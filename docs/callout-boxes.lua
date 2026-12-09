-- Pandoc Lua filter for TrailGraph:
-- 1. Colored callout boxes (concept, symbols, story, profile, exercise, solution)
--    rendered via LaTeX tcolorbox environments (PDF) or styled HTML cards.
-- 2. Non-floating images inside boxes (keeping Image AST nodes intact so
--    Pandoc resolves --resource-path=docs properly).
-- 3. Automatic proportional column widths + breakable inline code inside
--    LaTeX tables so columns never overlap or overflow margins.

local BOX_STYLES = {
  concept = { latex = "conceptbox", bg = "#EEF6FF", border = "#2B6CB0" },
  symbols = { latex = "symbolbox", bg = "#FFF8EB", border = "#D97706" },
  story = { latex = "storybox", bg = "#F0FAF4", border = "#2F855A" },
  profile = { latex = "profilebox", bg = "#F8F5F0", border = "#7C5C3E" },
  exercise = { latex = "exercisebox", bg = "#F3F0FF", border = "#6D28D9" },
  solution = { latex = "solutionbox", bg = "#F0FDFA", border = "#0F766E" },
}

-- Escape LaTeX specials inside table inline code and add clean break points
-- after _, /, ., -, :, and , so long identifiers wrap inside narrow columns.
local function escape_breakable_code(text)
  local out = {}
  for i = 1, #text do
    local ch = text:sub(i, i)
    if ch == "\\" then
      table.insert(out, "\\textbackslash{}")
    elseif ch == "{" then
      table.insert(out, "\\{")
    elseif ch == "}" then
      table.insert(out, "\\}")
    elseif ch == "_" then
      table.insert(out, "\\_\\allowbreak{}")
    elseif ch == "/" then
      table.insert(out, "/\\allowbreak{}")
    elseif ch == "." then
      table.insert(out, ".\\allowbreak{}")
    elseif ch == "-" then
      table.insert(out, "-\\allowbreak{}")
    elseif ch == ":" then
      table.insert(out, ":\\allowbreak{}")
    elseif ch == "," then
      table.insert(out, ",\\allowbreak{}")
    elseif ch == "#" or ch == "$" or ch == "%" or ch == "&" then
      table.insert(out, "\\" .. ch)
    elseif ch == "~" then
      table.insert(out, "\\textasciitilde{}")
    elseif ch == "^" then
      table.insert(out, "\\textasciicircum{}")
    else
      table.insert(out, ch)
    end
  end
  return "\\texttt{" .. table.concat(out) .. "}"
end

local function make_code_breakable(block)
  return pandoc.walk_block(block, {
    Code = function(el)
      return pandoc.RawInline("latex", escape_breakable_code(el.text))
    end,
  })
end

-- Estimate visual length of a table cell (trimming verbose LaTeX commands).
local function visual_length(cell)
  local text = pandoc.utils.stringify(cell.contents or {})
  text = text:gsub("\\[a-zA-Z]+", "X")
  text = text:gsub("[{}]", "")
  local ok, len = pcall(utf8.len, text)
  if ok and len then
    return len
  end
  return #text
end

local function collect_rows(tbl)
  local rows = {}
  if tbl.head and tbl.head.rows then
    for _, row in ipairs(tbl.head.rows) do
      table.insert(rows, row)
    end
  end
  if tbl.bodies then
    for _, body in ipairs(tbl.bodies) do
      if body.head then
        for _, row in ipairs(body.head) do
          table.insert(rows, row)
        end
      end
      if body.body then
        for _, row in ipairs(body.body) do
          table.insert(rows, row)
        end
      end
    end
  end
  return rows
end

