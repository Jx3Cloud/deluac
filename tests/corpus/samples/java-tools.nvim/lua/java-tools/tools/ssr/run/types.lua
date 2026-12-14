---@mod java-tools.tools.ssr.run.types type constraints through jdtls
---
---@brief [[
---After the scan, each candidate with a type constraint asks jdtls for the hover of
---its expression, eight at a time. An answer that never comes keeps the match but
---leaves it out of any replace.
---@brief ]]

local engine = require('java-tools.tools.ssr.engine')
local util = require('java-tools.core.util')

local M = {}

---How long jdtls gets to answer one type question, in ms.
M.TYPE_TIMEOUT = 3000

---The type jdtls shows for an expression, from its hover.
---@param hover any
---@return string|nil
function M.type_from_hover(hover)
  if not hover or not hover.contents then
    return nil
  end

  local c = hover.contents
  local code

  if type(c) == 'table' and c.value then
    code = c.value:match('```java\n(.-)\n```') or c.value
  elseif type(c) == 'table' then
    for _, part in ipairs(c) do
      if type(part) == 'table' and part.language == 'java' then
        code = part.value
        break
      elseif type(part) == 'string' and not code then
        code = part:match('```java\n(.-)\n```')
      end
    end
  elseif type(c) == 'string' then
    code = c:match('```java\n(.-)\n```') or c
  end

  if not code then
    return nil
  end

  -- Locals and parameters add their owner: `Optional<String> name - com.acme.Service.find(String)`.
  code = vim.split(code, '\n', { plain = true })[1]:gsub('%s+%-%s+.*$', '')

  -- Drop annotations and modifiers, then take what comes before the name.
  local MODS = {
    public = 1,
    private = 1,
    protected = 1,
    static = 1,
    final = 1,
    transient = 1,
    volatile = 1,
    abstract = 1,
    default = 1,
    synchronized = 1,
  }

  for _ = 1, 6 do
    local before = code
    code = code:gsub('^%s*@[%w_.]+%s*', '')
    local word, rest = code:match('^%s*(%l+)%s+(.*)$')

    if word and MODS[word] then
      code = rest
    end

    if code == before then
      break
    end
  end

  return code:match('^(.-)%s+[%w_$.]+%s*%(') or code:match('^(.-)%s+[%w_$]+%s*$') or code:match('^(%S+)')
end

---The token to hover for the type of the span s..e: the name at the end of a chain.
local function hover_token(ctx, s, e)
  local toks = ctx.toks
  local j = e

  if toks[j].v == ')' and ctx.partner[j] then
    j = ctx.partner[j] - 1
  end

  while j >= s and toks[j].t ~= 'ident' do
    j = j - 1
  end

  return j >= s and j or nil
end

---Checks type constraints with jdtls. Results whose type doesn't fit are dropped.
function M.check(job, results, done)
  local typed = {}

  for ri, rule in ipairs(job.rules) do
    for name, v in pairs(rule.pattern.vars) do
      if v.type then
        typed[ri] = typed[ri] or {}
        typed[ri][name] = vim.regex(v.type)
      end
    end
  end

  if not next(typed) then
    return done(results)
  end

  local client = require('java-tools.core.jdtls').client()

  if not client then
    util.warn('These templates check types with jdtls, which is not running. Results are unchecked.')
    return done(results)
  end

  local queue = {}

  for _, r in ipairs(results) do
    local vars = typed[r.rule]

    if vars then
      for name, re in pairs(vars) do
        queue[#queue + 1] = { r = r, name = name, re = re }
      end
    end
  end

  local bad = {}
  local left = #queue
  local next_i = 1
  local running = 0

  local function finish()
    local kept = {}

    for _, r in ipairs(results) do
      if not bad[r] then
        kept[#kept + 1] = r
      end
    end

    done(kept)
  end

  local launch

  local function settle(q, ty)
    if q.settled then
      return
    end

    q.settled = true

    if ty == false then
      -- jdtls did not answer in time. Keep the match, but out of any replace.
      q.r.unchecked = true
      q.r.excluded = true
    elseif not ty or not q.re:match_str(ty) then
      bad[q.r] = true
    end

    left = left - 1
    running = running - 1

    if left == 0 then
      finish()
    else
      launch()
    end
  end

  launch = function()
    while running < 8 and next_i <= #queue do
      local q = queue[next_i]
      next_i = next_i + 1
      running = running + 1
      local b = q.r.match.binds[q.name]
      local ctx = q.r.ctx
      local first = ctx.toks[b.s]

      if first.t == 'string' or first.t == 'text' then
        vim.schedule(function()
          settle(q, 'String')
        end)
      elseif first.v == 'new' and ctx.toks[b.s + 1] then
        local ty = engine.span_text(ctx, b.s + 1, b.s + 1)
        vim.schedule(function()
          settle(q, ty)
        end)
      else
        local ti = hover_token(ctx, b.s, b.e)

        if not ti then
          vim.schedule(function()
            settle(q, nil)
          end)
        else
          local row, col = util.offset_to_pos(ctx.text, ctx.toks[ti].s)
          local line = vim.split(ctx.text, '\n', { plain = true })[row + 1] or ''
          local params = {
            textDocument = { uri = vim.uri_from_fname(q.r.path) },
            position = util.to_lsp(line, row, col),
          }

          ---@diagnostic disable-next-line: param-type-mismatch
          local ok, id = client:request('textDocument/hover', params, function(err, res)
            settle(q, not err and M.type_from_hover(res) or nil)
          end)

          if ok then
            vim.defer_fn(function()
              if not q.settled then
                pcall(client.cancel_request, client, id)
                settle(q, false)
              end
            end, M.TYPE_TIMEOUT)
          end

          if not ok then
            vim.schedule(function()
              settle(q, nil)
            end)
          end
        end
      end
    end
  end

  if left == 0 then
    return finish()
  end

  launch()
end

return M
