"""The web edition: the same chapters, figures and colours as the PDF, one page per chapter.

`build_site` writes a static site that needs no server and no outside service. Formulas are MathML,
figures are SVG, the fonts come along, and `search.js` looks through the text in the reader's browser.
"""

from __future__ import annotations

import html
import json
import re
import shutil
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from pathlib import Path

from fontTools.ttLib import TTFont
from PIL import Image, ImageDraw, ImageFont

from build import (
    BOOK_DIRECTORY, BUILD_DIRECTORY, LICENSE_SHORT_NAME, LICENSE_URL, PDF_NAME, SOURCE_ASSETS, describe_credit, draw_images, pandoc, shrink,
)

FONT_ROOT = Path("/usr/share/texlive/texmf-dist/fonts/opentype")
FONTS = {  # file -> CSS family, weight, style
    "public/xcharter/XCharter-Roman.otf": ("Book Serif", 400, "normal"),
    "public/xcharter/XCharter-Italic.otf": ("Book Serif", 400, "italic"),
    "public/xcharter/XCharter-Bold.otf": ("Book Serif", 700, "normal"),
    "public/xcharter/XCharter-BoldItalic.otf": ("Book Serif", 700, "italic"),
    "public/xcharter-math/XCharter-Math.otf": ("Book Math", 400, "normal"),
    "adobe/sourcesanspro/SourceSansPro-Light.otf": ("Book Sans", 300, "normal"),
    "adobe/sourcesanspro/SourceSansPro-Regular.otf": ("Book Sans", 400, "normal"),
    "adobe/sourcesanspro/SourceSansPro-RegularIt.otf": ("Book Sans", 400, "italic"),
    "adobe/sourcesanspro/SourceSansPro-Semibold.otf": ("Book Sans", 600, "normal"),
    "public/inconsolata/InconsolataN-Regular.otf": ("Book Code", 400, "normal"),
    "public/inconsolata/InconsolataN-Bold.otf": ("Book Code", 700, "normal"),
}
HEADING = re.compile(r'<h([12])\s+id="([^"]+)"\s+class="([^"]+)">(.*?)</h\1>|<h([12])\s+class="([^"]+)"\s+id="([^"]+)">(.*?)</h\5>', re.S)
LONGEST_PHONE_FORMULA = 24  # characters of LaTeX that fit on one line of a phone
TAG = re.compile(r"<[^>]+>")

@dataclass
class Page:
    file_name: str
    kind: str
    label: str
    title: str
    body: str
    sections: list[tuple[str, str]] = field(default_factory=list)  # anchor, title


def plain_text(markup: str) -> str:
    markup = re.sub(r"<annotation.*?</annotation>", "", markup, flags=re.S)
    return re.sub(r"\s+", " ", html.unescape(TAG.sub(" ", markup))).strip()


def heading_parts(match: re.Match) -> tuple[int, str, str, str]:
    level, anchor, kind, content = match.group(1, 2, 3, 4)
    if level is None:
        level, kind, anchor, content = match.group(5, 6, 7, 8)
    return int(level), anchor, kind, content


def split_label(content: str) -> tuple[str, str]:
    """'<span class="number">7.3</span> Four pins' -> ('7.3', 'Four pins')."""
    label = re.match(r'\s*<span class="(?:number|eyebrow)">(.*?)</span>\s*', content, re.S)
    if not label:
        return "", content.strip()
    return plain_text(label.group(1)), content[label.end() :].strip()


def join_label(label: str, title: str) -> str:
    return f"{label}{':' if label == 'Math Room' else ''} {title}".strip()


def split_pages(body: str) -> list[Page]:
    """One page per chapter. The opening page of a part also carries the toolkit that follows it."""
    pages: list[Page] = []
    starts = [match for match in HEADING.finditer(body) if heading_parts(match)[0] == 1]
    for match, following in zip(starts, [*starts[1:], None]):
        _, anchor, kind, content = heading_parts(match)
        text = body[match.start() : following.start() if following else len(body)]
        label, title = split_label(content)
        if kind == "toolkit" and pages and pages[-1].kind == "part":
            pages[-1].body += text
            page = pages[-1]
        else:
            name = {"chapter": "chapter-", "opening": "", "part": "part-"}[kind]
            slug = "appendix" if label == "A" else name + anchor.removeprefix("sec-")
            page = Page(f"{slug}.html", kind, label.removeprefix("Part "), title, text)
            pages.append(page)
        page.sections += [
            (section_anchor, join_label(*split_label(section)))
            for level, section_anchor, section_kind, section in map(heading_parts, HEADING.finditer(text))
            if level == 2
        ]
    return pages


