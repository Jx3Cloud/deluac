---@mod java-tools.tools.spring.urls URLs of your own endpoints
---
---@brief [[
---Inside the strings MockMvc, WebTestClient, RestTestClient, TestRestTemplate,
---RestTemplate, RestClient, WebClient and @HttpExchange take, paths complete from the
---project's request mappings, jump to the controller method, and in tests a path no
---mapping serves is flagged.
---
---Only relative paths are judged. Absolute URLs point somewhere else.
---@brief ]]

local lsputil = require('java-tools.java.lsputil')

local M = {}

---Calls and annotations whose first string is a path, and the HTTP verb they imply.
---ANY means the verb comes from elsewhere (`.uri(...)` after `.get()`, `exchange`).
local CALLS = {
  { name = 'get', bare = true, verb = 'GET' },
  { name = 'post', bare = true, verb = 'POST' },
  { name = 'put', bare = true, verb = 'PUT' },
  { name = 'delete', bare = true, verb = 'DELETE' },
  { name = 'patch', bare = true, verb = 'PATCH' },
  { name = 'head', bare = true, verb = 'HEAD' },
  { name = 'options', bare = true, verb = 'OPTIONS' },
  { name = 'multipart', bare = true, verb = 'POST' },
  { name = 'uri', verb = 'ANY' },
  { name = 'getForObject', verb = 'GET' },
  { name = 'getForEntity', verb = 'GET' },
  { name = 'postForObject', verb = 'POST' },
  { name = 'postForEntity', verb = 'POST' },
  { name = 'postForLocation', verb = 'POST' },
  { name = 'patchForObject', verb = 'PATCH' },
  { name = 'headForHeaders', verb = 'HEAD' },
  { name = 'optionsForAllow', verb = 'OPTIONS' },
  { name = 'exchange', verb = 'ANY' },
  { name = '@GetExchange', verb = 'GET', remote = true },
  { name = '@PostExchange', verb = 'POST', remote = true },
  { name = '@PutExchange', verb = 'PUT', remote = true },
  { name = '@DeleteExchange', verb = 'DELETE', remote = true },
  { name = '@PatchExchange', verb = 'PATCH', remote = true },
  { name = '@HttpExchange', verb = 'ANY', remote = true },
}

---@param name string
---@return string
local function call_pattern(name)
  local head = name:sub(1, 1) == '@' and ('@' .. name:sub(2)) or ('%f[%w_]' .. name)
  return head .. '%s*%(%s*[%w_]*%s*=?%s*"'
end

---Whether a match of a short static-import name like `get(` is really MockMvc's,
---not `map.get("key")`: it's called bare or through MockMvcRequestBuilders.
---@param text string
---@param s integer Where the name starts.
---@return boolean
local function bare_call(text, s)
  local before = text:sub(1, s - 1)
  return not before:match('%.%s*$') or before:match('MockMvcRequestBuilders%.%s*$') ~= nil
end

---The URL call whose string the cursor is in, and the text typed so far.
---@param before string Line text before the cursor.
---@return { verb: string, typed: string, remote?: boolean }|nil
function M.context(before)
  for _, c in ipairs(CALLS) do
    local s = before:find(call_pattern(c.name) .. '[^"]*$')

    if s and (not c.bare or bare_call(before, s)) then
      local quote = before:find('"', s, true)
      return { verb = c.verb, typed = before:sub(quote + 1), remote = c.remote }
    end
  end
end

---Every path literal in a line that one of the calls takes.
---@param line string
---@return { verb: string, path: string, col: integer, remote?: boolean, partial: boolean }[]
function M.literals(line)
  local out = {}

  for _, c in ipairs(CALLS) do
    local from = 1

    while true do
      local s, e = line:find(call_pattern(c.name), from)

      if not s then
        break
      end

      local close = line:find('"', e + 1, true)

      if close and (not c.bare or bare_call(line, s)) then
        -- A literal followed by + only gives the start of the path.
        local partial = line:sub(close + 1):match('^%s*%+') ~= nil
        table.insert(
          out,
          { verb = c.verb, path = line:sub(e + 1, close - 1), col = e, remote = c.remote, partial = partial }
        )
      end

      from = e + 1
    end
  end

  return out
end

---@param path string
---@return string[]
local function segments(path)
  path = path:gsub('[?#].*$', ''):gsub('/+$', '')
  return vim.split(path, '/', { trimempty = true })
end

