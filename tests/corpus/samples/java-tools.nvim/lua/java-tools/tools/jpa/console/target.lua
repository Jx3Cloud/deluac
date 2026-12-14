---@mod java-tools.tools.jpa.console.target what the cursor points at
---
---@brief [[
---Works out which query to run from the cursor: a JPQL or HQL string (`@Query`,
---`@NamedQuery`, `createQuery`), a `createNamedQuery("Book.byTitle")` name, or a Spring Data
---repository method, which runs its `@Query`, its named query or the JPQL of its name.
---@brief ]]

local derive = require('java-tools.tools.jpa.console.derive')
local named = require('java-tools.tools.jpa.named')
local params = require('java-tools.tools.jpa.console.params')
local queries = require('java-tools.tools.jpa.queries')

local M = {}

---@class java-tools.jpa.Target
---@field jpql string
---@field params java-tools.jpa.Param[]
---@field id string Identifies the query for remembered values.
---@field title string
---@field limit? integer

---The repository of a buffer and the method the cursor is on, with its annotations.
---@param model java-tools.index.Model
---@param path string
---@param row integer 0-based
---@return table|nil repo, java-tools.java.Method|nil method
local function method_at(model, path, row)
  for _, repo in ipairs(model.repositories) do
    if repo.path == path then
      for _, m in ipairs(repo.type.methods) do
        local first = m.row

        for _, ann in ipairs(m.annotations) do
          first = math.min(first, ann.row)
        end

        if row >= first and row <= m.row then
          return repo, m
        end
      end

      return repo
    end
  end
end

---@param repo table|nil
---@param name string|nil
---@return java-tools.java.Method|nil
local function method_named(repo, name)
  for _, m in ipairs(repo and name and repo.type.methods or {}) do
    if m.name == name then
      return m
    end
  end
end

---@param jpql string
---@param method java-tools.java.Method|nil
---@return java-tools.jpa.Param[]
local function params_of(jpql, method)
  local list = params.of_jpql(jpql)

  return method and params.typed(list, method) or list
end

---@param path string
---@param key string
---@param jpql string
---@return string
local function id_of(path, key, jpql)
  return path .. '#' .. (key or vim.fn.sha256(jpql):sub(1, 12))
end

---The target of a query found in a string.
---@param model java-tools.index.Model
---@param q java-tools.jpa.Query
---@param path string
---@param repo table|nil
---@return java-tools.jpa.Target|nil, string|nil err
local function from_query(model, q, path, repo)
  local jpql, native = q.text, q.native
  local title = q.method or q.kind

  if q.kind == 'named-ref' then
    local nq = named.all(model)[q.text]

    if not nq then
      return nil, ("There is no named query '%s' in this project"):format(q.text)
    end

    jpql, native, title = nq.query, nq.native, nq.name
  end

  if native then
    return nil, 'This is native SQL. Run it from the database console with :Java database console'
  end

  return {
    jpql = jpql,
    params = params_of(jpql, method_named(repo, q.method)),
    id = id_of(path, q.method or title, jpql),
    title = title,
  }
end

---The target of a repository method without a string under the cursor.
---@param model java-tools.index.Model
---@param repo table
---@param method java-tools.java.Method
---@param path string
---@param buf integer
---@return java-tools.jpa.Target|nil, string|nil err
local function from_method(model, repo, method, path, buf)
  local ent = model.entities[repo.entity or '']

  if not ent then
    return nil, 'The entity of this repository is not in the project'
  end

  for _, q in ipairs((queries.of_buffer(buf))) do
    if q.method == method.name and not q.native then
      return from_query(model, q, path, repo)
    end
  end

  local nq = named.for_method(model, ent, method.name)

  if nq then
    return from_query(model, { text = nq.name, kind = 'named-ref', method = method.name }, path, repo)
  end

  local d, err = derive.jpql(model, ent, method.name)

  if not d then
    return nil, err
  end

  return {
    jpql = d.jpql,
    params = params.positional(d.labels, method),
    id = id_of(path, method.name, d.jpql),
    title = method.name,
    limit = d.limit,
  }
end

---What to run for the cursor of a Java buffer.
---@param buf integer
---@param row integer 0-based
---@param col integer 0-based byte column
---@param model java-tools.index.Model
---@return java-tools.jpa.Target|nil, string|nil err
function M.at(buf, row, col, model)
  local path = vim.api.nvim_buf_get_name(buf)
  local repo, method = method_at(model, path, row)
  local q = queries.at(buf, vim.fn.line2byte(row + 1) + col)

  if q then
    return from_query(model, q, path, repo)
  end

  if method then
    return from_method(model, repo, method, path, buf)
  end

  return nil, 'Put the cursor on a JPQL string or on a Spring Data repository method'
end

return M
