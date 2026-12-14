---@mod java-tools.sql.reserved reserved words per database
---
---@brief [[
---Words a database won't take as a bare table or column name. `year` is fine in
---PostgreSQL and a syntax error in H2, so a column called `year` breaks every query
---Hibernate sends to H2 unless it is renamed or quoted.
---
---The lists are the reserved words of each database's documentation, not every
---keyword: non-reserved keywords like `name` or `status` work as names everywhere.
---@brief ]]

local M = {}

local function set(words)
  local s = {}

  for w in words:gmatch('%S+') do
    s[w:lower()] = true
  end

  return s
end

-- H2 2.x, the embedded database @DataJpaTest uses by default.
local H2 = set([[
  all and any array as asymmetric authorization between both case cast check constraint cross
  current_catalog current_date current_path current_role current_schema current_time
  current_timestamp current_user day default distinct else end except exists false fetch for
  foreign from full group groups having hour if ilike in inner intersect interval is join key
  leading left like limit localtime localtimestamp minus minute month natural not null offset on
  or order over partition primary qualify range regexp right row rownum rows second select
  session_user set some symmetric system_user table to top trailing true uescape union unique
  unknown user using value values when where window with year _rowid_
]])

local POSTGRESQL = set([[
  all analyse analyze and any array as asc asymmetric authorization binary both case cast check
  collate collation column concurrently constraint create cross current_catalog current_date
  current_role current_schema current_time current_timestamp current_user default deferrable
  desc distinct do else end except false fetch for foreign freeze from full grant group having
  ilike in initially inner intersect into is isnull join lateral leading left like limit
  localtime localtimestamp natural not notnull null offset on only or order outer overlaps
  placing primary references returning right select session_user similar some symmetric
  system_user table tablesample then to trailing true union unique user using variadic verbose
  when where window with
]])

local MYSQL = set([[
  accessible add all alter analyze and as asc asensitive before between bigint binary blob both
  by call cascade case change char character check collate column condition constraint continue
  convert create cross cube cume_dist current_date current_time current_timestamp current_user
  cursor database databases day_hour day_microsecond day_minute day_second dec decimal declare
  default delayed delete dense_rank desc describe deterministic distinct distinctrow div double
  drop dual each else elseif empty enclosed escaped except exists exit explain false fetch
  first_value float float4 float8 for force foreign from fulltext function generated get grant
  group grouping groups having high_priority hour_microsecond hour_minute hour_second if ignore in
  index infile inner inout insensitive insert int int1 int2 int3 int4 int8 integer intersect
  interval into is iterate join json_table key keys kill lag last_value lateral lead leading
  leave left like limit linear lines load localtime localtimestamp lock long longblob longtext
  loop low_priority match maxvalue mediumblob mediumint mediumtext middleint minute_microsecond
  minute_second mod modifies natural not no_write_to_binlog nth_value ntile null numeric of on
  optimize option optionally or order out outer outfile over partition percent_rank precision
  primary procedure purge range rank read reads real recursive references regexp release rename
  repeat replace require resignal restrict return revoke right rlike row rows row_number schema
  schemas select sensitive separator set show signal smallint spatial specific sql sqlexception
  sqlstate sqlwarning ssl starting stored straight_join system table terminated then tinyblob
  tinyint tinytext to trailing trigger true undo union unique unlock unsigned update usage use
  using utc_date utc_time utc_timestamp values varbinary varchar varcharacter varying virtual
  when where while window with write xor year_month zerofill
]])

local SQLSERVER = set([[
  add all alter and any as asc authorization backup begin between break browse bulk by cascade
  case check checkpoint close clustered coalesce collate column commit compute constraint contains
  containstable continue convert create cross current current_date current_time current_timestamp
  current_user cursor database dbcc deallocate declare default delete deny desc disk distinct
  distributed double drop dump else end errlvl escape except exec execute exists exit external
  fetch file fillfactor for foreign freetext freetexttable from full function goto grant group
  having holdlock identity identity_insert identitycol if in index inner insert intersect into is
  join key kill left like lineno load merge national nocheck nonclustered not null nullif of off
  offsets on open opendatasource openquery openrowset openxml option or order outer over percent
  pivot plan precision primary print proc procedure public raiserror read readtext reconfigure
  references replication restore restrict return revert revoke right rollback rowcount rowguidcol
  rule save schema securityaudit select semantickeyphrasetable semanticsimilaritydetailstable
  semanticsimilaritytable session_user set setuser shutdown some statistics system_user table
  tablesample textsize then to top tran transaction trigger truncate try_convert tsequal union
  unique unpivot update updatetext use user values varying view waitfor when where while with
  writetext
]])

local ORACLE = set([[
  access add all alter and any as asc audit between by char check cluster column comment compress
  connect create current date decimal default delete desc distinct drop else exclusive exists file
  float for from grant group having identified immediate in increment index initial insert integer
  intersect into is level like lock long maxextents minus mlslabel mode modify noaudit nocompress
  not nowait null number of offline on online option or order pctfree prior public raw rename
  resource revoke row rowid rownum rows select session set share size smallint start successful
  synonym sysdate table then to trigger uid union unique update user validate values varchar
  varchar2 view whenever where with
]])

M.WORDS = {
  h2 = H2,
  hsqldb = H2,
  postgresql = POSTGRESQL,
  mysql = MYSQL,
  mariadb = MYSQL,
  sqlserver = SQLSERVER,
  oracle = ORACLE,
}

M.NAMES = {
  h2 = 'H2',
  hsqldb = 'HSQLDB',
  postgresql = 'PostgreSQL',
  mysql = 'MySQL',
  mariadb = 'MariaDB',
  sqlserver = 'SQL Server',
  oracle = 'Oracle',
}

---Whether a name is already quoted, like `"year"` or `` `year` ``.
---@param name string
---@return boolean
function M.is_quoted(name)
  return name:match('^".*"$') ~= nil or name:match('^`.*`$') ~= nil or name:match('^%[.*%]$') ~= nil
end

---The databases among `dialects` that reject `name` as a bare identifier.
---@param name string
---@param dialects string[]
---@return string[] names Display names, like `H2`.
function M.rejected_by(name, dialects)
  local out = {}

  if M.is_quoted(name) then
    return out
  end

  for _, d in ipairs(dialects) do
    local words = M.WORDS[d]

    if words and words[name:lower()] then
      table.insert(out, M.NAMES[d] or d)
    end
  end

  return out
end

---A name quoted the way Hibernate passes it through: a Java string with
---escaped double quotes, like `"\"year\""`, works on every database.
---@param name string
---@return string
function M.quoted_for_java(name)
  return '\\"' .. name .. '\\"'
end

return M
