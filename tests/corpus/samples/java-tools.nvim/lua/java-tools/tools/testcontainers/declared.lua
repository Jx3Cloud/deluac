---@mod java-tools.tools.testcontainers.declared the containers a project declares
---
---@brief [[
---Reads the containers out of Java sources: `@Container` fields, container beans of a
---`@TestConfiguration`, the `@DynamicPropertySource` methods that feed Spring from them,
---and the `TestXxxApplication` classes that run the app with its containers.
---
---The scanner keeps declarations, not initializers, so each container's statement is
---read from the text: its image, exposed ports, environment and database settings.
---@brief ]]

local modules = require('java-tools.tools.testcontainers.modules')
local scanner = require('java-tools.java.scanner')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.tc.Container
---@field name string Field or bean method name.
---@field class string Type as written, like `PostgreSQLContainer<?>`.
---@field owner java-tools.java.Type
---@field path? string
---@field bean boolean Declared by a `@Bean` method, not a field.
---@field method? java-tools.java.Method The `@Bean` method of a bean.
---@field static boolean
---@field container? java-tools.java.Annotation `@Container`.
---@field connection? java-tools.java.Annotation `@ServiceConnection`.
---@field image? string
---@field image_s? integer First byte of the image text, in the file.
---@field image_e? integer Last byte of the image text.
---@field ports integer[] Ports the test exposes.
---@field settings table<string, string> `withDatabaseName`, `withUsername` and `withPassword`.
---@field env table<string, string> `withEnv`.
---@field kind? java-tools.tc.Kind
---@field s integer Where the declaration's name starts.
---@field e integer Last byte of its statement.

---@class java-tools.tc.DynamicSource
---@field method java-tools.java.Method
---@field annotation java-tools.java.Annotation
---@field owner java-tools.java.Type
---@field properties string[] Property names it registers.
---@field uses string[] Names it reads containers by.

---@class java-tools.tc.DevApp
---@field type java-tools.java.Type
---@field path? string
---@field main string Simple name of the application class it starts.
---@field configs string[] Simple names of the classes passed to `with`.

---@class java-tools.tc.Declared
---@field containers java-tools.tc.Container[]
---@field dynamic java-tools.tc.DynamicSource[]
---@field apps java-tools.tc.DevApp[]

---Text from `from` to the `;` that ends the statement, skipping strings and brackets.
---@param text string
---@param from integer
---@return integer last Byte of the `;`, or the end of the text.
local function statement_end(text, from)
  local depth, i = 0, from

  while i <= #text do
    local c = text:sub(i, i)

    if c == '"' then
      i = i + 1

      while i <= #text and text:sub(i, i) ~= '"' do
        i = i + (text:sub(i, i) == '\\' and 2 or 1)
      end
    elseif c == '(' or c == '{' then
      depth = depth + 1
    elseif c == ')' or c == '}' then
      depth = depth - 1
    elseif c == ';' and depth <= 0 then
      return i
    end

    i = i + 1
  end

  return #text
end

---Whether a type name is a container class.
---@param ty string|nil
---@return boolean
local function is_container(ty)
  local name = ty and scanner.simple(ty)

  return name ~= nil and name:match('Container$') ~= nil and not name:match('^Docker') and not name:match('^Compose')
end

