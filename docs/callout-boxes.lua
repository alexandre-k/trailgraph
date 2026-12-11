-- docs/callout-boxes.lua
-- Pandoc Lua filter for TrailGraph:
--   1. Converts fenced callout divs (.concept, .symbols, .story, .profile, .exercise, .solution)
--      into breakable LaTeX tcolorbox environments (or styled HTML divs).
--   2. Prevents overlapping table columns by computing proportional column widths,
--      adding break points to underscore/slash identifiers in both inline code and
--      plain text cells, and giving rows clean vertical padding.

local BOX_ENVS = {
  concept  = "conceptbox",
  symbols  = "symbolbox",
  story    = "storybox",
  profile  = "profilebox",
  exercise = "exercisebox",
  solution = "solutionbox"
}

local LATEX_ESCAPE = {
  ["\\"] = "\\textbackslash{}",
  ["{"]  = "\\{",
  ["}"]  = "\\}",
  ["$"]  = "\\$",
  ["&"]  = "\\&",
  ["#"]  = "\\#",
  ["%"]  = "\\%",
  ["_"]  = "\\_",
  ["^"]  = "\\textasciicircum{}",
  ["~"]  = "\\textasciitilde{}"
}

local function escape_latex(s)
  return (s:gsub("[\\{}$&#%%_^~]", LATEX_ESCAPE))
end

local function escape_breakable_code(s)
  s = escape_latex(s)
  s = s:gsub("(\\_)", "%1\\allowbreak ")
  s = s:gsub("([/.:%-])", "%1\\allowbreak ")
  return s
end

local function escape_breakable_str(s)
  s = escape_latex(s)
  s = s:gsub("(\\_)", "%1\\allowbreak ")
  s = s:gsub("(/)", "%1\\allowbreak ")
  return s
end

local function render_inline_figure_latex(fig)
  local found_img = nil
  pandoc.walk_block(fig, {
    Image = function(img)
      if not found_img then
        found_img = img:clone()
      end
    end
  })
  if not found_img then
    return fig
  end
  local is_portrait = found_img.classes:includes("portrait")
  found_img.attributes["width"] = is_portrait and "34%" or "94%"
  local caption_text = ""
  if fig.caption and fig.caption.long then
    caption_text = pandoc.utils.stringify(fig.caption.long)
  end
  local inlines = {
    pandoc.RawInline("latex", "\\begin{center}\n"),
    found_img
  }
  if caption_text ~= "" then
    inlines[#inlines + 1] = pandoc.RawInline(
      "latex",
      "\\par\\smallskip\n{\\small\\sffamily\\itshape " .. escape_latex(caption_text) .. "}"
    )
  end
  inlines[#inlines + 1] = pandoc.RawInline("latex", "\n\\end{center}")
  return pandoc.Para(inlines)
end

function Div(el)
  local matched_class, env_name = nil, nil
  for cls, env in pairs(BOX_ENVS) do
    if el.classes:includes(cls) then
      matched_class = cls
      env_name = env
      break
    end
  end

  if not env_name then
    return nil
  end

  if FORMAT:match("latex") then
    local out = {
      pandoc.RawBlock("latex", "\\begin{" .. env_name .. "}")
    }
    for _, block in ipairs(el.content) do
      if block.t == "Figure" then
        out[#out + 1] = render_inline_figure_latex(block)
      else
        out[#out + 1] = block
      end
    end
    out[#out + 1] = pandoc.RawBlock("latex", "\\end{" .. env_name .. "}")
    return out
  elseif FORMAT:match("html") then
    el.classes = { "callout", "callout-" .. matched_class }
    return el
  end

  return nil
end

function Table(tbl)
  -- 1. Compute proportional column widths from cell content lengths
  local ncols = #tbl.colspecs
  if ncols > 0 then
    local max_lens = {}
    for i = 1, ncols do
      max_lens[i] = 6
    end

    local function scan_rows(rows)
      for _, row in ipairs(rows or {}) do
        for i, cell in ipairs(row.cells or {}) do
          if i <= ncols then
            local txt = pandoc.utils.stringify(cell.contents)
            if #txt > max_lens[i] then
              max_lens[i] = #txt
            end
          end
        end
      end
    end

    if tbl.head and tbl.head.rows then
      scan_rows(tbl.head.rows)
    end
    for _, body in ipairs(tbl.bodies or {}) do
      scan_rows(body.head)
      scan_rows(body.body)
    end
    if tbl.foot and tbl.foot.rows then
      scan_rows(tbl.foot.rows)
    end

    -- Square-root weighting gives prose columns wider shares without starving short columns
    local weights = {}
    local total = 0
    for i = 1, ncols do
      weights[i] = math.sqrt(max_lens[i])
      total = total + weights[i]
    end

    local usable = 0.96
    local min_w = math.min(0.15, usable / (ncols * 1.4))
    local sum_w = 0
    for i = 1, ncols do
      weights[i] = math.max(min_w, (weights[i] / total) * usable)
      sum_w = sum_w + weights[i]
    end
    for i = 1, ncols do
      tbl.colspecs[i][2] = (weights[i] / sum_w) * usable
    end
  end

  -- 2. Make long identifiers wrap cleanly inside narrow LaTeX table cells
  if FORMAT:match("latex") then
    tbl = pandoc.walk_block(tbl, {
      Code = function(c)
        return pandoc.RawInline(
          "latex",
          "\\texttt{\\small " .. escape_breakable_code(c.text) .. "}"
        )
      end,
      Str = function(s)
        if s.text:find("[_/]") then
          return pandoc.RawInline("latex", escape_breakable_str(s.text))
        end
        return nil
      end
    })

    return {
      pandoc.RawBlock(
        "latex",
        "\\begingroup\\small\\sffamily\\renewcommand{\\arraystretch}{1.3}\\setlength{\\tabcolsep}{5pt}"
      ),
      tbl,
      pandoc.RawBlock("latex", "\\endgroup")
    }
  end

  return tbl
end
