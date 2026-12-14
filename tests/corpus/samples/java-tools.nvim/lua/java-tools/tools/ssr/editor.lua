---@mod java-tools.tools.ssr.editor the template buffer
---
---@brief [[
---A buffer to write multi-line templates in. `:w` runs it, `q` closes it.
---
--->
---  search:
---    @Autowired $m:mods$ $T:type$ $f:ident$;
---  replace:
---    private final $T$ $f$;
---  constraints:
---    T regex=Service$
---    o type=Optional count=0,1 not=^this
---  scope: project
---<
---
---Lines that start with `#` are comments. Leave `replace:` empty to only search.
---@brief ]]

local M = {}

local HEADER = {
  '# Structural search and replace. :w runs it, q closes.',
  '# Variables: $x$ expression, $x:ident$, $x:type$, $x:mods$, $x:stmts$, $x:any$.',
  '# Counts: $x*$ zero or more, $x+$ one or more, $x?$ optional.',
  '# Constraints, one variable per line: x regex=<vim regex> not=<regex> count=min,max type=<regex>',
  '# Scope: file, package, module or project.',
}

---Turns the template into buffer lines.
---@param tpl java-tools.ssr.Saved
---@return string[]
function M.lines(tpl)
  local lines = vim.list_extend({}, HEADER)
  table.insert(lines, '')
  table.insert(lines, 'search:')

  for _, l in ipairs(vim.split(tpl.search or '', '\n', { plain = true })) do
    table.insert(lines, '  ' .. l)
  end

  table.insert(lines, 'replace:')

  for _, l in ipairs(vim.split(tpl.replace or '', '\n', { plain = true })) do
    if l ~= '' or tpl.replace then
      table.insert(lines, '  ' .. l)
    end
  end

  table.insert(lines, 'constraints:')

  for name, c in pairs(tpl.constraints or {}) do
    local parts = { '  ' .. name }

    for _, key in ipairs { 'regex', 'not', 'type', 'kind' } do
      if c[key] then
        table.insert(parts, key .. '=' .. c[key])
      end
    end

    if c.count then
      table.insert(parts, 'count=' .. (c.count[1] or 0) .. ',' .. (c.count[2] == nil and 'inf' or c.count[2]))
    end

    table.insert(lines, table.concat(parts, ' '))
  end

  table.insert(lines, 'scope: ' .. (tpl.scope or require('java-tools.tools.ssr.store').scope()))

  return lines
end

---Reads a template back from buffer lines.
---@param lines string[]
---@return java-tools.ssr.Saved|nil tpl, string|nil err
function M.parse(lines)
  local section
  local search, replace, constraints = {}, {}, {}
  local scope
  local has_replace = false

  for _, line in ipairs(lines) do
    if line:match('^#') then
      goto continue
    end

    local key, rest = line:match('^(%a+):%s*(.*)$')

    if key == 'search' or key == 'replace' or key == 'constraints' then
      section = key

      if rest ~= '' then
        table.insert(key == 'search' and search or replace, rest)
      end
    elseif key == 'scope' then
      scope = vim.trim(rest)
    elseif section == 'search' then
      table.insert(search, (line:gsub('^  ', '')))
    elseif section == 'replace' then
      has_replace = true
      table.insert(replace, (line:gsub('^  ', '')))
    elseif section == 'constraints' and vim.trim(line) ~= '' then
      local name, opts = vim.trim(line):match('^([%a_][%w_]*)%s*(.*)$')

      if not name then
        return nil, 'Cannot read the constraint line: ' .. line
      end

      local c = {}

      for k, v in opts:gmatch('(%a+)=(%S+)') do
        if k == 'count' then
          local a, b = v:match('^(%d+),?(.*)$')
          c.count = { tonumber(a) or 0, (b == '' or b == 'inf') and nil or tonumber(b) }
        else
          c[k] = v
        end
      end

      constraints[name] = c
    end

    ::continue::
  end

  local function trim_block(list)
    while list[1] and vim.trim(list[1]) == '' do
      table.remove(list, 1)
    end

    while list[#list] and vim.trim(list[#list]) == '' do
      table.remove(list)
    end

    return table.concat(list, '\n')
  end

  local s = trim_block(search)

  if s == '' then
    return nil, 'The search template is empty'
  end

  local r = trim_block(replace)

  return {
    name = 'Template',
    search = s,
    replace = (has_replace and r ~= '') and r or nil,
    constraints = constraints,
    scope = scope,
  }
end

---Opens the template buffer.
---@param tpl java-tools.ssr.Saved
---@param run fun(tpl: java-tools.ssr.Saved)
function M.open(tpl, run)
  local name = 'java-tools://ssr-template'
  local existing = vim.fn.bufnr(name)

  if existing ~= -1 then
    pcall(vim.api.nvim_buf_delete, existing, { force = true })
  end

  vim.cmd('botright 16new')
  local buf = vim.api.nvim_get_current_buf()
  vim.bo[buf].buftype = 'acwrite'
  vim.bo[buf].bufhidden = 'wipe'
  vim.bo[buf].swapfile = false
  vim.api.nvim_buf_set_name(buf, name)
  vim.api.nvim_buf_set_lines(buf, 0, -1, false, M.lines(tpl))
  vim.bo[buf].modified = false
  -- Java highlighting without the java filetype, so no language server attaches to a template.
  vim.bo[buf].syntax = 'java'

  vim.api.nvim_create_autocmd('BufWriteCmd', {
    buffer = buf,
    callback = function()
      local t, err = M.parse(vim.api.nvim_buf_get_lines(buf, 0, -1, false))

      if not t then
        require('java-tools.core.util').error(err --[[@as string]])
        return
      end

      vim.bo[buf].modified = false
      run(t)
    end,
  })

  vim.keymap.set('n', 'q', '<cmd>close<cr>', { buffer = buf, nowait = true, desc = 'Close' })

  -- Put the cursor on the first search line.
  for i, l in ipairs(vim.api.nvim_buf_get_lines(buf, 0, -1, false)) do
    if l == 'search:' then
      pcall(vim.api.nvim_win_set_cursor, 0, { i + 1, 2 })
      break
    end
  end
end

return M
