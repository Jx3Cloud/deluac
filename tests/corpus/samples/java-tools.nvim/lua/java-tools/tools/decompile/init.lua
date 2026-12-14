---@mod java-tools.tools.decompile decompiled classes
---
---@brief [[
---Opens library classes as source. Go-to-definition into a jar shows its attached
---sources when Maven or Gradle downloaded them, and Fernflower's decompiled code
---otherwise. `.class` files opened from disk are decompiled too.
---
---The buffers are read-only and keep jdtls attached, so definitions, hover and
---references keep working inside them.
---
---Actions:
---  `:Java decompile bytecode`  javap -c -v of the class in this buffer
---@brief ]]

local jdtls = require('java-tools.core.jdtls')
local util = require('java-tools.core.util')

local M = {
  desc = 'Open library classes and .class files as source',
}

local TIMEOUT = 15000

---Finds a jdtls client for a buffer that is not a project file.
---@param buf integer
---@return vim.lsp.Client|nil
local function client_for(buf)
  local alt = vim.fn.bufnr('#')

  if alt ~= -1 and alt ~= buf then
    local c = vim.lsp.get_clients({ bufnr = alt, name = jdtls.NAME })[1]

    if c then
      return c
    end
  end

  local c = vim.lsp.get_clients({ name = jdtls.NAME })[1]

  if c then
    return c
  end

  vim.wait(TIMEOUT, function()
    return vim.lsp.get_clients({ name = jdtls.NAME })[1] ~= nil
  end, 100)

  return vim.lsp.get_clients({ name = jdtls.NAME })[1]
end

---Loads decompiled source into `buf`. The plugin calls it from BufReadCmd.
---@param buf integer
---@param name string a `jdt://` URI or a path to a .class file
function M.open(buf, name)
  local uri, command = name, nil

  if not vim.startswith(name, 'jdt://') then
    uri = vim.uri_from_fname(vim.fn.fnamemodify(name, ':p'))
    command = 'java.decompile'
  end

  vim.bo[buf].modifiable = true
  vim.bo[buf].swapfile = false
  vim.bo[buf].buftype = 'nofile'
  vim.bo[buf].bufhidden = 'hide'

  -- Resources inside jars (XML, properties, ...) keep their own filetype.
  local inner = uri:match('contents/[^/]+/[^/]+/([^?]+)') or ''
  local ft = 'java'

  if inner ~= '' and not inner:match('%.class$') then
    ft = vim.filetype.match { filename = inner } or 'text'
  end

  local client = client_for(buf)

  if not client then
    vim.api.nvim_buf_set_lines(buf, 0, -1, false, { '// jdtls is not running, so this class cannot be opened.' })
    vim.bo[buf].modifiable = false
    return
  end

  local content
  local function done(err, result)
    if err then
      content = '// ' .. (err.message or vim.inspect(err))
    else
      content = result or '// No content'
    end
  end

  if command then
    ---@diagnostic disable-next-line: param-type-mismatch
    client:request('workspace/executeCommand', { command = command, arguments = { uri } }, done)
  else
    ---@diagnostic disable-next-line: param-type-mismatch
    client:request('java/classFileContents', { uri = uri }, done)
  end

  -- BufReadCmd must fill the buffer before it returns, or jumps land on empty lines.
  vim.wait(TIMEOUT, function()
    return content ~= nil
  end, 20)

  local lines = vim.split((content or '// Timed out waiting for jdtls'):gsub('\r\n', '\n'), '\n', { plain = true })
  vim.api.nvim_buf_set_lines(buf, 0, -1, false, lines)
  vim.bo[buf].modifiable = false
  vim.bo[buf].modified = false
  vim.bo[buf].filetype = ft

  if ft == 'java' and not vim.lsp.buf_is_attached(buf, client.id) then
    vim.lsp.buf_attach_client(buf, client.id)
  end
end

---Whether text is a dotted Java class name. javap reads anything else, `-J-javaagent:x` included,
---as an option, and the name of a class from a jar is the jar's to choose.
---@param name string
---@return boolean
local function is_class(name)
  for part in (name .. '.'):gmatch('([^.]*)%.') do
    if not part:match('^[%a_$][%w_$]*$') then
      return false
    end
  end

  return true
end

---Fully qualified name of the class in a buffer.
---@param buf integer
---@return string|nil
function M.class_name(buf)
  local name = vim.api.nvim_buf_get_name(buf)
  local from_uri = name:match('jdt://contents/[^/]+/([^?]+)%.class')

  if from_uri then
    local qualified = from_uri:gsub('/', '.')

    return is_class(qualified) and qualified or nil
  end

  local text = util.buf_text(buf)
  local pkg = text:match('\npackage%s+([%w_.]+)%s*;') or text:match('^package%s+([%w_.]+)%s*;')
  local cls = vim.fn.fnamemodify(name, ':t:r')

  -- The name goes to javap as an argument, so it must be a class name and not an option.
  local qualified = pkg and (pkg .. '.' .. cls) or cls

  return is_class(qualified) and qualified or nil
end

M.actions = {
  bytecode = {
    desc = 'Show the bytecode of this class with javap',
    impl = function()
      local buf = vim.api.nvim_get_current_buf()
      local cls = M.class_name(buf)

      if not cls then
        util.warn('No class in this buffer')
        return
      end

      local c = jdtls.client(buf)

      if not c then
        util.warn('jdtls is not running')
        return
      end

      local uri = vim.uri_from_bufnr(buf)

      jdtls.execute('java.project.getClasspaths', { uri, vim.json.encode { scope = 'test' } }, function(err, res)
        if err or not res then
          util.error('Could not get the classpath: ' .. (err and err.message or 'no result'))
          return
        end

        local jdk = require('java-tools.core.runtimes').jdk()
        local javap = jdk and vim.fs.joinpath(jdk.path, 'bin', 'javap') or 'javap'

        require('java-tools.core.exec').run(
          { javap, '-c', '-v', '-p', '--class-path', table.concat(res.classpaths, util.sep), cls },
          nil,
          function(out, e)
            if not out then
              util.error('javap failed: ' .. tostring(e))
              return
            end

            util.scratch('java-tools://javap/' .. cls, util.lines(out), { filetype = 'jvm-bytecode' })
          end
        )
      end, buf)
    end,
  },
}

M.keys = {
  { 'xb', 'bytecode' },
}

return M
