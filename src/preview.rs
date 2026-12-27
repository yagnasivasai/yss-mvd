use super::downloader;
use serde_json::Value;
use std::{io, path::PathBuf};
pub struct Preview {
    pub title: String,
    sizes: Sizes,
    pub thumbnail: Option<PathBuf>,
    pub combined: Vec<String>,
    pub separate: Vec<String>,
    _dir: tempfile::TempDir,
}

pub fn heights(data: &Value, separate: bool) -> Vec<String> {
    let mut values = Vec::new();
    for f in data["formats"].as_array().into_iter().flatten() {
        if f["has_drm"] == true
            || !f["vcodec"].as_str().is_some_and(|v| v != "none")
            || (separate && f["acodec"] != "none")
        {
            continue;
        }
        if let Some(h) = f["height"].as_u64().filter(|h| *h > 0) {
            values.push(h)
        }
    }
    values.sort_unstable_by(|a, b| b.cmp(a));
    values.dedup();
    values.into_iter().map(|v| format!("{v}p")).collect()
}
pub fn load(link: String) -> io::Result<Preview> {
    let dir = tempfile::tempdir()?;
    let result = downloader()?
        .args([
            "--ignore-config",
            "--no-playlist",
            "--skip-download",
            "--no-simulate",
            "--write-thumbnail",
            "--dump-single-json",
            "--encoding",
            "utf-8",
            "-o",
            "preview.%(ext)s",
            "-P",
        ])
        .arg(dir.path())
        .arg("--")
        .arg(link)
        .output()?;
    if !result.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&result.stderr)
                .lines()
                .last()
                .unwrap_or("Preview unavailable")
                .to_owned(),
        ));
    }
    let data: Value = serde_json::from_slice(&result.stdout)?;
    let thumbnail = std::fs::read_dir(dir.path())?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            matches!(
                p.extension().and_then(|v| v.to_str()),
                Some("jpg" | "png" | "webp" | "jpeg")
            )
        });
    Ok(Preview {
        sizes: Sizes::read(&data),
        title: data["title"].as_str().unwrap_or("Untitled").to_owned(),
        thumbnail,
        combined: heights(&data, false),
        separate: heights(&data, true),
        _dir: dir,
    })
}

#[derive(Default)]
struct Sizes {
    duration: Option<f64>,
    combined: std::collections::HashMap<u64, Option<f64>>,
    separate: std::collections::HashMap<u64, Option<f64>>,
}

fn positive(n: &Value) -> Option<f64> {
    n.as_f64().filter(|v| v.is_finite() && *v > 0.)
}

fn stream_bytes(f: &Value, duration: Option<f64>) -> Option<f64> {
    positive(&f["filesize"])
        .or_else(|| positive(&f["filesize_approx"]))
        .or_else(|| {
            let rate = positive(&f["tbr"])
                .or_else(|| positive(&f[if f["vcodec"] == "none" { "abr" } else { "vbr" }]))?;
            Some(rate * 125. * duration?)
        })
}

impl Sizes {
    fn read(data: &Value) -> Self {
        let duration = positive(&data["duration"]);
        let mut sizes = Self {
            duration,
            ..Default::default()
        };
        // yt-dlp orders formats from least to most preferred.
        let formats = data["formats"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let audio = formats
            .iter()
            .rev()
            .find(|f| f["vcodec"] == "none" && f["acodec"] != "none" && f["has_drm"] != true)
            .and_then(|f| stream_bytes(f, duration));
        for f in formats {
            if f["has_drm"] == true || !f["vcodec"].as_str().is_some_and(|v| v != "none") {
                continue;
            }
            let Some(h) = f["height"].as_u64() else {
                continue;
            };
            let bytes = stream_bytes(f, duration);
            let total = if f["acodec"] == "none" {
                let both = bytes.zip(audio).map(|(video, sound)| video + sound);
                sizes.separate.insert(h, both);
                both
            } else {
                bytes
            };
            sizes.combined.insert(h, total);
        }
        sizes
    }

    fn estimate(&self, mode: usize, label: &str) -> Option<f64> {
        if mode == 2 {
            let rate = label.strip_suffix('K')?.parse::<f64>().ok()?;
            return Some(rate * 125. * self.duration?);
        }
        let height = label.strip_suffix('p')?.parse::<u64>().ok()?;
        let map = if mode == 3 {
            &self.separate
        } else {
            &self.combined
        };
        map.get(&height).copied().flatten()
    }
}

impl Preview {
    pub fn estimate(&self, mode: usize, label: &str) -> String {
        match self.sizes.estimate(mode, label) {
            Some(n) if n >= 1e9 => format!("≈{:.2} GB", n / 1e9),
            Some(n) if n >= 1e6 => format!("≈{:.1} MB", n / 1e6),
            Some(n) => format!("≈{:.0} KB", (n / 1e3).max(1.)),
            None => "Unknown".into(),
        }
    }
}

#[cfg(test)]
#[path = "../tests/preview.rs"]
mod tests;