function Table(tbl)
  if not FORMAT:match("latex") then
    return nil
  end
  if not tbl.colspecs or #tbl.colspecs == 0 then
    return nil
  end

  local num_cols = #tbl.colspecs
  local max_lens = {}
  for c = 1, num_cols do
    max_lens[c] = 4
  end

  local rows = collect_rows(tbl)
  for _, row in ipairs(rows) do
    local col_idx = 1
    for _, cell in ipairs(row.cells) do
      local span = cell.col_span or 1
      if span == 1 and col_idx <= num_cols then
        local len = visual_length(cell)
        if len > max_lens[col_idx] then
          max_lens[col_idx] = len
        end
      end
      col_idx = col_idx + span
    end
  end

  -- Compute dampened proportional widths summing to 0.94 of \linewidth.
  local weights = {}
  local weight_sum = 0
  for c = 1, num_cols do
    local eff = math.max(max_lens[c], 3)
    -- Very short index columns (like "#" or "Pins") stay compact.
    local w = eff <= 4 and 2.5 or (eff ^ 0.72)
    weights[c] = w
    weight_sum = weight_sum + w
  end

  local total_target = 0.94
  local min_w = math.min(0.08, 0.75 / num_cols)
  local widths = {}
  local sum_w = 0
  for c = 1, num_cols do
    local frac = (weights[c] / weight_sum) * total_target
    if max_lens[c] <= 4 then
      frac = math.max(frac, 0.055)
    else
      frac = math.max(frac, min_w)
    end
    widths[c] = frac
    sum_w = sum_w + frac
  end

  -- Normalize strictly to total_target so longtable never overflows.
  for c = 1, num_cols do
    local align = tbl.colspecs[c][1]
    tbl.colspecs[c] = { align, (widths[c] / sum_w) * total_target }
  end

  -- Make all inline Code elements inside this table breakable at punctuation.
  local processed = make_code_breakable(tbl)

  local size_cmd = num_cols >= 5 and "\\footnotesize" or "\\small"
  local tab_sep = num_cols >= 5 and "4pt" or "5pt"
  local open_tex = string.format(
    "\\begingroup%s\\sffamily\\renewcommand{\\arraystretch}{1.35}\\setlength{\\tabcolsep}{%s}",
    size_cmd,
    tab_sep
  )

  return {
    pandoc.RawBlock("latex", open_tex),
    processed,
    pandoc.RawBlock("latex", "\\endgroup"),
  }
end

local function render_nonfloating_image(img)
  if img.classes:includes("portrait") then
    img.attributes["width"] = "3.4cm"
  elseif not img.attributes["width"] then
    img.attributes["width"] = "0.88\\linewidth"
  end
  return pandoc.Para({
    pandoc.RawInline("latex", "\\begin{center}\n"),
    img,
    pandoc.RawInline("latex", "\n\\end{center}"),
  })
end

local function unwrap_box_block(block)
  if block.t == "Para" and #block.content == 1 and block.content[1].t == "Image" then
    return render_nonfloating_image(block.content[1])
  elseif block.t == "Figure" then
    for _, inner in ipairs(block.content) do
      if inner.t == "Plain" or inner.t == "Para" then
        for _, inline in ipairs(inner.content) do
          if inline.t == "Image" then
            return render_nonfloating_image(inline)
          end
        end
      end
    end
  end
  return block
end

function Div(el)
  for class_name, style in pairs(BOX_STYLES) do
    if el.classes:includes(class_name) then
      if FORMAT:match("latex") then
        local blocks = { pandoc.RawBlock("latex", "\\begin{" .. style.latex .. "}") }
        for _, block in ipairs(el.content) do
          table.insert(blocks, unwrap_box_block(block))
        end
        table.insert(blocks, pandoc.RawBlock("latex", "\\end{" .. style.latex .. "}"))
        return blocks
      elseif FORMAT:match("html") then
        el.attributes["style"] = string.format(
          "background-color: %s; border-left: 4px solid %s; "
            .. "padding: 1.0em 1.25em; margin: 1.25em 0; border-radius: 6px;",
          style.bg,
          style.border
        )
        return el
      end
    end
  end
  return nil
end

function Image(img)
  if img.classes:includes("portrait") then
    if FORMAT:match("latex") then
      img.attributes["width"] = "3.4cm"
    elseif FORMAT:match("html") then
      img.attributes["style"] =
        "width: 140px; height: auto; border-radius: 6px; "
          .. "border: 1px solid #C8B69E; display: block; margin: 0.4em 0;"
    end
    return img
  end
  return nil
end
