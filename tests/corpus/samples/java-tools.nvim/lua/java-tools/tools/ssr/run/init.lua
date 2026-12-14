---@mod java-tools.tools.ssr.run searching files and replacing
---
---@brief [[
---Runs a set of rules over the files of a scope, checks type constraints with jdtls,
---then shows the results in a panel and the quickfix list. See the modules in this
---folder for each step.
---@brief ]]

local results = require('java-tools.tools.ssr.run.results')
local state = require('java-tools.tools.ssr.run.state')
local util = require('java-tools.core.util')

local M = {}

M.files = require('java-tools.tools.ssr.run.scope').files
M.panel = results.panel
M.to_quickfix = results.to_quickfix

function M.preview()
  require('java-tools.tools.ssr.run.replace').preview()
end

---@return integer files changed
function M.apply()
  return require('java-tools.tools.ssr.run.replace').apply()
end

function M.type_from_hover(hover)
  return require('java-tools.tools.ssr.run.types').type_from_hover(hover)
end

---The last search, or nil.
---@return java-tools.ssr.Last|nil
function M.last()
  return state.last
end

---@param job java-tools.ssr.Job
function M.start(job)
  local files = M.files(job)

  if #files == 0 then
    util.notify('No Java files in scope ' .. job.scope)
    return
  end

  local t0 = vim.uv.hrtime()
  local progress = require('java-tools.core.progress')
  local token = progress.begin(('Structural search in %d files'):format(#files))

  require('java-tools.tools.ssr.run.scan').scan(job, files, function(found, ctxs)
    require('java-tools.tools.ssr.run.types').check(job, found, function(kept)
      local ms = (vim.uv.hrtime() - t0) / 1e6
      local files_hit = {}

      for _, r in ipairs(kept) do
        files_hit[r.path] = true
      end

      state.last =
        { job = job, results = kept, files = ctxs, ms = ms, count = vim.tbl_count(files_hit), scanned = #files }
      progress.finish(token, ('%d matches in %d of %d files, %.0f ms'):format(#kept, state.last.count, #files, ms))
      vim.api.nvim_exec_autocmds('User', { pattern = 'JavaToolsSSR', modeline = false })

      M.to_quickfix()

      if #kept == 0 then
        util.notify(('No matches in %d files (%.0f ms)'):format(#files, ms))
        return
      end

      M.panel()

      if job.replace_now then
        M.preview()
      end
    end)
  end)
end

return M
