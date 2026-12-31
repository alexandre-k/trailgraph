#!/usr/bin/env python3
"""Verify (and regenerate where procedural) the 16 portrait plates
used by docs/TRAILGRAPH_GUIDE.md in docs/assets/portraits/.

Fifteen of them were made with AI: illustrations, not authentic likenesses.
Caspar Wessel's cameo is drawn by generate_figures.py.

Usage (from the repository root):

    python3 docs/assets/fetch_portraits.py
"""

from __future__ import annotations

import sys
from pathlib import Path

ASSET_DIR = Path(__file__).resolve().parent
PORTRAIT_DIR = ASSET_DIR / "portraits"

EXPECTED_PORTRAITS = [
    ("alberti.png", "Leon Battista Alberti (1404-1472)"),
    ("mercator.png", "Gerardus Mercator (1512-1594)"),
    ("newton.png", "Sir Isaac Newton (1643-1727)"),
    ("taylor.png", "Brook Taylor (1685-1731)"),
    ("bayes.png", "Thomas Bayes (1701-1761)"),
    ("euler.png", "Leonhard Euler (1707-1783)"),
    ("wessel.png", "Caspar Wessel (1745-1818)"),
    ("gauss.png", "Carl Friedrich Gauss (1777-1855)"),
    ("jacobi.png", "Carl Gustav Jacob Jacobi (1804-1851)"),
    ("hesse.png", "Otto Hesse (1811-1874)"),
    ("chebyshev.png", "Pafnuty Chebyshev (1821-1894)"),
    ("rayleigh.png", "Lord Rayleigh (1842-1919)"),
    ("hausdorff.png", "Felix Hausdorff (1868-1942)"),
    ("codd.png", "Edgar F. Codd (1923-2003)"),
    ("kruskal.png", "Joseph Kruskal (1928-2010)"),
    ("dijkstra.png", "Edsger Wybe Dijkstra (1930-2002)"),
]


def main() -> int:
    PORTRAIT_DIR.mkdir(parents=True, exist_ok=True)
    wessel_path = PORTRAIT_DIR / "wessel.png"
    if not wessel_path.exists():
        sys.path.insert(0, str(ASSET_DIR))
        import generate_figures  # noqa: PLC0415

        generate_figures.figure_portrait_wessel()

    missing = []
    for filename, label in EXPECTED_PORTRAITS:
        path = PORTRAIT_DIR / filename
        if path.exists() and path.stat().st_size > 0:
            print(f"ok   {filename:15s} ({path.stat().st_size:7d} bytes) — {label}")
        else:
            print(f"MISS {filename:15s} — {label}")
            missing.append(filename)

    if missing:
        print(f"Missing {len(missing)} portrait(s): {', '.join(missing)}", file=sys.stderr)
        return 1
    print(f"All {len(EXPECTED_PORTRAITS)} portrait plates verified in {PORTRAIT_DIR}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
