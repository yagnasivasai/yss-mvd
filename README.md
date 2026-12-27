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

## Updating yt-dlp

The portable app checks the selected channel on startup if 24 hours have elapsed since the last check. While open, it checks hourly whether another day has passed. The daily check automatically installs verified updates on the selected channel while idle. Manual checks let you review the version before installation.

Choose **Stable** (default) or **Nightly** to check that channel. Click **Install** to apply a manual update. After an HTTP 403 or extractor failure, the app checks the selected channel for a verified update and retries once. It never switches channels automatically. Switching channels can offer an older stable version. Wait for any download to finish before installing or rolling back.

The app checks the official OpenPGP signature against the [embedded yt-dlp key](assets/yt-dlp-public.asc), verifies the Windows executable's SHA-256 and runs its version check before activation. Both previews and downloads use the selected executable. **Roll back** restores the previous verified version, then the bundled copy if needed. No network connection is required for rollback.

Updates are stored under %LOCALAPPDATA%\YSS\Tools\yt-dlp. Close the app and remove this subfolder to reset to the bundled version and clear update settings. FFmpeg, FFprobe and Deno stay pinned. A signing key change requires a new trusted app build.

To run the optional live update test, set YSS_LIVE_UPDATE=1 and run cargo test --features portable live_nightly -- --ignored. The test uses a temporary directory.


## Android personal test build

On a 64-bit ARM phone running Android 10 or later, open GitHub Actions → Android APK → successful run → Artifacts → yss-mvd-android-arm64. Extract the ZIP and tap yss-mvd-arm64.apk. Allow installation from your file manager if Android asks. The APK uses a debug key. Future CI runs may use a different key, requiring uninstalling the earlier test app first.

Copy a YouTube link and tap **Paste and preview**, or type a URL and press Enter. Choose video with audio, original audio, MP3, or separate tracks. Select a resolution or MP3 bitrate and tap **Download**. Keep the app open until saving finishes. Files appear in Downloads/YSS. Temporary conversion and export require additional free space.

To build locally with Java 17, Android SDK 35 and Gradle 8.11.1, run 'gradle -p android assembleDebug'. The Android app uses the Android yt-dlp and FFmpeg libraries and their bundled QuickJS runtime. Tool updates are delivered with APK builds.
