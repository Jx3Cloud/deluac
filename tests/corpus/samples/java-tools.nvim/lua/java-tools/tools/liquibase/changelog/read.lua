---@mod java-tools.tools.liquibase.changelog.read changelog file formats
---
---@brief [[
---Reads the change sets and includes of one changelog file: YAML, JSON, XML or
---formatted SQL. A change set is `volatile` when it can run more than once or only
---in some contexts, so whether the database has it can't be told from the changelog.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---Whether a change set's attributes make it run more than once or only in some contexts.
---@param attrs table<string, any>
---@return boolean
local function volatile(attrs)
  local function on(v)
    return v == true or v == 'true'
  end

  return on(attrs.runAlways) or on(attrs.runOnChange) or attrs.context ~= nil or attrs.contexts ~= nil
end

---Attributes of a YAML or JSON change with `columns` taken apart.
---@param body table
---@param rows table|nil
---@return table attrs, table columns
local function split_columns(body, rows, yaml_rows)
  local attrs, columns = {}, {}

  for k, v in pairs(body) do
    if k == 'columns' and type(v) == 'table' then
      for _, entry in ipairs(v) do
        local col = type(entry) == 'table' and (entry.column or entry) or {}
        local cattrs = {}

        for ck, cv in pairs(col) do
          if ck ~= 'constraints' then
            cattrs[ck] = cv
          end
        end

        local r = yaml_rows and (yaml_rows[col] or yaml_rows[entry] or {})._ or rows

        columns[#columns + 1] = {
          attrs = cattrs,
          constraints = type(col.constraints) == 'table' and col.constraints or {},
          row = r or 0,
        }
      end
    else
      attrs[k] = v
    end
  end

  return attrs, columns
end

---@param changes any
---@param yrows table YAML rows or {}
---@param base_row integer
---@return java-tools.liquibase.Change[]
local function read_changes(changes, yrows, base_row)
  local out = {}

  for _, entry in ipairs(type(changes) == 'table' and changes or {}) do
    if type(entry) == 'table' then
      for ctype, body in pairs(entry) do
        local row = (yrows[entry] or {})[ctype] or base_row

        if type(body) == 'table' then
          local attrs, columns = split_columns(body, row, yrows)
          out[#out + 1] = {
            type = ctype,
            attrs = attrs,
            columns = columns,
            sql = type(body.sql) == 'string' and body.sql or nil,
            row = row,
          }
        elseif type(body) == 'string' and ctype == 'sql' then
          out[#out + 1] = { type = 'sql', attrs = {}, columns = {}, sql = body, row = row }
        end
      end
    end
  end

  return out
end

---Reads a YAML or JSON changelog. Includes are returned for the caller to follow.
---@param path string
---@param text string
---@param fmt 'yaml'|'json'
---@return java-tools.liquibase.ChangeSet[] sets, {
---  file?: string,
---  path?: string,
---  relative: boolean,
---  row: integer
---}[] includes, string|nil err
local function read_structured(path, text, fmt)
  local doc, yrows

  if fmt == 'yaml' then
    local perr
    doc, yrows, perr = require('java-tools.tools.liquibase.yaml').parse(text)

    if perr then
      return {}, {}, perr
    end
  else
    doc = util.json(text)
    yrows = {}
  end

  if type(doc) ~= 'table' or type(doc.databaseChangeLog) ~= 'table' then
    return {}, {}, 'no databaseChangeLog'
  end

  -- JSON has no rows: find each change set by its position in the text.
  local json_rows = {}

  if fmt == 'json' then
    for p in text:gmatch('()"changeSet"') do
      json_rows[#json_rows + 1] = select(1, util.offset_to_pos(text, p))
    end
  end

  local sets, includes = {}, {}
  local json_i = 0

  for _, entry in ipairs(doc.databaseChangeLog) do
    if type(entry) == 'table' then
      local row = (yrows[entry] or {})._ or 0

      if type(entry.changeSet) == 'table' then
        local cs = entry.changeSet

        if fmt == 'json' then
          json_i = json_i + 1
          row = json_rows[json_i] or 0
        else
          row = (yrows[entry] or {}).changeSet or row
        end

        sets[#sets + 1] = {
          id = tostring(cs.id or '?'),
          author = tostring(cs.author or '?'),
          file = path,
          row = row,
          changes = read_changes(cs.changes, yrows, row),
          volatile = volatile(cs),
        }
      elseif type(entry.include) == 'table' then
        includes[#includes + 1] = {
          file = entry.include.file,
          relative = entry.include.relativeToChangelogFile == true or entry.include.relativeToChangelogFile == 'true',
          row = row,
        }
      elseif type(entry.includeAll) == 'table' then
        includes[#includes + 1] = {
          path = entry.includeAll.path,
          relative = entry.includeAll.relativeToChangelogFile == true
            or entry.includeAll.relativeToChangelogFile == 'true',
          row = row,
        }
      end
    end
  end

  return sets, includes
end

---Values of an XML element as change attributes.
---@param el java-tools.xml.Element
---@return java-tools.liquibase.Change
local function xml_change(el)
  local attrs = {}

  for k, v in pairs(el.attrs) do
    attrs[k] = v
  end

  local columns = {}
  local sql

  for _, c in ipairs(el.children) do
    if c.tag == 'column' then
      local constraints = {}
      local con = require('java-tools.tools.liquibase.xml').children(c, 'constraints')[1]

      if con then
        constraints = con.attrs
      end

      columns[#columns + 1] = { attrs = c.attrs, constraints = constraints, row = c.row }
    end
  end

  if el.tag == 'sql' or el.tag == 'createProcedure' or el.tag == 'createView' then
    sql = el.text
  end

  return { type = el.tag, attrs = attrs, columns = columns, sql = sql, row = el.row }
end

local NOT_CHANGES = {
  comment = true,
  preConditions = true,
  rollback = true,
  validCheckSum = true,
  modifySql = true,
  tagDatabase = false,
}

---@param path string
---@param text string
local function read_xml(path, text)
  local xml = require('java-tools.tools.liquibase.xml')
  local doc = xml.parse(text)
  local log = xml.find(doc, 'databaseChangeLog')

  if not log then
    return {}, {}, 'no databaseChangeLog'
  end

  local sets, includes = {}, {}

  for _, el in ipairs(log.children) do
    if el.tag == 'changeSet' then
      local changes = {}

      for _, c in ipairs(el.children) do
        if not NOT_CHANGES[c.tag] then
          changes[#changes + 1] = xml_change(c)
        end
      end

      sets[#sets + 1] = {
        id = el.attrs.id or '?',
        author = el.attrs.author or '?',
        file = path,
        row = el.row,
        changes = changes,
        volatile = volatile(el.attrs),
      }
    elseif el.tag == 'include' then
      includes[#includes + 1] =
        { file = el.attrs.file, relative = el.attrs.relativeToChangelogFile == 'true', row = el.row }
    elseif el.tag == 'includeAll' then
      includes[#includes + 1] =
        { path = el.attrs.path, relative = el.attrs.relativeToChangelogFile == 'true', row = el.row }
    end
  end

  return sets, includes
end

---Formatted SQL: `--changeset author:id` starts a change set, the SQL up to the next one is its change.
---@param path string
---@param text string
local function read_sql(path, text)
  local sets = {}
  local lines = util.lines(text)
  local cur

  for i, l in ipairs(lines) do
    local author, id = l:match('^%-%-%s*changeset%s+([^:%s]+):(%S+)')

    if author then
      cur = {
        id = id,
        author = author,
        file = path,
        row = i - 1,
        changes = {},
        volatile = l:find('runAlways:true', 1, true) ~= nil
          or l:find('runOnChange:true', 1, true) ~= nil
          or l:find('context:', 1, true) ~= nil,
      }
      sets[#sets + 1] = cur
      cur.changes[1] = { type = 'sql', attrs = {}, columns = {}, sql = '', row = i, sql_lines = {} }
    elseif cur then
      -- `--rollback` lines are comments, so the replay skips them.
      table.insert(cur.changes[1].sql_lines, l)
    end
  end

  for _, cs in ipairs(sets) do
    local ch = cs.changes[1]
    ch.sql = table.concat(ch.sql_lines, '\n')
    ch.sql_lines = nil
  end

  return sets, {}
end

---Reads one changelog file.
---@param path string
---@param text string
---@param fmt 'yaml'|'json'|'xml'|'sql'
---@return java-tools.liquibase.ChangeSet[] sets, table includes, string|nil err
function M.read(path, text, fmt)
  if fmt == 'yaml' or fmt == 'json' then
    return read_structured(path, text, fmt)
  elseif fmt == 'xml' then
    return read_xml(path, text)
  end

  return read_sql(path, text)
end

return M
