#!/usr/bin/env python3
"""Build the TrailGraph book from docs/TRAILGRAPH_GUIDE.md.

    python3 book/build.py            # book/build/trailgraph-guide.pdf and the web edition, book/build/site/
    python3 book/build.py pdf        # only the PDF
    python3 book/build.py web        # only the web edition

The guide stays the single source; this folder holds only its design. See book/README.md.
"""

from __future__ import annotations

import argparse
import hashlib
import os
import re
import shutil
import subprocess
import sys
import tomllib
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
from pathlib import Path

BOOK_DIRECTORY = Path(__file__).resolve().parent
REPOSITORY_ROOT = BOOK_DIRECTORY.parent
sys.path.insert(0, str(BOOK_DIRECTORY))

from PIL import Image  # noqa: E402

from normalize import normalize  # noqa: E402

SOURCE_GUIDE = REPOSITORY_ROOT / "docs" / "TRAILGRAPH_GUIDE.md"
SOURCE_ASSETS = REPOSITORY_ROOT / "docs" / "assets"
BUILD_DIRECTORY = BOOK_DIRECTORY / "build"
PDF_NAME = "trailgraph-guide"
MARKDOWN_READER = "markdown+smart+tex_math_dollars-citations-example_lists-subscript-superscript-fancy_lists"
MAXIMUM_LATEX_RUNS = 5
LICENSE_NAME = "Creative Commons Attribution-ShareAlike 4.0 International"  # its text is in book/LICENSE
LICENSE_SHORT_NAME = "CC BY-SA 4.0"
LICENSE_URL = "https://creativecommons.org/licenses/by-sa/4.0/"


def run(command: list[str], **options) -> subprocess.CompletedProcess:
    completed = subprocess.run(command, capture_output=True, text=True, errors="replace", **options)
    if completed.returncode != 0:
        output = completed.stdout + completed.stderr
        print(output[max(output.find("\n!"), len(output) - 6000, 0) :], file=sys.stderr)
        raise SystemExit(f"{Path(command[0]).name} failed")
    return completed


