---@mod java-tools.tools.maven.artifact guesses about a picked artifact
---
---@brief [[
---What the Maven and Gradle add flows both guess from an artifact id: which kind of
---dependency it is, and the scope or configuration to offer first.
---@brief ]]

local M = {}

---Kind of dependency an artifact id suggests.
---@param a string artifactId
---@return 'test'|'processor'|'runtime'|nil
function M.kind(a)
  if a:match('test') or a:match('junit') or a:match('mockito') then
    return 'test'
  end

  if a == 'lombok' or a:match('processor') then
    return 'processor'
  end

  if a == 'postgresql' or a == 'h2' or a:match('mysql') or a:match('mariadb') then
    return 'runtime'
  end
end

---The suggested choice first, then the others.
---@param default string
---@param all string[]
---@return string[]
function M.with_default(default, all)
  return vim.list_extend(
    { default },
    vim.tbl_filter(function(s)
      return s ~= default
    end, all)
  )
end

return M
