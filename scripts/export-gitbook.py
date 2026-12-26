#!/usr/bin/env python3
"""Export docs/TRAILGRAPH_GUIDE.md into a GitBook-ready directory (gitbook/)."""

from pathlib import Path
import argparse
import re
import shutil

REPO_ROOT = Path(__file__).resolve().parent.parent
SOURCE_GUIDE = REPO_ROOT / "docs" / "TRAILGRAPH_GUIDE.md"
SOURCE_ASSETS = REPO_ROOT / "docs" / "assets"
GITBOOK_DIR = REPO_ROOT / "gitbook"

CALLOUT_STYLES = {
    "concept": ("info", "Concept"),
    "symbols": ("info", "Symbols"),
    "story": ("success", "Story"),
    "profile": ("info", "Profile"),
    "exercise": ("warning", "Exercise"),
    "solution": ("success", "Solution"),
}


def slugify(heading_text: str) -> str:
    """Convert a Markdown heading into a clean filename slug."""
    cleaned = re.sub(r"`([^`]+)`", r"\1", heading_text)
    cleaned = cleaned.lower()
    cleaned = re.sub(r"[^a-z0-9]+", "-", cleaned)
    return cleaned.strip("-")


def strip_frontmatter(lines: list[str]) -> list[str]:
    """Remove leading YAML/LaTeX frontmatter block if present."""
    if not lines or lines[0].strip() != "---":
        return lines
    for index in range(1, len(lines)):
        if lines[index].strip() == "---":
            return lines[index + 1 :]
    return lines


def transform_markdown_lines(
    lines: list[str], asset_prefix: str, honkit_mode: bool = False
) -> str:
    """Convert Pandoc-specific divs, image attributes, and page breaks for GitBook/HonKit."""
    output_lines: list[str] = []
    in_code_block = False
    active_callout: str | None = None

    for raw_line in lines:
        stripped = raw_line.rstrip("\n")

        if stripped.startswith("```"):
            in_code_block = not in_code_block
            if honkit_mode and active_callout is not None:
                output_lines.append(f"> {stripped}")
            else:
                output_lines.append(stripped)
            continue

        if in_code_block:
            if honkit_mode and active_callout is not None:
                output_lines.append(f"> {stripped}" if stripped else ">")
            else:
                output_lines.append(stripped)
            continue

        if stripped.strip() == "\\newpage":
            continue

        div_match = re.match(r"^:::\s*\{\.([a-z]+)\}\s*$", stripped)
        if div_match:
            callout_kind = div_match.group(1)
            hint_style, label = CALLOUT_STYLES.get(callout_kind, ("info", callout_kind.title()))
            active_callout = callout_kind
            if honkit_mode:
                output_lines.append(f"> **{label}**")
                output_lines.append(">")
            else:
                output_lines.append(f'{{% hint style="{hint_style}" %}}')
            continue

        if stripped.strip() == ":::" and active_callout is not None:
            active_callout = None
            if not honkit_mode:
                output_lines.append("{% endhint %}")
            continue

        transformed = re.sub(
            r"!\[([^\]]*)\]\((assets/[^)]+)\)(?:\{[^}]+\})?",
            lambda match: f"![{match.group(1)}]({asset_prefix}{match.group(2)})",
            stripped,
        )
        if honkit_mode and active_callout is not None:
            output_lines.append(f"> {transformed}" if transformed else ">")
        else:
            output_lines.append(transformed)

    text = "\n".join(output_lines).strip() + "\n"
    text = re.sub(r"\n{3,}", "\n\n", text)
    return text


def split_by_headings(lines: list[str], prefix: str) -> list[tuple[str, list[str]]]:
    """Split lines by a given Markdown heading prefix (e.g. '# ' or '## ') outside code blocks."""
    sections: list[tuple[str, list[str]]] = []
    current_title = ""
    current_lines: list[str] = []
    in_code_block = False

    for line in lines:
        stripped = line.rstrip("\n")
        if stripped.startswith("```"):
            in_code_block = not in_code_block
        if not in_code_block and stripped.startswith(prefix):
            if current_title or current_lines:
                sections.append((current_title, current_lines))
            current_title = stripped[len(prefix) :].strip()
            current_lines = [line]
        else:
            current_lines.append(line)

    if current_title or current_lines:
        sections.append((current_title, current_lines))

    return sections


