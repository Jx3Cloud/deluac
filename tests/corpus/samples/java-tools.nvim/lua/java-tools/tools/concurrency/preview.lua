---@mod java-tools.tools.concurrency.preview --enable-preview in the build
---
---@brief [[
---Whether a project's build turns on preview features for the compiler and for the JVMs
---that run tests and the app, read from its build files. Maven counts the compiler's
---`enablePreview` and `compilerArgs`, and `argLine` or `jvmArguments` for runs. Gradle
---counts a `compilerArgs` line and a `jvmArgs` line with the flag.
---
---`javac` accepts `--enable-preview` only with `--release` set to the JDK's own version,
---so a project on Java 25 needs JDK 25 to compile.
---@brief ]]

local M = {}

M.FLAG = '--enable-preview'

---@class java-tools.concurrency.Preview
---@field compile boolean The compiler gets the flag.
---@field run boolean Tests and the app get it.

---Contents of the elements named `tag` in `text`.
---@param text string
---@param tag string
---@return string[]
local function elements(text, tag)
  local out = {}

  for body in text:gmatch('<' .. tag .. '>(.-)</' .. tag .. '>') do
    out[#out + 1] = body
  end

  return out
end

---@param list string[]
---@return boolean
local function has_flag(list)
  for _, s in ipairs(list) do
    if s:find(M.FLAG, 1, true) then
      return true
    end
  end

  return false
end

---@param text string
---@return java-tools.concurrency.Preview
local function maven(text)
  local compile = text:find('enablePreview>%s*true')
  local compiler_args = vim.list_extend(elements(text, 'compilerArgs'), elements(text, 'compilerArgument'))

  local run_args = vim.list_extend(elements(text, 'argLine'), elements(text, 'jvmArguments'))
  vim.list_extend(run_args, elements(text, 'spring%-boot%.run%.jvmArguments'))

  return { compile = compile ~= nil or has_flag(compiler_args), run = has_flag(run_args) }
end

---@param text string
---@return java-tools.concurrency.Preview
local function gradle(text)
  local out = { compile = false, run = false }

  for line in text:gmatch('[^\n]+') do
    if line:find(M.FLAG, 1, true) then
      if line:find('compilerArgs', 1, true) or line:find('compilerArgumentProviders', 1, true) then
        out.compile = true
      elseif line:find('jvmArgs', 1, true) or line:find('jvmArgumentProviders', 1, true) then
        out.run = true
      end
    end
  end

  return out
end

---What the build of `project` turns on. Both false when there is no build file.
---@param project java-tools.Project
---@return java-tools.concurrency.Preview
function M.state(project)
  if project.build == 'maven' then
    return maven(project.text)
  elseif project.build == 'gradle' then
    return gradle(project.text)
  end

  return { compile = false, run = false }
end

---Whether the project's build enables preview features for the compiler.
---@param root string
---@return boolean
function M.enabled(root)
  return M.state(require('java-tools.core.project').get(root)).compile
end

---Adds `--enable-preview` to the JVM arguments `vm` when the build compiles with
---preview features and `vm` doesn't have the flag, so a run or test JVM can load
---the classes. Gives `vm` back.
---@param root string
---@param vm string[]
---@return string[]
function M.extend(root, vm)
  if M.enabled(root) and not vim.list_contains(vm, M.FLAG) then
    table.insert(vm, 1, M.FLAG)
  end

  return vm
end

return M
