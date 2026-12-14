---@mod java-tools.tools.designer.form.actions.common Designer action helpers
---
---@brief [[
---What the designer actions share: the entity model, the JPA package of a file, the
---field an attribute stands for, the follow-up after a change and the column questions.
---@brief ]]

local apply = require('java-tools.tools.designer.form.apply')
local render = require('java-tools.tools.designer.form.render')
local scanner = require('java-tools.java.scanner')
local source = require('java-tools.tools.designer.source')
local ui = require('java-tools.core.ui')

local M = {}

function M.model(st)
  return require('java-tools.java.index').model(st.root)
end

---The JPA package a file imports from.
---@param path string
---@return string
function M.jpa_of(path)
  return source.jpa_package(scanner.scan(apply.text(path)))
end

---The field an attribute stands for, scanned fresh from its file.
---@param attr java-tools.index.Attribute
---@return java-tools.java.Field|nil, string text
function M.field_of(attr)
  local text = apply.text(attr.path)
  local t = source.find_type(text, attr.owner)

  for _, f in ipairs(t and t.fields or {}) do
    if f.name == attr.name then
      return f, text
    end
  end

  return nil, text
end

---After a change: redraw, then offer the migration or change set that matches it.
---@param st java-tools.designer.State
function M.changed(st)
  render.render(st)

  local project = require('java-tools.core.project').get(st.root)
  local liquibase = project.uses.liquibase and require('java-tools.tools.liquibase.changelog').master(st.root)

  if not (project.uses.flyway or liquibase) then
    return
  end

  local what = liquibase and 'Liquibase change set' or 'Flyway migration'

  if ui.pick_one({ 'Not now', 'Create a ' .. what }, 'Database change for this?') == 'Not now' then
    return
  end

  vim.schedule(function()
    -- Open it in the source window, so the designer stays on screen.
    if vim.api.nvim_get_current_buf() == st.buf then
      vim.cmd('wincmd p')
    end

    if liquibase then
      require('java-tools.tools.liquibase.actions').generate(st.root)
    else
      require('java-tools.tools.flyway.actions').generate(st.root)
    end
  end)
end

---Asks for the column options of a basic attribute.
---@param name string
---@param java_type string
---@param current? { length?: integer } The attribute being edited, for its current length.
---@return { nullable: boolean, unique: boolean, length?: string }|nil
function M.ask_column(name, java_type, current)
  current = current or {}

  local required = ui.pick_one({ 'Nullable', 'Required (NOT NULL)' }, 'Can ' .. name .. ' be null?')

  if not required then
    return nil
  end

  local unique = ui.pick_one({ 'No', 'Yes' }, 'Unique?') == 'Yes'
  local length

  if java_type == 'String' then
    length = ui.input('Length', tostring(current.length or 255))
  end

  return { nullable = required == 'Nullable', unique = unique, length = length }
end

return M
