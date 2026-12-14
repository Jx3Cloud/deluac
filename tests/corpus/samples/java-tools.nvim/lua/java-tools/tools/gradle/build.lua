---@mod java-tools.tools.gradle.build build.gradle editing
---
---@brief [[
---Reads and edits dependencies in build.gradle (Groovy) and build.gradle.kts (Kotlin),
---line by line, so comments and layout stay. Version catalogs are in
---|java-tools.tools.gradle.toml|. Edits use the |java-tools.pom.Edit| shape.
---@brief ]]

local M = {}

M.CONFIGURATIONS = {
  'implementation',
  'api',
  'compileOnly',
  'runtimeOnly',
  'testImplementation',
  'testCompileOnly',
  'testRuntimeOnly',
  'annotationProcessor',
  'testAnnotationProcessor',
  'developmentOnly',
  'compile',
  'testCompile',
}

---@class java-tools.gradle.Dep
---@field conf string
---@field g string|nil
---@field a string|nil
---@field v string|nil
---@field alias string|nil version catalog accessor, like `libs.x.y`
---@field project string|nil `:core` for `project(":core")`
---@field platform boolean|nil declared with platform() or enforcedPlatform()
---@field row integer 0-based line
---@field line string

---Strips `//` comments that are not inside quotes.
---@param line string
---@return string
local function code_of(line)
  local out, quote = {}, nil
  local i = 1

  while i <= #line do
    local c = line:sub(i, i)

    if quote then
      if c == quote then
        quote = nil
      end
    elseif c == '"' or c == "'" then
      quote = c
    elseif c == '/' and line:sub(i + 1, i + 1) == '/' then
      break
    end

    out[#out + 1] = c
    i = i + 1
  end

  return table.concat(out)
end

---Coordinates in map notation: `group: 'g', name: 'a', version: 'v'`.
---@param rest string
---@return string|nil g, string|nil a, string|nil v
local function map_notation(rest)
  local g = rest:match('group%s*[:=]%s*["\']([^"\']+)')
  local a = rest:match('name%s*[:=]%s*["\']([^"\']+)')

  if g and a then
    return g, a, rest:match('version%s*[:=]%s*["\']([^"\']+)')
  end
end

---The string literal at the start of `text`, keeping `${...}` templates whole even when
---they hold quotes, like `"g:a:${property("v")}"`.
---@param text string
---@return string|nil
local function leading_string(text)
  local quote = text:sub(1, 1)

  if quote ~= '"' and quote ~= "'" then
    return nil
  end

  local i, depth = 2, 0

  while i <= #text do
    local c = text:sub(i, i)

    if c == '$' and text:sub(i + 1, i + 1) == '{' then
      depth = depth + 1
      i = i + 1
    elseif c == '}' and depth > 0 then
      depth = depth - 1
    elseif c == quote and depth == 0 then
      return text:sub(2, i - 1)
    end

    i = i + 1
  end
end

---Reads what follows a configuration name into a dependency, or nil.
---@param rest string
---@return table|nil
local function parse_notation(rest)
  rest = rest:gsub('^%(%s*', '')

  local wrapper, inner = rest:match('^(enforcedPlatform)%s*%(?%s*(.*)$')

  if not wrapper then
    wrapper, inner = rest:match('^(platform)%s*%(?%s*(.*)$')
  end

  if wrapper then
    local dep = parse_notation(inner)

    if dep then
      dep.platform = true
    end

    return dep
  end

  local path = rest:match('^project%s*%(?%s*["\']([^"\']+)["\']')

  if path then
    return { project = path }
  end

  local coord = leading_string(rest)

  if coord then
    local parts = vim.split(coord, ':', { plain = true })

    if #parts >= 2 then
      return { g = parts[1], a = parts[2], v = parts[3] }
    end

    return nil
  end

  local g, a, v = map_notation(rest)

  if g then
    return { g = g, a = a, v = v }
  end

  local alias = rest:match('^([%a_][%w_]*%.[%w%.%-_]+)')

  if alias then
    return { alias = alias }
  end
end

---Dependencies declared in a build script.
---@param lines string[]
---@return java-tools.gradle.Dep[]
function M.deps(lines)
  local out = {}

  for i, raw in ipairs(lines) do
    local line = code_of(raw)
    local conf, rest = line:match('^%s*([%a]+)%s*(.*)$')

    if conf and vim.list_contains(M.CONFIGURATIONS, conf) then
      local dep = parse_notation(rest)

      if dep then
        dep.conf, dep.row, dep.line = conf, i - 1, raw
        table.insert(out, dep)
      end
    end
  end

  return out
end

---Row range of the top-level `dependencies { }` block.
---@param lines string[]
---@return integer|nil open_row, integer|nil close_row 0-based
function M.dependencies_block(lines)
  local depth = 0
  local open_row

  for i, raw in ipairs(lines) do
    local line = code_of(raw)

    if not open_row and depth == 0 and line:match('^%s*dependencies%s*{') then
      open_row = i - 1
    end

    for c in line:gmatch('[{}]') do
      if c == '{' then
        depth = depth + 1
      else
        depth = depth - 1

        if open_row and depth == 0 then
          return open_row, i - 1
        end
      end
    end
  end

  return open_row, nil
end

---A dependency line in the script's own syntax.
---@param kotlin boolean
---@param conf string
---@param notation string `'g:a:v'` coordinate or catalog accessor like `libs.x`
---@param is_alias boolean
---@return string
function M.dep_line(kotlin, conf, notation, is_alias)
  if is_alias then
    return kotlin and (conf .. '(' .. notation .. ')') or (conf .. ' ' .. notation)
  end

  return kotlin and (conf .. '("' .. notation .. '")') or (conf .. " '" .. notation .. "'")
end

---Edit that adds a dependency line to the dependencies block, creating the block
---when missing. Returns nil when the coordinate or alias is already there.
---@param lines string[]
---@param kotlin boolean
---@param conf string
---@param notation string
---@param is_alias? boolean
---@return java-tools.pom.Edit|nil edit, string|nil why
function M.add(lines, kotlin, conf, notation, is_alias)
  for _, d in ipairs(M.deps(lines)) do
    if is_alias and d.alias == notation then
      return nil, notation .. ' is already a dependency'
    end

    if not is_alias and d.g and notation:find(d.g .. ':' .. d.a, 1, true) == 1 then
      local rest = notation:sub(#(d.g .. ':' .. d.a) + 1)

      if rest == '' or rest:sub(1, 1) == ':' then
        return nil, d.g .. ':' .. d.a .. ' is already a dependency'
      end
    end
  end

  local open_row, close_row = M.dependencies_block(lines)

  if open_row and close_row then
    -- Indent like the other entries, or one level in from the block.
    local indent

    for r = open_row + 1, close_row - 1 do
      local ws, word = lines[r + 1]:match('^(%s+)(%a)')

      if ws and word then
        indent = ws
        break
      end
    end

    indent = indent or ((lines[open_row + 1]:match('^%s*') or '') .. '    ')

    -- After the last line of the same configuration, else at the end of the block.
    local row = close_row

    for _, d in ipairs(M.deps(lines)) do
      if d.conf == conf and d.row > open_row and d.row < close_row then
        row = d.row + 1
      end
    end

    if open_row == close_row then
      -- dependencies { } on one line
      local base = lines[open_row + 1]:match('^%s*')
      return {
        row = open_row,
        del = 1,
        lines = {
          base .. 'dependencies {',
          base .. '    ' .. M.dep_line(kotlin, conf, notation, is_alias),
          base .. '}',
        },
      }
    end

    return { row = row, del = 0, lines = { indent .. M.dep_line(kotlin, conf, notation, is_alias) } }
  end

  return {
    row = #lines,
    del = 0,
    lines = { '', 'dependencies {', '    ' .. M.dep_line(kotlin, conf, notation, is_alias), '}' },
  }
end

---Edit that removes a declared dependency line.
---@param dep java-tools.gradle.Dep
---@return java-tools.pom.Edit
function M.remove(dep)
  return { row = dep.row, del = 1, lines = {} }
end

---Edit that changes the version in a coordinate string.
---@param dep java-tools.gradle.Dep
---@param version string
---@return java-tools.pom.Edit|nil
function M.set_version(dep, version)
  if not (dep.g and dep.v) then
    return nil
  end

  local old = dep.g .. ':' .. dep.a .. ':' .. dep.v
  local s, e = dep.line:find(old, 1, true)

  if not s then
    return nil
  end

  return {
    row = dep.row,
    del = 1,
    lines = { dep.line:sub(1, s - 1) .. dep.g .. ':' .. dep.a .. ':' .. version .. dep.line:sub(e + 1) },
  }
end

return M
