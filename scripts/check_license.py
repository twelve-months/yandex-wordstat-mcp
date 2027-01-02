#!/usr/bin/env python3
# Copyright (c) 2026 twelve-months
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
"""Verify PolyForm Strict 1.0.0 license headers, workflow packaging, and privacy hygiene."""

from __future__ import annotations

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
EXPECTED_COPYRIGHT = "Copyright (c) 2026 twelve-months"
EXPECTED_SPDX = "SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0"

PERSONAL_PATH_RE = re.compile(r"(?:/Users/[A-Za-z0-9._-]+|C:\\Users\\[A-Za-z0-9._-]+)")
STALE_MIT_RE = re.compile(r"\b(?:MIT License|license-MIT|MIT\s*·\s*v)\b")


def fail(msg: str) -> None:
    print(f"[lint:license] ERROR: {msg}", file=sys.stderr)


def check_license_file(errors: list[str]) -> None:
    lic = ROOT / "LICENSE"
    if not lic.is_file():
        errors.append("LICENSE file is missing")
        return
    text = lic.read_text(encoding="utf-8")
    for needle in (
        EXPECTED_COPYRIGHT,
        "PolyForm Strict License 1.0.0",
        "<https://polyformproject.org/licenses/strict/1.0.0>",
    ):
        if needle not in text:
            errors.append(f"LICENSE missing expected text: {needle}")


def check_cargo_toml(errors: list[str]) -> None:
    cargo = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    if 'license-file = "LICENSE"' not in cargo:
        errors.append('Cargo.toml must set license-file = "LICENSE"')
    if "publish = false" not in cargo:
        errors.append("Cargo.toml must set publish = false")
    if re.search(r'(?m)^license\s*=\s*"MIT"', cargo):
        errors.append('Cargo.toml must not declare license = "MIT"')


def check_headers(errors: list[str]) -> None:
    targets: list[pathlib.Path] = []
    targets.extend(sorted((ROOT / "src").rglob("*.rs")))
    targets.extend(sorted((ROOT / "tests").rglob("*.rs")))
    targets.extend(sorted((ROOT / "scripts").glob("*.py")))
    hook = ROOT / ".githooks" / "pre-commit"
    if hook.is_file():
        targets.append(hook)
    for installer in ("install.sh", "install.ps1"):
        fp = ROOT / installer
        if fp.is_file():
            targets.append(fp)

    for path in targets:
        lines = path.read_text(encoding="utf-8").splitlines()[:5]
        head = "\n".join(lines)
        rel = path.relative_to(ROOT)
        if EXPECTED_COPYRIGHT not in head or EXPECTED_SPDX not in head:
            errors.append(f"{rel} missing PolyForm Strict copyright/SPDX header in first 5 lines")


def check_release_workflows(errors: list[str]) -> None:
    for rel in (".github/workflows/release.yml",):
        fp = ROOT / rel
        if not fp.is_file():
            errors.append(f"missing release workflow: {rel}")
            continue
        text = fp.read_text(encoding="utf-8")
        if "LICENSE" not in text:
            errors.append(f"{rel} must bundle LICENSE inside release archives")


def check_docs_and_site(errors: list[str]) -> None:
    for rel in (
        "README.md",
        "README.en.md",
        "site/index.html",
        "site/app.js",
        "site/llms.txt",
        "site/llms-full.txt",
    ):
        text = (ROOT / rel).read_text(encoding="utf-8")
        if "PolyForm Strict" not in text:
            errors.append(f"{rel} must reference PolyForm Strict 1.0.0")
        m = STALE_MIT_RE.search(text)
        if m:
            errors.append(f"{rel} contains stale MIT reference: {m.group(0)!r}")


def check_personal_paths(errors: list[str]) -> None:
    scan_dirs = ("src", "tests", "scripts", "site", "skills", ".claude-plugin", ".github", ".githooks")
    scan_files = (
        "README.md",
        "README.en.md",
        "CHANGELOG.md",
        "SKILL.md",
        "AGENTS.md",
        "CONTRIBUTING.md",
        "SECURITY.md",
        "CODE_OF_CONDUCT.md",
        "Cargo.toml",
        "mise.toml",
        "install.sh",
        "install.ps1",
        "server.json",
    )
    candidates: list[pathlib.Path] = []
    for d in scan_dirs:
        p = ROOT / d
        if p.exists():
            candidates.extend(f for f in p.rglob("*") if f.is_file())
    for f in scan_files:
        p = ROOT / f
        if p.is_file():
            candidates.append(p)

    text_exts = {".rs", ".py", ".sh", ".ps1", ".json", ".md", ".toml", ".yml", ".yaml", ".html", ".css", ".js", ".txt", ".xml", ".svg"}
    for path in candidates:
        if path.name == "check_license.py":
            continue
        if path.suffix and path.suffix not in text_exts and path.name != "pre-commit":
            continue
        try:
            text = path.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            continue
        m = PERSONAL_PATH_RE.search(text)
        if m:
            errors.append(f"{path.relative_to(ROOT)} contains personal host path {m.group(0)!r}")


def main() -> int:
    errors: list[str] = []
    check_license_file(errors)
    check_cargo_toml(errors)
    check_headers(errors)
    check_release_workflows(errors)
    check_docs_and_site(errors)
    check_personal_paths(errors)
    if errors:
        for err in errors:
            fail(err)
        return 1
    print("lint:license passed (PolyForm Strict 1.0.0 verified)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
