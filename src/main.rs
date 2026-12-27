#![windows_subsystem = "windows"]
use gpui::prelude::FluentBuilder;
use gpui::*;
mod job;
use gpui_component::Root;
use std::{
    io::{BufRead, BufReader},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc::*,
    thread,
    time::Duration,
};

const MODES: [(&str, &str); 4] = [
    ("Video + audio", "bv*+ba/b"),
    ("Original audio", "ba"),
    ("MP3 audio", "ba/b"),
    ("Separate tracks", "bv,ba"),
];
struct Panel {
    link: String,
    folder: PathBuf,
    mode: usize,
    status: String,
    progress: f32,
    cancel: Option<Sender<()>>,
}
impl Panel {
    fn start(&mut self, cx: &mut Context<Self>) {
        let Ok(url) = url::Url::parse(&self.link) else {
            self.status = "Paste a YouTube link first".into();
            return;
        };
        if !matches!(url.scheme(), "https" | "http")
            || !url.host_str().is_some_and(|h| {
                h == "youtu.be" || h == "youtube.com" || h.ends_with(".youtube.com")
            })
        {
            self.status = "Use a YouTube URL".into();
            return;
        }
        let folder = self.folder.clone();
        let mode = self.mode;
        let (stop, signal) = channel();
        let (send, events) = channel();
        self.cancel = Some(stop);
        self.progress = 0.;
        self.status = "Connecting...".into();
        thread::spawn(move || {
            let result = download(folder, mode, url, signal, send.clone())
                .unwrap_or_else(|e| format!("Download process failed. {e}"));
            let _ = send.send((result, None));
        });
        cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let done = view.update(cx, |s, cx| {
                    for (msg, value) in events.try_iter() {
                        s.status = msg;
                        s.progress = value.unwrap_or(if s.status == "Saved" { 1. } else { 0. });
                        cx.notify();
                        if value.is_none() {
                            s.cancel = None;
                            return true;
                        }
                    }
                    false
                });
                if !matches!(done, Ok(false)) {
                    break;
                }
            }
        })
        .detach();
    }
}
fn run(
    mut cmd: Command,
    signal: Receiver<()>,
    send: Sender<(String, Option<f32>)>,
) -> std::io::Result<String> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let (job, mut child) = job::launch(&mut cmd)?;
    let output = child.stdout.take().unwrap();
    let errors = child.stderr.take().unwrap();
    let error = thread::spawn(move || BufReader::new(errors).lines().map_while(Result::ok).last());
    thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if let Some(value) = line
                .strip_prefix('P')
                .and_then(|p| p.trim().strip_suffix('%'))
                .and_then(|p| p.parse::<f32>().ok())
            {
                let _ = send.send((format!("Current track   {value:.1}%"), Some(value / 100.)));
            } else if line.starts_with('[') {
                let _ = send.send((line, Some(0.)));
            }
        }
    });
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(if status.success() {
                "Saved".into()
            } else {
                error
                    .join()
                    .ok()
                    .flatten()
                    .unwrap_or("Download failed".into())
            });
        }
        if !matches!(
            signal.recv_timeout(Duration::from_millis(100)),
            Err(RecvTimeoutError::Timeout)
        ) {
            drop(job);
            child.wait()?;
            return Ok("Cancelled".into());
        }
    }
}
impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.cancel.is_some();
        let button = |id: &'static str| {
            div()
                .id(id)
                .rounded_md()
                .px_3()
                .py_2()
                .bg(rgb(0x263449))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(0x364861)))
        };
        div()
            .size_full()
            .bg(rgb(0x101827))
            .text_color(rgb(0xeaf1ff))
            .p_6()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_2xl().child("YouTube downloader"))
            .child(
                button("paste")
                    .child(if self.link.is_empty() {
                        "Paste URL from clipboard".into()
                    } else {
                        self.link.clone()
                    })
                    .truncate()
                    .on_click(cx.listener(|s, _, _, cx| {
                        if s.cancel.is_none() {
                            s.link = cx
                                .read_from_clipboard()
                                .and_then(|v| v.text())
                                .unwrap_or_default()
                                .trim()
                                .to_string();
                            cx.notify()
                        }
                    })),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .children(MODES.iter().enumerate().map(|(i, (name, _))| {
                        button(*name)
                            .when(i == self.mode, |b| b.bg(rgb(0x116961)))
                            .child(*name)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if s.cancel.is_none() {
                                    s.mode = i;
                                    cx.notify()
                                }
                            }))
                    })),
            )
            .child(
                button("folder")
                    .child(format!("Save in   {}", self.folder.display()))
                    .truncate()
                    .on_click(cx.listener(|s, _, _, cx| {
                        if s.cancel.is_some() {
                            return;
                        }
                        let picker = cx.prompt_for_paths(PathPromptOptions {
                            files: false,
                            directories: true,
                            multiple: false,
                            prompt: Some("Select folder".into()),
                        });
                        cx.spawn(async move |view, cx| {
                            if let Ok(Ok(Some(paths))) = picker.await {
                                let _ = view.update(cx, |s, cx| {
                                    if s.cancel.is_none() {
                                        s.folder = paths[0].clone();
                                        cx.notify()
                                    }
                                });
                            }
                        })
                        .detach()
                    })),
            )
            .child(
                div().h(px(6.)).rounded_full().bg(rgb(0x304057)).child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(rgb(0x52dfbf))
                        .w(relative(self.progress)),
                ),
            )
            .child(div().text_sm().child(self.status.clone()))
            .child(
                button("action")
                    .bg(rgb(if busy { 0x984047 } else { 0x126e63 }))
                    .child(if busy { "Cancel" } else { "Download" })
                    .on_click(cx.listener(|s, _, _, cx| {
                        if let Some(stop) = &s.cancel {
                            let _ = stop.send(());
                            s.status = "Cancelling...".into()
                        } else {
                            s.start(cx)
                        }
                        cx.notify()
                    })),
            )
    }
}
fn download(
    folder: PathBuf,
    mode: usize,
    url: url::Url,
    signal: Receiver<()>,
    send: Sender<(String, Option<f32>)>,
) -> std::io::Result<String> {
    #[cfg(feature = "portable")]
    let runtime = Some(unpack()?);
    #[cfg(not(feature = "portable"))]
    let runtime: Option<PathBuf> = None;
    let runtime = runtime.unwrap_or_else(|| {
        std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join("../runtime")
    });
    let mut cmd = if runtime.join("yt-dlp.exe").is_file() {
        let mut local = Command::new(runtime.join("yt-dlp.exe"));
        local
            .arg("--ffmpeg-location")
            .arg(&runtime)
            .arg("--js-runtimes")
            .arg(format!("deno:{}", runtime.join("deno.exe").display()));
        local
    } else if runtime.join("bin/yt-dlp.exe").is_file() {
        let mut local = Command::new(runtime.join("bin/yt-dlp.exe"));
        local
            .env("PYTHONPATH", &runtime)
            .arg("--ffmpeg-location")
            .arg(&runtime)
            .arg("--js-runtimes")
            .arg(format!("deno:{}", runtime.join("deno.exe").display()));
        local
    } else {
        Command::new("yt-dlp")
    };
    cmd.creation_flags(0x08000000)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .args([
            "--ignore-config",
            "--no-playlist",
            "--newline",
            "--no-color",
            "--progress-template",
            "download:P%(progress._percent_str)s",
            "--no-overwrites",
            "-P",
        ])
        .arg(folder)
        .args([
            "-o",
            "%(title).140s [%(id)s].%(format_id)s.%(ext)s",
            "-f",
            MODES[mode].1,
        ]);
    if mode == 2 {
        cmd.args(["-x", "--audio-format", "mp3"]);
    }
    cmd.arg("--").arg(url.as_str());
    run(cmd, signal, send)
}
fn main() -> std::io::Result<()> {
    #[cfg(feature = "portable")]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--check-tools")) {
        let tools = unpack()?;
        for name in ["yt-dlp.exe", "ffmpeg.exe", "ffprobe.exe", "deno.exe"] {
            let mut cmd = Command::new(tools.join(name));
            cmd.arg(if name.starts_with("ff") {
                "-version"
            } else {
                "--version"
            });
            let (_job, mut child) = job::launch(&mut cmd)?;
            if !child.wait()?.success() {
                return Err(std::io::Error::other(name));
            }
        }
        return Ok(());
    }
    gpui_platform::application().run(|cx| {
        gpui_component::init(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(640.), px(420.)),
                    cx,
                ))),
                ..Default::default()
            },
            |window, cx| {
                let folder = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default())
                    .join("Downloads");
                let view = cx.new(|_| Panel {
                    link: String::new(),
                    folder,
                    mode: 0,
                    status: "Ready".into(),
                    progress: 0.,
                    cancel: None,
                });
                cx.new(|cx| Root::new(view, window, cx))
            },
        )
        .detach_and_log_err(cx);
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Command, Duration, channel, run};

    #[test]
    fn reads_progress() {
        let (_stop, signal) = channel();
        let (send, events) = channel();
        let mut cmd = Command::new("cmd.exe");
        cmd.args(["/d", "/c", "echo P 42.5%"]);
        assert_eq!(run(cmd, signal, send).unwrap(), "Saved");
        assert_eq!(
            events.recv_timeout(Duration::from_secs(3)).unwrap().1,
            Some(0.425)
        );
    }

    #[test]
    fn cancels_worker() {
        let (stop, signal) = channel();
        let (send, _) = channel();
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-Command", "Start-Sleep 10"]);
        stop.send(()).unwrap();
        assert_eq!(run(cmd, signal, send).unwrap(), "Cancelled");
    }
    #[test]
    #[ignore = "requires local FFmpeg"]
    fn cancels_ffmpeg_child() {
        let (stop, signal) = channel();
        let (send, events) = channel();
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile","-Command",r#"$p=Start-Process -PassThru -NoNewWindow target/runtime/ffmpeg.exe -ArgumentList '-v error -re -f lavfi -i anullsrc -f null -'; Start-Sleep -Milliseconds 700; if (!$p.HasExited) { Write-Output '[running]' }; $p.WaitForExit(); Write-Output '[exited]'"#]);
        let worker = std::thread::spawn(move || run(cmd, signal, send));
        assert_eq!(
            events.recv_timeout(Duration::from_secs(10)).unwrap().0,
            "[running]"
        );
        stop.send(()).unwrap();
        assert_eq!(worker.join().unwrap().unwrap(), "Cancelled");
        // The inherited stdout pipe closes only once FFmpeg also exits.
        assert!(matches!(
            events.recv_timeout(Duration::from_secs(3)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
        ));
    }
}