def describe_edition() -> dict[str, str]:
    """Version, date and commit of the text, so a printed copy says which code it describes."""
    edition = tomllib.loads((BOOK_DIRECTORY / "edition.toml").read_text(encoding="utf-8"))
    cargo = tomllib.loads((REPOSITORY_ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    commit, timestamp = run(["git", "log", "-1", "--format=%h %ct"], cwd=REPOSITORY_ROOT).stdout.split()
    date = datetime.fromtimestamp(int(timestamp), timezone.utc)
    license_text = (REPOSITORY_ROOT / "LICENSE").read_text(encoding="utf-8")
    edition.update(
        version=cargo["package"]["version"],
        commit=commit,
        date=f"{date.day} {date:%B %Y}",
        timestamp=timestamp,
        copyright=re.search(r"Copyright \(c\) (.+)", license_text).group(1).strip(),
    )
    return edition


def describe_credit(edition: dict[str, str], title: str) -> str:
    """The line that someone who reuses the book can copy."""
    by_author = f" by {edition['author']}" if edition["author"] else ""
    return f"“{title}”{by_author}, {edition['website']}, {LICENSE_SHORT_NAME}."


def is_current(stamp: Path, sources: list[Path]) -> bool:
    digest = hashlib.sha256(b"".join(source.read_bytes() for source in sources)).hexdigest()
    if stamp.exists() and stamp.read_text() == digest:
        return True
    stamp.parent.mkdir(parents=True, exist_ok=True)
    stamp.with_suffix(".new").write_text(digest)
    return False


def draw_images(figure_format: str) -> None:
    """Redraw the figures and the artwork when the scripts behind them have changed."""
    figure_directory = BUILD_DIRECTORY / f"figures-{figure_format}"
    artwork_format = "png" if figure_format == "svg" else "pdf"
    artwork_directory = BUILD_DIRECTORY / f"artwork-{artwork_format}"
    jobs = [
        (figure_directory, [BOOK_DIRECTORY / "figures.py", SOURCE_ASSETS / "generate_figures.py"],
         ["figures.py", str(figure_directory), "--format", figure_format]),
        (artwork_directory, [BOOK_DIRECTORY / "artwork.py"], ["artwork.py", str(artwork_directory), artwork_format]),
    ]

    def draw(job) -> None:
        directory, sources, (script, *arguments) = job
        stamp = BUILD_DIRECTORY / f"{directory.name}.sha256"
        if not is_current(stamp, sources):
            run([sys.executable, str(BOOK_DIRECTORY / script), *arguments])
            stamp.with_suffix(".new").replace(stamp)

    with ThreadPoolExecutor() as executor:
        list(executor.map(draw, jobs))


def shrink(source: Path, target: Path, width: int) -> None:
    """Save a JPEG no wider than `width` pixels."""
    with Image.open(source) as image:
        image = image.convert("RGB")
        image.thumbnail((width, width * 2))
        image.save(target, quality=90, optimize=True)


def tex(text: str) -> str:
    return re.sub(r"([&%$#_{}])", r"\\\1", text)


def cover_and_front_matter(edition: dict[str, str], title: str, subtitle: str) -> tuple[str, str]:
    name, _, kind = title.partition(": ")
    author, publisher = tex(edition["author"]), tex(edition["publisher"])
    cover = rf"""
\thispagestyle{{empty}}\pdfbookmark[0]{{Cover}}{{cover}}
\begin{{tikzpicture}}[remember picture,overlay]
  \node[inner sep=0] at (current page.center) {{\includegraphics[width=\paperwidth,height=\paperheight]{{cover}}}};
  \node[anchor=north west,text width=6.1in,align=left,white,inner sep=0]
    at ([xshift=0.72in,yshift=-0.95in]current page.north west)
    {{{{\sffamily\bfseries\fontsize{{57}}{{60}}\selectfont {tex(name)}\par}}\vspace{{11pt}}
     {{\parbox{{4.6in}}{{\raggedright\sanslight\fontsize{{26}}{{31}}\selectfont {tex(kind)}}}\par}}\vspace{{17pt}}
     {{\color{{white}}\rule{{0.62in}}{{1.6pt}}\par}}\vspace{{13pt}}
     {{\parbox{{3.7in}}{{\raggedright\sffamily\fontsize{{12.2}}{{16.8}}\selectfont {tex(subtitle)}}}\par}}}};
  \node[anchor=south west,white,inner sep=0] at ([xshift=0.72in,yshift=0.42in]current page.south west)
    {{\sffamily\bfseries\fontsize{{14}}{{17}}\selectfont {author}}};
\end{{tikzpicture}}\clearpage\thispagestyle{{empty}}\null\clearpage"""

    imprint = [
        rf"\textbf{{{tex(title)}}}",
        rf"This edition describes TrailGraph {edition['version']}. It was typeset from revision "
        rf"\bookcode{{{edition['commit']}}} of the text, dated {edition['date']}.",
        rf"Copyright \textcopyright\ {tex(edition['copyright'])}",
        rf"The text and the figures of this book are licensed under the {LICENSE_NAME} License ({LICENSE_SHORT_NAME}): "
        r"you may copy, share and adapt them for any purpose, as long as you credit the author, link to the licence, say "
        r"what you changed, and share your version under the same licence. "
        rf"\url{{{LICENSE_URL}}}",
        rf"To credit it: {tex(describe_credit(edition, title))}",
        r"The program code in the book is also available under the MIT License of the TrailGraph software, in the file "
        r"\bookcode{LICENSE} of the source repository. The software and this book come without warranty of any kind.",
        tex(edition["map_data_credit"]),
        r"Source, issues and new editions: \url{https://github.com/alexandre-k/trailgraph}",
    ]
    if edition["portrait_credit"]:
        imprint.insert(-1, tex(edition["portrait_credit"]))
    if edition["publisher"]:
        imprint.insert(1, f"Published by {publisher}")
    if edition["isbn"]:
        imprint.append(f"ISBN {tex(edition['isbn'])}")
    imprint_paragraphs = "\n\n".join(imprint)
    title_page_author = rf"{{\sffamily\fontsize{{15}}{{19}}\selectfont {author}\par}}" if author else ""
    title_page_publisher = rf"{{\sffamily\fontsize{{10}}{{13}}\selectfont\color{{quiet}}{publisher}\par}}" if publisher else ""
    dedication = rf"\thispagestyle{{empty}}\vspace*{{2.2in}}\begin{{center}}\itshape {tex(edition['dedication'])}\end{{center}}\cleartorecto" if edition["dedication"] else ""
    front_matter = rf"""
\thispagestyle{{empty}}\begingroup\raggedright\parindent0pt
\vspace*{{1.15in}}
{{\sffamily\bfseries\fontsize{{44}}{{47}}\selectfont\color{{pine}}{tex(name)}\par}}\vspace{{9pt}}
{{\begin{{minipage}}{{4.1in}}\raggedright\sanslight\fontsize{{22}}{{27}}\selectfont\color{{pine}}{tex(kind)}\end{{minipage}}\par}}\vspace{{20pt}}
{{\color{{trail}}\rule{{0.62in}}{{1.6pt}}\par}}\vspace{{14pt}}
{{\begin{{minipage}}{{3.9in}}\raggedright\itshape\fontsize{{12.5}}{{17.5}}\selectfont {tex(subtitle)}\end{{minipage}}\par}}
\vspace{{34pt}}{title_page_author}\vfill {title_page_publisher}\trailstrip{{0}}\par
\endgroup\clearpage
\thispagestyle{{empty}}\null\vfill
{{\sffamily\fontsize{{8.6}}{{12}}\selectfont\raggedright\parindent0pt\parskip7pt
{imprint_paragraphs}

}}\clearpage
{dedication}
\pdfbookmark[0]{{Contents}}{{contents}}\pagestyle{{book}}\marktitle{{Contents}}
\thispagestyle{{opener}}\openchapter{{0}}{{}}{{Contents}}\vspace{{14pt}}
\makeatletter\@starttoc{{toc}}\makeatother\cleartorecto"""
    return cover, front_matter


BACK_MATTER = r"""
\clearpage\phantomsection\addcontentsline{toc}{chapter}{Index}\openchapter{0}{}{Index}\marktitle{Index}
\begingroup\vspace{18pt}\sffamily\fontsize{7.9}{9.9}\selectfont\input{index-body}\endgroup
\clearpage\thispagestyle{empty}\pdfbookmark[0]{Colophon}{colophon}\null\vfill
{\sffamily\fontsize{8.8}{12.6}\selectfont\raggedright\parindent0pt\parskip6pt
\eyebrow{trail}{Colophon}

The text is set in XCharter, Michael Sharpe's extension of Matthew Carter's Bitstream Charter, with its
companion mathematics font. Headings, captions and tables are in Source Sans by Paul D. Hunt, code is in
Inconsolata by Raph Levien, and Japanese is in Noto Serif CJK and Noto Sans CJK.

The pages were typeset with Pandoc and LuaLaTeX from the same Markdown file as the web edition. The diagrams
are drawn by the program that computes them. The mountain on the cover and the part openers is imaginary, and
its trails were found with the algorithm of Chapter 19.

}"""


def build_index(index_file: Path) -> None:
    """Sort the raw entries of LaTeX into a two-column index with letter headings."""
    style = index_file.with_name("index.ist")
    style.write_text(
        'preamble "\\n\\\\begin{bookindex}\\n"\npostamble "\\n\\\\end{bookindex}\\n"\n'
        'heading_prefix "\\\\indexletter{"\nheading_suffix "}\\n"\nheadings_flag 1\n'
        'delim_0 "\\\\quad "\ndelim_1 "\\\\quad "\ngroup_skip ""\nnumhead_positive ""\nsymhead_positive ""\n'
    )
    body = index_file.with_name("index-body.tex")
    if index_file.exists():
        run(["makeindex", "-q", "-s", style.name, "-o", body.name, index_file.name], cwd=index_file.parent)
    else:
        body.write_text("")


def pandoc(target: Path, target_format: str, markdown: Path, metadata: dict[str, str], *options: str) -> None:
    command = [
        "pandoc", str(markdown), "--from", MARKDOWN_READER, "--to", target_format, "--output", str(target),
        "--lua-filter", str(BOOK_DIRECTORY / "book.lua"), "--highlight-style", str(BOOK_DIRECTORY / "code.theme"), *options,
    ]
    for key, value in metadata.items():
        command += ["--metadata", f"{key}={value}"]
    warnings = run(command).stderr.strip()
    if warnings:
        print(warnings, file=sys.stderr)


def build_pdf(edition: dict[str, str], markdown: Path, title: str, subtitle: str) -> Path:
    work_directory = BUILD_DIRECTORY / "latex"
    work_directory.mkdir(parents=True, exist_ok=True)
    draw_images("pdf")
    (work_directory / "portraits").mkdir(exist_ok=True)
    for portrait in (SOURCE_ASSETS / "portraits").glob("*.png"):
        shrink(portrait, work_directory / "portraits" / f"{portrait.stem}.jpg", 740)  # 600 dots per inch in print
    for name, source in {"figures": BUILD_DIRECTORY / "figures-pdf", "artwork": BUILD_DIRECTORY / "artwork-pdf"}.items():
        link = work_directory / name
        if not link.exists():
            link.symlink_to(source, target_is_directory=True)

    cover, front_matter = cover_and_front_matter(edition, title, subtitle)
    parts = {"cover": cover, "frontmatter": front_matter, "backmatter": BACK_MATTER}
    options = ["--template", str(BOOK_DIRECTORY / "template.tex"), "--top-level-division=chapter"]
    for name, content in parts.items():
        (work_directory / f"{name}.tex").write_text(content, encoding="utf-8")
        options += ["--variable", f"{name}=\\input{{{name}}}"]
    tex_file = work_directory / f"{PDF_NAME}.tex"
    pandoc(tex_file, "latex", markdown, {
        "title": title, "subtitle": subtitle, "author": edition["author"], "index-terms": str(BOOK_DIRECTORY / "index-terms.txt"),
    }, *options)

    environment = {**os.environ, "SOURCE_DATE_EPOCH": edition["timestamp"], "max_print_line": "2000"}
    index_file = work_directory / f"{PDF_NAME}.idx"
    previous_state = None
    for latex_run in range(1, MAXIMUM_LATEX_RUNS + 1):
        build_index(index_file)
        run(["lualatex", "-interaction=nonstopmode", "-halt-on-error", tex_file.name], cwd=work_directory, env=environment)
        state = b"".join((work_directory / f"{PDF_NAME}{suffix}").read_bytes() for suffix in (".aux", ".toc", ".idx"))
        print(f"LaTeX run {latex_run} done", flush=True)
        if state == previous_state:
            break
        previous_state = state
    log = (work_directory / f"{PDF_NAME}.log").read_text(encoding="utf-8", errors="replace")
    problems = re.findall(r"^(?:Missing character.*|LaTeX Warning: (?:Reference|Hyper reference).*undefined.*)$", log, re.M)
    if problems:
        print("\n".join(sorted(set(problems))), file=sys.stderr)
        raise SystemExit("The PDF has missing characters or references")
    finished = BUILD_DIRECTORY / f"{PDF_NAME}.pdf"
    shutil.copyfile(work_directory / finished.name, finished)
    return finished


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("edition", nargs="?", choices=["all", "pdf", "web"], default="all")
    wanted = parser.parse_args().edition

    BUILD_DIRECTORY.mkdir(exist_ok=True)
    edition = describe_edition()
    fields, body = normalize(SOURCE_GUIDE.read_text(encoding="utf-8"))
    markdown = BUILD_DIRECTORY / "guide.md"
    markdown.write_text(body, encoding="utf-8")
    if wanted in ("all", "pdf"):
        print("PDF:", build_pdf(edition, markdown, fields["title"], fields["subtitle"]))
    if wanted in ("all", "web"):
        from web import build_site

        print("Web edition:", build_site(edition, markdown, fields["title"], fields["subtitle"]))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
