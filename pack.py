from pathlib import Path
import hashlib,gzip
for p in Path("target/runtime").glob("*.exe"):
 data=p.read_bytes()
 p.with_suffix(".gz").write_bytes(gzip.compress(data,6,mtime=0))
 p.with_suffix(".sha").write_text(hashlib.sha256(data).hexdigest())
