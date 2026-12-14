---@mod java-tools.tools.flyway.diff.types Entity to SQL types
---
---@brief [[
---Hibernate's default SQL type for a Java type in each database, and the type of a key
---column for foreign keys.
---@brief ]]

local M = {}

local TYPES = {
  postgresql = {
    Long = 'bigint',
    long = 'bigint',
    Integer = 'integer',
    int = 'integer',
    Short = 'smallint',
    short = 'smallint',
    Byte = 'smallint',
    byte = 'smallint',
    Boolean = 'boolean',
    boolean = 'boolean',
    Double = 'double precision',
    double = 'double precision',
    Float = 'real',
    float = 'real',
    BigDecimal = 'numeric(38, 2)',
    BigInteger = 'numeric(38, 0)',
    String = 'varchar(255)',
    Character = 'char(1)',
    char = 'char(1)',
    UUID = 'uuid',
    Instant = 'timestamp(6) with time zone',
    OffsetDateTime = 'timestamp(6) with time zone',
    ZonedDateTime = 'timestamp(6) with time zone',
    LocalDateTime = 'timestamp(6)',
    LocalDate = 'date',
    LocalTime = 'time(6)',
    Duration = 'numeric(21, 0)',
    Date = 'timestamp(6)',
    ['byte[]'] = 'bytea',
    ['Byte[]'] = 'bytea',
    lob_string = 'text',
    lob_bytes = 'bytea',
    enum_string = 'varchar(255)',
    enum_ordinal = 'smallint',
    json = 'jsonb',
  },
  mysql = {
    Long = 'bigint',
    long = 'bigint',
    Integer = 'int',
    int = 'int',
    Short = 'smallint',
    short = 'smallint',
    Byte = 'tinyint',
    byte = 'tinyint',
    Boolean = 'bit',
    boolean = 'bit',
    Double = 'double',
    double = 'double',
    Float = 'float',
    float = 'float',
    BigDecimal = 'decimal(38, 2)',
    BigInteger = 'decimal(38, 0)',
    String = 'varchar(255)',
    Character = 'char(1)',
    char = 'char(1)',
    UUID = 'binary(16)',
    Instant = 'datetime(6)',
    OffsetDateTime = 'datetime(6)',
    ZonedDateTime = 'datetime(6)',
    LocalDateTime = 'datetime(6)',
    LocalDate = 'date',
    LocalTime = 'time(6)',
    Duration = 'bigint',
    Date = 'datetime(6)',
    ['byte[]'] = 'varbinary(255)',
    lob_string = 'longtext',
    lob_bytes = 'longblob',
    enum_string = 'varchar(255)',
    enum_ordinal = 'tinyint',
    json = 'json',
  },
}

TYPES.mariadb = TYPES.mysql
TYPES.h2 = vim.tbl_extend('force', TYPES.postgresql, { json = 'json', lob_string = 'clob', lob_bytes = 'blob' })
TYPES.hsqldb = TYPES.h2
TYPES.oracle = vim.tbl_extend('force', TYPES.postgresql, {
  Long = 'number(19, 0)',
  Integer = 'number(10, 0)',
  Boolean = 'number(1, 0)',
  boolean = 'number(1, 0)',
  String = 'varchar2(255 char)',
  lob_string = 'clob',
  lob_bytes = 'blob',
  UUID = 'raw(16)',
})
TYPES.sqlserver = vim.tbl_extend('force', TYPES.postgresql, {
  Boolean = 'bit',
  boolean = 'bit',
  UUID = 'uniqueidentifier',
  Instant = 'datetimeoffset(6)',
  OffsetDateTime = 'datetimeoffset(6)',
  LocalDateTime = 'datetime2(6)',
  lob_string = 'varchar(max)',
  lob_bytes = 'varbinary(max)',
})

---@param dialect string
local function types(dialect)
  return TYPES[dialect] or TYPES.postgresql
end

---SQL type of an attribute.
---@param model java-tools.index.Model
---@param attr java-tools.index.Attribute
---@param dialect string
---@return string
function M.sql_type(model, attr, dialect)
  local t = types(dialect)
  local simple = require('java-tools.java.scanner').simple(attr.type)

  if attr.type:match('%[%]$') then
    simple = simple .. '[]'
  end

  local f = attr.field
  local scanner = require('java-tools.java.scanner')
  local code = f and scanner.find(f.annotations, 'JdbcTypeCode')

  if code and (scanner.arg_text(code, 'value') or ''):find('JSON') then
    return t.json
  end

  if attr.lob then
    return simple == 'String' and t.lob_string or t.lob_bytes
  end

  if attr.enum_string ~= nil or (model.types[simple] and model.types[simple][1].type.kind == 'enum') then
    return attr.enum_string == false and t.enum_ordinal or t.enum_string
  end

  local base = t[simple] or t[attr.type] or 'varchar(255)'

  if simple == 'String' and attr.length then
    base = base:gsub('%(%d+', '(' .. attr.length)
  end

  if (simple == 'BigDecimal') and (attr.precision or attr.scale) then
    base = base:gsub('%(%d+, %d+%)', ('(%d, %d)'):format(attr.precision or 38, attr.scale or 2))
  end

  return base
end

---Key column type of an entity, for foreign keys.
function M.id_type(model, ent, dialect)
  if ent and ent.id then
    return M.sql_type(model, ent.id, dialect)
  end

  return types(dialect).Long
end

return M
