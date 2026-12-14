---@mod java-tools.tools.run.source running a Java file without a build
---
---@brief [[
---`:Java run` on a Java file that no Maven or Gradle build owns. It reads what the file needs
---(a compact source file, an instance main, `import module`, the files of its directory tree
---it uses), picks the JDK that can run that, and starts it through the same process
---machinery as every other app, in the directory of the file.
---
---The JDK is the one `java` gives you when it runs the file without a flag, else the lowest
---installed one that does, else the lowest that runs it as a preview with `--enable-preview`
---and `--source`. When none can, a message names the Java version the file needs and why.
---A run configuration's `jdk` wins when set. See `java-tools.tools.run.source.versions`.
---@brief ]]

local async = require('java-tools.core.async')
local command = require('java-tools.tools.run.source.command')
local configs = require('java-tools.tools.run.configs')
local features = require('java-tools.tools.run.source.features')
local runtimes = require('java-tools.core.runtimes')
local util = require('java-tools.core.util')
local versions = require('java-tools.tools.run.source.versions')

local M = {}

---The installed JDK that `java` starts: JAVA_HOME, else the java on PATH.
---@param jdks java-tools.Jdk[]
---@return java-tools.Jdk|nil
function M.default_jdk(jdks)
  local java = vim.env.JAVA_HOME and vim.fs.joinpath(vim.env.JAVA_HOME, 'bin', 'java') or vim.fn.exepath('java')
  local real = vim.uv.fs_realpath(java)

  for _, jdk in ipairs(jdks) do
    if real and vim.uv.fs_realpath(jdk.java) == real then
      return jdk
    end
  end
end

---Works out how to run the file of a configuration.
---@param cfg java-tools.run.Config
---@return java-tools.run.source.Plan|nil, string|nil err
function M.plan(cfg)
  local f, err = features.read(cfg.main)

  if not f then
    return nil, err
  end

  if not f.main then
    return nil,
      ('%s has no main method. Add `void main()` or `public static void main(String[] args)`.'):format(
        vim.fs.basename(f.file)
      )
  end

  local keys = versions.used(f)
  local jdks = runtimes.find()
  local jdk, preview

  if #jdks == 0 then
    return nil, 'No JDK found. Install one, or set JAVA_HOME.'
  end

  if cfg.jdk and cfg.jdk ~= '' then
    for _, j in ipairs(jdks) do
      if vim.uv.fs_realpath(cfg.jdk) == j.path then
        jdk = j
      end
    end

    if not jdk then
      return nil, 'No JDK found at ' .. cfg.jdk
    end

    local ok
    ok, preview = versions.fits(keys, jdk.major)

    if not ok then
      return nil, ('%s The JDK of this run configuration is Java %d.'):format(versions.explain(f, keys), jdk.major)
    end
  else
    jdk, preview = versions.choose(keys, jdks, M.default_jdk(jdks))

    if not jdk then
      local newest = jdks[1] and ('The newest JDK found is Java %d.'):format(jdks[1].major) or 'No JDK was found.'

      return nil, versions.explain(f, keys) .. ' ' .. newest
    end
  end

  return { features = f, keys = keys, jdk = jdk, preview = preview, launch = versions.launches(f, jdk.major) }
end

---Compiles what a plan needs compiled. Must run inside async.run. Says why and returns
---false when it fails.
---@param built java-tools.run.source.Command
---@param plan java-tools.run.source.Plan
---@param cfg java-tools.run.Config
---@return boolean
local function compile(built, plan, cfg)
  if not built.compile then
    return true
  end

  if vim.fn.executable(built.compile[1]) ~= 1 then
    util.error(('The JDK %s has no javac'):format(plan.jdk.path))
    return false
  end

  vim.fn.delete(built.out, 'rf')
  vim.fn.mkdir(built.out, 'p')

  local res = async.await(function(cb)
    vim.system(built.compile, { text = true, cwd = plan.features.dir }, cb)
  end)

  if res.code ~= 0 then
    util.error(('Compiling %s failed:\n%s'):format(vim.fs.basename(cfg.main), vim.trim(res.stderr or '')))
    return false
  end

  return true
end

---The command and working directory that run a source file. Compiles first when the JDK
---has no source launcher for it. Must run inside async.run. Says why and returns nil when
---the file cannot run.
---@param cfg java-tools.run.Config
---@return string[]|nil cmd, string|nil cwd
function M.command(cfg)
  local plan, err = M.plan(cfg)

  if not plan then
    util.warn(err or 'Cannot run ' .. tostring(cfg.main))
    return nil
  end

  local built = command.build(plan, cfg)

  if not compile(built, plan, cfg) then
    return nil
  end

  return built.run, cfg.cwd or plan.features.dir
end

---The nvim-dap launch of a source file: compiled with `-g` into the cache, started by the
---java-debug adapter on that folder. Must run inside async.run. Says why and returns nil
---when the file cannot run.
---@param cfg java-tools.run.Config
---@return table|nil
function M.debug_config(cfg)
  local plan, err = M.plan(cfg)

  if not plan then
    util.warn(err or 'Cannot debug ' .. tostring(cfg.main))
    return nil
  end

  local built = command.build(plan, cfg, true)

  if not compile(built, plan, cfg) then
    return nil
  end

  return {
    type = 'java',
    request = 'launch',
    name = cfg.name,
    mainClass = built.class,
    projectName = '',
    classPaths = { built.out },
    modulePaths = {},
    vmArgs = table.concat(built.vm, ' '),
    args = table.concat(built.args, ' '),
    env = cfg.env,
    cwd = cfg.cwd or plan.features.dir,
    javaExec = plan.jdk.java,
  }
end

---The run configuration of a Java file, saved on first use so `last` and `restart` find it
---again.
---@param root string
---@param file string
---@return java-tools.run.Config
function M.for_file(root, file)
  local name = vim.fn.fnamemodify(file, ':t:r')
  local taken = configs.get(root, name)

  if taken and taken.type == 'source' and taken.main == file then
    return taken
  end

  if taken then
    name = vim.fs.basename(vim.fs.dirname(file)) .. '/' .. name
    taken = configs.get(root, name)

    if taken and taken.main == file then
      return taken
    end
  end

  ---@type java-tools.run.Config
  local cfg = { name = name, type = 'source', main = file }
  configs.put(root, cfg)

  return cfg
end

---The run configuration of the current buffer when it is a Java file outside any build.
---Nil for anything else.
---@param root string
---@return java-tools.run.Config|nil
function M.current(root)
  local file = vim.api.nvim_buf_get_name(0)

  if not file:match('%.java$') or require('java-tools.core.project').get(root).build ~= 'none' then
    return nil
  end

  return M.for_file(root, file)
end

return M
