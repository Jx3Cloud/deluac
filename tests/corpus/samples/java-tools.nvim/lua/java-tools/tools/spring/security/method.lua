---@mod java-tools.tools.spring.security.method whether method security is on
---
---@brief [[
---@PreAuthorize and the other method security annotations do nothing until a class
---has @EnableMethodSecurity. @Secured also needs `securedEnabled = true` and
---@RolesAllowed `jsr250Enabled = true`. Spring Boot doesn't turn any of them on. See
---https://docs.spring.io/spring-security/reference/servlet/authorization/method-security.html
---@brief ]]

local project = require('java-tools.tools.spring.security.project')

local M = {}

local PACKAGE = 'org.springframework.security.config.annotation.method.configuration.'

---@class java-tools.security.MethodFacts
---@field pre_post boolean @PreAuthorize, @PostAuthorize, @PreFilter and @PostFilter are on.
---@field secured boolean @Secured is on.
---@field jsr250 boolean @RolesAllowed is on.
---@field enable? { path: string, name_e: integer, open?: integer, close?: integer } The first enabling annotation: end
---of its name, and its parentheses.
---@field config? { path: string, at: integer, indent: string } Where a security configuration class's annotations
---start.

-- What each annotation needs, as the attribute that turns it on.
M.NEEDS = {
  PreAuthorize = 'prePostEnabled',
  PostAuthorize = 'prePostEnabled',
  PreFilter = 'prePostEnabled',
  PostFilter = 'prePostEnabled',
  Secured = 'securedEnabled',
  RolesAllowed = 'jsr250Enabled',
}

local FACT = { prePostEnabled = 'pre_post', securedEnabled = 'secured', jsr250Enabled = 'jsr250' }

-- Annotations that turn method security on, and whether pre/post is on by default.
local ENABLERS =
  { EnableMethodSecurity = true, EnableGlobalMethodSecurity = false, EnableReactiveMethodSecurity = true }

---@param attrs string
---@param name string
---@return boolean|nil
local function flag(attrs, name)
  local v = attrs:match(name .. '%s*=%s*(%a+)')

  if v == 'true' then
    return true
  elseif v == 'false' then
    return false
  end
end

---@return java-tools.security.MethodFacts
local function blank()
  return { pre_post = false, secured = false, jsr250 = false }
end

---Reads what one file turns on into `acc`.
---@param acc java-tools.security.MethodFacts
---@param text string
---@param path string
local function read(acc, text, path)
  for at, name, after in text:gmatch('()@([%w_]+)()') do
    local default_pre_post = ENABLERS[name]

    if default_pre_post ~= nil then
      local open, attrs, close = text:match('^%s*()(%b())()', after)
      attrs = attrs or ''
      local pre_post = flag(attrs, 'prePostEnabled')

      acc.pre_post = acc.pre_post or (pre_post == nil and default_pre_post) or pre_post == true
      acc.secured = acc.secured or flag(attrs, 'securedEnabled') == true
      acc.jsr250 = acc.jsr250 or flag(attrs, 'jsr250Enabled') == true
      acc.enable = acc.enable or { path = path, name_e = after - 1, open = open, close = close and close - 1 }
    elseif
      not acc.config
      and (
        name == 'EnableWebSecurity'
        or name == 'EnableWebFluxSecurity'
        or (name == 'Configuration' and text:find('SecurityFilterChain', 1, true))
      )
    then
      local line_start = (text:sub(1, at - 1):match('.*\n()') or 1)
      acc.config = { path = path, at = line_start, indent = text:sub(line_start, at - 1):match('^%s*') }
    end
  end
end

---What turns method security on in a project.
---@param root string
---@return java-tools.security.MethodFacts
function M.facts(root)
  return project.fold(root, 'method-security', {
    init = blank,
    read = function(text, path)
      local found = blank()
      read(found, text, path)

      return (found.pre_post or found.secured or found.jsr250 or found.enable or found.config) and found or nil
    end,
    merge = function(acc, found)
      acc.pre_post = acc.pre_post or found.pre_post
      acc.secured = acc.secured or found.secured
      acc.jsr250 = acc.jsr250 or found.jsr250
      acc.enable = acc.enable or found.enable
      acc.config = acc.config or found.config
    end,
  })
end

---Edits that import `class` into a file, as byte offsets like the other security edits.
---@param path string
---@param text string
---@param class string
---@return table[]
local function import_edit(path, text, class)
  local starts = require('java-tools.java.scanner').line_starts(text)
  local edits = {}

  for _, e in ipairs(require('java-tools.java.imports').edits(vim.split(text, '\n'), { PACKAGE .. class })) do
    local at = starts[e.range.start.line + 1] or (#text + 1)
    table.insert(edits, { path = path, s = at, e = at, text = e.newText })
  end

  return edits
end

---A fix that turns on what `attr` needs: an attribute on the existing annotation, or a
---new @EnableMethodSecurity on the security configuration class.
---@param facts java-tools.security.MethodFacts
---@param attr string
---@return { title: string, edits: table[] }|nil
local function enable_fix(facts, attr)
  local enable = facts.enable
  local setting = attr .. ' = true'

  if enable then
    local text = require('java-tools.core.util').file_text(enable.path) or ''
    local edit

    if not enable.open then
      edit = { path = enable.path, s = enable.name_e + 1, e = enable.name_e + 1, text = '(' .. setting .. ')' }
    elseif text:sub(enable.open + 1, enable.close - 1):match('^%s*$') then
      edit = { path = enable.path, s = enable.open, e = enable.close + 1, text = '(' .. setting .. ')' }
    else
      edit = { path = enable.path, s = enable.open + 1, e = enable.open + 1, text = setting .. ', ' }
    end

    return { title = ('Add %s to the method security annotation'):format(setting), edits = { edit } }
  end

  local config = facts.config

  if not config then
    return nil
  end

  local text = require('java-tools.core.util').file_text(config.path) or ''
  local annotation = attr == 'prePostEnabled' and '@EnableMethodSecurity'
    or ('@EnableMethodSecurity(' .. setting .. ')')
  local edits = { { path = config.path, s = config.at, e = config.at, text = config.indent .. annotation .. '\n' } }
  vim.list_extend(edits, import_edit(config.path, text, 'EnableMethodSecurity'))

  return { title = ('Add %s to %s'):format(annotation, vim.fs.basename(config.path)), edits = edits }
end

---Problems with method security annotations in one file.
---@param toks java-tools.java.Token[]
---@param root string
---@return table[]
function M.check(toks, root)
  local out = {}
  local facts

  for i, t in ipairs(toks) do
    local attr = t.t == 'ident' and M.NEEDS[t.v]

    if attr and toks[i - 1] and toks[i - 1].v == '@' then
      facts = facts or M.facts(root)

      if not facts[FACT[attr]] then
        local message

        if not facts.enable then
          message = ('@%s does nothing: no class has @EnableMethodSecurity, so Spring never checks it.'):format(t.v)
        else
          message = ('@%s does nothing until method security has %s = true.'):format(t.v, attr)
        end

        out[#out + 1] = {
          s = toks[i - 1].s,
          e = t.e,
          severity = vim.diagnostic.severity.WARN,
          code = 'security.method-security-off',
          message = message,
          fix = enable_fix(facts, attr),
        }
      end
    end
  end

  return out
end

return M
