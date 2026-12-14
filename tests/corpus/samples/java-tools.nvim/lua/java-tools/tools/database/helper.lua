---@mod java-tools.tools.database.helper how a helper process starts
---
---@brief [[
---Compiles the Java sources of a helper once into stdpath('cache') and works out the
---command that runs it. The JDBC helper is one, the Hibernate helper of the JPQL console
---another: both speak the same line protocol of |java-tools.tools.database.jdbc|.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

local SOURCE = vim.fs.joinpath(vim.fs.dirname(debug.getinfo(1, 'S').source:sub(2)), 'JavaToolsDb.java')

---What a helper process runs: its sources, main class and JVM flags. The default is the
---JDBC helper. Another helper that shares this protocol, like the Hibernate one of the
---JPQL console, passes its own.
---@class java-tools.db.HelperSpec
---@field suffix string Added to the project root to key the process.
---@field sources string[] Java files compiled together, the ones the main class needs included.
---@field main string
---@field flags? string[] JVM flags besides the common ones.
---@field compile_classpath? boolean The sources need the process classpath to compile.

---@type java-tools.db.HelperSpec
M.DEFAULT = { suffix = '', sources = { SOURCE }, main = 'JavaToolsDb' }

---@param spec java-tools.db.HelperSpec
---@return string[]
local function jvm_flags(spec)
  local flags = { '-XX:+UseSerialGC', '-Xss512k', '-XX:TieredStopAtLevel=1' }

  return vim.list_extend(flags, spec.flags or {})
end

---@param spec java-tools.db.HelperSpec
---@param jars string[]
---@param cb fun(cmd: string[]|nil, err: string|nil, classes: string|nil) the java command before the classpath
function M.command(spec, jars, cb)
  local runtimes = require('java-tools.core.runtimes')
  local java = runtimes.server_java()

  if not java then
    return cb(nil, 'No JDK 21 or newer found to run the database helper')
  end

  local texts = {}

  for _, file in ipairs(spec.sources) do
    texts[#texts + 1] = util.read_file(file)

    if not texts[#texts] then
      return cb(nil, vim.fs.basename(file) .. ' is missing from the plugin')
    end
  end

  local stamp = table.concat(texts, '\0') .. (spec.compile_classpath and table.concat(jars, '\0') or '')
  local out = vim.fs.joinpath(
    vim.fn.stdpath('cache') --[[@as string]],
    'java-tools',
    'db',
    'helper-' .. vim.fn.sha256(stamp):sub(1, 12)
  )
  local run = vim.list_extend({ java }, jvm_flags(spec))
  vim.list_extend(run, { '-cp' })

  if util.exists(vim.fs.joinpath(out, spec.main .. '.class')) then
    return cb(run, nil, out)
  end

  local javac = vim.fs.joinpath(vim.fs.dirname(java), util.is_win and 'javac.exe' or 'javac')

  if vim.fn.executable(javac) ~= 1 then
    if spec ~= M.DEFAULT then
      return cb(nil, 'This helper needs a JDK with javac, found only ' .. java)
    end

    -- A JRE has no javac. Java's source launcher still runs the file directly.
    return cb({ java, '-XX:+UseSerialGC', SOURCE, '--classpath-from-env' }, nil, nil)
  end

  vim.fn.mkdir(out, 'p')

  local compile = { javac, '-nowarn', '-proc:none', '-d', out }

  if spec.compile_classpath then
    vim.list_extend(compile, { '-cp', table.concat(jars, util.sep) })
  end

  vim.list_extend(compile, spec.sources)
  vim.system(compile, { text = true }, function(res)
    vim.schedule(function()
      if res.code ~= 0 then
        cb(nil, 'Could not compile the helper: ' .. (res.stderr or ''))
      else
        cb(run, nil, out)
      end
    end)
  end)
end

return M
