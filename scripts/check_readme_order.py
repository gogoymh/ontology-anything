#!/usr/bin/env python3
"""Check the README section order: core usage first, integrations later.

Usage: check_readme_order.py {order|hero|nav|anchors}
Exits 0 only when the named check holds.
"""
import re
import sys
from pathlib import Path

README = Path(__file__).resolve().parent.parent / "README.md"
text = README.read_text(encoding="utf-8")
lines = text.splitlines()

ORDER = [
    "Highlights",
    "Quick Start",
    "Use it from your agent",
    "Supported inputs",
    "How It Works",
    "Swap Anything",
    "Output Formats",
    "Works with auto-ontology-mcp",
    "Benchmarks",
    "API",
    "Extend It",
    "Development",
    "Scope",
    "License",
]


def slug(title: str) -> str:
    s = title.strip().lower()
    s = re.sub(r"[^\w\- ]", "", s)
    return s.replace(" ", "-")


def h2() -> list[str]:
    return [l[3:].strip() for l in lines if l.startswith("## ")]


def check_order() -> bool:
    got = h2()
    if got != ORDER:
        print(f"[readme-order] sections: {got}\n[readme-order] expected: {ORDER}")
        return False
    return True


def check_hero() -> bool:
    first = next(i for i, l in enumerate(lines) if l.startswith("## "))
    hero = "\n".join(lines[:first])
    if "auto-ontology-mcp" in hero or "auto--ontology--mcp" in hero:
        print("[readme-order] hero (before first section) still promotes auto-ontology-mcp")
        return False
    return True


def check_nav() -> bool:
    nav = []
    for l in lines:
        if l.startswith("## "):
            break
        nav += re.findall(r"^\[([^\]]+)\]\(#([^)]+)\) ?(?:&nbsp;)?", l)
    anchors = [a for _, a in nav]
    positions = {slug(t): i for i, t in enumerate(ORDER)}
    idx = [positions.get(a, -1) for a in anchors]
    if len(anchors) < 6 or -1 in idx or idx != sorted(idx):
        print(f"[readme-order] nav anchors out of order or unknown: {anchors}")
        return False
    return True


def check_anchors() -> bool:
    known = {slug(l.lstrip("#").strip()) for l in lines if l.startswith("#")}
    bad = [a for a in re.findall(r"\]\(#([^)]+)\)", text) if a not in known]
    if bad:
        print(f"[readme-order] broken in-page links: {bad}")
        return False
    return True


BASE = "dcefa3a"  # README before the reorder


def check_content() -> bool:
    import subprocess

    old = subprocess.run(
        ["git", "show", f"{BASE}:README.md"], capture_output=True, text=True, cwd=README.parent, check=True
    ).stdout.splitlines()
    start = next(i for i, l in enumerate(old) if l.startswith("## "))
    new = set(lines)
    missing = [l for l in old[start:] if l.strip() and l not in new]
    if missing:
        print(f"[readme-order] section lines lost in the move: {missing[:5]}")
        return False
    return True


CHECKS = {
    "order": check_order,
    "hero": check_hero,
    "nav": check_nav,
    "anchors": check_anchors,
    "content": check_content,
}

if __name__ == "__main__":
    names = sys.argv[1:] or list(CHECKS)
    ok = all(CHECKS[n]() for n in names)
    print(f"[readme-order] {' '.join(names)}: {'ok' if ok else 'FAIL'}")
    sys.exit(0 if ok else 1)
