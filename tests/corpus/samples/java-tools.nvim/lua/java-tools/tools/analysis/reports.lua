---@mod java-tools.tools.analysis.reports XML reports as findings
---
---@brief [[
---Reads the reports SpotBugs, PMD and Checkstyle write, whether Maven or Gradle ran
---them, and turns each violation into a |java-tools.analysis.Finding| on a file and a
---line. Positions are 0-based, as in Neovim.
---@brief ]]

local rules = require('java-tools.tools.analysis.rules')
local util = require('java-tools.core.util')
local xml = require('java-tools.tools.analysis.xml')

local M = {}

---@class java-tools.analysis.Finding
---@field tool string `errorprone`, `spotbugs`, `pmd` or `checkstyle`.
---@field path string Absolute path of the source file.
---@field row integer
---@field col integer
---@field end_row? integer
---@field end_col? integer
---@field severity integer A `vim.diagnostic.severity`.
---@field code string The rule id.
---@field message string
---@field url? string Page that explains the rule.

---@param path string
---@param dir? string Folder that relative paths in the report start from.
---@return string
local function absolute(path, dir)
  if path:sub(1, 1) == '/' or path:match('^%a:[\\/]') or not dir then
    return path
  end

  return vim.fs.joinpath(dir, path)
end

---@param node java-tools.analysis.Node
---@param name string
---@return string|nil
local function text_of(node, name)
  local child = xml.first(node, name)

  return child and child.text
end

---The first source line below `node` that carries a line number.
---@param node java-tools.analysis.Node
---@return java-tools.analysis.Node|nil
local function numbered(node)
  local line = xml.first(node, 'SourceLine')

  return line and line.attrs.start and line or nil
end

---The line SpotBugs points at: its own, the method's, or the class's. Only the class's
---is no good for a field, so the second result says to look the declaration up.
---@param bug java-tools.analysis.Node
---@return java-tools.analysis.Node|nil line, boolean from_class
local function bug_line(bug)
  local line = numbered(bug)

  if line then
    return line, false
  end

  local method = xml.first(bug, 'Method')
  line = method and numbered(method)

  if line then
    return line, false
  end

  local class = xml.first(bug, 'Class')

  return class and numbered(class), true
end

---The 0-based row of a field's declaration, or nil.
---@param path string
---@param name string
---@return integer|nil
local function field_row(path, name)
  local text = util.file_text(path)

  for i, line in ipairs(text and util.lines(text) or {}) do
    if line:find('%f[%w_]' .. util.pesc(name) .. '%f[^%w_]%s*[;=]') then
      return i - 1
    end
  end
end

---@param srcdirs string[]
---@param sourcepath string
---@return string
local function resolve_source(srcdirs, sourcepath)
  for _, dir in ipairs(srcdirs) do
    if util.exists(vim.fs.joinpath(dir, sourcepath)) then
      return vim.fs.joinpath(dir, sourcepath)
    end
  end

  return vim.fs.joinpath(srcdirs[1] or '', sourcepath)
end

---SpotBugs' spotbugsXml.xml.
---@param text string
---@param dir? string module folder, for a report that names no source folder
---@return java-tools.analysis.Finding[]
function M.spotbugs(text, dir)
  local root = xml.first(xml.read(text), 'BugCollection')

  if not root then
    return {}
  end

  local project = xml.first(root, 'Project')
  local srcdirs = {}
  local patterns = {}

  for _, d in ipairs(project and xml.all(project, 'SrcDir') or {}) do
    table.insert(srcdirs, d.text)
  end

  if #srcdirs == 0 and dir then
    srcdirs[1] = vim.fs.joinpath(dir, 'src', 'main', 'java')
  end

  for _, p in ipairs(xml.all(root, 'BugPattern')) do
    patterns[p.attrs.type] = { type = p.attrs.type, abbrev = p.attrs.abbrev, short = text_of(p, 'ShortDescription') }
  end

  local out = {}

  for _, bug in ipairs(xml.all(root, 'BugInstance')) do
    local line, from_class = bug_line(bug)
    local path = line and resolve_source(srcdirs, line.attrs.sourcepath)
    local row = line and tonumber(line.attrs.start) - 1
    local field = from_class and xml.first(bug, 'Field')

    if path and field then
      row = field_row(path, field.attrs.name) or row
    end

    if path then
      table.insert(out, {
        tool = 'spotbugs',
        path = path,
        row = row,
        col = 0,
        severity = rules.spotbugs(bug.attrs.priority),
        code = bug.attrs.type,
        message = text_of(bug, 'LongMessage') or text_of(bug, 'ShortMessage') or bug.attrs.type,
        url = rules.spotbugs_url(patterns[bug.attrs.type] or { type = bug.attrs.type }),
      })
    end
  end

  return out
end

---PMD's pmd.xml.
---@param text string
---@param dir? string
---@return java-tools.analysis.Finding[]
function M.pmd(text, dir)
  local root = xml.first(xml.read(text), 'pmd')
  local out = {}

  for _, file in ipairs(root and xml.all(root, 'file') or {}) do
    for _, v in ipairs(xml.all(file, 'violation')) do
      local a = v.attrs

      table.insert(out, {
        tool = 'pmd',
        path = absolute(file.attrs.name, dir),
        row = (tonumber(a.beginline) or 1) - 1,
        col = (tonumber(a.begincolumn) or 1) - 1,
        end_row = a.endline and tonumber(a.endline) - 1,
        end_col = a.endcolumn and tonumber(a.endcolumn),
        severity = rules.pmd(a.priority),
        code = a.rule,
        message = v.text or a.rule,
        url = a.externalInfoUrl,
      })
    end
  end

  return out
end

---Checkstyle's checkstyle-result.xml.
---@param text string
---@param dir? string
---@return java-tools.analysis.Finding[]
function M.checkstyle(text, dir)
  local root = xml.first(xml.read(text), 'checkstyle')
  local out = {}

  for _, file in ipairs(root and xml.all(root, 'file') or {}) do
    for _, e in ipairs(xml.all(file, 'error')) do
      local a = e.attrs
      local severity = rules.checkstyle(a.severity)
      local code, url = rules.checkstyle_rule(a.source or '')

      if severity then
        table.insert(out, {
          tool = 'checkstyle',
          path = absolute(file.attrs.name, dir),
          row = math.max((tonumber(a.line) or 1) - 1, 0),
          col = math.max((tonumber(a.column) or 1) - 1, 0),
          severity = severity,
          code = code,
          message = a.message or code,
          url = url,
        })
      end
    end
  end

  return out
end

return M