def write_page(
    relative_path: str,
    lines: list[str],
    promote_h2: bool = False,
    honkit_mode: bool = False,
) -> None:
    """Transform and write a single GitBook Markdown page."""
    target_path = GITBOOK_DIR / relative_path
    target_path.parent.mkdir(parents=True, exist_ok=True)

    depth = len(Path(relative_path).parts) - 1
    asset_prefix = "../" * depth

    page_lines = list(lines)
    if promote_h2 and page_lines and page_lines[0].startswith("## "):
        page_lines[0] = page_lines[0][1:]

    content = transform_markdown_lines(
        page_lines, asset_prefix=asset_prefix, honkit_mode=honkit_mode
    )
    target_path.write_text(content, encoding="utf-8")


def main() -> None:
    parser = argparse.ArgumentParser(description="Export TrailGraph guide for GitBook or HonKit.")
    parser.add_argument(
        "--honkit",
        action="store_true",
        help="Emit standard Markdown blockquotes instead of GitBook {%% hint %%} tags.",
    )
    args = parser.parse_args()
    honkit_mode = args.honkit

    if GITBOOK_DIR.exists():
        shutil.rmtree(GITBOOK_DIR)
    GITBOOK_DIR.mkdir(parents=True)

    if SOURCE_ASSETS.exists():
        shutil.copytree(SOURCE_ASSETS, GITBOOK_DIR / "assets")

    raw_lines = SOURCE_GUIDE.read_text(encoding="utf-8").splitlines(keepends=True)
    body_lines = strip_frontmatter(raw_lines)
    top_sections = split_by_headings(body_lines, "# ")

    summary_lines = ["# Table of contents", ""]

    for section_title, section_lines in top_sections:
        if not section_title:
            continue

        if section_title == "TrailGraph: The Complete Guide":
            subsections = split_by_headings(section_lines, "## ")
            intro_lines = [
                line
                for sub_title, sub_lines in subsections
                if sub_title != "Contents"
                for line in sub_lines
            ]
            write_page("README.md", intro_lines, honkit_mode=honkit_mode)
            summary_lines.append("* [TrailGraph: The Complete Guide](README.md)")
            continue

        subsections = split_by_headings(section_lines, "## ")
        section_slug = slugify(section_title)

        if len(subsections) <= 1:
            page_rel = f"{section_slug}.md"
            write_page(page_rel, section_lines, honkit_mode=honkit_mode)
            summary_lines.append(f"* [{section_title}]({page_rel})")
            continue

        intro_title, intro_lines = subsections[0]
        if intro_title == "":
            section_readme = f"{section_slug}/README.md"
            write_page(section_readme, intro_lines, honkit_mode=honkit_mode)
            summary_lines.append(f"* [{section_title}]({section_slug}/README.md)")
            child_subsections = subsections[1:]
        else:
            section_readme = f"{section_slug}/README.md"
            write_page(section_readme, [f"# {section_title}\n"], honkit_mode=honkit_mode)
            summary_lines.append(f"* [{section_title}]({section_slug}/README.md)")
            child_subsections = subsections

        for sub_title, sub_lines in child_subsections:
            sub_slug = slugify(sub_title)
            sub_rel = f"{section_slug}/{sub_slug}.md"
            write_page(sub_rel, sub_lines, promote_h2=True, honkit_mode=honkit_mode)
            summary_lines.append(f"  * [{sub_title}]({sub_rel})")

    (GITBOOK_DIR / "SUMMARY.md").write_text("\n".join(summary_lines) + "\n", encoding="utf-8")
    print(f"Exported {'HonKit' if honkit_mode else 'GitBook'} to {GITBOOK_DIR}")


if __name__ == "__main__":
    main()