---Whether a concrete or templated path is served by a mapping template.
---@param template string Like `/books/{id}`.
---@param path string Like `/books/42` or `/books/{id}`.
---@param prefix_only? boolean The path only gives the start, like `"/books/" + id`.
---@return boolean
function M.matches(template, path, prefix_only)
  local t, p = segments(template), segments(path)

  if prefix_only then
    if #p > #t then
      return false
    end
  elseif #t ~= #p then
    -- `/files/**` style patterns take any depth.
    if not (t[#t] == '**' and #p >= #t - 1) then
      return false
    end
  end

  for i, seg in ipairs(p) do
    local want = t[i]

    if want == '**' then
      return true
    end

    if not want then
      return false
    end

    local variable = want:match('^{.*}$') ~= nil or seg:match('^{.*}$') ~= nil
    local last_partial = prefix_only and i == #p

    if not variable and want ~= seg and not (last_partial and vim.startswith(want, seg)) then
      return false
    end
  end

  return true
end

---Request mappings of the project.
---@param root string
---@return java-tools.index.Mapping[]|nil
local function mappings(root)
  local idx = require('java-tools.java.index')

  if not idx.is_built(root) then
    idx.get(root)
    return nil
  end

  return idx.model(root).mappings
end

---@param mapping java-tools.index.Mapping
---@return string
local function label_of(mapping)
  return ('%s %s#%s'):format(mapping.verb, mapping.type.name, mapping.method.name)
end

---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.completion(ctx)
  local here = ctx.filetype == 'java' and M.context(ctx.before)
  local all = here and mappings(ctx.root)

  if not all then
    return nil
  end

  local range = {
    start = lsputil.pos(ctx.lines, ctx.row, ctx.col - #here.typed),
    ['end'] = lsputil.pos(ctx.lines, ctx.row, ctx.col),
  }

  local items, seen = {}, {}

  for _, m in ipairs(all) do
    local key = m.verb .. ' ' .. m.path

    if not seen[key] then
      seen[key] = true
      local fits = here.verb == 'ANY' or m.verb == 'ANY' or m.verb == here.verb

      table.insert(items, {
        label = m.path,
        kind = vim.lsp.protocol.CompletionItemKind.Value,
        detail = label_of(m),
        filterText = m.path,
        sortText = (fits and '0' or '1') .. m.path,
        textEdit = { range = range, newText = m.path },
      })
    end
  end

  return items
end

---Mappings that serve the path literal under the cursor.
---@param ctx java-tools.server.Ctx
---@return lsp.Location[]|nil
function M.definition(ctx)
  if ctx.filetype ~= 'java' then
    return nil
  end

  local all = mappings(ctx.root)

  for _, lit in ipairs(all and M.literals(ctx.line) or {}) do
    if ctx.col >= lit.col and ctx.col <= lit.col + #lit.path + 1 then
      local out = {}

      for _, m in ipairs(all) do
        if
          M.matches(m.path, lit.path, lit.partial) and (lit.verb == 'ANY' or m.verb == 'ANY' or m.verb == lit.verb)
        then
          table.insert(out, lsputil.location(m.path_file, m.method.row, m.method.col))
        end
      end

      return out
    end
  end
end

---Relative paths in tests that no mapping serves.
---@param ctx java-tools.server.Ctx
---@return table[]|nil
function M.diagnostics(ctx)
  if ctx.filetype ~= 'java' or not ctx.path:find('/src/test/', 1, true) then
    return nil
  end

  local all = mappings(ctx.root)

  if not all or #all == 0 then
    return nil
  end

  local d = {}

  for row, line in ipairs(ctx.lines) do
    for _, lit in ipairs(M.literals(line)) do
      local relative = vim.startswith(lit.path, '/') and not lit.remote
      local framework = lit.path:match('^/actuator') or lit.path:match('^/v3/api%-docs') or lit.path:match('^/swagger')

      if relative and not framework and lit.path ~= '/' then
        local any_verb, this_verb = {}, false

        for _, m in ipairs(all) do
          if M.matches(m.path, lit.path, lit.partial) then
            table.insert(any_verb, m.verb)
            this_verb = this_verb or lit.verb == 'ANY' or m.verb == 'ANY' or m.verb == lit.verb
          end
        end

        local message

        if #any_verb == 0 then
          message = ('No endpoint of this app serves %s'):format(lit.path)
        elseif not this_verb then
          local verbs = {}

          for _, v in ipairs(any_verb) do
            if not vim.list_contains(verbs, v) then
              table.insert(verbs, v)
            end
          end

          message = ('%s %s has no mapping. It takes %s.'):format(lit.verb, lit.path, table.concat(verbs, ', '))
        end

        if message then
          table.insert(d, {
            row = row - 1,
            col = lit.col,
            end_col = lit.col + #lit.path,
            severity = vim.diagnostic.severity.WARN,
            message = message,
            code = 'spring.unknown-url',
          })
        end
      end
    end
  end

  return d
end

return M
