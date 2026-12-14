---@mod java-tools.tools.spring.security.inspect security configuration inspections
---
---@brief [[
---Checks of the authorization rules of a SecurityFilterChain, following
---https://docs.spring.io/spring-security/reference/servlet/authorization/authorize-http-requests.html
---
---  order       anyRequest() not last, a broad matcher above a narrower one
---  open paths  permitAll on admin pages, the H2 console and actuator
---  paths       matcher paths no request mapping serves
---
---Deprecated APIs, CSRF and role prefixes are in |java-tools.tools.spring.security.api|.
---Each problem has buffer offsets, and a fix where the change is mechanical.
---@brief ]]

local paths = require('java-tools.tools.spring.security.paths')
local rules_mod = require('java-tools.tools.spring.security.rules')

local M = {}

local ERROR, WARN, INFO, HINT = 1, 2, 3, 4
local UNNECESSARY = 1

---@class java-tools.security.Edit
---@field path? string Another file. The buffer when nil.
---@field s integer First byte replaced.
---@field e integer First byte kept after it: s == e inserts.
---@field text string

---@class java-tools.security.Problem
---@field s integer
---@field e integer Last byte, inclusive.
---@field severity integer
---@field code string
---@field message string
---@field tags? integer[]
---@field fix? { title: string, edits: java-tools.security.Edit[] }

