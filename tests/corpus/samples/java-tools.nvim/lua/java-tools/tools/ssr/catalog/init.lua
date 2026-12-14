---@mod java-tools.tools.ssr.catalog built-in templates
---
---@brief [[
---Common inspections and their fixes, written as structural templates.
---Each entry has one or more rules. A rule without `replace` only searches.
---
---Hooks:
---  filter(m)    drop a match, for the whole entry or for one rule. `m` has `text`, `binds` (name to
---               text), `file_text`, `method` (the enclosing method's text, from its parameters on),
---               and `prev` and `next` (the tokens around the match)
---  post(text, info)  edit the whole file after the replacements, e.g. add an import
---@brief ]]

local edits = require('java-tools.tools.ssr.catalog.edits')

local M = {
  annotate_class = edits.annotate_class,
  entries = require('java-tools.tools.ssr.catalog.entries'),
}

---The severity a rule has on Java `java`: a plain level, or a table of the Java majors a level starts at.
---@param spec string|table<integer, string>|nil
---@param java? integer
---@return java-tools.ssr.Severity|nil
local function severity(spec, java)
  if type(spec) ~= 'table' then
    return spec
  end

  local level, from = spec[0], 0

  for major, name in pairs(spec) do
    if java and major <= java and major > from then
      level, from = name, major
    end
  end

  return level
end

---The rules of an entry as a search job takes them. A rule that needs a newer Java than the
---project's, or any when the project's is unknown, is left out.
---@param entry java-tools.ssr.Entry
---@param java? integer The project's Java major.
---@return java-tools.ssr.JobRule[]
function M.rules(entry, java)
  local engine = require('java-tools.tools.ssr.engine')
  local rules = {}

  for _, r in ipairs(entry.rules) do
    if not r.since or (java and java >= r.since) then
      rules[#rules + 1] = {
        pattern = engine.parse(r.search, r.constraints),
        replace = r.replace,
        filter = r.filter,
        severity = severity(r.severity or entry.severity, java),
      }
    end
  end

  return rules
end

---@param id string
---@return java-tools.ssr.Entry|nil
function M.get(id)
  for _, e in ipairs(M.entries) do
    if e.id == id then
      return e
    end
  end
end

return M
