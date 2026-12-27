use super::*;
#[test]
fn signed_manifests() {
    let stable = include_bytes!("fixtures/yt-dlp-SHA2-256SUMS");
    let sig = include_bytes!("fixtures/yt-dlp-SHA2-256SUMS.sig");
    assert_eq!(
        checksum(stable, sig).unwrap().to_uppercase(),
        serde_json::from_str::<serde_json::Value>(include_str!("../tools.lock.json")).unwrap()["yt-dlp"]
            [1]
    );
    let nightly = include_bytes!("fixtures/yt-dlp-nightly-builds-SHA2-256SUMS");
    checksum(
        nightly,
        include_bytes!("fixtures/yt-dlp-nightly-builds-SHA2-256SUMS.sig"),
    )
    .unwrap();
    assert!(checksum(nightly, sig).is_err());
}

#[test]
fn rollback_restores_previous_then_bundle() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = State {
        active: Some(Release {
            channel: Channel::Nightly,
            tag: "2026.12.22.232701".into(),
        }),
        previous: Some(Release {
            channel: Channel::Stable,
            tag: "2026.12.12".into(),
        }),
        ..State::default()
    };
    state.rollback();
    save(dir.path(), &state).unwrap();
    let mut loaded = read(dir.path()).unwrap();
    assert_eq!(loaded.active.unwrap().tag, "2026.12.12");
    loaded = read(dir.path()).unwrap();
    loaded.rollback();
    save(dir.path(), &loaded).unwrap();
    assert!(read(dir.path()).unwrap().active.is_none());
}
#[test]
fn rejects_corrupt_exe() {
    let tmp = tempfile::tempdir().unwrap();
    let release = Release {
        channel: Channel::Stable,
        tag: "2026.12.12".into(),
    };
    let dir = release.dir(tmp.path()).unwrap();
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("sums"),
        include_bytes!("fixtures/yt-dlp-SHA2-256SUMS"),
    )
    .unwrap();
    fs::write(
        dir.join("sums.sig"),
        include_bytes!("fixtures/yt-dlp-SHA2-256SUMS.sig"),
    )
    .unwrap();
    fs::write(dir.join("yt-dlp.exe"), b"wrong").unwrap();
    assert_eq!(
        release.verified(tmp.path()).unwrap_err().to_string(),
        "yt-dlp checksum mismatch"
    );
    assert!(version("../unsafe").is_err());
}

#[test]
#[ignore = "opt-in live release verification"]
fn live_nightly() -> anyhow::Result<()> {
    if std::env::var_os("YSS_LIVE_UPDATE").is_none() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let run = |action| apply_in(action, tmp.path().to_owned());
    let (checked, _) = run(Action::Choose(Channel::Nightly))?;
    let tag = checked.candidate().unwrap();
    let (installed, _) = run(Action::Install)?;
    assert_eq!(installed.active.as_ref().unwrap().tag, tag);
    installed.active.unwrap().verified(tmp.path())?;
    let (back, _) = run(Action::Rollback)?;
    assert!(back.active.is_none());
    assert!(read(tmp.path())?.active.is_none());
    Ok(())
}

#[test]
fn daily_check_respects_manual_check_time() {
    let tmp = tempfile::tempdir().unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let state = State {
        checked: now,
        channel: Channel::Nightly,
        ..State::default()
    };
    save(tmp.path(), &state).unwrap();
    let (cached, message) = apply_in(Action::Daily, tmp.path().into()).unwrap();
    assert_eq!(cached.channel, Channel::Nightly);
    assert!(message.is_empty());
    assert_eq!(cached.checked, now);
}
