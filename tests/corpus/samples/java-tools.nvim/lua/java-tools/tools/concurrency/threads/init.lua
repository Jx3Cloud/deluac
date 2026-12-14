---@mod java-tools.tools.concurrency.threads live thread dumps
---
---@brief [[
---Dumps the threads of a running JVM with `jcmd <pid> Thread.dump_to_file -format=json`,
---which, unlike `jstack`, includes virtual threads and the containers and structured
---concurrency scopes they belong to, and shows them grouped, with stacks that fold.
---
---The JVM is the app of the run tool when one is running, else a pick among the JVMs
---`jcmd -l` lists. `jcmd` comes from the project's JDK.
---@brief ]]

local jvms = require('java-tools.core.jvms')
local util = require('java-tools.core.util')

local M = {}

---Dumps the threads of `pid` and calls back with the decoded `threadDump`.
---@param root string
---@param pid integer
---@param cb fun(dump: table|nil, err: string|nil)
function M.dump(root, pid, cb)
  local file = vim.fn.tempname() .. '.json'

  require('java-tools.core.children').system(
    { jvms.jcmd(root), tostring(pid), 'Thread.dump_to_file', '-format=json', file },
    { text = true },
    function(res)
      vim.schedule(function()
        local text = res.code == 0 and util.read_file(file)
        os.remove(file)

        if not text then
          return cb(nil, (res.stderr ~= '' and res.stderr or res.stdout or 'jcmd failed'):sub(1, 400))
        end

        local ok, decoded = pcall(vim.json.decode, text, { luanil = { object = true, array = true } })

        if not ok or type(decoded) ~= 'table' or not decoded.threadDump then
          return cb(
            nil,
            'jcmd did not write a JSON thread dump. Thread.dump_to_file -format=json needs Java 21 or later.'
          )
        end

        cb(decoded.threadDump)
      end)
    end
  )
end

local NAME = 'java-tools://threads'

---Shows a dump in a split, or a float.
---@param dump table
---@param opts { float?: boolean, refresh: fun() }
function M.show(dump, opts)
  local render = require('java-tools.tools.concurrency.threads.render')
  local lines = render.lines(dump)
  local buf

  if opts.float then
    buf = vim.api.nvim_create_buf(false, true)
    vim.api.nvim_buf_set_lines(buf, 0, -1, false, lines)
    vim.bo[buf].bufhidden = 'wipe'
    local width, height = math.floor(vim.o.columns * 0.8), math.floor(vim.o.lines * 0.8)
    vim.api.nvim_open_win(buf, true, {
      relative = 'editor',
      width = width,
      height = height,
      row = math.floor((vim.o.lines - height) / 2),
      col = math.floor((vim.o.columns - width) / 2),
      style = 'minimal',
      border = 'rounded',
      title = ' Threads ',
    })
    vim.keymap.set('n', 'q', '<cmd>close<cr>', { buffer = buf, nowait = true, desc = 'Close' })
  else
    buf = util.scratch(NAME, lines)
  end

  vim.bo[buf].modifiable = false
  vim.bo[buf].filetype = 'java-tools-threads'
  vim.keymap.set('n', 'r', opts.refresh, { buffer = buf, nowait = true, desc = 'Dump the threads again' })

  vim.wo.foldmethod = 'expr'
  vim.wo.foldexpr = "v:lua.require'java-tools.tools.concurrency.threads.render'.foldexpr(v:lnum)"
  vim.wo.foldtext = "v:lua.require'java-tools.tools.concurrency.threads.render'.foldtext()"
  vim.wo.foldlevel = 0
end

return M