#[cfg(feature = "portable")]
fn unpack() -> std::io::Result<PathBuf> {
    use sha2::{Digest, Sha256};
    use std::{fs, io};
    let dir = PathBuf::from(
        std::env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("Missing LOCALAPPDATA"))?,
    )
    .join("YSS/Tools");
    fs::create_dir_all(&dir)?;
    macro_rules! tool {
        ($name:literal) => {{
            let hash = include_str!(concat!("../target/runtime/", $name, ".sha"));
            let path = dir.join(concat!($name, ".exe"));
            let valid = || -> io::Result<bool> {
                let mut digest = Sha256::new();
                io::copy(&mut fs::File::open(&path)?, &mut digest)?;
                Ok(format!("{:x}", digest.finalize()) == hash)
            };
            if !valid().unwrap_or(false) {
                let mut file = tempfile::NamedTempFile::new_in(&dir)?;
                let bytes = &include_bytes!(concat!("../target/runtime/", $name, ".gz"))[..];
                io::copy(&mut flate2::read::GzDecoder::new(bytes), &mut file)?;
                if let Err(e) = file.persist(&path) {
                    if !valid()? {
                        return Err(e.error);
                    }
                }
                if !valid()? {
                    return Err(io::Error::other("Tool checksum failed"));
                }
            }
        }};
    }
    tool!("yt-dlp");
    tool!("ffmpeg");
    tool!("ffprobe");
    tool!("deno");
    Ok(dir)
}
