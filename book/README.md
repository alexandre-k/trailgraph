# The TrailGraph book

Everything that turns [`docs/TRAILGRAPH_GUIDE.md`](../docs/TRAILGRAPH_GUIDE.md) into a book. The guide stays the only source: write there, in Markdown, and both editions follow.

```bash
python3 book/build.py        # the PDF and the web edition
python3 book/build.py pdf    # book/build/trailgraph-guide.pdf
python3 book/build.py web    # book/build/site/index.html
```

## Name the author, the publisher, the ISBN

[`edition.toml`](edition.toml) holds what the guide does not say. Whatever is left empty is left out. The version comes from `Cargo.toml`, the copyright line from `LICENSE`, and the revision and date from git.

## What you need

On Ubuntu 24.04, which is what CI uses:

```bash
sudo apt-get install pandoc texlive-luatex texlive-latex-recommended texlive-latex-extra texlive-pictures \
  texlive-fonts-recommended texlive-fonts-extra texlive-lang-english fonts-noto-core fonts-noto-cjk fonts-dejavu-core
pip install matplotlib numpy pillow fonttools   # Python 3.11 or newer
```

## What each file does

| File | Job |
| --- | --- |
| `build.py` | Runs the steps below; writes the cover, the title page and the copyright page |
| `normalize.py` | Adds the blank lines Pandoc needs around lists; never changes a word |
| `book.lua` | Recognises parts, chapters, Math Rooms and callouts; numbers the figures; makes "§14.3" and "Chapter 7" links; marks the index |
| `template.tex` | The page design: 7.5 × 9.25 in with facing margins, type, running heads, boxes, contents, index |
| `code.theme` | The colours of the code |
| `figures.py` | Redraws the figures of `docs/assets/generate_figures.py` as vector art at the size of the page |
| `artwork.py` | Draws the cover and the part openers |
| `index-terms.txt` | The terms of the index, one a line |
| `web.py`, `web/` | The web edition: one page per chapter, a contents menu and a search that runs in the browser |

## When the text changes

- A new figure needs only its drawing function in `generate_figures.py`. If its labels come out too small or collide, give it a line in `LAYOUTS` or `ARRANGEMENTS` in `figures.py`.
- A new chapter needs a height for its point on the trail (`\trailheights` in `template.tex`), which has one for each of the 27 chapters.
- The build stops when a character has no glyph or a reference leads nowhere, so CI catches both.

## Publishing

- **PDF:** `.github/workflows/build-guide.yml` builds it on every pull request that touches the book. A version tag attaches it to the GitHub Release.
- **Web:** `.github/workflows/publish-book.yml` puts it on GitHub Pages when `master` changes, once Settings → Pages → Source is set to **GitHub Actions**.

## Licence

The text and the figures are under CC BY-SA 4.0, whose text is in [`LICENSE`](LICENSE). The code in the book and the scripts in this folder are also under the MIT License of the repository. `build.py` holds the licence's name and address, and `edition.toml` the credit for the map data.

## Fonts and pictures

XCharter and its mathematics font, Source Sans, Inconsolata and Noto are all free to embed and to share, under licences of their own. The cover and the part openers are original drawings made by `artwork.py`.
