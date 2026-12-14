---@mod java-tools.tools.run.source.features what a Java source file needs
---
---@brief [[
---Reads one Java file, and the files of its directory tree it uses, for what decides how it
---can run: a compact source file (methods or fields outside any class), the kind of `main`,
---`import module` declarations, `IO` and the sibling files it needs. Nothing runs and no
---JDK is asked; `source.versions` turns the answer into a Java version.
---@brief ]]

local scanner = require('java-tools.java.scanner')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.run.source.Features
---@field file string
---@field dir string The directory of the file, where the program runs.
---@field class string The class to launch, with its package.
---@field compact boolean Methods or fields outside any class.
---@field main 'classic'|'modern'|nil `public static void main(String[])`, any other main, or none.
---@field modules boolean Has `import module`.
---@field io boolean Uses `IO`, which Java 25 imports.
---@field first boolean The class is the first type of the file, which older launchers run.
---@field siblings string[] Other files of the directory tree it uses, directly or not.

local TYPE_KW = { class = true, interface = true, enum = true }

---Whether the identifier at `i` starts a type declaration.
---@param toks java-tools.java.Token[]
---@param i integer
---@return boolean
local function starts_type(toks, i)
  local t, nxt = toks[i], toks[i + 1]

  if TYPE_KW[t.v] then
    return true
  end

  return t.v == 'record' and nxt ~= nil and nxt.t == 'ident' and not TYPE_KW[nxt.v]
end

---Index after the `}` that closes the `{` at `i`.
---@param toks java-tools.java.Token[]
---@param i integer
---@return integer
local function skip_block(toks, i)
  local depth = 0

  while i <= #toks do
    local t = toks[i]

    if t.t == 'op' and t.v == '{' then
      depth = depth + 1
    elseif t.t == 'op' and t.v == '}' then
      depth = depth - 1

      if depth == 0 then
        return i + 1
      end
    end

    i = i + 1
  end

  return i
end

---Index after the `;` that ends the statement at `i`, braces of initializers skipped.
---@param toks java-tools.java.Token[]
---@param i integer
---@return integer
local function skip_statement(toks, i)
  while i <= #toks and not (toks[i].t == 'op' and toks[i].v == ';') do
    i = toks[i].t == 'op' and toks[i].v == '{' and skip_block(toks, i) or i + 1
  end

  return i + 1
end

---Heads of the declarations that stand outside any type, like `static void main(String[] a)`.
---@param toks java-tools.java.Token[]
---@return java-tools.java.Token[][]
function M.loose_members(toks)
  local heads = {}
  local i, n = 1, #toks

  while i <= n do
    local t = toks[i]

    if t.t == 'ident' and (t.v == 'package' or t.v == 'import') then
      while i <= n and not (toks[i].t == 'op' and toks[i].v == ';') do
        i = i + 1
      end

      i = i + 1
    else
      local head, type_decl, paren = {}, false, 0

      while i <= n do
        local k = toks[i]

        if k.t == 'op' and k.v == '(' then
          paren = paren + 1
        elseif k.t == 'op' and k.v == ')' then
          paren = paren - 1
        elseif k.t == 'op' and paren == 0 and (k.v == '{' or k.v == ';' or k.v == '=') then
          break
        elseif k.t == 'ident' and paren == 0 and starts_type(toks, i) then
          type_decl = true
        end

        table.insert(head, k)
        i = i + 1
      end

      local stop = toks[i]

      if stop and stop.v == '{' then
        i = skip_block(toks, i)
      else
        i = skip_statement(toks, i)
      end

      if #head > 0 and not type_decl then
        table.insert(heads, head)
      end
    end
  end

  return heads
end

---Whether a parameter type is `String[]` or `String...`.
---@param type_text string
---@return boolean
local function string_array(type_text)
  return type_text:match('^[%w.]*String%s*%[%s*%]$') ~= nil or type_text:match('^[%w.]*String%s*%.%.%.$') ~= nil
end