def link_across_pages(pages: list[Page]) -> None:
    """References were written for one long document; point each at the page that holds it."""
    home = {anchor: page.file_name for page in pages for anchor in re.findall(r'\sid="([^"]+)"', page.body)}
    missing = set()

    def retarget(match: re.Match) -> str:
        anchor = match.group(1)
        if anchor not in home:
            missing.add(anchor)
            return match.group(0)
        return f'href="{home[anchor]}#{anchor}"'

    for page in pages:
        page.body = re.sub(r'href="#([^"]+)"', retarget, page.body)
    if missing:
        raise SystemExit(f"The web edition has links that lead nowhere: {', '.join(sorted(missing))}")


def set_formulas(body: str) -> str:
    """Give brackets around one-line formulas their plain size, and let long ones scroll on a phone."""

    def refine(match: re.Match) -> str:
        formula = match.group(0)
        if not re.search("<(mfrac|mtable|munder|munderover)[ >]", formula):
            formula = formula.replace('stretchy="true"', 'stretchy="false"')
        source = re.search(r"<annotation[^>]*>(.*?)</annotation>", formula, re.S)
        is_long = source and len(source.group(1)) > LONGEST_PHONE_FORMULA and 'display="inline"' in formula
        return f'<span class="long-formula">{formula}</span>' if is_long else formula

    return re.sub(r"<math .*?</math>", refine, body, flags=re.S)


def trail_strip(chapter: int) -> str:
    """The trail from the chapter openings of the printed book, walked as far as this chapter."""
    template = (BOOK_DIRECTORY / "template.tex").read_text(encoding="utf-8")
    heights = [int(value) for value in re.search(r"\\trailheights}{([\d,]+)}", template).group(1).split(",")]
    points = [(10 + index * 37, 78 - height * 1.35) for index, height in enumerate(heights)]

    def line(part: list[tuple[float, float]], css_class: str) -> str:
        return f'<polyline class="{css_class}" points="{" ".join(f"{x:.0f},{y:.1f}" for x, y in part)}"/>' if len(part) > 1 else ""

    nodes = "".join(
        f'<circle class="{"walked" if index < chapter - 1 else "ahead"}" cx="{x:.0f}" cy="{y:.1f}" r="2.6"/>'
        for index, (x, y) in enumerate(points)
        if index != chapter - 1
    )
    if chapter:
        x, y = points[chapter - 1]
        nodes += f'<circle class="here" cx="{x:.0f}" cy="{y:.1f}" r="6.5"/><circle class="walked" cx="{x:.0f}" cy="{y:.1f}" r="2.8"/>'
    walked = max(chapter, 1)
    return (
        '<svg class="trail" viewBox="0 0 982 90" aria-hidden="true">'
        f'{line(points[walked - 1 :], "ahead")}{line(points[:walked], "walked")}{nodes}</svg>'
    )


def contents(pages: list[Page], current: Page | None, with_sections: bool) -> str:
    """The list of parts and chapters: the menu of every page, and the table of contents."""
    rows = []
    for page in pages:
        number = f'<span class="number">{"Part " if page.kind == "part" else ""}{page.label}</span> ' if page.label else ""
        here = ' aria-current="page"' if page is current else ""
        sections = ""
        if page.sections and (with_sections or page is current):
            links = "".join(f'<li><a href="{page.file_name}#{anchor}">{title}</a></li>' for anchor, title in page.sections)
            sections = f"<ol>{links}</ol>"
        rows.append(f'<li class="{page.kind}"><a href="{page.file_name}"{here}>{number}{page.title}</a>{sections}</li>')
    return f'<ol class="contents">{"".join(rows)}</ol>'


