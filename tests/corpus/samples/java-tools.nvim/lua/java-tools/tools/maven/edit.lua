---@mod java-tools.tools.maven.edit build file edits
---
---@brief [[
---Applies line edits to a build file: to its buffer when it is loaded, so `u`
---undoes them, or to the file on disk otherwise. Then saves and asks jdtls to
---reimport the project, which downloads new dependencies and recompiles in the
---background. Maven and Gradle share it.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---Current lines of a file, from its buffer when loaded.
---@param path string
---@return string[]
function M.lines(path)
  local buf = vim.fn.bufnr(path)

  if buf ~= -1 and vim.api.nvim_buf_is_loaded(buf) then
    return vim.api.nvim_buf_get_lines(buf, 0, -1, false)
  end

  local text = util.read_file(path)

  if not text then
    return {}
  end

  local lines = vim.split(text, '\n', { plain = true })

  -- A final newline is not an extra empty line, as in a buffer.
  if lines[#lines] == '' then
    table.remove(lines)
  end

  return lines
end

---@param path string
---@return string
function M.text(path)
  return table.concat(M.lines(path), '\n')
end

---Applies edits, last row first so earlier rows stay valid, and saves.
---@param path string
---@param edits java-tools.pom.Edit[]
---@param opts? { save?: boolean, reload?: boolean }
---@return boolean ok
function M.apply(path, edits, opts)
  opts = opts or {}
  table.sort(edits, function(a, b)
    return a.row > b.row
  end)

  local buf = vim.fn.bufnr(path)

  if buf ~= -1 and vim.api.nvim_buf_is_loaded(buf) then
    -- One undo step for the whole change.
    for i, e in ipairs(edits) do
      if i > 1 then
        pcall(vim.api.nvim_buf_call, buf, function()
          vim.cmd('undojoin')
        end)
      end

      vim.api.nvim_buf_set_lines(buf, e.row, e.row + e.del, false, e.lines)
    end

    if opts.save ~= false then
      vim.api.nvim_buf_call(buf, function()
        vim.cmd('silent keepalt update')
      end)
    end
  else
    local lines = M.lines(path)
    local pom = require('java-tools.tools.maven.pom')

    for _, e in ipairs(edits) do
      lines = pom.apply(lines, e)
    end

    if not util.write_file(path, table.concat(lines, '\n') .. '\n') then
      util.error('Could not write ' .. path)
      return false
    end
  end

  if opts.reload ~= false then
    M.reload(path)
  end

  return true
end

---Asks jdtls to reimport the build of `path`. It recompiles in the background.
---@param path string a pom.xml or build.gradle
function M.reload(path)
  local jdtls = require('java-tools.core.jdtls')
  local root = jdtls.root(path)
  local client

  for _, c in ipairs(vim.lsp.get_clients { name = jdtls.NAME }) do
    if c.root_dir == root then
      client = c
    end
  end

  require('java-tools.core.project').clear()

  if not client then
    return
  end

  local uri = vim.uri_from_fname(path)

  -- The file watcher may not see writes made outside a buffer.
  client:notify('workspace/didChangeWatchedFiles', { changes = { { uri = uri, type = 2 } } })

  -- A notification, as vscode-java sends it. jdtls answers a request with an error.
  client:notify('java/projectConfigurationUpdate', { uri = uri })
end

---Reimports every module of every project jdtls has.
---@param buf? integer
function M.reload_all(buf)
  local jdtls = require('java-tools.core.jdtls')

  jdtls.execute('java.project.getAll', {}, function(err, projects)
    if err or not projects then
      util.warn('jdtls is not ready')
      return
    end

    local client = jdtls.client(buf)

    if not client then
      return
    end

    client:notify('java/projectConfigurationsUpdate', {
      identifiers = vim.tbl_map(function(p)
        return { uri = p }
      end, projects),
    })
    util.notify(('Reloading %d project%s'):format(#projects, #projects == 1 and '' or 's'))
  end, buf)
end

return M
