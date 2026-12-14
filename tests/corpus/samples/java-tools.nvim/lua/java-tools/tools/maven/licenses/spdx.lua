---@mod java-tools.tools.maven.licenses.spdx license names as SPDX ids
---
---@brief [[
---POMs name their license in free text: `The Apache Software License, Version 2.0`,
---`Apache 2`, a URL. This maps the common ones to an SPDX id, so the report groups them
---and the deny list can name them by id. A name it does not know stays as written.
---@brief ]]

local M = {}

-- Ordered: the first rule that matches wins, so the specific ones come before the general.
-- Patterns match the lowercased name and URL.
local RULES = {
  { 'AGPL-3.0', { 'affero', 'agpl' } },
  { 'LGPL-2.1', { 'lgpl.-2%.1', 'lesser general public license.-2%.1' } },
  { 'LGPL-3.0', { 'lgpl.-3', 'lesser general public license.-3' } },
  { 'LGPL-2.0', { 'library general public license' } },
  { 'LGPL-2.1', { 'lgpl', 'lesser general public' } },
  { 'GPL-2.0-with-classpath-exception', { 'gpl.-classpath', 'classpath exception' } },
  { 'GPL-3.0', { 'general public license.-3', 'gpl.-3', 'gplv3' } },
  { 'GPL-2.0', { 'general public license.-2', 'gpl.-2', 'gplv2' } },
  { 'Apache-2.0', { 'apache.-2', 'asl 2' } },
  { 'MIT', { '%f[%w]mit%f[%W]' } },
  { 'BSD-2-Clause', { 'bsd.-2', '2%-clause', 'simplified bsd' } },
  { 'BSD-3-Clause', { 'bsd.-3', '3%-clause', 'new bsd', 'eclipse distribution license' } },
  { 'EPL-2.0', { 'eclipse public license.-2', 'epl.-2' } },
  { 'EPL-1.0', { 'eclipse public license.-1', 'epl.-1' } },
  { 'MPL-2.0', { 'mozilla public license.-2', 'mpl.-2' } },
  { 'MPL-1.1', { 'mozilla public license.-1%.1', 'mpl.-1%.1' } },
  { 'CDDL-1.1', { 'cddl.-1%.1', 'distribution license.-1%.1' } },
  { 'CDDL-1.0', { 'cddl', 'common development and distribution' } },
  { 'CC0-1.0', { 'cc0', 'creative commons zero' } },
  { 'Unlicense', { 'unlicense' } },
  { 'ISC', { '%f[%w]isc%f[%W]' } },
}

---The SPDX id of a license, or nil when it is not one this knows.
---@param name string|nil as the POM writes it
---@param url? string
---@return string|nil
function M.id(name, url)
  local text = ((name or '') .. ' ' .. (url or '')):lower()

  for _, rule in ipairs(RULES) do
    if rule[1]:lower() == vim.trim((name or ''):lower()) then
      return rule[1]
    end
  end

  for _, rule in ipairs(RULES) do
    for _, pattern in ipairs(rule[2]) do
      if text:find(pattern) then
        return rule[1]
      end
    end
  end
end

---@param id string
---@return string
local function base(id)
  return (id:lower():gsub('%-only$', ''):gsub('%-or%-later$', ''):gsub('%+$', ''))
end

---Whether two license ids or names are the same license, ignoring case and the
---`-only` and `-or-later` suffixes: `GPL-3.0` matches `GPL-3.0-or-later`.
---@param x string
---@param y string
---@return boolean
function M.same(x, y)
  return base(vim.trim(x)) == base(vim.trim(y))
end

return M
