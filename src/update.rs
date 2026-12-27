use anyhow::{Context, Result, ensure};
use pgp::composed::{Deserializable, DetachedSignature, SignedPublicKey};
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

fn checksum(data: &[u8], sig: &[u8]) -> Result<String> {
    let (key, _) =
        SignedPublicKey::from_armor_single(&include_bytes!("../assets/yt-dlp-public.asc")[..])?;
    let signature = DetachedSignature::from_bytes(sig)?;
    signature.verify(&key, data)?;
    let hash = std::str::from_utf8(data)?
        .lines()
        .find_map(|line| line.strip_suffix("  yt-dlp.exe"))
        .context("Missing Windows checksum")?;
    ensure!(
        hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid checksum"
    );
    Ok(hash.to_ascii_lowercase())
}
#[cfg(test)]
#[path = "../tests/update.rs"]
mod tests;

use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq, Debug)]
pub enum Channel {
    #[default]
    Stable,
    Nightly,
}
impl Channel {
    fn repo(self) -> &'static str {
        match self {
            Self::Stable => "yt-dlp",
            Self::Nightly => "yt-dlp-nightly-builds",
        }
    }
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Release {
    channel: Channel,
    tag: String,
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct State {
    pub channel: Channel,
    active: Option<Release>,
    previous: Option<Release>,
    available: Option<Release>,
    checked: u64,
}
pub enum Action {
    Daily,
    Repair,
    Check,
    Choose(Channel),
    Install,
    Rollback,
}
fn root() -> io::Result<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("Missing LOCALAPPDATA"))?,
    )
    .join("YSS/Tools/yt-dlp"))
}
fn read(dir: &Path) -> io::Result<State> {
    match fs::read(dir.join("state.json")) {
        Ok(data) => Ok(serde_json::from_slice(&data)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(State::default()),
        Err(e) => Err(e),
    }
}
fn save(dir: &Path, state: &State) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut file, state)?;
    file.as_file().sync_all()?;
    file.persist(dir.join("state.json"))?;
    Ok(())
}
pub fn current() -> State {
    root().and_then(|d| read(&d)).unwrap_or_default()
}
fn bundled() -> String {
    serde_json::from_str::<serde_json::Value>(include_str!("../tools.lock.json")).unwrap()["yt-dlp"]
        [0]
    .as_str()
    .unwrap()
    .to_owned()
}
fn version(tag: &str) -> Result<Vec<u32>> {
    ensure!(
        tag.len() <= 32
            && matches!(tag.split('.').count(), 3 | 4)
            && tag
                .split('.')
                .all(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit())),
        "Invalid release version"
    );
    tag.split('.').map(|v| Ok(v.parse()?)).collect()
}
impl State {
    pub fn active_name(&self) -> String {
        self.active
            .as_ref()
            .map(|r| format!("{:?} {}", r.channel, r.tag))
            .unwrap_or_else(|| format!("Bundled {}", bundled()))
    }
    pub fn candidate(&self) -> Option<String> {
        self.available.as_ref().map(|r| r.tag.clone())
    }
    pub fn rollback_name(&self) -> Option<String> {
        self.active.as_ref().map(|_| {
            self.previous
                .as_ref()
                .map(|r| r.tag.clone())
                .unwrap_or_else(|| "bundled".into())
        })
    }
    fn rollback(&mut self) {
        self.active = self.previous.take();
        self.available = None;
    }
    fn newer(&self, tag: &str) -> Result<bool> {
        let latest = version(tag)?;
        Ok(match &self.active {
            Some(active) if active.channel != self.channel => true,
            Some(active) => latest > version(&active.tag)?,
            None => latest > version(&bundled())?,
        })
    }
}
fn get(url: &str, max: u64) -> Result<Vec<u8>> {
    let mut response = ureq::get(url)
        .header("User-Agent", "yss-mvd-updater")
        .config()
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .call()?;
    Ok(response.body_mut().with_config().limit(max).read_to_vec()?)
}
impl Release {
    fn dir(&self, root: &Path) -> Result<PathBuf> {
        version(&self.tag)?;
        Ok(root.join(self.channel.repo()).join(&self.tag))
    }
    fn verified(&self, root: &Path) -> Result<PathBuf> {
        let dir = self.dir(root)?;
        let expected = checksum(
            &fs::read(dir.join("sums"))?,
            &fs::read(dir.join("sums.sig"))?,
        )?;
        let path = dir.join("yt-dlp.exe");
        let mut digest = Sha256::new();
        io::copy(&mut fs::File::open(&path)?, &mut digest)?;
        ensure!(
            format!("{:x}", digest.finalize()) == expected,
            "yt-dlp checksum mismatch"
        );
        Ok(path)
    }
    fn install(&self, root: &Path) -> Result<()> {
        let dir = self.dir(root)?;
        let base = format!(
            "https://github.com/yt-dlp/{}/releases/download/{}",
            self.channel.repo(),
            self.tag
        );
        let sums = get(&format!("{base}/SHA2-256SUMS"), 131072)?;
        let sig = get(&format!("{base}/SHA2-256SUMS.sig"), 16384)?;
        let hash = checksum(&sums, &sig).context("Invalid release signature")?;
        let bytes = get(&format!("{base}/yt-dlp.exe"), 100_000_000)?;
        ensure!(
            format!("{:x}", Sha256::digest(&bytes)) == hash,
            "Invalid download checksum"
        );
        fs::create_dir_all(dir.parent().unwrap())?;
        let stage = tempfile::tempdir_in(dir.parent().unwrap())?;
        fs::write(stage.path().join("sums"), sums)?;
        fs::write(stage.path().join("sums.sig"), sig)?;
        let exe = stage.path().join("yt-dlp.exe");
        fs::write(&exe, bytes)?;
        let mut cmd = Command::new(exe);
        cmd.creation_flags(0x08000000)
            .args(["--ignore-config", "--version"])
            .stdout(std::process::Stdio::piped());
        let (_job, mut child) = crate::job::launch(&mut cmd)?;
        let start = std::time::Instant::now();
        while child.try_wait()?.is_none() {
            ensure!(
                start.elapsed() < Duration::from_secs(30),
                "Version check timed out"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
        let output = child.wait_with_output()?;
        ensure!(
            output.status.success() && std::str::from_utf8(&output.stdout)?.trim() == self.tag,
            "Unexpected yt-dlp version"
        );
        if dir.exists() {
            if self.verified(root).is_ok() {
                return Ok(());
            }
            let quarantine = tempfile::tempdir_in(dir.parent().unwrap())?;
            fs::rename(&dir, quarantine.path().join("invalid"))?;
        }
        fs::rename(stage.path(), dir)?;
        Ok(())
    }
}
pub fn executable(runtime: &Path) -> PathBuf {
    let fallback = runtime.join("yt-dlp.exe");
    let Ok(dir) = root() else { return fallback };
    let Ok(state) = read(&dir) else {
        return fallback;
    };
    state
        .active
        .iter()
        .chain(state.previous.iter())
        .find_map(|r| r.verified(&dir).ok())
        .unwrap_or(fallback)
}
pub fn apply(action: Action) -> Result<(State, String)> {
    apply_in(action, root()?)
}
fn apply_in(action: Action, dir: PathBuf) -> Result<(State, String)> {
    fs::create_dir_all(&dir)?;
    let lock = fs::File::create(dir.join("update.lock"))?;
    lock.try_lock().context("Updater busy")?;
    let mut s = read(&dir)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    match action {
        Action::Rollback => {
            if let Some(prev) = &s.previous {
                if prev.verified(&dir).is_err() {
                    s.previous = None;
                }
            }
            s.rollback();
            save(&dir, &s)?;
            return Ok((s, "Rolled back".into()));
        }
        Action::Install => return activate(s, &dir),
        Action::Daily if s.checked <= now && now - s.checked < 86400 => {
            return Ok((s, String::new()));
        }
        Action::Choose(channel) => {
            s.channel = channel;
            s.available = None;
        }
        _ => {}
    }
    s.checked = now;
    save(&dir, &s)?;
    let url = format!(
        "https://api.github.com/repos/yt-dlp/{}/releases/latest",
        s.channel.repo()
    );
    let info: serde_json::Value = serde_json::from_slice(&get(&url, 2_000_000)?)?;
    let tag = info["tag_name"]
        .as_str()
        .context("Missing release version")?;
    s.available = s.newer(tag)?.then(|| Release {
        channel: s.channel,
        tag: tag.into(),
    });
    save(&dir, &s)?;
    if matches!(action, Action::Repair | Action::Daily) && s.available.is_some() {
        return activate(s, &dir);
    }
    let msg = if s.available.is_some() {
        "Update available"
    } else {
        "Up to date"
    };
    Ok((s, msg.into()))
}

fn activate(mut s: State, dir: &Path) -> Result<(State, String)> {
    let next = s.available.clone().context("Check for updates first")?;
    ensure!(
        next.channel == s.channel && s.newer(&next.tag)?,
        "Check again"
    );
    next.install(&dir)?;
    s.previous = s.active.replace(next);
    s.available = None;
    save(&dir, &s)?;
    return Ok((s, "Verified and installed".into()));
}
