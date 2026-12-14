---@mod java-tools.tools.designer.form.render drawing the designer

local scanner = require('java-tools.java.scanner')

local M = {}

local ns = vim.api.nvim_create_namespace('java-tools.designer')

---@class java-tools.designer.State
---@field root string
---@field class string
---@field buf integer
---@field rows table<integer, { kind: 'attr'|'relation', attr: java-tools.index.Attribute }>

---Short description of an attribute's mapping.
---@param attr java-tools.index.Attribute
---@return string
function M.attr_details(attr)
  local d = {}

  if attr.kind == 'id' then
    d[#d + 1] = 'PK'

    if attr.generated then
      d[#d + 1] = 'generated ' .. attr.generated:gsub('^GenerationType%.', '')
    end
  end

  if attr.kind == 'version' then
    d[#d + 1] = 'version'
  end

  if attr.kind == 'embedded' then
    d[#d + 1] = 'embedded'
  end

  if attr.nullable == false then
    d[#d + 1] = 'not null'
  end

  if attr.unique then
    d[#d + 1] = 'unique'
  end

  if attr.length then
    d[#d + 1] = 'length ' .. attr.length
  end

  if attr.enum_string then
    d[#d + 1] = 'enum as text'
  end

  if attr.lob then
    d[#d + 1] = 'lob'
  end

  return table.concat(d, ', ')
end

---Short description of a relation's mapping.
---@param attr java-tools.index.Attribute
---@return string
function M.relation_details(attr)
  local ann = scanner.find(attr.field.annotations, attr.relation)
  local d = {}

  if attr.mapped_by then
    d[#d + 1] = 'mappedBy ' .. attr.mapped_by
  elseif attr.join_table then
    d[#d + 1] = 'join table ' .. attr.join_table
  elseif attr.column then
    d[#d + 1] = 'join ' .. attr.column
  end

  local fetch = scanner.arg_text(ann, 'fetch')

  if fetch then
    d[#d + 1] = 'fetch ' .. fetch:gsub('^FetchType%.', '')
  end

  local cascade = scanner.arg_text(ann, 'cascade')

  if cascade then
    d[#d + 1] = 'cascade ' .. cascade:gsub('CascadeType%.', '')
  end

  return table.concat(d, ', ')
end

---Lines and highlights of the form, and which row holds which item.
---@param ent java-tools.index.Entity
---@return string[] lines, { [1]: integer, [2]: string }[] marks, table rows
local function layout(ent)
  local lines, marks, rows = {}, {}, {}

  local function add(text, hl)
    lines[#lines + 1] = text

    if hl then
      marks[#marks + 1] = { #lines - 1, hl }
    end
  end

  local kind = ent.kind ~= 'entity' and ('  (' .. ent.kind .. ')') or ''
  add((' %s  →  table %s%s'):format(ent.class, ent.table, kind), 'Title')

  local extends = ent.superclass and ('extends ' .. ent.superclass .. ' · ') or ''
  add(' ' .. extends .. vim.fn.fnamemodify(ent.path, ':~:.'), 'Comment')
  add(' a attribute  r relation  e edit  i unique  dd delete  <CR> source  ? keys', 'Comment')
  add('')

  local attrs, rels = {}, {}
  local width = 4

  for _, a in ipairs(ent.attributes) do
    width = math.max(width, #a.name)

    if a.kind == 'relation' then
      rels[#rels + 1] = a
    else
      attrs[#attrs + 1] = a
    end
  end

  local function inherited(a)
    return a.owner ~= ent.class and ('  (from ' .. a.owner .. ')') or ''
  end

  local function dim(a)
    return a.owner ~= ent.class and 'Comment' or nil
  end

  add(' Attributes', 'Statement')

  for _, a in ipairs(attrs) do
    local fmt = '   %-' .. width .. 's  %-14s  %-18s  %s%s'
    add(fmt:format(a.name, a.type, a.column or '', M.attr_details(a), inherited(a)), dim(a))
    rows[#lines] = { kind = 'attr', attr = a }
  end

  if #attrs == 0 then
    add('   none', 'Comment')
  end

  add('')
  add(' Relations', 'Statement')

  for _, a in ipairs(rels) do
    local fmt = '   %-' .. width .. 's  %-11s → %-14s  %s%s'
    add(fmt:format(a.name, a.relation, a.target, M.relation_details(a), inherited(a)), dim(a))
    rows[#lines] = { kind = 'relation', attr = a }
  end

  if #rels == 0 then
    add('   none', 'Comment')
  end

  return lines, marks, rows
end

---Draws the form for the state's entity, from the project index.
---@param st java-tools.designer.State
function M.render(st)
  if not vim.api.nvim_buf_is_valid(st.buf) then
    return
  end

  local model = require('java-tools.java.index').model(st.root)
  local ent = model.entities[st.class]
  local lines, marks

  if ent then
    lines, marks, st.rows = layout(ent)
  else
    lines, marks, st.rows = { ' ' .. st.class .. ' is no longer an entity' }, { { 0, 'DiagnosticWarn' } }, {}
  end

  vim.bo[st.buf].modifiable = true
  vim.api.nvim_buf_set_lines(st.buf, 0, -1, false, lines)
  vim.bo[st.buf].modifiable = false
  vim.api.nvim_buf_clear_namespace(st.buf, ns, 0, -1)

  for _, m in ipairs(marks) do
    vim.api.nvim_buf_set_extmark(st.buf, ns, m[1], 0, { line_hl_group = m[2] })
  end
end

---The item on the cursor row of the form.
---@param st java-tools.designer.State
---@return { kind: 'attr'|'relation', attr: java-tools.index.Attribute }|nil
function M.item(st)
  return st.rows[vim.api.nvim_win_get_cursor(0)[1]]
end

return M
