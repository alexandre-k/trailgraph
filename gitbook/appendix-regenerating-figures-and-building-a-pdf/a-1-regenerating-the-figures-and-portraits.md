# A.1 Regenerating the figures and portraits

Every mathematical diagram and visual concept plate in this guide (35 figures in `docs/assets/`, plus Caspar Wessel's engraved cameo in `docs/assets/portraits/wessel.png`) is drawn reproducibly by one Python script, and all 16 historical portrait plates in `docs/assets/portraits/` are verified by `fetch_portraits.py`:

```bash
python3 docs/assets/fetch_portraits.py
python3 docs/assets/generate_figures.py
```

`generate_figures.py` needs Python 3 with NumPy and Matplotlib, writes the PNGs next to itself in `docs/assets/`, and produces identical images on every run (every random draw is seeded).
