---@mod java-tools.tools.analysis.rules severities and documentation links
---
---@brief [[
---Maps each tool's own priority to a diagnostic severity and builds the link to the page
---that explains a rule, for the tools that publish one.
---@brief ]]

local M = {}

local severity = vim.diagnostic.severity

---Tools in the order they run: the compiler first, then the checks that read its classes.
M.TOOLS = { 'errorprone', 'spotbugs', 'pmd', 'checkstyle' }

---SpotBugs priority 1 is high, 2 normal and 3 low.
---@param priority integer|string|nil
---@return integer
function M.spotbugs(priority)
  return ({ [1] = severity.ERROR, [2] = severity.WARN })[tonumber(priority)] or severity.INFO
end

---PMD priority 1 must be changed, 2 and 3 should be, 4 and 5 are optional.
---@param priority integer|string|nil
---@return integer
function M.pmd(priority)
  local p = tonumber(priority) or 3

  if p <= 1 then
    return severity.ERROR
  end

  return p <= 3 and severity.WARN or severity.INFO
end

---Checkstyle's own severities. `ignore` findings are not reported.
---@param name string|nil
---@return integer|nil
function M.checkstyle(name)
  return ({ error = severity.ERROR, warning = severity.WARN, info = severity.INFO })[name or 'error']
end

---Error Prone's levels. A suggestion is the mildest.
---@param level string
---@return integer
function M.errorprone(level)
  return ({ error = severity.ERROR, warning = severity.WARN })[level:lower()] or severity.INFO
end

---The anchor SpotBugs' manual gives a pattern: its heading, `ABBREV: Short text (TYPE)`,
---with every run of other characters turned into one dash.
---@param abbrev string
---@param short string
---@param type string
---@return string
local function spotbugs_anchor(abbrev, short, type)
  local heading = ('%s: %s (%s)'):format(abbrev, short, type)

  return (heading:lower():gsub('[^%w]+', '-'):gsub('^%-+', ''):gsub('%-+$', ''))
end

---@param pattern { abbrev?: string, short?: string, type: string }
---@return string
function M.spotbugs_url(pattern)
  local page = 'https://spotbugs.readthedocs.io/en/stable/bugDescriptions.html'

  if not (pattern.abbrev and pattern.short) then
    return page
  end

  return page .. '#' .. spotbugs_anchor(pattern.abbrev, pattern.short, pattern.type)
end

---Checkstyle documents each check under the folder named after its package, and the
---checks that sit in the root package under `misc`.
---@param source string class name of the check, like `com.puppycrawl.tools.checkstyle.checks.coding.MagicNumberCheck`
---@return string rule, string|nil url
function M.checkstyle_rule(source)
  local category, name = source:match('%.checks%.(%l+)%.(%u[%w]*)$')

  if not name then
    name = source:match('%.checks%.(%u[%w]*)$')
    category = 'misc'
  end

  if not name then
    return source:match('([^.]+)$') or source, nil
  end

  local rule = name:gsub('Check$', '')

  return rule, ('https://checkstyle.org/checks/%s/%s.html'):format(category, rule:lower())
end

---@param name string Error Prone check name
---@return string
function M.errorprone_url(name)
  return 'https://errorprone.info/bugpattern/' .. name
end

return M
