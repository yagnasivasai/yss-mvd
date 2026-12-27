"""Prepare the pinned Windows x64 tools for cargo build --features portable."""
import gzip
import hashlib
import io
import json
import tarfile
import urllib.request
import zipfile
from pathlib import Path


def fetch(url):
    with urllib.request.urlopen(url, timeout=120) as response:
        return response.read()


def download(name, version):
    if name == "yt-dlp":
        return fetch(f"https://github.com/yt-dlp/yt-dlp/releases/download/{version}/yt-dlp.exe")
    if name == "ffmpeg":
        metadata = json.loads(fetch(f"https://pypi.org/pypi/imageio-ffmpeg/{version}/json"))
        wheel = next(item for item in metadata["urls"] if item["filename"].endswith("win_amd64.whl"))
        with zipfile.ZipFile(io.BytesIO(fetch(wheel["url"]))) as archive:
            return archive.read("imageio_ffmpeg/binaries/ffmpeg-win-x86_64-v9.0.2.exe")
    package = "@deno/win32-x64" if name == "deno" else "@ffprobe-installer/win32-x64"
    archive = fetch(f"https://registry.npmjs.org/{package}/-/win32-x64-{version}.tgz")
    with tarfile.open(fileobj=io.BytesIO(archive), mode="r:gz") as tar:
        return tar.extractfile(f"package/{name}.exe").read()


runtime = Path("target/runtime")
runtime.mkdir(parents=True, exist_ok=True)
for name, (version, expected) in json.loads(Path("tools.lock.json").read_text()).items():
    path = runtime / f"{name}.exe"
    data = path.read_bytes() if path.exists() else download(name, version)
    digest = hashlib.sha256(data).hexdigest()
    if digest.upper() != expected:
        raise ValueError(f"Unexpected SHA-256 for {path}")
    path.write_bytes(data)
    path.with_suffix(".gz").write_bytes(gzip.compress(data, 6, mtime=0))
    path.with_suffix(".sha").write_text(digest)
