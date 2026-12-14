---@mod java-tools.tools.liquibase.actions.render writing changelogs
---
---@brief [[
---Writes change sets as YAML or XML in the layout Liquibase's docs use.
---@brief ]]

local xml = require('java-tools.tools.liquibase.xml')

local M = {}

---@class java-tools.liquibase.Out
---@field type string
---@field attrs { [1]: string, [2]: any }[] In order.
---@field columns? { attrs: { [1]: string, [2]: any }[], constraints: { [1]: string, [2]: any }[] }[]
---@field note? string A comment written above the change.

local function yaml_value(v)
  if type(v) == 'boolean' or type(v) == 'number' then
    return tostring(v)
  end

  v = tostring(v)

  if v:match('^[%w_.()-]+$') and not v:match('^%d') or v:match('^%d+$') then
    -- Plain words and numbers stay plain. Types like `decimal(19, 2)` get quotes.
    return v
  end

  return '"' .. v:gsub('\\', '\\\\'):gsub('"', '\\"') .. '"'
end

---YAML lines of change sets.
---@param sets { id: string, author: string, changes: java-tools.liquibase.Out[] }[]
---@param header boolean Start with `databaseChangeLog:`.
---@return string[]
function M.yaml(sets, header)
  local L = {}

  if header then
    L[#L + 1] = 'databaseChangeLog:'
  end

  for _, cs in ipairs(sets) do
    L[#L + 1] = '  - changeSet:'
    L[#L + 1] = '      id: ' .. yaml_value(cs.id)
    L[#L + 1] = '      author: ' .. yaml_value(cs.author)
    L[#L + 1] = '      changes:'

    for _, ch in ipairs(cs.changes) do
      if ch.note then
        L[#L + 1] = '        # ' .. ch.note
      end

      L[#L + 1] = '        - ' .. ch.type .. ':'

      for _, kv in ipairs(ch.attrs) do
        L[#L + 1] = ('            %s: %s'):format(kv[1], yaml_value(kv[2]))
      end

      if ch.columns and #ch.columns > 0 then
        L[#L + 1] = '            columns:'

        for _, col in ipairs(ch.columns) do
          L[#L + 1] = '              - column:'

          for _, kv in ipairs(col.attrs) do
            L[#L + 1] = ('                  %s: %s'):format(kv[1], yaml_value(kv[2]))
          end

          if #col.constraints > 0 then
            L[#L + 1] = '                  constraints:'

            for _, kv in ipairs(col.constraints) do
              L[#L + 1] = ('                    %s: %s'):format(kv[1], yaml_value(kv[2]))
            end
          end
        end
      end
    end
  end

  return L
end

local function xml_attrs(list)
  local parts = {}

  for _, kv in ipairs(list) do
    parts[#parts + 1] = ('%s="%s"'):format(kv[1], xml.escape(tostring(kv[2])))
  end

  return table.concat(parts, ' ')
end

M.XML_HEADER = {
  '<?xml version="1.0" encoding="UTF-8"?>',
  '<databaseChangeLog',
  '    xmlns="http://www.liquibase.org/xml/ns/dbchangelog"',
  '    xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"',
  '    xsi:schemaLocation="http://www.liquibase.org/xml/ns/dbchangelog',
  '        https://www.liquibase.org/xml/ns/dbchangelog/dbchangelog-latest.xsd">',
}

---XML lines of change sets.
---@param sets { id: string, author: string, changes: java-tools.liquibase.Out[] }[]
---@param header boolean Wrap them in a full `<databaseChangeLog>`.
---@return string[]
function M.xml(sets, header)
  local L = header and vim.deepcopy(M.XML_HEADER) or {}

  if header then
    L[#L + 1] = ''
  end

  for _, cs in ipairs(sets) do
    L[#L + 1] = ('    <changeSet id="%s" author="%s">'):format(xml.escape(cs.id), xml.escape(cs.author))

    for _, ch in ipairs(cs.changes) do
      if ch.note then
        L[#L + 1] = '        <!-- ' .. ch.note .. ' -->'
      end

      local attrs = xml_attrs(ch.attrs)

      if ch.columns and #ch.columns > 0 then
        L[#L + 1] = ('        <%s %s>'):format(ch.type, attrs)

        for _, col in ipairs(ch.columns) do
          if #col.constraints > 0 then
            L[#L + 1] = ('            <column %s>'):format(xml_attrs(col.attrs))
            L[#L + 1] = ('                <constraints %s/>'):format(xml_attrs(col.constraints))
            L[#L + 1] = '            </column>'
          else
            L[#L + 1] = ('            <column %s/>'):format(xml_attrs(col.attrs))
          end
        end

        L[#L + 1] = ('        </%s>'):format(ch.type)
      else
        L[#L + 1] = ('        <%s %s/>'):format(ch.type, attrs)
      end
    end

    L[#L + 1] = '    </changeSet>'
  end

  if header then
    L[#L + 1] = ''
    L[#L + 1] = '</databaseChangeLog>'
  end

  return L
end

return M