def page_document(edition: dict[str, str], site_title: str, heading: str, menu: str, main: str, description: str, body_class: str) -> str:
    download = f'<a class="download" href="{edition["pdf"]}">PDF</a>' if edition["pdf"] else ""
    return f"""<!DOCTYPE html>
<html lang="en-GB">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{html.escape(heading)}</title>
<meta name="description" content="{html.escape(description, quote=True)}">
<meta property="og:title" content="{html.escape(heading, quote=True)}">
<meta property="og:image" content="cover.jpg">
<link rel="license" href="{LICENSE_URL}">
<link rel="icon" href="icon.svg" type="image/svg+xml">
<link rel="stylesheet" href="book.css">
<script src="search.js" defer></script>
</head>
<body class="{body_class}">
<header class="bar">
<a class="home" href="index.html">{html.escape(site_title.partition(":")[0])}</a>
<form role="search"><input type="search" id="search" placeholder="Search the book" aria-label="Search the book" autocomplete="off"><div id="results" hidden></div></form>
{download}
</header>
{menu}
{main}
</body>
</html>
"""


def write_pages(site: Path, pages: list[Page], edition: dict[str, str], title: str, subtitle: str) -> None:
    for position, page in enumerate(pages):
        chapter = int(page.label) if page.kind == "chapter" and page.label.isdigit() else 0
        opening = f'<div class="part-art" style="background-image:url(part-{page.label}.jpg)"></div>' if page.kind == "part" else trail_strip(chapter)
        neighbours = []
        for step, css_class, word in ((-1, "previous", "Previous"), (1, "next", "Next")):
            if 0 <= position + step < len(pages):
                other = pages[position + step]
                neighbours.append(f'<a class="{css_class}" href="{other.file_name}" rel="{css_class[:4]}"><small>{word}</small>{other.title}</a>')
        menu = (
            f'<details class="menu"><summary>Contents</summary>{contents(pages, page, False)}</details>'
            f'<nav class="side" aria-label="Contents">{contents(pages, page, False)}</nav>'
        )
        main = f'<main>{opening}{page.body}<nav class="turn" aria-label="Pages">{"".join(neighbours)}</nav></main>'
        name = f"{plain_text(page.title)} · {title.partition(':')[0]}"
        (site / page.file_name).write_text(page_document(edition, title, name, menu, main, subtitle, page.kind), encoding="utf-8")

    name, _, kind = title.partition(": ")
    download = f'<a class="button quiet" href="{edition["pdf"]}">Download the PDF</a>' if edition["pdf"] else ""
    author = f'<p class="author">{html.escape(edition["author"])}</p>' if edition["author"] else ""
    source_credits = " ".join(filter(None, (edition["portrait_credit"], edition["map_data_credit"])))
    main = f"""<main class="front">
<section class="hero"><img src="cover.jpg" alt="Cover of {html.escape(title, quote=True)}" width="600" height="740">
<div><h1>{html.escape(name)}<span>{html.escape(kind)}</span></h1><p class="subtitle">{html.escape(subtitle)}</p>{author}
<p class="actions"><a class="button" href="{pages[0].file_name}">Start reading</a> {download}</p>
<p class="edition">Describes TrailGraph {edition["version"]}, revision {edition["commit"]}, {edition["date"]}. Copyright © {html.escape(edition["copyright"])}.</p>
<p class="edition">Free to copy, share and adapt under <a href="{LICENSE_URL}">{LICENSE_SHORT_NAME}</a>: credit the author, say what you changed, and share your version under the same licence. The program code is also under the MIT License.</p>
<p class="edition">To credit it: {html.escape(describe_credit(edition, title))}</p>
<p class="edition">{html.escape(source_credits)}</p></div></section>
<h2>Contents</h2>{contents(pages, None, True)}</main>"""
    (site / "index.html").write_text(page_document(edition, title, title, "", main, subtitle, "front"), encoding="utf-8")


def search_entries(pages: list[Page]) -> list[dict[str, str]]:
    """One entry per section, so a hit leads to the section and not to the top of a chapter."""
    entries = []
    for page in pages:
        starts = list(HEADING.finditer(page.body))
        for match, following in zip(starts, [*starts[1:], None]):
            _, anchor, _, content = heading_parts(match)
            text = page.body[match.end() : following.start() if following else len(page.body)]
            entries.append({
                "url": f"{page.file_name}#{anchor}",
                "title": plain_text(join_label(*split_label(content))),
                "text": plain_text(text),
            })
    return entries


