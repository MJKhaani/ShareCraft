#!/usr/bin/env python3
"""Render the compact README progress SVG from the canonical JSON (build tool only)."""
import argparse
import json
from pathlib import Path
from xml.sax.saxutils import escape

ROOT = Path(__file__).resolve().parent.parent
DATA = ROOT / "resources/development-progress.json"
SVG = ROOT / "resources/development-progress-grid.svg"

def render(data):
    rows = data["features"]
    if not rows or len(rows) > 60:
        raise ValueError("expected 1 to 60 progress entries")
    names = set()
    for row in rows:
        name, label, percent = row["feature"], row["label"], row["percent"]
        if not isinstance(name, str) or not name or name in names:
            raise ValueError("duplicate or invalid feature")
        names.add(name)
        if not isinstance(label, str) or not 1 <= len(label) <= 30:
            raise ValueError("compact labels must contain 1 to 30 characters")
        if type(percent) is not int or not 0 <= percent <= 100:
            raise ValueError("invalid progress estimate")
    h = 26 + 36 * ((len(rows) + 2) // 3)
    desc = "; ".join(f'{escape(r["feature"])}: {r["percent"]}%' for r in rows)
    out = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="768" height="{h}" viewBox="0 0 768 {h}" role="img" aria-labelledby="title desc">',
        '<title id="title">ShareCraft development progress</title>',
        f'<desc id="desc">{desc}. {escape(data["note"])}</desc>',
        f'<rect x="0.5" y="0.5" width="767" height="{h-1}" rx="12" fill="#161b22" stroke="#30363d"/>',
        '<g font-family="system-ui,-apple-system,BlinkMacSystemFont,Segoe UI,sans-serif" font-size="11.5">',
    ]
    for i, r in enumerate(rows):
        x, y, p = 14 + i % 3 * 252, 23 + i // 3 * 36, r["percent"]
        line = (
            f'<g><title>{escape(r["feature"])}: {p}%</title>'
            f'<text x="{x:.2f}" y="{y}" fill="#e6edf3">{escape(r["label"])}</text>'
            f'<text x="{x+236:.2f}" y="{y}" text-anchor="end" font-weight="600" fill="#b1bac4">{p}%</text>'
            f'<rect x="{x:.2f}" y="{y+8}" width="236.00" height="4" rx="2" fill="#30363d"/>'
        )
        if p:
            line += f'<rect x="{x:.2f}" y="{y+8}" width="{236*p/100:.2f}" height="4" rx="2" fill="#2ea043"/>'
        out.append(line + "</g>")
    return "\n".join(out + ["</g>", "</svg>", ""])

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    expected = render(json.loads(DATA.read_text(encoding="utf-8")))
    if args.check:
        if SVG.read_text(encoding="utf-8") != expected:
            raise SystemExit("Progress SVG is stale; run python3 scripts/render_progress.py")
    else:
        SVG.write_text(expected, encoding="utf-8")

if __name__ == "__main__":
    main()
