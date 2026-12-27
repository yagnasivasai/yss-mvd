#![windows_subsystem = "windows"]
use gpui::prelude::FluentBuilder;
use gpui::*;
mod job;
mod preview;
mod update;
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
    (
        "Video + audio",
        "One video with sound. Choose an available resolution.",
    ),
    (
        "Original audio",
        "Audio only in the source format, usually M4A or WebM. No conversion.",
    ),
    (
        "MP3 audio",
        "Converts audio to MP3. Higher bitrates use more space and can preserve more detail.",
    ),
    (
        "Separate tracks",
        "Silent video and audio in two files. Choose the video resolution.",
    ),
];

const BITRATES: &[&str] = &["128K", "192K", "256K", "320K"];

fn format_selector(mode: usize, resolution: &str) -> String {
    let limit = resolution
        .strip_suffix('p')
        .map(|h| format!("[height={h}]"))
        .unwrap_or_default();
    match mode {
        0 => format!("bv*{limit}+ba/b{limit}"),
        1 => "ba".into(),
        2 => "ba/b".into(),
        _ => format!("bv{limit},ba"),
    }
}
struct Panel {
    fit_content: bool,
    settings_open: bool,
    tools: update::State,
    updating: bool,
    update_message: String,
    link: String,
    preview: Option<preview::Preview>,
    generation: u64,
    folder: PathBuf,
    mode: usize,
    resolution: String,
    bitrate: usize,
    status: String,
    progress: f32,
    cancel: Option<Sender<()>>,
}
impl Panel {
    fn update_tools(&mut self, action: update::Action, cx: &mut Context<Self>) {
        if self.updating || self.cancel.is_some() {
            return;
        }
        let silent = matches!(action, update::Action::Daily);
        if !silent {
            self.update_message = match action {
                update::Action::Install => "Downloading and verifying yt-dlp...",
                update::Action::Rollback => "Checking previous version...",
                _ => "Checking for updates...",
            }
            .into();
        }
        self.updating = true;
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { update::apply(action) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |s, cx| {
                s.updating = false;
                match result {
                    Ok((state, message)) => {
                        s.tools = state;
                        if !silent && !message.is_empty() {
                            s.update_message = message
                        }
                    }
                    Err(e) => {
                        s.tools = update::current();
                        if silent {
                            return;
                        }
                        s.update_message = format!("Update failed: {e}").chars().take(90).collect();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn choices(&self) -> &[String] {
        self.preview
            .as_ref()
            .map(|p| {
                if self.mode == 3 {
                    p.separate.as_slice()
                } else {
                    p.combined.as_slice()
                }
            })
            .unwrap_or_default()
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.preview = None;
        self.fit_content = true;
        self.progress = 0.;
        self.resolution.clear();
        let link = self.link.clone();
        if !url::Url::parse(&link).is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.host_str().is_some_and(|h| {
                    h == "youtu.be" || h == "youtube.com" || h.ends_with(".youtube.com")
                })
        }) {
            self.status = "Paste a YouTube URL".into();
            return;
        }
        self.status = "Loading video details...".into();
        let task = cx
            .background_executor()
            .spawn(async move { preview::load(link) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |s, cx| {
                if generation != s.generation {
                    return;
                }
                match result {
                    Ok(info) => {
                        s.preview = Some(info);
                        s.fit_content = true;
                        s.resolution = s.choices().first().cloned().unwrap_or_default();
                        if s.cancel.is_none() {
                            s.status = "Ready".into()
                        }
                    }
                    Err(e) => {
                        if s.cancel.is_none() {
                            s.status = format!("Preview unavailable: {e}")
                        }
                    }
                }
                cx.notify()
            });
        })
        .detach()
    }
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
        let resolution = self.resolution.clone();
        if matches!(self.mode, 0 | 3) && resolution.is_empty() {
            self.status = "Wait for available resolutions or paste the link again.".into();
            return;
        }
        let bitrate = self.bitrate;
        let (stop, signal) = channel();
        let (send, events) = channel();
        self.cancel = Some(stop);
        self.progress = 0.;
        self.status = "Connecting...".into();
        thread::spawn(move || {
            let result = download(
                folder,
                mode,
                resolution,
                bitrate,
                url,
                &signal,
                send.clone(),
            )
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
                            s.tools = update::current();
                            s.update_message.clear();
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
fn retryable(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    [
        "http error 403",
        "403 forbidden",
        "extractorerror",
        "extractor error",
        "unable to extract",
        "failed to extract",
        "signature extraction failed",
        "nsig extraction failed",
    ]
    .iter()
    .any(|pattern| lower.contains(pattern))
}
fn run(
    mut cmd: Command,
    signal: &Receiver<()>,
    send: Sender<(String, Option<f32>)>,
) -> std::io::Result<String> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let (job, mut child) = job::launch(&mut cmd)?;
    let output = child.stdout.take().unwrap();
    let errors = child.stderr.take().unwrap();
    let error = thread::spawn(move || {
        BufReader::new(errors)
            .lines()
            .map_while(Result::ok)
            .fold(None::<String>, |prior, line| match prior {
                Some(old) if retryable(&old) => Some(old),
                _ => Some(line),
            })
    });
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
                .py_1p5()
                .bg(rgb(0x263449))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(0x364861)))
        };
        let page = div()
            .id("download-page")
            .overflow_y_scroll()
            .size_full()
            .bg(rgb(0x101827))
            .text_color(rgb(0xeaf1ff))
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_2xl().child(if self.settings_open {
                        "Settings"
                    } else {
                        "YouTube downloader"
                    }))
                    .child(
                        button("settings")
                            .text_sm()
                            .child(if self.settings_open {
                                "Back to downloads"
                            } else {
                                "Settings"
                            })
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.settings_open = !s.settings_open;
                                s.fit_content = !s.settings_open && s.preview.is_some();
                                cx.notify()
                            })),
                    ),
            );
        if self.settings_open {
            return page
                .child(div().text_lg().child("yt-dlp updates"))
                .child(div().text_sm().text_color(rgb(0xb7c9dc)).child(
                    "Stable is recommended for daily use. Nightly includes the latest fixes.",
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .border_t_1()
                        .border_color(rgb(0x304057))
                        .pt_3()
                        .text_sm()
                        .child(div().text_color(rgb(0xb7c9dc)).child(format!(
                            "yt-dlp   {}    {}",
                            self.tools.active_name(),
                            self.update_message
                        )))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .flex_wrap()
                                .children(
                                    [
                                        ("Stable", update::Channel::Stable),
                                        ("Nightly", update::Channel::Nightly),
                                    ]
                                    .into_iter()
                                    .map(|(name, channel)| {
                                        button(name)
                                            .when(self.tools.channel == channel, |b| {
                                                b.bg(rgb(0x116961))
                                            })
                                            .child(name)
                                            .on_click(cx.listener(move |s, _, _, cx| {
                                                s.update_tools(update::Action::Choose(channel), cx)
                                            }))
                                    }),
                                )
                                .when_some(self.tools.candidate(), |row, tag| {
                                    row.child(
                                        button("install")
                                            .bg(rgb(0x116961))
                                            .child(format!("Install {tag}"))
                                            .on_click(cx.listener(|s, _, _, cx| {
                                                if s.cancel.is_none() {
                                                    s.update_tools(update::Action::Install, cx)
                                                }
                                            })),
                                    )
                                })
                                .when_some(self.tools.rollback_name(), |row, version| {
                                    row.child(
                                        button("rollback")
                                            .child(format!("Roll back to {version}"))
                                            .on_click(cx.listener(|s, _, _, cx| {
                                                if s.cancel.is_none() {
                                                    s.update_tools(update::Action::Rollback, cx)
                                                }
                                            })),
                                    )
                                })
                                .when(self.updating || busy, |row| row.opacity(0.6)),
                        ),
                );
        }
        let fit = std::mem::take(&mut self.fit_content);
        page.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .flex_none()
                .on_children_prepainted(move |bounds, window, cx| {
                    if !fit || window.is_maximized() || window.is_fullscreen() {
                        return;
                    }
                    let Some(last) = bounds.last() else { return };
                    let viewport = window.viewport_size();
                    let content = last.bottom() - bounds[0].origin.y + px(92.);
                    let frame = window.bounds().size.height - viewport.height;
                    let Some(display) = window.display(cx) else {
                        return;
                    };
                    let limit = display.visible_bounds().size.height - frame - px(24.);
                    let height = content.max(px(400.)).min(limit);
                    if (height - viewport.height).abs() >= px(1.) {
                        window.defer(cx, move |win, _| win.resize(size(viewport.width, height)));
                    }
                })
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
                                s.refresh(cx);
                                cx.notify()
                            }
                        })),
                )
                .child(div().flex().gap_2().children(MODES.iter().enumerate().map(
                    |(i, (name, _))| {
                        button(*name)
                            .when(i == self.mode, |b| b.bg(rgb(0x116961)))
                            .child(*name)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if s.cancel.is_none() {
                                    s.mode = i;
                                    s.fit_content = true;
                                    if matches!(i, 0 | 3) && !s.choices().contains(&s.resolution) {
                                        s.resolution =
                                            s.choices().first().cloned().unwrap_or_default()
                                    }
                                    cx.notify()
                                }
                            }))
                    },
                )))
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(0xb7c9dc))
                        .child(MODES[self.mode].1),
                )
                .when_some(self.preview.as_ref(), |panel, p| {
                    panel.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when_some(
                                p.thumbnail.clone().filter(|_| matches!(self.mode, 0 | 3)),
                                |row, path| {
                                    row.child(
                                        img(path)
                                            .w(px(96.))
                                            .h(px(54.))
                                            .object_fit(ObjectFit::Contain),
                                    )
                                },
                            )
                            .child(div().flex_1().truncate().child(p.title.clone())),
                    )
                })
                .when(self.mode != 1, |panel| {
                    let audio = self.mode == 2;
                    let choices: Vec<String> = if audio {
                        BITRATES.iter().map(|v| v.to_string()).collect()
                    } else {
                        self.choices().to_vec()
                    };
                    if choices.is_empty() {
                        return panel.child(div().text_sm().child(if self.preview.is_some() {
                            "No available video resolutions for this mode"
                        } else {
                            "Paste a link to see available resolutions"
                        }));
                    }

                    let active = if audio {
                        self.bitrate
                    } else {
                        choices
                            .iter()
                            .position(|v| v == &self.resolution)
                            .unwrap_or(0)
                    };
                    panel.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_sm()
                            .flex_wrap()
                            .child(if audio { "MP3 bitrate" } else { "Resolution" })
                            .children(choices.iter().enumerate().map(|(index, label)| {
                                button(
                                    BITRATES
                                        .get(index)
                                        .copied()
                                        .filter(|_| audio)
                                        .unwrap_or("quality"),
                                )
                                .id(("quality", index))
                                .when(index == active, |b| b.bg(rgb(0x116961)))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .child(if audio {
                                            format!("{} kbps", label.trim_end_matches('K'))
                                        } else {
                                            label.to_string()
                                        })
                                        .when_some(self.preview.as_ref(), |b, p| {
                                            b.child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(0xd2e7ed))
                                                    .child(p.estimate(self.mode, label)),
                                            )
                                        }),
                                )
                                .on_click(cx.listener(
                                    move |s, _, _, cx| {
                                        if s.cancel.is_none() {
                                            if audio {
                                                s.bitrate = index
                                            } else {
                                                s.resolution = s.choices()[index].clone()
                                            }
                                            cx.notify()
                                        }
                                    },
                                ))
                            })),
                    )
                })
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
                ),
        )
    }
}
fn download(
    folder: PathBuf,
    mode: usize,
    resolution: String,
    bitrate: usize,
    url: url::Url,
    signal: &Receiver<()>,
    send: Sender<(String, Option<f32>)>,
) -> std::io::Result<String> {
    let attempt = || -> std::io::Result<String> {
        let mut cmd = downloader()?;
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
            .arg(&folder)
            .args([
                "-o",
                if mode == 2 {
                    format!(
                        "%(title).140s [%(id)s].%(format_id)s.{}.%(ext)s",
                        BITRATES[bitrate]
                    )
                } else {
                    "%(title).140s [%(id)s].%(format_id)s.%(ext)s".into()
                }
                .as_str(),
                "-f",
                &format_selector(mode, &resolution),
            ]);
        if mode == 2 {
            cmd.args([
                "-x",
                "--audio-format",
                "mp3",
                "--audio-quality",
                BITRATES[bitrate],
            ]);
        }
        cmd.arg("--").arg(url.as_str());
        run(cmd, signal, send.clone())
    };
    let result = attempt()?;
    if !retryable(&result) {
        return Ok(result);
    }
    if !matches!(signal.try_recv(), Err(TryRecvError::Empty)) {
        return Ok("Cancelled".into());
    }
    let _ = send.send(("Checking yt-dlp before one retry...".into(), Some(0.)));
    let repair = update::apply(update::Action::Repair);
    if !matches!(signal.try_recv(), Err(TryRecvError::Empty)) {
        return Ok("Cancelled".into());
    }
    let _ = send.send(("Retrying once...".into(), Some(0.)));
    let retry = attempt()?;
    if let Err(e) = repair
        && retry != "Saved"
        && retry != "Cancelled"
    {
        return Ok(format!("{retry} (Update failed: {e})"));
    }
    Ok(retry)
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
                    size(px(640.), px(400.)),
                    cx,
                ))),
                ..Default::default()
            },
            |window, cx| {
                let folder = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default())
                    .join("Downloads");
                let view = cx.new(|cx| {
                    let mut panel = Panel {
                        fit_content: false,
                        settings_open: false,
                        tools: update::current(),
                        updating: false,
                        update_message: String::new(),
                        link: String::new(),
                        folder,
                        mode: 0,
                        resolution: String::new(),
                        preview: None,
                        generation: 0,
                        bitrate: 1,
                        status: "Ready".into(),
                        progress: 0.,
                        cancel: None,
                    };
                    panel.update_tools(update::Action::Daily, cx);
                    cx.spawn(async move |view, cx| {
                        loop {
                            cx.background_executor()
                                .timer(Duration::from_secs(3600))
                                .await;
                            if view
                                .update(cx, |s, cx| s.update_tools(update::Action::Daily, cx))
                                .is_err()
                            {
                                break;
                            }
                        }
                    })
                    .detach();
                    panel
                });
                cx.new(|cx| Root::new(view, window, cx))
            },
        )
        .detach_and_log_err(cx);
    });
    Ok(())
}

#[cfg(test)]
#[path = "../tests/worker.rs"]
mod tests;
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

fn downloader() -> std::io::Result<Command> {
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
        let mut local = Command::new(update::executable(&runtime));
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
    cmd.arg("--no-update").creation_flags(0x08000000);
    Ok(cmd)
}
