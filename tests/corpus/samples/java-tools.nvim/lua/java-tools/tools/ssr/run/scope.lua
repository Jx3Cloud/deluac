---@mod java-tools.tools.ssr.run.scope files of a scope

local util = require('java-tools.core.util')

local M = {}

---Java files of a scope.
---@param job java-tools.ssr.Job
---@return string[]
function M.files(job)
  local project = require('java-tools.core.project')
  local origin = job.origin
  local dirs = {}

  if job.scope == 'file' then
    return origin:match('%.java$') and { origin } or {}
  elseif job.scope == 'package' then
    local dir = vim.fs.dirname(origin)
    local out = {}

    for name, kind in vim.fs.dir(dir) do
      if kind == 'file' and name:match('%.java$') then
        out[#out + 1] = vim.fs.joinpath(dir, name)
      end
    end

    table.sort(out)

    return out
  elseif job.scope == 'module' then
    local module = vim.fs.root(origin, { 'pom.xml', 'build.gradle', 'build.gradle.kts' }) or job.root

    for _, rel in ipairs { 'src/main/java', 'src/test/java' } do
      local d = vim.fs.joinpath(module, rel)

      if util.is_dir(d) then
        dirs[#dirs + 1] = { dir = d, kind = rel:match('src/(%a+)') }
      end
    end
  else
    for _, d in ipairs(project.source_dirs(job.root, 'main')) do
      dirs[#dirs + 1] = { dir = d, kind = 'main' }
    end

    for _, d in ipairs(project.source_dirs(job.root, 'test')) do
      dirs[#dirs + 1] = { dir = d, kind = 'test' }
    end
  end

  local out = {}

  for _, d in ipairs(dirs) do
    if not job.sources or job.sources == 'all' or job.sources == d.kind then
      vim.list_extend(out, util.find_files(d.dir, '%.java$'))
    end
  end

  return out
end

return M
