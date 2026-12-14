---@mod java-tools.tools.spring.spel.sites where expressions are
---
---@brief [[
---Finds the strings of a Java buffer that hold SpEL, by annotation and attribute, as
---each context declares them. A context never guesses from the content of a string.
---
---Each string becomes a site with the expression parts in it:
---
---  expression  the whole string is SpEL, like @PreAuthorize("hasRole('A')")
---  template    only `#{...}` parts are, like @Value("#{2 * ${app.size}}")
---  auto        SpEL, or a template when it has `#{`, like @ConditionalOnExpression
---  query       `:#{...}`, `?#{...}` and `#{...}` inside a Spring Data @Query
---  plain       the string is a value of its own, like a role in @Secured("ROLE_A")
---@brief ]]

local literals = require('java-tools.java.literals')

local M = {}

---@class java-tools.spel.Segment
---@field s integer Offset of the expression's first byte in the site text.
---@field e integer Offset of its last byte.
---@field text string
---@field open? boolean The `#{` never closes.

---@class java-tools.spel.Site
---@field context java-tools.spel.Context
---@field ann java-tools.java.Annotation
---@field parent? java-tools.java.Annotation The annotation it is nested in, like @Caching.
---@field attr string
---@field mode 'expression'|'template'|'auto'|'query'|'plain'
---@field strings java-tools.java.Token[]
---@field text string
---@field segments java-tools.spel.Segment[]
---@field type java-tools.java.Type
---@field method? java-tools.java.Method
---@field field? java-tools.java.Field
---@field root? string Project root, set by the provider.

---@class java-tools.spel.Context
---@field name string
---@field source? string Where its diagnostics say they come from. `spel` by default.
---@field annotations table<string, table<string, string>> Annotation name, then attribute, then mode.
---@field applies fun(project: java-tools.Project): boolean Cheap check that the project can use it.
---@field scope fun(site: java-tools.spel.Site, model: java-tools.index.Model): java-tools.spel.Scope
---@field complete_string? fun(site: java-tools.spel.Site, model: java-tools.index.Model, fn: string|nil,
---  prefix: string): { label: string, doc?: string }[]
---@field check_string? fun(site: java-tools.spel.Site, model: java-tools.index.Model, fn: string|nil,
---  value: string): java-tools.spel.StringProblem|nil

---@class java-tools.spel.StringProblem
---@field message string
---@field severity? integer Warning by default.
---@field replace? string Value that fixes it, offered as a quick fix.

---The end of the `{` block that starts at `open`, past nested braces and quotes.
local function closing(text, open)
  local depth = 0
  local quote
  local i = open

  while i <= #text do
    local c = text:sub(i, i)

    if quote then
      if c == quote then
        quote = nil
      end
    elseif c == "'" then
      quote = c
    elseif c == '{' then
      depth = depth + 1
    elseif c == '}' then
      depth = depth - 1

      if depth == 0 then
        return i
      end
    end

    i = i + 1
  end
end

---Expression parts of a template: the inside of each `#{...}`. `markers` are the
---prefixes that open one, longest first.
local function template_segments(text, markers)
  local out = {}
  local i = 1

  while i <= #text do
    local at, marker

    for _, m in ipairs(markers) do
      local found = text:find(m, i, true)

      if found and (not at or found < at) then
        at, marker = found, m
      end
    end

    if not at then
      break
    end

    local open = at + #marker - 1
    local close = closing(text, open)
    local s = open + 1
    local e = (close or #text + 1) - 1
    out[#out + 1] = { s = s, e = e, text = text:sub(s, e), open = close == nil }
    i = (close or #text) + 1
  end

  return out
end

---The expression parts of a site's text.
---@param text string
---@param mode string
---@return java-tools.spel.Segment[]
function M.segments(text, mode)
  if mode == 'plain' then
    return {}
  end

  if mode == 'auto' then
    mode = text:find('#{', 1, true) and 'template' or 'expression'
  end

  if mode == 'expression' then
    return { { s = 1, e = #text, text = text } }
  elseif mode == 'query' then
    return template_segments(text, { ':#{', '?#{', '#{' })
  end

  return template_segments(text, { '#{' })
end

---Every site of a buffer for the given contexts.
---@param buf integer
---@param contexts java-tools.spel.Context[]
---@return java-tools.spel.Site[], integer[] line_starts
function M.of_buffer(buf, contexts)
  local analysis = require('java-tools.java.analysis').of(buf)
  local file, starts = analysis.scan, analysis.starts
  local out = {}

  for _, owner in ipairs(literals.annotations(file)) do
    for _, context in ipairs(contexts) do
      local attrs = context.annotations[owner.ann.name]

      for attr, mode in pairs(attrs or {}) do
        for _, strings in ipairs(literals.attribute(owner.ann, attr)) do
          local text = literals.text(strings)
          out[#out + 1] = {
            context = context,
            ann = owner.ann,
            parent = owner.parent,
            attr = attr,
            mode = mode,
            strings = strings,
            text = text,
            segments = M.segments(text, mode),
            type = owner.type,
            method = owner.method,
            field = owner.field,
          }
        end
      end
    end
  end

  return out, starts
end

---The site under a buffer offset, the offset in its text, and the expression part
---the offset is in when there is one.
---@param sites java-tools.spel.Site[]
---@param pos integer
---@return java-tools.spel.Site|nil, integer|nil, java-tools.spel.Segment|nil
function M.at(sites, pos)
  for _, site in ipairs(sites) do
    local off = literals.offset(site.strings, pos)

    if off then
      for _, seg in ipairs(site.segments) do
        if off >= seg.s and off <= seg.e + 1 then
          return site, off, seg
        end
      end

      return site, off, nil
    end
  end
end

return M