def copy_fonts(site: Path) -> str:
    """Repack the book's fonts for the web and return the CSS that names them."""
    (site / "fonts").mkdir()
    rules = []

    def repack(entry: tuple[str, tuple[str, int, str]]) -> str:
        source, (family, weight, style) = entry
        target = site / "fonts" / (Path(source).stem + ".woff")
        font = TTFont(FONT_ROOT / source)
        font.flavor = "woff"
        font.save(target)
        return (f'@font-face{{font-family:"{family}";font-weight:{weight};font-style:{style};'
                f'font-display:swap;src:url(fonts/{target.name}) format("woff")}}')

    with ThreadPoolExecutor() as executor:
        rules = list(executor.map(repack, FONTS.items()))
    return "\n".join(rules)


def print_cover(artwork: Path, target: Path, title: str, subtitle: str, author: str) -> None:
    """Set the title on the cover drawing, placed as on the cover of the PDF (sizes in points)."""
    with Image.open(artwork) as image:
        cover = image.convert("RGB")
    pixels_per_point = cover.width / (7.5 * 72)
    pen = ImageDraw.Draw(cover)
    left, baseline = 0.72 * 72, 0.95 * 72

    def write(text: str, weight: str, size: float, leading: float, width: float) -> None:
        nonlocal baseline
        font = ImageFont.truetype(str(FONT_ROOT / f"adobe/sourcesanspro/SourceSansPro-{weight}.otf"), size * pixels_per_point)
        lines = [""]
        for word in text.split():
            longer = f"{lines[-1]} {word}".strip()
            if font.getlength(longer) > width * pixels_per_point:
                lines.append(word)
            else:
                lines[-1] = longer
        for line in lines:
            baseline += leading
            pen.text((left * pixels_per_point, baseline * pixels_per_point), line, "white", font, anchor="ls")

    name, _, kind = title.partition(": ")
    write(name, "Semibold", 57, 41, 6.1 * 72)
    baseline += 8
    write(kind, "Light", 26, 33, 4.6 * 72)
    rule_top = (baseline + 22) * pixels_per_point
    pen.rectangle((left * pixels_per_point, rule_top, (left + 45) * pixels_per_point, rule_top + 1.6 * pixels_per_point), "white")
    baseline += 24 + 8
    write(subtitle, "Regular", 12.2, 16.8, 3.7 * 72)
    baseline = (9.25 - 0.42) * 72 - 17
    write(author, "Semibold", 14, 17, 6.1 * 72)
    cover.save(target, quality=90, optimize=True)


def build_site(edition: dict[str, str], markdown: Path, title: str, subtitle: str) -> Path:
    draw_images("svg")
    single_page = BUILD_DIRECTORY / "guide.html"
    pandoc(single_page, "html5", markdown, {"title": title, "subtitle": subtitle}, "--mathml", "--wrap=none",
           "--template", str(BOOK_DIRECTORY / "web" / "single.html"))
    code_colours, _, body = single_page.read_text(encoding="utf-8").partition("<!-- body -->")
    pages = split_pages(set_formulas(body))
    link_across_pages(pages)

    site = BUILD_DIRECTORY / "site"
    if site.exists():
        shutil.rmtree(site)
    site.mkdir()
    shutil.copytree(BUILD_DIRECTORY / "figures-svg", site / "figures")
    (site / "portraits").mkdir()
    for portrait in sorted((SOURCE_ASSETS / "portraits").glob("*.png")):
        shrink(portrait, site / "portraits" / f"{portrait.stem}.jpg", 420)
    for artwork in sorted((BUILD_DIRECTORY / "artwork-png").glob("*.png")):
        shrink(artwork, site / f"{artwork.stem}.jpg", 1400)
    print_cover(BUILD_DIRECTORY / "artwork-png" / "cover.png", site / "cover.jpg", title, subtitle, edition["author"])
    style = (BOOK_DIRECTORY / "web" / "book.css").read_text(encoding="utf-8")
    (site / "book.css").write_text(f"{copy_fonts(site)}\n{code_colours}\n{style}", encoding="utf-8")
    for name in ("search.js", "icon.svg"):
        shutil.copyfile(BOOK_DIRECTORY / "web" / name, site / name)
    (site / ".nojekyll").touch()
    finished_pdf = BUILD_DIRECTORY / f"{PDF_NAME}.pdf"
    write_pages(site, pages, {**edition, "pdf": finished_pdf.name if finished_pdf.exists() else ""}, title, subtitle)
    (site / "search.json").write_text(json.dumps(search_entries(pages), ensure_ascii=False), encoding="utf-8")
    if finished_pdf.exists():
        shutil.copyfile(finished_pdf, site / finished_pdf.name)
    return site
