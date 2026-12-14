---@mod java-tools.tools.lombok Lombok
---
---@brief [[
---jdtls runs with the Lombok agent (see `jdtls.lombok` in |java-tools.config|), so
---generated getters, builders and constructors show up in completion, navigation
---and refactoring.
---
---  `:Java lombok delombok`  show this file with Lombok expanded, in a split
---  `:Java lombok apply`     replace this file with its delomboked code (undo with u)
---@brief ]]

local M = {
  desc = 'Lombok support in jdtls, and delombok',
}

local function lombok_jar()
  local dir = require('java-tools.core.install').path('lombok')
  return dir and vim.fs.joinpath(dir, 'lombok.jar')
end

---Runs delombok on the buffer's file with the project classpath.
---@param buf integer
---@param cb fun(lines: string[])
local function delombok(buf, cb)
  local util = require('java-tools.core.util')
  local jar = lombok_jar()

  if not jar then
    util.warn('Lombok is not installed. :Java install lombok')
    return
  end

  local path = vim.api.nvim_buf_get_name(buf)

  if vim.bo[buf].modified then
    util.warn('Save the file first')
    return
  end

  local jdtls = require('java-tools.core.jdtls')
  local java = require('java-tools.core.runtimes').server_java() or 'java'

  local function run(cp)
    local cmd = { java, '-jar', jar, 'delombok', '-p', '--encoding=UTF-8' }

    if cp and #cp > 0 then
      table.insert(cmd, '--classpath=' .. table.concat(cp, util.sep))
    end

    table.insert(cmd, path)

    vim.system(cmd, { text = true }, function(res)
      vim.schedule(function()
        if res.code ~= 0 or (res.stdout or '') == '' then
          util.error('delombok failed: ' .. vim.trim(res.stderr or ''))
          return
        end

        cb(util.lines((res.stdout:gsub('\n$', ''))))
      end)
    end)
  end

  -- The classpath of a project that is not trusted can hold jars of its own, and delombok loads
  -- the handlers they bring.
  if not jdtls.client(buf) or not require('java-tools.core.trust').allows(vim.fs.dirname(path)) then
    run(nil)
    return
  end

  jdtls.execute(
    'java.project.getClasspaths',
    { vim.uri_from_bufnr(buf), vim.json.encode { scope = 'test' } },
    function(err, res)
      run(not err and res and res.classpaths or nil)
    end,
    buf
  )
end

M.actions = {
  delombok = {
    desc = 'Show this file delomboked',
    impl = function()
      local buf = vim.api.nvim_get_current_buf()

      delombok(buf, function(lines)
        require('java-tools.core.util').scratch(
          'java-tools://delombok/' .. vim.fn.fnamemodify(vim.api.nvim_buf_get_name(buf), ':t'),
          lines,
          { filetype = 'java', split = 'vertical botright new' }
        )
      end)
    end,
  },
  apply = {
    desc = 'Replace this file with its delomboked code',
    impl = function()
      local buf = vim.api.nvim_get_current_buf()

      delombok(buf, function(lines)
        vim.api.nvim_buf_set_lines(buf, 0, -1, false, lines)
        require('java-tools.core.util').notify('Delomboked. :w to keep it, u to undo.')
      end)
    end,
  },
}

M.keys = {
  { 'ld', 'delombok' },
  { 'lD', 'apply' },
}

function M.health()
  local h = vim.health
  local config = require('java-tools.config.internal')
  local jar = lombok_jar()

  if not config.jdtls.lombok then
    h.info('Lombok support is off (jdtls.lombok = false)')
  elseif jar then
    h.ok('jdtls loads the Lombok agent from ' .. jar)
  else
    h.warn('Lombok is not installed, so Lombok code shows errors', { ':Java install lombok' })
  end

  for _, c in ipairs(vim.lsp.get_clients { name = 'jdtls' }) do
    local pid = c.rpc and c.rpc.pid
    local cmdline = pid and require('java-tools.core.util').read_file('/proc/' .. pid .. '/cmdline')

    if cmdline then
      if cmdline:find('lombok.jar', 1, true) then
        h.ok('Running jdtls has the Lombok agent (' .. (c.root_dir or '?') .. ')')
      else
        h.warn('Running jdtls has no Lombok agent (' .. (c.root_dir or '?') .. ')', { ':Java restart' })
      end
    end
  end
end

return M