---Where a rule sits: its whole lines when nothing else shares them, or just its text.
---@param text string
---@param s integer
---@param e integer
---@return integer s, integer e_exclusive, boolean whole_lines
local function span(text, s, e)
  local line_s = text:sub(1, s - 1):match('.*\n()') or 1
  local line_e = text:find('\n', e + 1, true)

  if text:sub(line_s, s - 1):match('^%s*$') and text:sub(e + 1, (line_e or #text + 1) - 1):match('^%s*$') then
    return line_s, (line_e or #text) + 1, true
  end

  return s, e + 1, false
end

---Edits that move `rule` to just before `target`, or just after it with `after`.
---@param text string
---@param rule java-tools.security.Rule
---@param target java-tools.security.Rule
---@param after? boolean
---@return java-tools.security.Edit[]
local function move(text, rule, target, after)
  local rs, re, rule_whole = span(text, rule.s, rule.e)
  local ts, te, target_whole = span(text, target.s, target.e)
  local insert

  if rule_whole and target_whole then
    insert = { s = after and te or ts, text = text:sub(rs, re - 1) }

    if insert.text:sub(-1) ~= '\n' then
      insert.text = '\n' .. insert.text
    end
  elseif rule_whole then
    -- The rule had a line of its own, so it keeps one next to a target that shares its line,
    -- like the last rule before the closing parenthesis.
    local indent = text:sub(rs, rule.s - 1)
    local code = text:sub(rule.s, rule.e)

    if after then
      insert = { s = target.e + 1, text = '\n' .. indent .. code }
    else
      insert = { s = target.s, text = code .. '\n' .. indent }
    end
  else
    insert = { s = after and target.e + 1 or target.s, text = text:sub(rule.s, rule.e) }
  end

  return { { s = insert.s, e = insert.s, text = insert.text }, { s = rs, e = re, text = '' } }
end

---An edit that removes a rule, with its lines when nothing else is on them.
---@param text string
---@param rule java-tools.security.Rule
---@return java-tools.security.Edit
local function remove(text, rule)
  local s, e = span(text, rule.s, rule.e)
  return { s = s, e = e, text = '' }
end

---@param rule java-tools.security.Rule
local function access_text(rule)
  local args = vim.tbl_map(function(t)
    return t.v
  end, rule.access_args)

  return rule.access and (rule.access.v .. '(' .. table.concat(args, ',') .. ')') or ''
end

---The pattern of `prev` that covers each pattern of `rule`, or nil when one isn't covered.
---@param prev java-tools.security.Rule
---@param rule java-tools.security.Rule
---@return string|nil
local function covering(prev, rule)
  if prev.http_method and prev.http_method ~= rule.http_method then
    return nil
  end

  local by

  for _, q in ipairs(rule.patterns) do
    local found

    for _, p in ipairs(prev.patterns) do
      if paths.covers(p.v, q.v) then
        found = p.v
        break
      end
    end

    if not found then
      return nil
    end

    by = by or found
  end

  return by
end

---Rule order: anyRequest() not last, and rules a broader one above already matches.
---@param text string
---@param block java-tools.security.Block
---@param push fun(p: java-tools.security.Problem)
local function check_order(text, block, push)
  local list = block.rules

  for j, rule in ipairs(list) do
    if rule.any and j < #list then
      push {
        s = rule.matcher.s,
        e = rule.matcher.e,
        severity = ERROR,
        code = 'security.any-not-last',
        message = (
          '%s() must be the last rule: Spring refuses to start when rules come after it, and they could never match '
          .. 'anyway.'
        ):format(rule.matcher.v),
        fix = { title = ('Move %s() to the end'):format(rule.matcher.v), edits = move(text, rule, list[#list], true) },
      }
    end

    if rule.literal and not rule.any and #rule.patterns > 0 then
      for i = 1, j - 1 do
        local prev = list[i]
        local by = prev.literal and not prev.any and covering(prev, rule)

        if by then
          local first, last = rule.patterns[1], rule.patterns[#rule.patterns]

          if access_text(prev) == access_text(rule) then
            push {
              s = first.s,
              e = last.e,
              severity = HINT,
              tags = { UNNECESSARY },
              code = 'security.redundant-rule',
              message = ("Redundant: '%s' above already matches this with the same access."):format(by),
              fix = { title = 'Remove this rule', edits = { remove(text, rule) } },
            }
          else
            push {
              s = first.s,
              e = last.e,
              severity = WARN,
              code = 'security.unreachable-rule',
              message = (
                "Never applies: '%s' above already matches it, and the first matching rule wins. Put the narrower "
                .. 'rule first.'
              ):format(by),
              fix = { title = ("Move this rule above '%s'"):format(by), edits = move(text, rule, prev) },
            }
          end

          break
        end
      end
    end
  end
end

---@param segs string[]
local function sensitive(segs)
  if segs[1] == 'h2-console' or vim.list_contains(segs, 'admin') then
    return true
  end

  return segs[1] == 'actuator' and segs[2] ~= 'health' and segs[2] ~= 'info'
end

---Whether a block sits inside an `if` that checks for a profile, like JHipster's
---`if (env.acceptsProfiles(Profiles.of("dev")))`, so it only applies there.
---@param text string
---@param block java-tools.security.Block
---@return boolean
local function profile_guarded(text, block)
  local depth = 0

  for i = block.call.s - 1, 1, -1 do
    local c = text:sub(i, i)

    if c == '}' then
      depth = depth + 1
    elseif c == '{' then
      if depth == 0 then
        local head = text:sub(math.max(1, i - 200), i):match('if%s*(%b())%s*{$')
        return head ~= nil and (head:find('acceptsProfiles', 1, true) or head:find('Profiles.of', 1, true)) ~= nil
      end

      depth = depth - 1
    end
  end

  return false
end

---permitAll on admin pages, the H2 console, and actuator beyond health and info.
---Rules that only apply under a profile check are left alone.
---@param text string
---@param block java-tools.security.Block
---@param push fun(p: java-tools.security.Problem)
local function check_open(text, block, push)
  if profile_guarded(text, block) then
    return
  end

  for _, rule in ipairs(block.rules) do
    if rule.access and rule.access.v == 'permitAll' then
      local hit

      for _, p in ipairs(rule.patterns) do
        if sensitive(vim.split(p.v, '/', { trimempty = true })) then
          hit = p.v
          break
        end
      end

      if not hit and rule.args_text:find('EndpointRequest.toAnyEndpoint', 1, true) then
        hit = 'every actuator endpoint'
      end

      if hit then
        push {
          s = rule.matcher.s,
          e = rule.access.e,
          severity = INFO,
          code = 'security.open-sensitive-path',
          message = (
            'Anyone can reach %s. Admin pages, the H2 console and actuator endpoints other than health and info '
            .. 'usually need a role.'
          ):format(hit:find('^/') and ("'" .. hit .. "'") or hit),
        }
      end
    end
  end
end

---Matcher paths that no request mapping of the project serves.
---@param block java-tools.security.Block
---@param root string
---@param model java-tools.index.Model
---@param push fun(p: java-tools.security.Problem)
local function check_mapped(block, root, model, push)
  local served = paths.served(model, paths.prefixes(root))

  if #served == 0 then
    return
  end

  for _, rule in ipairs(block.rules) do
    for _, p in ipairs(rule.literal and rule.patterns or {}) do
      if not paths.served_elsewhere(root, p.v) then
        local found = false

        for _, path in ipairs(served) do
          if paths.matches(p.v, path) then
            found = true
            break
          end
        end

        if not found then
          push {
            s = p.s,
            e = p.e,
            severity = INFO,
            code = 'security.unmapped-path',
            message = ("No request mapping of this project matches '%s'."):format(p.v),
          }
        end
      end
    end
  end
end

---Problems of the authorization rules in a file.
---@param text string
---@param toks java-tools.java.Token[]
---@param root string
---@param model java-tools.index.Model
---@return java-tools.security.Problem[]
function M.rules(text, toks, root, model)
  local out = {}

  local function push(p)
    out[#out + 1] = p
  end

  for _, block in ipairs(rules_mod.find(text, toks)) do
    check_order(text, block, push)
    check_open(text, block, push)
    check_mapped(block, root, model, push)
  end

  return out
end

return M
