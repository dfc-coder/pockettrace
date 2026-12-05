"""Generate notices from the locked Cargo graph for the packaged native target."""

import json
from pathlib import Path
import re
import sys


def main():
    metadata = json.load(sys.stdin)
    workspace = set(metadata["workspace_members"])
    print("PocketTrace — third-party license notices (native x86-64 target)\n")
    for package in sorted(metadata["packages"], key=lambda p: (p["name"], p["version"])):
        if package["id"] in workspace:
            continue
        base = Path(package["manifest_path"]).parent
        name = f'{package["name"]} {package["version"]}'
        files = {
            p for p in base.iterdir() if p.is_file()
            and p.name.upper().startswith(("LICENSE", "COPYING", "NOTICE", "COPYRIGHT"))
        }
        if package["license_file"]:
            files.add(base / package["license_file"])
        if not files:
            sys.exit(f"No license text found for {name}; review before packaging")
        print(f'=== {name} ({package["license"] or "see supplied license file"}) ===\n')
        for path in sorted(files):
            print(f"--- {path.relative_to(base)} ---")
            print(path.read_text(encoding="utf-8").strip(), end="\n\n")
        if package["name"] == "libsqlite3-sys":
            header = (base / "sqlite3/sqlite3.h").read_text(encoding="utf-8")
            version = re.search(r'^#define SQLITE_VERSION\s+"([^"\n]+)"', header, re.M)
            if version is None:
                sys.exit("Could not identify bundled SQLite; review before packaging")
            print(f"Bundled SQLite {version[1]} is in the public domain.")
            print("https://sqlite.org/copyright.html\n")


if __name__ == "__main__":
    main()
