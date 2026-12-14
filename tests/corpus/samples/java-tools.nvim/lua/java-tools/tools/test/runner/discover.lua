---@mod java-tools.tools.test.runner.discover finding tests
---
---@brief [[
---Asks jdtls which tests a file holds, picks the ones a scope means (the test under
---the cursor, its class, the file, the package or everything) and gets their launch
---arguments.
---@brief ]]

local async = require('java-tools.core.async')
local util = require('java-tools.core.util')

local M = {}

local TestLevel = { Project = 3, Package = 4, Class = 5, Method = 6 }

---Test items of a file.
---@param client vim.lsp.Client
---@param uri string
---@param buf integer
---@return table[]|nil
function M.find_items(client, uri, buf)
  local err, items = async.command(client, 'vscode.java.test.findTestTypesAndMethods', { uri }, buf)

  if err then
    util.error('Could not find tests: ' .. (err.message or vim.inspect(err)))
    return nil
  end

  require('java-tools.tools.test.results').remember(items or {})

  return items or {}
end

---@param range lsp.Range
---@param row integer
function M.contains(range, row)
  return range and range.start.line <= row and range['end'].line >= row
end

---Flattens items into a list of methods and classes.
---@param items table[]
---@return table[] classes, table[] methods
function M.flatten(items)
  local classes, methods = {}, {}

  local function walk(list)
    for _, item in ipairs(list or {}) do
      if item.testLevel == TestLevel.Class then
        table.insert(classes, item)
      elseif item.testLevel == TestLevel.Method then
        table.insert(methods, item)
      end

      walk(item.children)
    end
  end

  walk(items)

  return classes, methods
end

---Picks the items a scope runs.
---@param items table[]
---@param scope string
---@param row integer
---@return table[] picked, integer level
function M.pick(items, scope, row)
  local classes, methods = M.flatten(items)

  if scope == 'nearest' then
    local best

    for _, m in ipairs(methods) do
      if M.contains(m.range, row) then
        best = m
      end
    end

    -- Cursor above a test method, on its annotations or javadoc.
    if not best then
      for _, m in ipairs(methods) do
        if m.range and m.range.start.line >= row and m.range.start.line - row <= 3 then
          best = m
          break
        end
      end
    end

    if best then
      return { best }, TestLevel.Method
    end

    scope = 'class'
  end

  if scope == 'class' then
    local best

    for _, c in ipairs(classes) do
      if M.contains(c.range, row) then
        best = c
      end
    end

    if best or classes[1] then
      return { best or classes[1] }, TestLevel.Class
    end
  end

  return classes, TestLevel.Class
end

---Launch arguments for items at a level, with the full test classpath.
---@param client vim.lsp.Client
---@param items table[]
---@param level integer
---@param buf integer
---@return table|nil args
function M.launch_args(client, items, level, buf)
  local names = {}

  for _, item in ipairs(items) do
    table.insert(names, level == TestLevel.Method and item.jdtHandler or item.fullName)
  end

  local first = items[1] or {}
  local req = {
    projectName = first.projectName,
    testLevel = level,
    testKind = first.testKind,
    testNames = names,
  }

  if level == TestLevel.Class and #items > 1 then
    req.testHandles = vim.tbl_map(function(i)
      return i.jdtHandler
    end, items)
  end

  local err, res = async.command(client, 'vscode.java.test.junit.argument', { vim.json.encode(req) }, buf)

  if err or not res then
    util.error('Could not resolve the test launch: ' .. (err and err.message or 'no answer'))
    return nil
  end

  if res.errorMessage then
    util.error(res.errorMessage)
    return nil
  end

  local args = res.body or res
  local uri = first.uri or vim.uri_from_bufnr(buf)
  local cerr, cp = async.command(client, 'java.project.getClasspaths', { uri, vim.json.encode { scope = 'test' } }, buf)

  if not cerr and cp then
    local seen = {}
    local merged = {}

    for _, list in ipairs { args.classpath or {}, cp.classpaths or {} } do
      for _, p in ipairs(list) do
        if not seen[p] then
          seen[p] = true
          table.insert(merged, p)
        end
      end
    end

    local ext = require('java-tools.core.install').path('java_test')
    args.classpath =
      require('java-tools.tools.test.runner.junit').align(merged, ext and vim.fs.joinpath(ext, 'extension', 'server'))
  end

  args.testKind = first.testKind

  return args
end

return M
