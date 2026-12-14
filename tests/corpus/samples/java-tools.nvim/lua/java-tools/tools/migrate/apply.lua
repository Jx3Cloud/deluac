---@mod java-tools.tools.migrate.apply applying the accepted files
---
---@brief [[
---Hands the accepted blocks of a patch to `git apply`, one build directory at a time. A file
---with uncommitted changes is never overwritten without asking. Afterwards jdtls reimports
---the build and a summary says what changed and what to do next.
---
---Every function here must run inside |java-tools.async| `run`.
---@brief ]]

local async = require('java-tools.core.async')
local patch = require('java-tools.tools.migrate.patch')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

---Build files, by name: a change to one of them needs a reimport.
local BUILD_FILE = { 'pom.xml', 'build.gradle', 'build.gradle.kts', 'settings.gradle', 'settings.gradle.kts' }

---Runs git in `cwd` and waits, without blocking the editor.
---@param cwd string
---@param args string[]
---@param stdin? string
---@return { code: integer, stdout: string, stderr: string }
local function git(cwd, args, stdin)
  return async.await(function(cb)
    local opts = { cwd = cwd, text = true, stdin = stdin }
    local ok, proc = pcall(vim.system, vim.list_extend({ 'git' }, args), opts, function(res)
      vim.schedule(function()
        cb { code = res.code, stdout = res.stdout or '', stderr = res.stderr or '' }
      end)
    end)

    if ok then
      require('java-tools.core.children').track(proc)
    else
      cb { code = -1, stdout = '', stderr = tostring(proc) }
    end
  end)
end

---Files grouped by the directory their paths are relative to, in order.
---@param files java-tools.migrate.File[]
---@return { base: string, files: java-tools.migrate.File[] }[]
function M.group(files)
  local groups = {}
  local by_base = {}

  for _, f in ipairs(files) do
    if not by_base[f.base] then
      by_base[f.base] = { base = f.base, files = {} }
      table.insert(groups, by_base[f.base])
    end

    table.insert(by_base[f.base].files, f)
  end

  return groups
end

---Files of `files` that differ from the last commit. Empty outside a git checkout.
---@param base string
---@param files java-tools.migrate.File[]
---@return string[] paths
function M.uncommitted(base, files)
  local args = { 'diff', '--relative', '--name-only', 'HEAD', '--' }

  for _, f in ipairs(files) do
    table.insert(args, f.path)
    table.insert(args, f.old_path)
  end

  local res = git(base, args)

  if res.code ~= 0 then
    return {}
  end

  return patch.dirty(files, util.lines(res.stdout))
end

---Whether a path is a build file.
---@param path string
---@return boolean
function M.is_build_file(path)
  return vim.list_contains(BUILD_FILE, vim.fs.basename(path))
end

---Applies one directory's accepted files with `git apply`.
---@param base string
---@param files java-tools.migrate.File[]
---@param accepted table<string, boolean>
---@return string|nil err
local function apply_group(base, files, accepted)
  local prefix = git(base, { 'rev-parse', '--show-prefix' })
  local args = { 'apply' }

  -- Inside a git checkout the patch paths are read from its root, so name where `base` is.
  if prefix.code == 0 and vim.trim(prefix.stdout) ~= '' then
    table.insert(args, '--directory=' .. vim.trim(prefix.stdout))
  end

  table.insert(args, '-')

  local res = git(base, args, patch.apply_input(files, accepted))

  if res.code ~= 0 then
    return vim.trim(res.stderr)
  end
end

---Applies the accepted files, asking first about any with uncommitted changes.
---@param files java-tools.migrate.File[] every file of the patch
---@param accepted table<string, boolean> paths to apply
---@return java-tools.migrate.File[]|nil applied nil when nothing was applied
---@return string|nil err
function M.apply(files, accepted)
  local picked = vim.tbl_filter(function(f)
    return accepted[f.path]
  end, files)
  local groups = M.group(picked)
  local dirty = {}

  for _, g in ipairs(groups) do
    vim.list_extend(dirty, M.uncommitted(g.base, g.files))
  end

  if #dirty > 0 then
    local prompt = ('%d file%s with uncommitted changes would be overwritten: %s. Apply anyway?'):format(
      #dirty,
      #dirty == 1 and '' or 's',
      table.concat(dirty, ', ')
    )

    if not ui.confirm(prompt) then
      return nil, 'Cancelled. Commit or stash ' .. table.concat(dirty, ', ') .. ' first.'
    end
  end

  for _, g in ipairs(groups) do
    local err = apply_group(g.base, g.files, accepted)

    if err then
      return nil, 'git apply failed in ' .. g.base .. ': ' .. err
    end
  end

  return picked
end

---Tells jdtls to read the build again, and open buffers to read their files again.
---@param p java-tools.Project
---@return boolean notified false when jdtls is not running
function M.reimport(p)
  vim.cmd.checktime()
  require('java-tools.core.project').clear()

  local client = require('java-tools.core.jdtls').client(vim.api.nvim_get_current_buf())

  if not client then
    return false
  end

  local identifiers = {}
  local seen = {}

  for _, f in ipairs(p.build_files) do
    local dir = vim.fs.dirname(f)

    if not seen[dir] then
      seen[dir] = true
      table.insert(identifiers, { uri = vim.uri_from_fname(dir) })
    end
  end

  client:notify('java/projectConfigurationsUpdate', { identifiers = identifiers })

  return true
end

---The lines of the summary: what changed, the build files among it, and what to do next.
---@param recipe java-tools.migrate.Recipe
---@param applied java-tools.migrate.File[]
---@param reimported boolean
---@return string[]
function M.summary(recipe, applied, reimported)
  local lines = { recipe.title, '' }
  local added, removed = 0, 0
  local builds = {}

  for _, f in ipairs(applied) do
    added, removed = added + f.added, removed + f.removed

    if M.is_build_file(f.path) then
      table.insert(builds, f.path)
    end
  end

  table.insert(lines, ('%d file%s changed, +%d -%d'):format(#applied, #applied == 1 and '' or 's', added, removed))

  if #builds > 0 then
    table.insert(lines, ('Build files updated: %s'):format(table.concat(builds, ', ')))
  end

  table.insert(
    lines,
    reimported and 'jdtls is reimporting the build.' or 'jdtls is not running. It imports the build when it starts.'
  )
  vim.list_extend(lines, {
    '',
    'Next: run the tests, for example :Java test all, then review the changes with git diff.',
    'Some changes need a human, like Java code OpenRewrite could not rewrite. Look for compile errors in quickfix.',
  })

  return lines
end

return M
