#!/usr/bin/env python3
"""Checks that non-CJK locale catalogs do not ship untranslated CJK text.

When a message is added to the template ARB file, copying the Chinese source
into the other locale files is an easy way to keep key parity while leaving the
UI untranslated. Key parity checks and "value equals English" checks both miss
that case, because the placeholder text is identical across every locale that
was filled by copying. This script looks at the values themselves: a locale that
does not use CJK script must not contain CJK characters.

Usage:
    python tools/tests/arb_cjk_residue.py            # report and exit non-zero on residue
    python tools/tests/arb_cjk_residue.py --json     # machine readable output
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

ARB_DIR = Path(__file__).resolve().parents[2] / "apps/flutter/app/lib/l10n"

# Locales written in CJK script. Their catalogs are expected to contain CJK.
CJK_LOCALES = {"zh", "ja", "ko"}

CJK_RANGES = (
    (0x3400, 0x4DBF),  # CJK Unified Ideographs Extension A
    (0x4E00, 0x9FFF),  # CJK Unified Ideographs
    (0x3040, 0x30FF),  # Hiragana and Katakana
    (0xAC00, 0xD7AF),  # Hangul Syllables
)


def contains_cjk(text: str) -> bool:
    return any(start <= ord(ch) <= end for ch in text for start, end in CJK_RANGES)


def load_catalog(path: Path) -> dict[str, object]:
    with path.open(encoding="utf-8") as handle:
        return json.load(handle)


def find_residue(path: Path) -> list[tuple[str, str]]:
    catalog = load_catalog(path)
    residue: list[tuple[str, str]] = []
    for key, value in catalog.items():
        if key.startswith("@"):
            continue
        if isinstance(value, str) and contains_cjk(value):
            residue.append((key, value))
    return residue


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--json", action="store_true", help="print a JSON report")
    parser.add_argument(
        "--limit",
        type=int,
        default=20,
        help="how many offending keys to print per locale (0 prints all)",
    )
    args = parser.parse_args()

    if not ARB_DIR.is_dir():
        print(f"ARB directory not found: {ARB_DIR}", file=sys.stderr)
        return 2

    catalogs = sorted(ARB_DIR.glob("app_*.arb"))
    if not catalogs:
        print(f"No ARB catalogs found in {ARB_DIR}", file=sys.stderr)
        return 2

    report: dict[str, list[dict[str, str]]] = {}
    for path in catalogs:
        locale = path.stem.removeprefix("app_")
        if locale in CJK_LOCALES:
            continue
        residue = find_residue(path)
        if residue:
            report[locale] = [{"key": key, "value": value} for key, value in residue]

    if args.json:
        print(json.dumps(report, ensure_ascii=False, indent=2))
    else:
        if not report:
            print("No CJK residue found in non-CJK catalogs.")
        for locale, entries in report.items():
            print(f"{locale}: {len(entries)} key(s) still contain CJK text")
            shown = entries if args.limit == 0 else entries[: args.limit]
            for entry in shown:
                preview = entry["value"].replace("\n", "\\n")
                if len(preview) > 60:
                    preview = preview[:60] + "..."
                print(f"  {entry['key']} = {preview!r}")
            if args.limit and len(entries) > args.limit:
                print(f"  ... {len(entries) - args.limit} more")

    return 1 if report else 0


if __name__ == "__main__":
    raise SystemExit(main())