---@mod java-tools.tools.analysis.store findings kept until the next run
---
---@brief [[
---Keeps the findings of each tool per project and file, shows them as diagnostics in a
---namespace of their own so they never mix with the language server's, and lists them
---in the quickfix window.
---
---A run replaces what its tool found before, in the files it covered. Findings stay
---when a file is closed and show again when it is opened.
---@brief ]]

local M = {}

M.ns = vim.api.nvim_create_namespace('java-tools.analysis')

local TYPES = {
  [vim.diagnostic.severity.ERROR] = 'E',
  [vim.diagnostic.severity.WARN] = 'W',
  [vim.diagnostic.severity.INFO] = 'I',
}

-- Findings by project root, then tool, then file.
local results = {} ---@type table<string, table<string, table<string, java-tools.analysis.Finding[]>>>

---@param path string
---@param dir string
---@return boolean
local function within(path, dir)
  return path == dir or vim.startswith(path, dir .. '/')
end

---Findings of a file, from every tool and project.
---@param path string
---@return java-tools.analysis.Finding[]
function M.of(path)
  local out = {}

  for _, tools in pairs(results) do
    for _, files in pairs(tools) do
      vim.list_extend(out, files[path] or {})
    end
  end

  return out
end

---Findings that cover a row of a file.
---@param path string
---@param row integer 0-based
---@return java-tools.analysis.Finding[]
function M.at(path, row)
  return vim.tbl_filter(function(f)
    return row >= f.row and row <= (f.end_row or f.row)
  end, M.of(path))
end

---@param f java-tools.analysis.Finding
---@param lines string[]
---@return vim.Diagnostic
local function diagnostic(f, lines)
  local row = math.min(f.row, math.max(#lines - 1, 0))
  local col = math.min(f.col, #(lines[row + 1] or ''))
  local end_row = math.min(f.end_row or row, math.max(#lines - 1, 0))

  return {
    lnum = row,
    col = col,
    end_lnum = end_row,
    end_col = f.end_col and math.min(f.end_col, #(lines[end_row + 1] or '')) or nil,
    severity = f.severity,
    message = f.message,
    source = f.tool,
    code = f.code,
    user_data = { url = f.url, tool = f.tool },
  }
end

---Shows the findings of a buffer's file as diagnostics.
---@param buf integer
function M.show(buf)
  if not vim.api.nvim_buf_is_loaded(buf) then
    return
  end

  local found = M.of(vim.fs.normalize(vim.api.nvim_buf_get_name(buf)))
  local lines = vim.api.nvim_buf_get_lines(buf, 0, -1, false)

  vim.diagnostic.set(
    M.ns,
    buf,
    vim.tbl_map(function(f)
      return diagnostic(f, lines)
    end, found)
  )
end

---Shows the findings in every loaded buffer.
function M.refresh()
  for _, buf in ipairs(vim.api.nvim_list_bufs()) do
    M.show(buf)
  end
end

---Replaces what `tool` found in `root`. With `scope`, only the files below that folder
---are replaced.
---@param root string
---@param tool string
---@param findings java-tools.analysis.Finding[]
---@param scope? string
function M.replace(root, tool, findings, scope)
  local files = (results[root] and results[root][tool]) or {}

  for path in pairs(files) do
    if not scope or within(path, scope) then
      files[path] = nil
    end
  end

  for _, f in ipairs(findings) do
    f.path = vim.fs.normalize(f.path)
    files[f.path] = files[f.path] or {}
    table.insert(files[f.path], f)
  end

  results[root] = results[root] or {}
  results[root][tool] = files
  M.refresh()
end

---Forgets the findings of a project, or of every project.
---@param root? string
function M.clear(root)
  if root then
    results[root] = nil
  else
    results = {}
  end

  vim.diagnostic.reset(M.ns)
  M.refresh()
end

---Every finding of a project, by file and line.
---@param root string
---@return java-tools.analysis.Finding[]
function M.all(root)
  local out = {}

  for _, files in pairs(results[root] or {}) do
    for _, list in pairs(files) do
      vim.list_extend(out, list)
    end
  end

  table.sort(out, function(a, b)
    if a.path ~= b.path then
      return a.path < b.path
    end

    return a.row == b.row and a.tool < b.tool or a.row < b.row
  end)

  return out
end

---Lists the findings of a project in the quickfix window.
---@param root string
---@return integer count
function M.quickfix(root)
  local items = vim.tbl_map(function(f)
    return {
      filename = f.path,
      lnum = f.row + 1,
      col = f.col + 1,
      type = TYPES[f.severity],
      text = ('[%s %s] %s'):format(f.tool, f.code, f.message),
    }
  end, M.all(root))

  vim.fn.setqflist({}, ' ', { title = 'Java analysis', items = items })

  if #items > 0 then
    vim.cmd('botright copen')
  end

  return #items
end

return M
