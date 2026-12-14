---@mod java-tools.java.index.repositories Spring Data repositories of a project
---
---@brief [[
---Finds the Spring Data repositories a project declares, whatever the store and however
---they reach a Spring Data interface: directly (`extends JpaRepository<Book, Long>`),
---through a base interface of the project (`extends BaseRepository<Book, Long>`, where
---the base is marked `@NoRepositoryBean`), or with no base at all through
---`@RepositoryDefinition(domainClass = Book.class, idClass = Long.class)`.
---
---Interfaces marked `@NoRepositoryBean` are bases, never repositories themselves.
---@brief ]]

local scanner = require('java-tools.java.scanner')

local M = {}

---@class java-tools.index.Repository
---@field type java-tools.java.Type
---@field path string
---@field file java-tools.java.File
---@field entity? string Simple name of the domain type.
---@field id? string Simple name of the id type.
---@field reactive boolean Whether its methods return publishers instead of waiting.

-- Spring Data interfaces a repository extends, by store. True marks the reactive ones.
local BASES = {
  Repository = false,
  CrudRepository = false,
  ListCrudRepository = false,
  PagingAndSortingRepository = false,
  ListPagingAndSortingRepository = false,
  JpaRepository = false,
  JdbcRepository = false,
  MongoRepository = false,
  ElasticsearchRepository = false,
  CassandraRepository = false,
  Neo4jRepository = false,
  CouchbaseRepository = false,
  KeyValueRepository = false,
  RevisionRepository = false,
  ReactiveCrudRepository = true,
  ReactiveSortingRepository = true,
  R2dbcRepository = true,
  ReactiveMongoRepository = true,
  ReactiveCassandraRepository = true,
  ReactiveNeo4jRepository = true,
  ReactiveElasticsearchRepository = true,
  ReactiveCouchbaseRepository = true,
  CoroutineCrudRepository = true,
  CoroutineSortingRepository = true,
}

---The simple name of a class literal, `Book.class` gives Book.
---@param ann java-tools.java.Annotation
---@param key string
---@return string|nil
local function class_arg(ann, key)
  local text = scanner.arg_text(ann, key)
  return text and scanner.simple((text:gsub('%.class$', '')))
end

---A type argument passed through a base, with the base's own parameters replaced by
---what the child gave them.
---@param arg string|nil As the base passed it on.
---@param generics string[] The base's type parameters.
---@param given string[] What the child wrote for them.
---@return string|nil
local function substitute(arg, generics, given)
  for i, name in ipairs(generics) do
    if arg == name then
      return given[i] and scanner.simple(given[i])
    end
  end

  return arg
end

---Repository facts of an interface, memoized. Bases in the project are found by their
---simple name.
---@param interfaces table<string, java-tools.java.Type>
---@return fun(t: java-tools.java.Type, seen?: table): { entity?: string, id?: string, reactive: boolean }|nil
local function resolver(interfaces)
  local memo = {}

  local function resolve(t, seen)
    if memo[t] ~= nil then
      return memo[t] or nil
    end

    seen = seen or {}

    if seen[t] then
      return nil
    end

    seen[t] = true
    local found
    local def = scanner.find(t.annotations, 'RepositoryDefinition')

    if def then
      found = { entity = class_arg(def, 'domainClass'), id = class_arg(def, 'idClass'), reactive = false }
    end

    for _, ext in ipairs(t.extends) do
      if found then
        break
      end

      local raw, args = scanner.type_args(ext)
      local simple = scanner.simple(raw)

      if BASES[simple] ~= nil then
        found = {
          entity = args[1] and scanner.simple(args[1]),
          id = args[2] and scanner.simple(args[2]),
          reactive = BASES[simple],
        }
      elseif interfaces[simple] then
        local base = resolve(interfaces[simple], seen)
        local generics = interfaces[simple].generics or {}

        if base then
          found = {
            entity = substitute(base.entity, generics, args),
            id = substitute(base.id, generics, args),
            reactive = base.reactive,
          }
        end
      end
    end

    memo[t] = found or false

    return found
  end

  return resolve
end

---The repositories among the given files.
---@param entries { path: string, file: java-tools.java.File }[]
---@return java-tools.index.Repository[]
function M.find(entries)
  local interfaces, order = {}, {}

  for _, entry in ipairs(entries) do
    for _, t in ipairs(entry.file.all_types) do
      if t.kind == 'interface' then
        interfaces[t.name] = interfaces[t.name] or t
        order[#order + 1] = { type = t, file = entry.file, path = entry.path }
      end
    end
  end

  local resolve = resolver(interfaces)
  local out = {}

  for _, it in ipairs(order) do
    local facts = not scanner.find(it.type.annotations, 'NoRepositoryBean') and resolve(it.type)

    if facts then
      out[#out + 1] = {
        type = it.type,
        path = it.path,
        file = it.file,
        entity = facts.entity,
        id = facts.id,
        reactive = facts.reactive,
      }
    end
  end

  return out
end

return M
