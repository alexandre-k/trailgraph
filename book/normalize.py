"""Turn docs/TRAILGRAPH_GUIDE.md into Markdown that Pandoc reads the way its author meant it.

GitHub and GitBook accept a list right under a paragraph and a paragraph right under a list;
Pandoc glues them together unless a blank line stands between. The guide relies on the first
reading in more than a hundred places, so this module adds the missing blank lines. It never
touches a word of the text.
"""

from __future__ import annotations

import re

LIST_ITEM = re.compile(r"^(\s*)([-*+]|\d+[.)])(\s+)\S")
FENCE = re.compile(r"^\s*(```|~~~)")
OWN_PARAGRAPH = ("**A:**", "*Why it matters")  # leads that open a paragraph of their own


def split_front_matter(source: str) -> tuple[dict[str, str], str]:
    """Return the simple `key: value` pairs of the YAML header, and the text after it."""
    lines = source.split("\n")
    if lines[0].strip() != "---":
        return {}, source
    end = next(index for index, line in enumerate(lines[1:], 1) if line.strip() == "---")
    fields = {}
    for line in lines[1:end]:
        match = re.match(r'^(\w[\w-]*):\s*"?(.*?)"?\s*$', line)
        if match and match.group(2) not in ("", "|"):
            fields[match.group(1)] = match.group(2)
    return fields, "\n".join(lines[end + 1 :])


def drop_manual_contents(lines: list[str]) -> list[str]:
    """Remove the hand-kept "Contents" list: both editions generate theirs, with page numbers."""
    kept, skipping = [], False
    for line in lines:
        if line.startswith("## Contents"):
            skipping = True
        elif skipping and re.match(r"^#{1,2} ", line):
            skipping = False
        if not skipping and line.strip() != "\\newpage":
            kept.append(line)
    return kept


def separate_blocks(lines: list[str]) -> list[str]:
    """Insert the blank lines Pandoc needs around lists and between questions and answers."""
    result: list[str] = []
    open_items: list[int] = []  # content column of every list item we are inside
    in_code = in_display_math = False

    for line in lines:
        previous = result[-1] if result else ""
        if in_code:
            result.append(line)
            in_code = not FENCE.match(line)
            continue
        indentation = len(line) - len(line.lstrip())
        item = LIST_ITEM.match(line)

        if not in_display_math and line.strip():
            continues_text = bool(previous.strip())
            if item:
                enclosing = [column for column in open_items if column <= indentation]
                starts_list = continues_text and not LIST_ITEM.match(previous) and len(enclosing) == len(open_items)
                if starts_list and not previous.startswith("#"):
                    result.append("")
                open_items = enclosing + [indentation + len(item.group(2)) + len(item.group(3))]
            elif open_items and indentation < open_items[-1]:
                if continues_text:
                    result.append("")
                while open_items and indentation < open_items[-1]:
                    open_items.pop()
            elif line.lstrip().startswith(OWN_PARAGRAPH) and continues_text:
                result.append("")
            elif FENCE.match(line) and continues_text and open_items:
                result.append("")

        if FENCE.match(line):
            in_code = True
        elif line.count("$$") % 2 == 1:
            in_display_math = not in_display_math
        result.append(line)
    return result


def normalize(source: str) -> tuple[dict[str, str], str]:
    fields, body = split_front_matter(source)
    lines = separate_blocks(drop_manual_contents(body.split("\n")))
    return fields, "\n".join(lines) + "\n"