---Whether a loose declaration is a main method: `void main` with no parameter or a `String[]`.
---@param head java-tools.java.Token[]
---@return boolean
function M.loose_main(head)
  for i, t in ipairs(head) do
    if t.v == 'main' and head[i + 1] and head[i + 1].v == '(' and head[i - 1] and head[i - 1].v == 'void' then
      local params = {}
      local j = i + 2

      while head[j] and head[j].v ~= ')' do
        if head[j].v ~= 'final' then
          table.insert(params, head[j].v)
        end

        j = j + 1
      end

      local none = #params == 0

      -- The last token is the parameter name.
      table.remove(params)

      return none or string_array(table.concat(params))
    end
  end

  return false
end

---The kind of a main method of a class.
---@param method java-tools.java.Method
---@return 'classic'|'modern'|nil
function M.class_main(method)
  if method.name ~= 'main' or method.constructor or method.type ~= 'void' then
    return nil
  end

  local p = method.params[1]

  if #method.params > 1 or (p and not string_array(p.type)) then
    return nil
  end

  if p and method.modifiers.public and method.modifiers.static then
    return 'classic'
  end

  return 'modern'
end

---The type to launch, the one named like the file or else the first.
---@param types java-tools.java.Type[]
---@param stem string
---@return java-tools.java.Type|nil
function M.launched(types, stem)
  for _, t in ipairs(types) do
    if t.name == stem then
      return t
    end
  end

  return types[1]
end

---Every Java file of a directory tree by simple name.
---@param dir string
---@return table<string, string[]>
local function index(dir)
  local by = {}

  for _, f in ipairs(util.find_files(dir, '%.java$')) do
    local stem = vim.fn.fnamemodify(f, ':t:r')
    by[stem] = by[stem] or {}
    table.insert(by[stem], f)
  end

  return by
end

---Identifiers of tokens, the names the file refers to.
---@param toks java-tools.java.Token[]
---@return table<string, boolean>
local function names(toks)
  local seen = {}

  for _, t in ipairs(toks) do
    if t.t == 'ident' then
      seen[t.v] = true
    end
  end

  return seen
end

---Files of the tree that `file` uses, through other files too.
---@param file string
---@param toks java-tools.java.Token[]
---@return string[]
local function used_files(file, toks)
  local by = index(vim.fs.dirname(file))
  local seen = { [file] = true }
  local found = {}
  local queue = { toks }

  while #queue > 0 do
    for name in pairs(names(table.remove(queue))) do
      for _, path in ipairs(by[name] or {}) do
        if not seen[path] then
          seen[path] = true
          table.insert(found, path)
          table.insert(queue, scanner.tokenize(util.file_text(path) or ''))
        end
      end
    end
  end

  table.sort(found)

  return found
end

---Reads what a file needs. Returns nil and a reason when it cannot be read.
---@param file string
---@return java-tools.run.source.Features|nil, string|nil err
function M.read(file)
  local text = util.file_text(file)

  if not text then
    return nil, 'Cannot read ' .. file
  end

  local toks = scanner.tokenize(text)
  local parsed = scanner.scan(text, toks)
  local stem = vim.fn.fnamemodify(file, ':t:r')
  local loose = M.loose_members(toks)
  local type_decl = M.launched(parsed.types, stem)

  ---@type java-tools.run.source.Features
  local f = {
    file = file,
    dir = vim.fs.dirname(file),
    class = stem,
    compact = #loose > 0,
    modules = false,
    io = false,
    first = true,
    siblings = {},
  }

  if f.compact then
    for _, head in ipairs(loose) do
      f.main = (M.loose_main(head) or f.main) and 'modern' or nil
    end
  elseif type_decl then
    f.first = type_decl == parsed.types[1]
    f.class = type_decl.qualified

    for _, m in ipairs(type_decl.methods) do
      local kind = M.class_main(m)

      if kind and (f.main ~= 'classic') then
        f.main = kind
      end
    end
  end

  for i, t in ipairs(toks) do
    local nxt = toks[i + 1]

    if t.v == 'import' and nxt and nxt.v == 'module' and toks[i + 2] and toks[i + 2].t == 'ident' then
      f.modules = true
    elseif t.v == 'IO' and nxt and nxt.v == '.' and not (toks[i - 1] and toks[i - 1].v == '.') then
      f.io = true
    end
  end

  f.siblings = used_files(file, toks)
  f.io = f.io and not vim.tbl_contains(f.siblings, vim.fs.joinpath(f.dir, 'IO.java'))

  return f
end

return M
