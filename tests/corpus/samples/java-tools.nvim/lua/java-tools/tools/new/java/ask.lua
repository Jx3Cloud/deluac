---@mod java-tools.tools.new.java.ask the questions of the new Java project wizard
---
---@brief [[
---One question at a time, with the plugin's pickers and inputs. Esc at any question stops
---the wizard before anything is written. An answer that is not valid is explained and asked
---again.
---
---  1. Build tool: Maven, Gradle with the Kotlin DSL, Gradle with the Groovy DSL
---  2. Shape: application, library, application and library, or several modules
---  3. Group id and base package, the package defaults to the group
---  4. Project name
---  5. For several modules: the libraries, the applications, and which libraries each uses
---  6. Java version, from the installed JDKs
---  7. The folder to create the project in
---@brief ]]

local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local model = require('java-tools.tools.new.java.model')

local M = {}

M.TOOLS = {
  { id = 'maven', label = 'Maven' },
  { id = 'gradle-kotlin', label = 'Gradle (Kotlin DSL)' },
  { id = 'gradle-groovy', label = 'Gradle (Groovy DSL)' },
}

M.SHAPES = {
  { id = 'app', label = 'Application', name = 'myapp' },
  { id = 'lib', label = 'Library', name = 'mylib' },
  { id = 'both', label = 'Application and library, the application uses the library', name = 'myproject' },
  { id = 'many', label = 'Several libraries and applications that use each other', name = 'myproject' },
}

-- The Java versions with long term support.
local LTS = { [8] = true, [11] = true, [17] = true, [21] = true, [25] = true }

---@param item { label: string }
---@return string
local function label(item)
  return item.label
end

---Asks for a line of text until `check` accepts it. Nil when the user cancels.
---@param prompt string
---@param default string
---@param check fun(value: string): boolean, string|nil
---@return string|nil
local function text(prompt, default, check)
  while true do
    local value = ui.input(prompt, default)

    if not value then
      return nil
    end

    local ok, err = check(value)

    if ok then
      return value
    end

    util.error(err)
    default = value
  end
end

---Asks for a list of module names.
---@param prompt string
---@param default string
---@return string[]|nil
local function names(prompt, default)
  local value = text(prompt .. ' (comma separated, - for none)', default, function(v)
    for _, name in ipairs(model.names(v)) do
      local ok, err = model.valid_name(name)

      if not ok then
        return false, err
      end
    end

    return true
  end)

  return value and model.names(value)
end

---The Java versions to offer, the default first: the newest LTS installed, then the rest, newest first.
---@param jdks java-tools.Jdk[]
---@return { major: integer, label: string }[]
function M.java_choices(jdks)
  local majors, seen = {}, {}

  for _, jdk in ipairs(jdks) do
    if jdk.major >= 8 and not seen[jdk.major] then
      seen[jdk.major] = true
      table.insert(majors, jdk.major)
    end
  end

  if #majors == 0 then
    majors = { 21, 17 }
  end

  table.sort(majors, function(a, b)
    return a > b
  end)

  local default = vim.iter(majors):find(function(major)
    return LTS[major]
  end) or majors[1]

  local out = { { major = default } }

  for _, major in ipairs(majors) do
    if major ~= default then
      table.insert(out, { major = major })
    end
  end

  for i, item in ipairs(out) do
    local notes = {}

    if LTS[item.major] then
      table.insert(notes, 'LTS')
    end

    if i == 1 then
      table.insert(notes, 'default')
    end

    item.label = ('Java %d%s'):format(item.major, #notes > 0 and (' (' .. table.concat(notes, ', ') .. ')') or '')
  end

  return out
end

---Whether a folder can hold the new project: it does not exist or is empty.
---@param dir string
---@return boolean
function M.usable(dir)
  if not util.exists(dir) then
    return true
  end

  return vim.fn.isdirectory(dir) == 1 and #vim.fn.readdir(dir) == 0
end

---Asks which libraries each module uses.
---@param modules java-tools.new.Module[]
local function ask_uses(modules)
  local libs = vim.tbl_filter(function(m)
    return m.kind == 'lib'
  end, modules)

  for _, m in ipairs(modules) do
    local choices = vim.tbl_filter(function(lib)
      return lib.name ~= m.name
    end, libs)

    if #choices > 0 then
      local picked = ui.pick_many(choices, ('Libraries %s uses'):format(m.name), function(lib)
        return lib.name
      end, function()
        return m.kind == 'app'
      end)

      if not picked then
        return false
      end

      m.uses = vim.tbl_map(function(lib)
        return lib.name
      end, picked)
    end
  end

  return true
end

---The modules of the shape.
---@param shape string
---@param name string project name
---@return java-tools.new.Module[]|nil
local function ask_modules(shape, name)
  if shape == 'app' or shape == 'lib' then
    return { { name = name, kind = shape, uses = {} } }
  end

  if shape == 'both' then
    return {
      { name = name .. '-core', kind = 'lib', uses = {} },
      { name = name .. '-app', kind = 'app', uses = { name .. '-core' } },
    }
  end

  local libs = names('Libraries', 'core')
  local apps = libs and names('Applications', 'app')

  if not apps then
    return nil
  end

  local modules = {}

  for _, lib in ipairs(libs) do
    table.insert(modules, { name = lib, kind = 'lib', uses = {} })
  end

  for _, app in ipairs(apps) do
    table.insert(modules, { name = app, kind = 'app', uses = {} })
  end

  return ask_uses(modules) and modules or nil
end

---Asks for the folder, until it is free to use.
---@param name string
---@return string|nil
local function ask_dir(name)
  local default = vim.fn.getcwd()

  while true do
    local parent = ui.input('Create in folder', default)

    if not parent then
      return nil
    end

    local dest = vim.fs.joinpath((vim.fn.fnamemodify(vim.fn.expand(parent), ':p'):gsub('/$', '')), name)

    if M.usable(dest) then
      return dest
    end

    util.error(dest .. ' already exists and is not empty. Pick another folder.')
    default = parent
  end
end

---Runs the wizard. Runs inside |java-tools.async| `run`.
---@return java-tools.new.Spec|nil spec nil when the user cancelled or the project cannot be made
function M.ask()
  local tool = ui.pick_one(M.TOOLS, 'Build tool', label)
  local shape = tool and ui.pick_one(M.SHAPES, 'What to create', label)

  local group = shape and text('Group id', 'com.example', model.valid_group)
  local pkg = group and text('Base package', model.package_of_group(group), model.valid_package)
  local name = pkg and text('Project name', shape.name, model.valid_name)
  local modules = name and ask_modules(shape.id, name)

  if not modules then
    return nil
  end

  local spec = { tool = tool.id, name = name, group = group, package = pkg, java = 0, dir = '', modules = modules }
  local _, err = model.build(spec)

  if err then
    util.error(err)
    return nil
  end

  local java = ui.pick_one(M.java_choices(require('java-tools.core.runtimes').find()), 'Java version', label)
  local dir = java and ask_dir(name)

  if not dir then
    return nil
  end

  spec.java, spec.dir = java.major, dir

  return spec
end

return M
