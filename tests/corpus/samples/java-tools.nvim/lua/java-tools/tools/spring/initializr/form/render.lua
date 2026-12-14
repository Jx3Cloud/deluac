---@mod java-tools.tools.spring.initializr.form.render Initializr form drawing
---
---@brief [[
---Draws the form into its buffer: the fields, the selected dependencies, the filter
---line and the dependency groups, and records which row means what.
---@brief ]]

local metadata = require('java-tools.tools.spring.initializr.metadata')
local fields = require('java-tools.tools.spring.initializr.form.fields')
local filter = require('java-tools.tools.spring.initializr.form.filter')

local M = {}

local ns = vim.api.nvim_create_namespace('java-tools.initializr')

---Width of the longest dependency name, so descriptions line up with a gap after it.
---@param s java-tools.initializr.State
---@return integer
local function name_width(s)
  if s.name_width then
    return s.name_width
  end

  local width = 0

  for _, group in ipairs(s.meta.dependencies.values) do
    for _, d in ipairs(group.values) do
      width = math.max(width, vim.fn.strdisplaywidth(d.name or ''))
    end
  end

  s.name_width = width

  return width
end

---@param s java-tools.initializr.State
function M.render(s)
  local lines, marks = {}, {}
  s.rows = {}

  local function add(line, row, hls)
    table.insert(lines, line)

    if row then
      s.rows[#lines] = row
    end

    for _, h in ipairs(hls or {}) do
      table.insert(marks, { #lines - 1, h[1], h[2], h[3] })
    end
  end

  local title = s.mode == 'add' and '  Add Spring Boot starters' or '  Spring Initializr'
  add(title, nil, { { 0, #title, 'Title' } })
  add('  <CR> change/toggle  <Space> toggle  / filter  s selected only  K details  gs generate  q close', nil, {
    { 0, -1, 'Comment' },
  })
  add('')

  for _, f in ipairs(fields.fields(s)) do
    local label = ('  %-13s'):format(f.label)
    local value = fields.show_value(s, f.key)
    add(
      label .. value,
      { kind = 'field', key = f.key },
      { { 0, #label, 'Label' }, { #label, #label + #value, 'String' } }
    )
  end

  add('')

  local selected_names = {}
  local by_id = {}

  for _, group in ipairs(s.meta.dependencies.values) do
    for _, d in ipairs(group.values) do
      by_id[d.id] = d
    end
  end

  for _, id in ipairs(s.req.dependencies) do
    table.insert(selected_names, by_id[id] and by_id[id].name or id)
  end

  local sel = ('  Selected (%d): %s'):format(
    #selected_names,
    #selected_names > 0 and table.concat(selected_names, ', ') or 'none'
  )
  add(sel, nil, { { 0, #sel, 'DiagnosticOk' } })

  local filter_line = '  Filter: '
    .. (s.filter ~= '' and s.filter or '(press /)')
    .. (s.only_selected and '   [selected only]' or '')
  add(filter_line, nil, { { 0, #filter_line, 'Comment' } })
  add('')

  for _, group in ipairs(s.meta.dependencies.values) do
    local shown = {}

    for _, d in ipairs(group.values) do
      local is_sel = vim.list_contains(s.req.dependencies, d.id)

      if
        metadata.in_range(d.versionRange, s.req.bootVersion)
        and filter.matches(d, s.filter)
        and (not s.only_selected or is_sel)
      then
        table.insert(shown, d)
      end
    end

    if #shown > 0 then
      local header = '  ' .. group.name
      add(header, { kind = 'group', group = group.name }, { { 0, #header, 'Title' } })

      for _, d in ipairs(shown) do
        local is_sel = vim.list_contains(s.req.dependencies, d.id)
        local box = is_sel and '[x]' or '[ ]'
        local gap = name_width(s) - vim.fn.strdisplaywidth(d.name) + 3
        local name = ('    %s %s'):format(box, d.name) .. string.rep(' ', gap)
        local desc = (d.description or ''):gsub('\n', ' ')
        add(name .. desc, { kind = 'dep', dep = d }, {
          { 4, 7, is_sel and 'DiagnosticOk' or 'Comment' },
          { #name, #name + #desc, 'Comment' },
        })
      end
    end
  end

  vim.bo[s.buf].modifiable = true
  vim.api.nvim_buf_set_lines(s.buf, 0, -1, false, lines)
  vim.bo[s.buf].modifiable = false
  vim.api.nvim_buf_clear_namespace(s.buf, ns, 0, -1)

  for _, m in ipairs(marks) do
    local line = lines[m[1] + 1]
    local e = m[3] == -1 and #line or math.min(m[3], #line)

    if m[2] < e then
      vim.api.nvim_buf_set_extmark(s.buf, ns, m[1], m[2], { end_col = e, hl_group = m[4] })
    end
  end
end

---@param s java-tools.initializr.State
---@param dep table
function M.toggle(s, dep)
  if vim.list_contains(s.req.dependencies, dep.id) then
    s.req.dependencies = vim.tbl_filter(function(x)
      return x ~= dep.id
    end, s.req.dependencies)
  else
    table.insert(s.req.dependencies, dep.id)
  end

  M.render(s)
end

return M
