use super::{Command, Duration, channel, run};

#[test]
fn reads_progress() {
    let (_stop, signal) = channel();
    let (send, events) = channel();
    let mut cmd = Command::new("cmd.exe");
    cmd.args(["/d", "/c", "echo P 42.5%"]);
    assert_eq!(run(cmd, &signal, send).unwrap(), "Saved");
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
    assert_eq!(run(cmd, &signal, send).unwrap(), "Cancelled");
}
#[test]
#[ignore = "requires local FFmpeg"]
fn cancels_ffmpeg_child() {
    let (stop, signal) = channel();
    let (send, events) = channel();
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile","-Command",r#"$p=Start-Process -PassThru -NoNewWindow target/runtime/ffmpeg.exe -ArgumentList '-v error -re -f lavfi -i anullsrc -f null -'; Start-Sleep -Milliseconds 700; if (!$p.HasExited) { Write-Output '[running]' }; $p.WaitForExit(); Write-Output '[exited]'"#]);
    let worker = std::thread::spawn(move || run(cmd, &signal, send));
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

#[test]
fn retry_only_for_extraction_and_forbidden() {
    for msg in [
        "HTTP Error 403: Forbidden",
        "ERROR: Unable to extract player",
        "ExtractorError",
    ] {
        assert!(super::retryable(msg))
    }
    for msg in ["Saved", "Cancelled", "Disk full", "HTTP Error 404"] {
        assert!(!super::retryable(msg))
    }
}
