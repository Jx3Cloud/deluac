---@mod java-tools.tools.gradle.script.variables versions kept in variables
---
---@brief [[
---Finds the variables a build script can use for versions, and edits the line that
---defines one, so an upgrade changes the definition and not the reference.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---@class java-tools.gradle.Variable
---@field name string
---@field value string
---@field file string
---@field row integer 0-based

---Version variables a script can use, by name.
---@param file string build script
---@param root string
---@return table<string, java-tools.gradle.Variable>
function M.variables(file, root)
  local vars = {}

  local function add(name, value, f, row)
    if not vars[name] then
      vars[name] = { name = name, value = value, file = f, row = row }
    end
  end

  local function scan(f)
    local text = util.file_text(f)

    if not text then
      return
    end

    local in_ext = false

    for i, line in ipairs(util.lines(text)) do
      local row = i - 1
      local name, value = line:match('^%s*va[lr]%s+([%w_]+)%s*=%s*"([^"$]+)"')

      if not name then
        name, value = line:match('^%s*def%s+([%w_]+)%s*=%s*[\'"]([^\'"$]+)[\'"]')
      end

      if not name then
        name, value = line:match('extra%[%s*"([%w_.]+)"%s*%]%s*=%s*"([^"$]+)"')
      end

      if not name then
        name, value = line:match('extra%.set%(%s*"([%w_.]+)"%s*,%s*"([^"$]+)"')
      end

      if not name then
        name, value = line:match('^%s*ext%.([%w_]+)%s*=%s*[\'"]([^\'"$]+)[\'"]')
      end

      if line:match('^%s*ext%s*{') then
        in_ext = true
      elseif in_ext and line:match('^%s*}') then
        in_ext = false
      elseif in_ext and not name then
        name, value = line:match('^%s*([%w_]+)%s*=%s*[\'"]([^\'"$]+)[\'"]')
      end

      if name and value then
        add(name, value, f, row)
      end
    end
  end

  scan(file)

  for _, name in ipairs { 'build.gradle.kts', 'build.gradle' } do
    local root_script = vim.fs.joinpath(root, name)

    if root_script ~= file and util.exists(root_script) then
      scan(root_script)
    end
  end

  local props = vim.fs.joinpath(root, 'gradle.properties')
  local text = util.read_file(props)

  for i, line in ipairs(text and util.lines(text) or {}) do
    local name, value = line:match('^%s*([%w_.%-]+)%s*[=:]%s*(%S.-)%s*$')

    if name and not line:match('^%s*#') then
      add(name, value, props, i - 1)
    end
  end

  return vars
end

---The variable a version string refers to, like `$x`, `${x}` or `${property("x")}`.
---@param version string
---@param vars table<string, java-tools.gradle.Variable>
---@return java-tools.gradle.Variable|nil
function M.variable_of(version, vars)
  local name = version:match('^%$([%w_]+)$')
    or version:match('^%${([%w_]+)}$')
    or version:match('^%${%s*property%(%s*"([%w_.]+)"%s*%)%s*}$')
    or version:match('^%${%s*project%.property%(%s*"([%w_.]+)"%s*%)%s*}$')
    or version:match('^%${%s*extra%[%s*"([%w_.]+)"%s*%]%s*}$')
    or version:match('^%${%s*rootProject%.extra%[%s*"([%w_.]+)"%s*%]%s*}$')

  return name and vars[name] or nil
end

---Edit that sets a variable to a new value, keeping the rest of its line.
---@param var java-tools.gradle.Variable
---@param value string
---@return java-tools.pom.Edit|nil
function M.set_variable(var, value)
  local line = util.lines(util.file_text(var.file) or '')[var.row + 1]

  if not line then
    return nil
  end

  local s, e = line:find(var.value, 1, true)

  if not s then
    return nil
  end

  return { row = var.row, del = 1, lines = { line:sub(1, s - 1) .. value .. line:sub(e + 1) } }
end

return M
