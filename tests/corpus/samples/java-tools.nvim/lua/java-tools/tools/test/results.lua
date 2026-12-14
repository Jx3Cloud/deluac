---@mod java-tools.tools.test.results test marks in buffers
---
---@brief [[
---Signs and virtual text on test methods, diagnostics for failures, and the
---quickfix list of failures with their stack frames.
---@brief ]]

local M = {}

M.ns = vim.api.nvim_create_namespace('java-tools.test')
M.diag_ns = vim.api.nvim_create_namespace('java-tools.test.diagnostics')

---Where each test lives, by `class#method` and by `class`.
---@type table<string, { uri: string, range: lsp.Range }>
M.locations = {}

---Last state of each test, by `class#method`.
---@type table<string, java-tools.test.Result>
M.state = {}

local ICONS = {
  passed = { '✓', 'DiagnosticOk' },
  failed = { '✗', 'DiagnosticError' },
  skipped = { '○', 'DiagnosticWarn' },
  running = { '…', 'DiagnosticInfo' },
}

---`name(params)` to `name`.
---@param method string
---@return string
function M.method_key(method)
  return (method:gsub('%(.*$', ''):gsub('%[%d+%]$', ''))
end

---@param class string
---@param method? string
---@return string
function M.key(class, method)
  return method and (class .. '#' .. M.method_key(method)) or class
end

---Remembers where the tests of a file are, from findTestTypesAndMethods items.
---@param items table[]
function M.remember(items)
  local function walk(list)
    for _, item in ipairs(list or {}) do
      if item.uri and item.range then
        local class, method = item.fullName:match('^(.-)#(.*)$')

        if class then
          M.locations[M.key(class, method)] = { uri = item.uri, range = item.range }
        else
          M.locations[item.fullName] = { uri = item.uri, range = item.range }
        end
      end

      walk(item.children)
    end
  end

  walk(items)
end

---@param uri string
---@return integer|nil
local function loaded_buf(uri)
  local ok, buf = pcall(vim.uri_to_bufnr, uri)

  if ok and vim.api.nvim_buf_is_loaded(buf) then
    return buf
  end
end

---Shows the mark of one result.
---@param r java-tools.test.Result
function M.mark(r)
  if not r.method then
    return
  end

  local key = M.key(r.class, r.method)
  M.state[key] = r
  local loc = M.locations[key]

  if not loc then
    return
  end

  local buf = loaded_buf(loc.uri)

  if not buf then
    return
  end

  local row = loc.range.start.line
  local id = vim.fn.sha256(key):sub(1, 6)
  id = tonumber(id, 16) % 2000000000 + 1

  local icon = ICONS[r.status] or ICONS.running
  local virt = { { ' ' .. icon[1], icon[2] } }

  if r.duration and r.status ~= 'running' then
    table.insert(virt, { (' %dms'):format(math.floor(r.duration)), require('java-tools.core.decor').HL })
  end

  if r.status == 'failed' and r.message then
    table.insert(virt, { '  ' .. r.message:gsub('\n.*', ''):sub(1, 120), 'DiagnosticVirtualTextError' })
  end

  if row < vim.api.nvim_buf_line_count(buf) then
    pcall(vim.api.nvim_buf_set_extmark, buf, M.ns, row, 0, {
      id = id,
      sign_text = icon[1],
      sign_hl_group = icon[2],
      virt_text = virt,
      virt_text_pos = 'eol',
      priority = 20,
    })
  end
end

---Clears the marks of every test that is about to run, in the given buffers.
---@param keys string[]
function M.reset(keys)
  for _, key in ipairs(keys) do
    M.state[key] = nil
  end
end

---The file of a class in the project's source folders of `kinds`.
---@param class string
---@param root string
---@param kinds string[]
---@return string|nil
function M.in_sources(class, root, kinds)
  local rel = class:gsub('%$.*$', ''):gsub('%.', '/') .. '.java'

  for _, kind in ipairs(kinds) do
    for _, dir in ipairs(require('java-tools.core.project').source_dirs(root, kind)) do
      local p = vim.fs.joinpath(dir, rel)

      if vim.uv.fs_stat(p) then
        return p
      end
    end
  end
end

---Finds the project file of a class, from known test locations or the source folders.
---@param class string
---@param root string
---@return string|nil
function M.file_of(class, root)
  local loc = M.locations[class:gsub('%$.*$', '')]

  if loc then
    return vim.uri_to_fname(loc.uri)
  end

  return M.in_sources(class, root, { 'test', 'main' })
end

---Publishes failure diagnostics and fills the quickfix list.
---@param results java-tools.test.Result[]
---@param root string
---@param open_qf? boolean
function M.publish(results, root, open_qf)
  local protocol = require('java-tools.tools.test.protocol')
  local by_buf = {}
  local qf = {}

  for _, r in ipairs(results) do
    if r.status == 'failed' then
      local file = M.file_of(r.class, root)
      local frame = protocol.frame_in(r.trace, r.class)
      local lnum

      if frame then
        lnum = frame.line - 1
      else
        local loc = M.locations[M.key(r.class, r.method)]
        lnum = loc and loc.range.start.line or 0
      end

      local msg = r.message or 'Test failed'

      if r.expected and r.actual then
        msg = msg .. ('\nexpected: %s\nactual:   %s'):format(r.expected, r.actual)
      end

      if file then
        local buf = vim.fn.bufadd(file)
        by_buf[buf] = by_buf[buf] or {}
        table.insert(by_buf[buf], {
          lnum = lnum,
          col = 0,
          severity = vim.diagnostic.severity.ERROR,
          source = 'test',
          message = r.method .. ': ' .. msg,
        })
        table.insert(
          qf,
          { filename = file, lnum = lnum + 1, col = 1, type = 'E', text = r.method .. ': ' .. msg:gsub('\n', ' ') }
        )
      end

      for _, f in ipairs(protocol.frames(r.trace)) do
        local ffile = M.file_of(f.class, root)

        if ffile and not (ffile == file and f.line - 1 == lnum) then
          table.insert(qf, { filename = ffile, lnum = f.line, col = 1, type = 'I', text = '  ' .. f.text })
        end
      end
    end
  end

  vim.diagnostic.reset(M.diag_ns)

  for buf, diags in pairs(by_buf) do
    vim.diagnostic.set(M.diag_ns, buf, diags)
  end

  vim.fn.setqflist({}, 'r', { title = 'Test failures', items = qf })

  if open_qf and #qf > 0 then
    vim.cmd('botright copen')
    vim.cmd('wincmd p')
  end
end

---Redraws the marks of every remembered test in `buf`, after the buffer was reloaded.
---@param buf integer
function M.redraw(buf)
  local uri = vim.uri_from_bufnr(buf)

  for key, loc in pairs(M.locations) do
    if loc.uri == uri and M.state[key] then
      M.mark(M.state[key])
    end
  end
end

function M.clear()
  for _, buf in ipairs(vim.api.nvim_list_bufs()) do
    if vim.api.nvim_buf_is_loaded(buf) then
      vim.api.nvim_buf_clear_namespace(buf, M.ns, 0, -1)
    end
  end

  vim.diagnostic.reset(M.diag_ns)
  M.state = {}
end

return M
