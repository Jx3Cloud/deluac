---@mod java-tools.tools.ssr.run.replace previewing and applying replacements
---
---@brief [[
---Replacing shows a diff of every file first and applies only when you confirm.
---Loaded buffers are edited hunk by hunk, so `u` undoes the change. Other files are
---written to disk.
---@brief ]]

local engine = require('java-tools.tools.ssr.engine')
local state = require('java-tools.tools.ssr.run.state')
local util = require('java-tools.core.util')

local M = {}

---New text of each file with the replacements and the file hook applied.
---@return table<string, { old: string, new: string }>
local function new_texts()
  local last = assert(state.last)
  local job = last.job
  local edits = {}

  for _, r in ipairs(last.results) do
    if r.replacement and not r.excluded then
      edits[r.path] = edits[r.path] or {}
      table.insert(edits[r.path], {
        s = r.ctx.toks[r.match.s].s,
        e = r.ctx.toks[r.match.e].e,
        text = r.replacement,
      })
    end
  end

  local p = require('java-tools.core.project').get(job.root)
  local out = {}

  for path, list in pairs(edits) do
    local old = last.files[path].text
    local new = engine.apply(old, list)

    if job.post then
      local ok, res = pcall(job.post, new, { lombok = p.uses.lombok == true, path = path, root = job.root })

      if ok and type(res) == 'string' then
        new = res
      elseif not ok then
        util.warn('SSR file hook failed for ' .. path .. ': ' .. tostring(res))
      end
    end

    if new ~= old then
      out[path] = { old = old, new = new }
    end
  end

  return out
end

---Writes `text` into a loaded buffer hunk by hunk, as one undo step.
---@param buf integer
---@param old string
---@param new string
local function patch_buffer(buf, old, new)
  local hunks = vim.diff(old, new, { result_type = 'indices' }) --[[@as integer[][] ]]
  local new_lines = vim.split(new, '\n', { plain = true })

  for k = #hunks, 1, -1 do
    local a_start, a_count, b_start, b_count = unpack(hunks[k])
    local repl = vim.list_slice(new_lines, b_start, b_start + b_count - 1)
    local from = a_count == 0 and a_start or a_start - 1
    local to = a_count == 0 and a_start or a_start - 1 + a_count
    vim.api.nvim_buf_set_lines(buf, from, to, false, repl)
  end
end

---Applies the replacements of the last search.
---@return integer files changed
function M.apply()
  local changes = new_texts()
  local n = 0

  for path, c in pairs(changes) do
    local buf = vim.fn.bufnr(path)

    if buf ~= -1 and vim.api.nvim_buf_is_loaded(buf) then
      patch_buffer(buf, c.old, c.new)
    else
      util.write_file(path, c.new)
    end

    n = n + 1
  end

  -- Positions moved, so the old results no longer point anywhere useful.
  state.last.results = {}

  return n
end

---Shows the diff of every file the replace would change, and applies it on `a`.
function M.preview()
  local last = state.last

  if not last then
    util.notify('No structural search yet')
    return
  end

  local changes = new_texts()
  local paths = vim.tbl_keys(changes)
  table.sort(paths)

  if #paths == 0 then
    util.notify('Nothing to replace. Search-only templates show matches but have no replacement.')
    return
  end

  local lines = {
    '# Replace preview: ' .. last.job.name,
    '# a or <CR> applies to ' .. #paths .. ' files, q closes. Loaded buffers can be undone with u.',
    '',
  }

  for _, path in ipairs(paths) do
    local c = changes[path]
    local rel = require('java-tools.tools.ssr.run.results').relpath(last.job.root, path)
    table.insert(lines, 'diff --ssr a/' .. rel .. ' b/' .. rel)
    table.insert(lines, '--- a/' .. rel)
    table.insert(lines, '+++ b/' .. rel)

    local diff = vim.diff(c.old .. '\n', c.new .. '\n', { ctxlen = 2 }) --[[@as string]]

    for _, l in ipairs(vim.split(diff, '\n', { plain = true })) do
      if l ~= '' then
        table.insert(lines, l)
      end
    end
  end

  local buf = util.scratch('java-tools://ssr-preview', lines, { filetype = 'diff' })

  local function apply()
    local n = M.apply()
    pcall(vim.api.nvim_buf_delete, buf, { force = true })
    util.notify(('Replaced in %d files. :wa saves them.'):format(n))
  end

  vim.keymap.set('n', 'a', apply, { buffer = buf, nowait = true, desc = 'Apply the replacements' })
  vim.keymap.set('n', '<CR>', apply, { buffer = buf, nowait = true, desc = 'Apply the replacements' })
end

return M
