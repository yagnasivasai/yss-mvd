# yss-mvd

A portable Windows app for downloading a single YouTube video, saving just the audio, or getting separate video and audio files.

## Download for Windows · v1.0.0

| Your PC | Direct download |
| --- | --- |
| Intel or AMD (x64) | [Download yss-mvd-v1.0.0-windows-x64.exe](https://github.com/yagnasivasai/yss-mvd/releases/download/v1.0.0/yss-mvd-v1.0.0-windows-x64.exe) · 157 MB |
| Windows 11 on Arm (ARM64) | [Download yss-mvd-v1.0.0-windows-arm64.exe](https://github.com/yagnasivasai/yss-mvd/releases/download/v1.0.0/yss-mvd-v1.0.0-windows-arm64.exe) · 154 MB |

Unsure which file to choose? Open **Settings → System → About** and look for **System type**. Choose x64 for an x64-based processor or ARM64 for an ARM-based processor.

Double-click the downloaded executable to open the app. It bundles yt-dlp, FFmpeg, FFprobe, and Deno, so you can skip installation. The first link may take longer to load while the app extracts these tools.

## How to download

1. Copy a YouTube video link. Use a video you own or have permission to download.
2. Click **Paste URL from clipboard**. Wait for the title and thumbnail to appear. To switch videos, copy another link and click the URL area again.
3. Choose an output mode from the table below. For video, select one of the available resolutions. For MP3, select a bitrate.
4. Click **Save in** to change the destination, or keep the default **Downloads** folder.
5. Click **Download**. When the status says **Saved**, open the destination folder to find your files.

| Mode | What you get |
| --- | --- |
| **Video + audio** | One video with sound. The highest available resolution is selected by default. |
| **Original audio** | Audio in its source format, usually M4A or WebM, without conversion. |
| **MP3 audio** | An MP3 at 128, 192, 256, or 320 kbps. Higher bitrates produce larger files. |
| **Separate tracks** | A silent video and an audio file for editing. Only resolutions with a video-only stream appear. |

Sizes marked **≈** are estimates. For separate tracks, the estimate covers both files together. **Unknown** means the video metadata lacks enough information to estimate the size.

The app downloads one video at a time, even when the link includes a playlist. Progress resets for each track. **Cancel** stops the download and any active conversion. Partial files may remain for resuming. The app skips existing files with the same name.

## Bundled tools

The app caches its tools in `%LOCALAPPDATA%\YSS\Tools`. To reclaim space, close the app and delete that folder. The app recreates it the next time it needs the tools. The ARM64 build runs the bundled x64 tools through Windows 11 emulation.

## Build from source

Install Rust with the MSVC toolchain, Visual Studio C++ build tools, and Python 3.13. From the repository root in PowerShell, run:

```powershell
python pack.py
cargo test --locked --features portable -- --include-ignored
cargo build --locked --release --features portable
```

The packaging script downloads missing tools and checks their SHA-256 hashes against [tools.lock.json](tools.lock.json). Run `target\release\yss-mv.exe` to open the portable build. Pass `--check-tools` to verify the bundled tools without downloading a video.

## Icon credits

The app icon adapts the [Lucide download icon](https://lucide.dev/icons/download) with a teal background. See the [Lucide license](assets/lucide-LICENSE.txt).
