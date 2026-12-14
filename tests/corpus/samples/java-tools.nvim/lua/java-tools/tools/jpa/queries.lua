---@mod java-tools.tools.jpa.queries queries inside Java source
---
---@brief [[
---Finds the JPQL and SQL written in Java strings, by where the string is:
---
---  JPQL  @Query, @NamedQuery, createQuery, createSelectionQuery, createMutationQuery
---  SQL   @NativeQuery, @NamedNativeQuery, @Query(nativeQuery = true), createNativeQuery,
---        @Formula, @Sql(statements = ...), JdbcTemplate and NamedParameterJdbcTemplate
---        calls, JdbcClient.sql(...), and @Query in Spring Data JDBC projects
---
---It also finds the names passed to createNamedQuery, which point at a @NamedQuery.
---
---A query made of several concatenated literals or a text block counts as one. Results
---are cached per buffer change.
---@brief ]]

local literals = require('java-tools.java.literals')
local scanner = require('java-tools.java.scanner')

local M = {}

---@class java-tools.jpa.Query
---@field text string
---@field native boolean SQL rather than JPQL.
---@field strings java-tools.java.Token[]
---@field kind string Query, NamedQuery, createQuery, jdbc, named-ref, ...
---@field method? string Name of the repository method it sits on.

---@class java-tools.jpa.FindOpts
---@field query_is_sql? boolean @Query holds SQL, as in Spring Data JDBC projects.
---@field skip_query? boolean @Query belongs to a store whose queries are not checked.

local ANNOTATIONS = {
  Query = 'value',
  NamedQuery = 'query',
  NativeQuery = 'value',
  NamedNativeQuery = 'query',
  Formula = 'value',
}

-- Stores whose own @Query holds something other than JPQL: SQL for the relational ones,
-- JSON, Cypher or CQL for the rest, which no check here reads.
local QUERY_STORES = {
  jdbc = 'sql',
  r2dbc = 'sql',
  mongodb = false,
  neo4j = false,
  cassandra = false,
  elasticsearch = false,
  couchbase = false,
  redis = false,
}

local NATIVE_ANNOTATIONS = { NativeQuery = true, NamedNativeQuery = true, Formula = true }

local CALLS =
  { createQuery = false, createNativeQuery = true, createSelectionQuery = false, createMutationQuery = false }

-- Methods of JdbcTemplate, NamedParameterJdbcTemplate and their interfaces whose first
-- argument is SQL.
local JDBC_CALLS = {
  query = true,
  queryForObject = true,
  queryForList = true,
  queryForMap = true,
  queryForRowSet = true,
  queryForStream = true,
  update = true,
  batchUpdate = true,
  execute = true,
}

local JDBC_TYPES = {
  JdbcTemplate = true,
  JdbcOperations = true,
  NamedParameterJdbcTemplate = true,
  NamedParameterJdbcOperations = true,
  JdbcClient = true,
}

---@type table<integer, { analysis: java-tools.java.Analysis, sql: boolean, queries: java-tools.jpa.Query[] }>
local cache = require('java-tools.core.server').track {}

