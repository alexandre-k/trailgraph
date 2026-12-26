# A.2 Building a PDF

The guide is Markdown with LaTeX mathematics, O'Reilly-style book typography (`Noto Serif` + `Noto Sans` + `Noto Sans Mono` with full CJK/Math/Symbols HarfBuzz fallbacks), colored `titlesec` headings, six spacious `tcolorbox` environments (`docs/callout-boxes.lua` with automatic table-width balancing and breakable inline code), and Visual Studio Code Dark+ (`#1E1E1E`) syntax highlighting (`docs/vscode-dark.theme`). Build into `/tmp/trailgraph-guide.pdf` with:

```bash
pandoc docs/TRAILGRAPH_GUIDE.md -o /tmp/trailgraph-guide.pdf \
  --pdf-engine=lualatex --resource-path=docs \
  --lua-filter=docs/callout-boxes.lua \
  --highlight-style=docs/vscode-dark.theme
```

The `Noto Serif CJK JP` / `Noto Sans CJK JP` fallback fonts ensure Japanese signboard labels render seamlessly. Without LaTeX, running pandoc with `-s --mathml --resource-path=docs --lua-filter=docs/callout-boxes.lua --highlight-style=docs/vscode-dark.theme -o /tmp/guide.html` produces a standalone HTML book with matching colored boxes and Dark+ code panels.
