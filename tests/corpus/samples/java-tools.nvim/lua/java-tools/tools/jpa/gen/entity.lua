---@mod java-tools.tools.jpa.gen.entity Entity generator
---
---@brief [[
---Writes an entity class for a table of the migrations, mapping SQL column types to
---Java types.
---@brief ]]

local async = require('java-tools.core.async')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')
local files = require('java-tools.tools.jpa.gen.files')

local index = files.index
local package_dir = files.package_dir
local create = files.create

local M = {}

local SQL_TO_JAVA = {
  { '^bigint', 'Long' },
  { '^bigserial', 'Long' },
  { '^int8', 'Long' },
  { '^serial', 'Integer' },
  { '^int', 'Integer' },
  { '^integer', 'Integer' },
  { '^mediumint', 'Integer' },
  { '^smallint', 'Short' },
  { '^tinyint%(1%)', 'Boolean' },
  { '^tinyint', 'Short' },
  { '^bool', 'Boolean' },
  { '^bit', 'Boolean' },
  { '^numeric', 'BigDecimal' },
  { '^decimal', 'BigDecimal' },
  { '^number', 'BigDecimal' },
  { '^double', 'Double' },
  { '^float', 'Double' },
  { '^real', 'Float' },
  { '^uuid', 'UUID' },
  { '^timestamp.*time zone', 'OffsetDateTime' },
  { '^timestamptz', 'OffsetDateTime' },
  { '^timestamp', 'LocalDateTime' },
  { '^datetime', 'LocalDateTime' },
  { '^date', 'LocalDate' },
  { '^time', 'LocalTime' },
  { '^bytea', 'byte[]' },
  { 'blob', 'byte[]' },
  { '^varbinary', 'byte[]' },
  { '^jsonb?', 'String' },
}

local JAVA_IMPORTS = {
  BigDecimal = 'java.math.BigDecimal',
  UUID = 'java.util.UUID',
  OffsetDateTime = 'java.time.OffsetDateTime',
  LocalDateTime = 'java.time.LocalDateTime',
  LocalDate = 'java.time.LocalDate',
  LocalTime = 'java.time.LocalTime',
}

---Java type for an SQL column type.
---@param sql_type string
---@return string
function M.java_type(sql_type)
  local t = sql_type:lower()

  for _, m in ipairs(SQL_TO_JAVA) do
    if t:match(m[1]) then
      return m[2]
    end
  end

  return 'String'
end

---Writes an entity for a table of the migrations, JPA Buddy's "Entity from DB".
---@param root string
---@param table_name? string
function M.entity(root, table_name)
  async.run(function()
    local schema = require('java-tools.tools.flyway.schema').get(root)
    local m = index().wait(root) and index().model(root)
    local taken = {}

    for _, e in pairs(m.entities) do
      taken[e.table:lower()] = e
    end

    local tbl

    if table_name then
      tbl = schema.tables[table_name:lower()]
    else
      local list = vim.tbl_values(schema.tables)
      table.sort(list, function(a, b)
        return a.name < b.name
      end)

      tbl = ui.pick_one(list, 'Table', function(t)
        return t.name .. (taken[t.name:lower()] and ('  (mapped by ' .. taken[t.name:lower()].class .. ')') or '')
      end)
    end

    if not tbl then
      return
    end

    -- Singular class name: order_lines → OrderLine.
    local base = tbl.name:gsub('ies$', 'y'):gsub('([^s])s$', '%1')
    local cls = ui.input('Entity class', util.pascal(base))

    if not cls then
      return
    end

    local sample = next(m.entities) and m.entities[next(m.entities)]
    local pkg

    if sample then
      pkg = sample.file.package
    else
      pkg = ui.input('Package')
    end

    if not pkg then
      return
    end

    local by_table = {}

    for _, e in pairs(m.entities) do
      by_table[e.table:lower()] = e
    end

    local facts = require('java-tools.core.project').get(root)
    local uses_lombok = facts.uses.lombok
    local imports = { [(facts.versions.jakarta and 'jakarta' or 'javax') .. '.persistence.*'] = true }
    local body = {}

    for _, c in ipairs(tbl.columns) do
      local ref = c.references and by_table[c.references.table]

      if c.pk then
        body[#body + 1] = '    @Id'

        if c.identity then
          body[#body + 1] = '    @GeneratedValue(strategy = GenerationType.IDENTITY)'
        elseif c.type:match('uuid') then
          body[#body + 1] = '    @GeneratedValue(strategy = GenerationType.UUID)'
        end
      end

      if ref and not c.pk then
        local field = util.camel(c.name:gsub('_id$', ''))
        body[#body + 1] = '    @ManyToOne(fetch = FetchType.LAZY' .. (c.nullable and '' or ', optional = false') .. ')'
        body[#body + 1] = ('    @JoinColumn(name = "%s"%s)'):format(c.name, c.nullable and '' or ', nullable = false')
        body[#body + 1] = ('    private %s %s;'):format(ref.class, field)
      else
        local jt = M.java_type(c.type)
        local field = util.camel(c.name)
        local args = { ('name = "%s"'):format(c.name) }

        if not c.nullable and not c.pk then
          args[#args + 1] = 'nullable = false'
        end

        local len = c.type:match('^varchar%((%d+)%)')

        if len and len ~= '255' then
          args[#args + 1] = 'length = ' .. len
        end

        local p, s = c.type:match('%((%d+),%s*(%d+)%)')

        if p and jt == 'BigDecimal' then
          args[#args + 1] = 'precision = ' .. p
          args[#args + 1] = 'scale = ' .. s
        end

        if c.unique and not c.pk then
          args[#args + 1] = 'unique = true'
        end

        if c.type:match('json') then
          body[#body + 1] = '    @JdbcTypeCode(SqlTypes.JSON)'
          imports['org.hibernate.annotations.JdbcTypeCode'] = true
          imports['org.hibernate.type.SqlTypes'] = true
        end

        body[#body + 1] = ('    @Column(%s)'):format(table.concat(args, ', '))
        body[#body + 1] = ('    private %s %s;'):format(jt, field)

        if JAVA_IMPORTS[jt] then
          imports[JAVA_IMPORTS[jt]] = true
        end
      end

      body[#body + 1] = ''
    end

    if body[#body] == '' then
      body[#body] = nil
    end

    if uses_lombok then
      imports['lombok.Getter'] = true
      imports['lombok.Setter'] = true
      imports['lombok.NoArgsConstructor'] = true
    end

    local lines = require('java-tools.java.imports').header(pkg, vim.tbl_keys(imports), { root = root })

    if uses_lombok then
      vim.list_extend(lines, { '@Getter', '@Setter', '@NoArgsConstructor' })
    end

    vim.list_extend(lines, {
      '@Entity',
      ('@Table(name = "%s")'):format(tbl.name),
      ('public class %s {'):format(cls),
    })
    vim.list_extend(lines, body)

    if not uses_lombok then
      vim.list_extend(lines, { '', ('    protected %s() {'):format(cls), '    }' })
    end

    lines[#lines + 1] = '}'

    local dir = sample and package_dir(sample.path, sample.file.package or '', pkg)
      or vim.fs.joinpath(require('java-tools.core.project').source_dirs(root, 'main')[1] or root, (pkg:gsub('%.', '/')))

    create(vim.fs.joinpath(dir, cls .. '.java'), lines)
  end)
end

return M