---String tokens of a value from toks[i] up to `,` or `)` at depth 0.
local function collect(toks, i)
  local strings = {}
  local depth = 0

  while toks[i] do
    local t = toks[i]

    if t.t == 'op' and (t.v == '(' or t.v == '{') then
      depth = depth + 1
    elseif t.t == 'op' and (t.v == ')' or t.v == '}') then
      if depth == 0 then
        break
      end

      depth = depth - 1
    elseif t.t == 'op' and t.v == ',' and depth == 0 then
      break
    elseif t.t == 'string' or t.t == 'text' then
      strings[#strings + 1] = t
    end

    i = i + 1
  end

  return strings, i
end

---Each element of an array value `{ "a", "b" + "c" }` from toks[i], or the single value.
local function collect_each(toks, i)
  if not (toks[i] and toks[i].v == '{') then
    local strings, close = collect(toks, i)
    return { strings }, close
  end

  local out = {}
  i = i + 1

  while toks[i] and toks[i].v ~= '}' do
    local strings, stop = collect(toks, i)
    out[#out + 1] = strings
    i = toks[stop] and toks[stop].v == ',' and stop + 1 or stop
  end

  return out, i + 1
end

---Names declared with a JDBC type anywhere in the text: fields, parameters and locals.
local function jdbc_names(toks)
  local names = {}

  for i = 1, #toks - 1 do
    local t, nx = toks[i], toks[i + 1]

    if t.t == 'ident' and JDBC_TYPES[t.v] and nx.t == 'ident' then
      names[nx.v] = true
    end
  end

  return names
end

---Whether the receiver of the call at toks[i] is a JDBC template or client.
local function jdbc_receiver(toks, i, names)
  local dot, recv = toks[i - 1], toks[i - 2]

  if not (dot and dot.v == '.' and recv and recv.t == 'ident') then
    return false
  end

  local lower = recv.v:lower()

  return names[recv.v] == true
    or lower:match('jdbctemplate$') ~= nil
    or lower:match('jdbcclient$') ~= nil
    or lower:match('jdbcoperations$') ~= nil
end

local function query(strings, fields)
  return vim.tbl_extend('force', { text = literals.text(strings), strings = strings }, fields)
end

---The method an annotation that ends at toks[close] sits on.
local function method_after(toks, close)
  local k = close + 1

  while toks[k] and k < close + 40 do
    if toks[k].t == 'ident' and toks[k + 1] and toks[k + 1].v == '(' and toks[k - 1] and toks[k - 1].v ~= '@' then
      return toks[k].v
    end

    k = k + 1
  end
end

---Reads the annotation at toks[i] and adds its queries. Returns where scanning resumes.
local function read_annotation(toks, i, queries, opts)
  local name = toks[i].v
  local key = ANNOTATIONS[name]
  local native = NATIVE_ANNOTATIONS[name] == true or (name == 'Query' and opts.query_is_sql == true)
  local j = i + 2
  local strings = {}
  local close

  if toks[j] and toks[j].t == 'ident' and toks[j + 1] and toks[j + 1].v == '=' then
    local depth = 0

    while toks[j] do
      local x = toks[j]

      if x.v == '(' then
        depth = depth + 1
      elseif x.v == ')' then
        if depth == 0 then
          break
        end

        depth = depth - 1
      end

      if depth == 0 and x.t == 'ident' and toks[j + 1] and toks[j + 1].v == '=' then
        if x.v == key then
          strings = collect(toks, j + 2)
        elseif x.v == 'nativeQuery' and toks[j + 2] and toks[j + 2].v == 'true' then
          native = true
        end
      end

      j = j + 1
    end

    close = j
  else
    strings, close = collect(toks, j)
  end

  if #strings > 0 then
    queries[#queries + 1] = query(strings, { native = native, kind = name, method = method_after(toks, close) })
  end

  return close + 1
end

---Reads @Sql(statements = ...) at toks[i]. Every statement is its own query.
local function read_sql_annotation(toks, i, queries)
  local j = i + 2
  local depth = 0

  while toks[j] do
    local x = toks[j]

    if x.v == '(' then
      depth = depth + 1
    elseif x.v == ')' then
      if depth == 0 then
        break
      end

      depth = depth - 1
    end

    if depth == 0 and x.v == 'statements' and toks[j + 1] and toks[j + 1].v == '=' then
      local each, stop = collect_each(toks, j + 2)

      for _, strings in ipairs(each) do
        if #strings > 0 then
          queries[#queries + 1] = query(strings, { native = true, kind = 'Sql' })
        end
      end

      j = stop
    else
      j = j + 1
    end
  end

  return j + 1
end

---What @Query holds in a file, by the store its import names: 'sql', false for a store
---whose queries are not SQL or JPQL, nil for JPQL.
---@param toks java-tools.java.Token[]
---@return 'sql'|false|nil
local function query_store(toks)
  for i = 1, #toks - 1 do
    local t = toks[i]

    if t.t == 'ident' and t.v == 'import' then
      local parts, k = {}, i + 1

      while toks[k] and toks[k].v ~= ';' do
        if toks[k].t == 'ident' then
          parts[#parts + 1] = toks[k].v
        end

        k = k + 1
      end

      if parts[3] == 'data' and parts[#parts] == 'Query' and QUERY_STORES[parts[4]] ~= nil then
        return QUERY_STORES[parts[4]]
      end
    elseif t.t == 'ident' and (t.v == 'class' or t.v == 'interface') then
      return nil
    end
  end
end

---Finds queries in Java text.
---@param text string
---@param opts? java-tools.jpa.FindOpts
---@param tokens? java-tools.java.Token[] Tokens of `text`, when they are already at hand.
---@return java-tools.jpa.Query[]
function M.find(text, opts, tokens)
  opts = opts or {}
  local toks = tokens or scanner.tokenize(text)
  local names = jdbc_names(toks)
  local queries = {}
  local n = #toks
  local i = 1
  local store = query_store(toks)

  if store ~= nil then
    opts = vim.tbl_extend('force', opts, { query_is_sql = store == 'sql', skip_query = store == false })
  end

  while i <= n do
    local t = toks[i]
    local at = toks[i - 1] and toks[i - 1].v == '@'
    local open = toks[i + 1] and toks[i + 1].v == '('

    if t.t == 'ident' and at and open and t.v == 'Query' and opts.skip_query then
      i = i + 1
    elseif t.t == 'ident' and at and open and ANNOTATIONS[t.v] then
      i = read_annotation(toks, i, queries, opts)
    elseif t.t == 'ident' and at and open and t.v == 'Sql' then
      i = read_sql_annotation(toks, i, queries)
    elseif t.t == 'ident' and open and CALLS[t.v] ~= nil then
      local strings, close = collect(toks, i + 2)

      if #strings > 0 then
        queries[#queries + 1] = query(strings, { native = CALLS[t.v], kind = t.v })
      end

      i = close + 1
    elseif t.t == 'ident' and open and t.v == 'createNamedQuery' then
      local strings, close = collect(toks, i + 2)

      if #strings > 0 then
        queries[#queries + 1] = query(strings, { native = false, kind = 'named-ref' })
      end

      i = close + 1
    elseif t.t == 'ident' and open and (JDBC_CALLS[t.v] or t.v == 'sql') and jdbc_receiver(toks, i, names) then
      local strings, close = collect(toks, i + 2)

      -- Only a literal first argument is SQL. A variable or a builder call is not ours.
      if #strings > 0 and toks[i + 2] and (toks[i + 2].t == 'string' or toks[i + 2].t == 'text') then
        queries[#queries + 1] = query(strings, { native = true, kind = 'jdbc' })
      end

      i = close + 1
    else
      i = i + 1
    end
  end

  return queries
end

---Queries of a buffer, found once per text.
---@param buf integer
---@param opts? java-tools.jpa.FindOpts
---@return java-tools.jpa.Query[], integer[] line_starts
function M.of_buffer(buf, opts)
  local sql = opts ~= nil and opts.query_is_sql == true
  local analysis = require('java-tools.java.analysis').of(buf)
  local c = cache[buf]

  if not (c and c.analysis == analysis and c.sql == sql) then
    c = { analysis = analysis, sql = sql, queries = M.find(analysis.text, opts, analysis.tokens) }
    cache[buf] = c
  end

  return c.queries, analysis.starts
end

---Buffer offset (1-based) of a query offset.
---@param q java-tools.jpa.Query
---@param offset integer 1-based in q.text
---@return integer
function M.to_buffer(q, offset)
  return literals.to_buffer(q.strings, offset)
end

---The query under a buffer offset and the offset inside it, or nil.
---@param buf integer
---@param pos integer 1-based buffer offset of the cursor
---@param opts? java-tools.jpa.FindOpts
---@return java-tools.jpa.Query|nil, integer|nil
function M.at(buf, pos, opts)
  for _, q in ipairs((M.of_buffer(buf, opts))) do
    local off = literals.offset(q.strings, pos)

    if off then
      return q, off
    end
  end
end

return M
