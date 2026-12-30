#!/usr/bin/env python3
# Copyright (c) 2026 twelve-months
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
"""Sync version metadata from Cargo.toml into site/ or build a clean Pages output directory."""

from __future__ import annotations

import argparse
import datetime as dt
import pathlib
import re
import shutil

ROOT = pathlib.Path(__file__).resolve().parent.parent
SITE_DIR = ROOT / "site"
CARGO_TOML = ROOT / "Cargo.toml"
SEMVER = r"\d+\.\d+\.\d+(?:[-+][A-Za-z0-9.]+)?"

TEXT_TARGETS = ("index.html", "llms.txt", "llms-full.txt", "sitemap.xml")


def read_version() -> str:
    text = CARGO_TOML.read_text(encoding="utf-8")
    m = re.search(rf'(?m)^version\s*=\s*"({SEMVER})"', text)
    if not m:
        raise ValueError(f"Could not find package version in {CARGO_TOML}")
    return m.group(1)


def stamp_text(name: str, text: str, version: str, iso_date: str) -> str:
    """Replace anchored yandex-wordstat-mcp version markers cleanly."""
    out = text
    out = re.sub(
        rf'(<meta\s+name="wordstat-version"\s+content="){SEMVER}(")',
        rf"\g<1>{version}\g<2>",
        out,
    )
    out = re.sub(
        rf"(releases/tag/v){SEMVER}",
        rf"\g<1>{version}",
        out,
    )
    out = re.sub(
        rf'("softwareVersion":\s*"){SEMVER}(")',
        rf"\g<1>{version}\g<2>",
        out,
    )
    out = re.sub(
        rf'(<span[^>]*data-version="prefix"[^>]*>)v{SEMVER}(</span>)',
        rf"\g<1>v{version}\g<2>",
        out,
    )
    out = re.sub(
        rf"(PolyForm Strict 1\.0\.0\s*·\s*v){SEMVER}",
        rf"\g<1>{version}",
        out,
    )
    if name in ("llms.txt", "llms-full.txt"):
        out = re.sub(
            rf"(\bCurrent version:\s*)v*{SEMVER}",
            rf"\g<1>v{version}",
            out,
        )
    if name == "sitemap.xml":
        out = re.sub(
            r"(<lastmod>)\d{4}-\d{2}-\d{2}(</lastmod>)",
            rf"\g<1>{iso_date}\g<2>",
            out,
        )
    return out


def sync_dir(target_dir: pathlib.Path, version: str, iso_date: str) -> None:
    for fname in TEXT_TARGETS:
        fp = target_dir / fname
        if not fp.is_file():
            continue
        original = fp.read_text(encoding="utf-8")
        updated = stamp_text(fname, original, version, iso_date)
        if updated != original:
            fp.write_text(updated, encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser(description="Build/sync yandex-wordstat-mcp Pages site")
    parser.add_argument("--out", help="Copy site/ to this directory and inject Cargo.toml version")
    parser.add_argument("--sync", action="store_true", help="Update site/ files in-place")
    args = parser.parse_args()

    version = read_version()
    iso_date = dt.date.today().isoformat()

    if args.sync:
        sync_dir(SITE_DIR, version, iso_date)

    if args.out:
        out_dir = (ROOT / args.out).resolve() if not pathlib.Path(args.out).is_absolute() else pathlib.Path(args.out)
        if out_dir.exists():
            shutil.rmtree(out_dir)
        shutil.copytree(SITE_DIR, out_dir)
        sync_dir(out_dir, version, iso_date)

    if not args.sync and not args.out:
        sync_dir(SITE_DIR, version, iso_date)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
