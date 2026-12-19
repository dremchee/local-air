"""Stage the pinned Preview 1 ARM pair for Pages without executing the host binary."""
from hashlib import sha256
from pathlib import Path
from subprocess import run
from sys import argv
from zipfile import ZipFile

root = Path(__file__).resolve().parents[1]
archive = Path(argv[1])
if sha256(archive.read_bytes()).hexdigest() != "fe6a1a4bb3a7e6daa48d730d93f8d9e4992b4db7c8b86148e65b6ed314489fd1":
    raise ValueError("Unexpected preview archive")
out = root / "site/content/public/usb"
out.mkdir(parents=True, exist_ok=True)
# Preview 1 only published the host archive. These are its two include_bytes!
# ranges. Future releases can supply the ARM artifacts directly.
with ZipFile(archive) as release:
    host = release.read("local-air")
    for name in ("THIRD-PARTY-NOTICES.txt", "COPYRIGHT-library.html", "RUST-DEPENDENCIES.tsv"):
        (out / (name + ".txt" if name.endswith(".html") else name)).write_bytes(release.read(name))
for name, start, size, digest in [
    ("local-air", 431012, 2438284, "4e62f59e771c99ad1be96e898e0caeb07acfa46d88b9447e3b054de9e23813d0"),
    ("air-display", 2869296, 7049620, "241faa7057e60b938dea3433acaaa7a7443db015855794febec395cb9a131eb7"),
]:
    image = host[start:start+size]
    if sha256(image).hexdigest() != digest:
        raise ValueError("Invalid ARM image " + name)
    (out / name).write_bytes(image)
run(["cargo", "run", "--quiet", "--locked", "--manifest-path", "tools/Cargo.toml",
     "--bin", "web-usb", "--", out], cwd=root, check=True)
