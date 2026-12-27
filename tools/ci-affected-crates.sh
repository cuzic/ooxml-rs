#!/usr/bin/env bash
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
exec python3 -I - "$@" <<'PY'
import json
import os
from pathlib import Path
import subprocess
import sys

if len(sys.argv) != 2:
    sys.exit("usage: ci-affected-crates.sh <base-ref> | --self-test")

base = sys.argv[1]
if base != "--self-test":
    # See both sides of moves, including moves out of a crate.
    diff = subprocess.run(
        ["git", "diff", "--name-only", "--no-renames", "-z", f"{base}...HEAD", "--"],
        stdout=subprocess.PIPE,
    )
    if diff.returncode:
        print("--workspace")
        sys.exit(0)
    paths = os.fsdecode(diff.stdout).split("\0")[:-1]

metadata = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--format-version", "1", "--all-features"]
))
members = set(metadata["workspace_members"])
root = Path(metadata["workspace_root"])
names = {}
owners = {}
reverse = {key: set() for key in members}
for package in metadata["packages"]:
    key = package["id"]
    if key in members:
        names[key] = package["name"]
        owners[Path(package["manifest_path"]).parent.relative_to(root)] = key

# Cargo's resolved edges include dev and build dependencies and renamed crates.
for node in metadata["resolve"]["nodes"]:
    if node["id"] in members:
        for dep in members.intersection(node["dependencies"]):
            reverse[dep].add(node["id"])


def classify(paths):
    affected = set()
    for path in paths:
        if (path in {"Cargo.toml", "Cargo.lock", ".github/workflows/ci.yml"}
                or path.startswith(("rust-toolchain", "crates/ooxml-core/",
                                    "crates/ooxml-schema/", "codegen/", "xtask/"))):
            return "--workspace"
        if path.endswith(".md") or path.startswith(("docs/", ".loop/", "packages/", "spikes/")):
            continue
        owner = next((owners[p] for p in Path(path).parents if p in owners), None)
        if owner is None:
            return "--workspace"
        affected.add(owner)

    pending = list(affected)
    while pending:
        for dependent in reverse[pending.pop()] - affected:
            affected.add(dependent)
            pending.append(dependent)
    return " ".join(f"-p {name}" for name in sorted(names[key] for key in affected))


if base == "--self-test":
    for path, expected in [
        ("crates/ooxml-docx/src/lib.rs", "-p ooxml-docx -p ooxml-robustness"),
        ("crates/ooxml-xlsx/src/lib.rs",
         "-p ooxml-bench -p ooxml-robustness -p ooxml-xlsx -p ooxml-xlsx-wasm"),
        ("crates/ooxml-core/src/lib.rs", "--workspace"),
        ("docs/guide.txt", ""),
        ("reference/fixtures/sample", "--workspace"),
        ("Cargo.lock", "--workspace"),
        ("AGENTS.md", ""),
        (".github/workflows/ci.yml", "--workspace"),
    ]:
        actual = classify([path])
        if actual != expected:
            sys.exit(f"{path}: expected {expected!r}, got {actual!r}")
        print(f"{path} -> {actual!r}")
else:
    print(classify(paths))
PY
