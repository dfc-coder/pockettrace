#!/usr/bin/env python3
"""Build and package PocketTrace beta for the native x86-64 target."""

import hashlib
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile


ROOT = Path(__file__).resolve().parent.parent


def native_target():
    if platform.machine().lower() not in ("x86_64", "amd64"):
        raise SystemExit("Beta packaging supports native x86-64 only")
    if sys.platform == "linux":
        return "x86_64-unknown-linux-gnu", "linux-x86_64", ".tar.gz"
    if sys.platform == "win32":
        return "x86_64-pc-windows-msvc", "windows-x86_64", ".zip"
    raise SystemExit("Beta packaging supports native Linux or Windows x86-64 only")


def main():
    target, platform_name, extension = native_target()
    env = os.environ.copy()
    target_dir = Path(env.get("CARGO_TARGET_DIR", "target"))
    if not target_dir.is_absolute():
        target_dir = ROOT / target_dir
    env["CARGO_TARGET_DIR"] = str(target_dir)
    if platform_name == "windows-x86_64":
        env["CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS"] = "-C target-feature=+crt-static"

    subprocess.run(
        ["cargo", "build", "--release", "--locked", "--target", target],
        cwd=ROOT, env=env, check=True,
    )
    executable = target_dir / target / "release" / ("pockettrace.exe" if extension == ".zip" else "pockettrace")
    version = subprocess.check_output([executable, "--version"], cwd=ROOT, encoding="utf-8").strip()
    match = re.fullmatch(r"pockettrace ([0-9]+\.[0-9]+\.[0-9]+-beta\.[0-9]+)", version)
    if match is None:
        raise SystemExit(f"Expected a beta version, got {version.removeprefix('pockettrace ')}")

    basename = f"pockettrace-{match[1]}-{platform_name}"
    archive_name = basename + extension
    output_dir = target_dir / "beta"
    output_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="pockettrace-beta-") as temporary:
        root = Path(temporary) / basename
        root.mkdir()
        shutil.copy2(executable, root / executable.name)
        shutil.copy2(ROOT / "LICENSE", root / "LICENSE")
        shutil.copy2(ROOT / "examples" / "traces.json", root / "traces.json")
        shutil.copy2(ROOT / "docs" / "BETA.md", root / "README.md")
        metadata = subprocess.check_output(
            ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target],
            cwd=ROOT, env=env,
        )
        notices = subprocess.run(
            [sys.executable, "-X", "utf8", str(ROOT / "scripts" / "third-party-notices.py")],
            input=metadata, stdout=subprocess.PIPE, check=True,
        ).stdout
        (root / "THIRD-PARTY-NOTICES.txt").write_bytes(notices)
        archive = output_dir / archive_name
        if extension == ".tar.gz":
            with tarfile.open(archive, "w:gz") as bundle:
                bundle.add(root, arcname=basename)
        else:
            with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as bundle:
                for path in sorted(root.rglob("*")):
                    if path.is_file():
                        bundle.write(path, (Path(basename) / path.relative_to(root)).as_posix())

    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    sidecar = archive.with_name(archive.name + ".sha256")
    sidecar.write_text(f"{digest}  {archive.name}\n", encoding="ascii", newline="\n")
    print(Path(os.path.relpath(archive, ROOT)).as_posix())


if __name__ == "__main__":
    main()