---Integers listed in `withExposedPorts(5432, 80)`.
---@param stmt string
---@return integer[]
local function exposed_ports(stmt)
  local ports = {}

  for list in stmt:gmatch('withExposedPorts%(([^)]*)%)') do
    for n in list:gmatch('%d+') do
      ports[#ports + 1] = tonumber(n)
    end
  end

  return ports
end

---The image literal of a statement, and where it sits.
---@param stmt string
---@return string|nil image, integer|nil first, integer|nil last Offsets in the statement.
local function image_of(stmt)
  local patterns = {
    'DockerImageName%.parse%(%s*"()([^"]*)()"',
    'new%s+[%w_.]+%s*<[^>]*>%s*%(%s*"()([^"]*)()"',
    'new%s+[%w_.]+%s*%(%s*"()([^"]*)()"',
  }

  for _, p in ipairs(patterns) do
    local first, image, after = stmt:match(p)

    if first then
      return image, first, after - 1
    end
  end
end

---Fills the parts of a container that come from its statement.
---@param c java-tools.tc.Container
---@param stmt string
---@param base integer Byte of the file where `stmt` starts.
local function read_statement(c, stmt, base)
  local image, first, last = image_of(stmt)

  c.image = image
  c.image_s = first and base + first - 1
  c.image_e = last and base + last - 1
  c.ports = exposed_ports(stmt)
  c.env = {}
  c.settings = {}

  for k, v in stmt:gmatch('withEnv%(%s*"([^"]*)"%s*,%s*"([^"]*)"') do
    c.env[k] = v
  end

  for role, setter in pairs { database = 'withDatabaseName', username = 'withUsername', password = 'withPassword' } do
    c.settings[role] = stmt:match(setter .. '%(%s*"([^"]*)"')
  end

  c.kind = modules.kind(c.class, c.image)
end

---@param type java-tools.java.Type
---@param file java-tools.java.File
---@return boolean
function M.testcontainers_class(type, file)
  local t = type

  while t do
    if scanner.find(t.annotations, 'Testcontainers') then
      return true
    end

    local ext = scanner.find(t.annotations, 'ExtendWith')

    if ext and (scanner.arg_text(ext, 'value') or ''):find('Testcontainers', 1, true) then
      return true
    end

    local outer = t.outer
    t = nil

    for _, candidate in ipairs(file.all_types) do
      if outer and (candidate.qualified == outer or candidate.name == outer) then
        t = candidate
      end
    end
  end

  return false
end

---@param type java-tools.java.Type
---@param text string
---@param path? string
---@param out java-tools.tc.Container[]
local function type_containers(type, text, path, out)
  for _, f in ipairs(type.fields) do
    if is_container(f.type) then
      local e = statement_end(text, f.s)
      local c = {
        name = f.name,
        class = f.type,
        owner = type,
        path = path,
        bean = false,
        static = f.modifiers.static == true,
        container = scanner.find(f.annotations, 'Container'),
        connection = scanner.find(f.annotations, 'ServiceConnection'),
        s = f.s,
        e = e,
      }

      read_statement(c, text:sub(f.s, e), f.s)
      out[#out + 1] = c
    end
  end

  for _, m in ipairs(type.methods) do
    if m.body_s and is_container(m.type) and scanner.find(m.annotations, 'Bean') then
      local c = {
        name = m.name,
        class = m.type --[[@as string]],
        owner = type,
        path = path,
        bean = true,
        method = m,
        static = m.modifiers.static == true,
        connection = scanner.find(m.annotations, 'ServiceConnection'),
        s = m.s,
        e = m.body_e,
      }

      read_statement(c, text:sub(m.body_s, m.body_e), m.body_s)
      out[#out + 1] = c
    end
  end
end

---@param type java-tools.java.Type
---@param text string
---@param path? string
---@param out java-tools.tc.Declared
local function type_sources(type, text, path, out)
  for _, m in ipairs(type.methods) do
    local ann = scanner.find(m.annotations, 'DynamicPropertySource')

    if ann and m.body_s then
      local body = text:sub(m.body_s, m.body_e)
      local source = { method = m, annotation = ann, owner = type, properties = {}, uses = {} }

      for prop in body:gmatch('%.add%(%s*"([^"]*)"') do
        source.properties[#source.properties + 1] = prop
      end

      for name in body:gmatch('([%w_]+)%s*::') do
        source.uses[#source.uses + 1] = name
      end

      for name in body:gmatch('([%w_]+)%.[%w_]+%(') do
        source.uses[#source.uses + 1] = name
      end

      out.dynamic[#out.dynamic + 1] = source
    end

    local app = m.name == 'main' and m.body_s and text:sub(m.body_s, m.body_e)
    local main = app and app:match('SpringApplication%.from%(%s*([%w_]+)::main')

    if main then
      local configs = {}

      for list in app:gmatch('%.with%(([^)]*)%)') do
        for class in list:gmatch('([%w_]+)%.class') do
          configs[#configs + 1] = class
        end
      end

      out.apps[#out.apps + 1] = { type = type, path = path, main = main, configs = configs }
    end
  end
end

---What one file declares.
---@param text string
---@param file java-tools.java.File Scan of `text`.
---@param path? string
---@return java-tools.tc.Declared
function M.of_text(text, file, path)
  local out = { containers = {}, dynamic = {}, apps = {} }

  for _, type in ipairs(file.all_types) do
    type_containers(type, text, path, out.containers)
    type_sources(type, text, path, out)
  end

  return out
end

local cache = {} ---@type table<string, { generation: integer, value: java-tools.tc.Declared }>

---What a whole project declares, kept until its index changes.
---@param root string
---@return java-tools.tc.Declared
function M.of(root)
  local index = require('java-tools.java.index')
  local model = index.model(root)
  local generation = index.get(root).revision
  local hit = cache[root]

  if hit and hit.generation == generation then
    return hit.value
  end

  local all = { containers = {}, dynamic = {}, apps = {} }

  for path, file in pairs(model.files) do
    local found = M.of_text(util.file_text(path) or '', file, path)

    vim.list_extend(all.containers, found.containers)
    vim.list_extend(all.dynamic, found.dynamic)
    vim.list_extend(all.apps, found.apps)
  end

  table.sort(all.containers, function(a, b)
    return (a.path or '') .. a.name < (b.path or '') .. b.name
  end)

  cache[root] = { generation = generation, value = all }

  return all
end

return M
