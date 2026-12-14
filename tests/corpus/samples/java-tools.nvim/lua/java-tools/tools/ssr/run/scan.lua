---@mod java-tools.tools.ssr.run.scan reading and matching files
---
---@brief [[
---Files are read and matched in slices of a few milliseconds, with a yield to the
---event loop between slices, so Neovim stays responsive on big projects.
---@brief ]]

local engine = require('java-tools.tools.ssr.engine')
local util = require('java-tools.core.util')

local M = {}

local SLICE_MS = 8

---Text of the method around token `i`, from its parameter list to its closing brace: the
---nearest block whose `{` follows a parameter list of something that is not a control statement.
local CONTROL =
  { ['if'] = true, ['for'] = true, ['while'] = true, ['switch'] = true, ['catch'] = true, ['synchronized'] = true }

local function enclosing_method(ctx, i)
  local toks = ctx.toks
  local depth = 0

  for j = i - 1, 1, -1 do
    local t = toks[j]

    if t.v == '}' then
      depth = depth + 1
    elseif t.v == '{' then
      if depth == 0 then
        -- A throws clause sits between the parameter list and the brace.
        local k = j - 1

        while toks[k] and toks[k].v ~= 'throws' and (toks[k].t == 'ident' or toks[k].v == '.' or toks[k].v == ',') do
          k = k - 1
        end

        local close = toks[k] and toks[k].v == 'throws' and k - 1 or j - 1
        local p = toks[close]

        if p and p.v == ')' and ctx.partner[close] then
          local before = toks[ctx.partner[close] - 1]

          if before and before.t == 'ident' and not CONTROL[before.v] then
            local last = ctx.partner[j] or #toks
            return ctx.text:sub(toks[ctx.partner[close]].s, toks[last].e)
          end
        elseif p and (p.t == 'ident' and (p.v == 'class' or p.v == 'interface' or p.v == 'enum')) then
          break
        end
      else
        depth = depth - 1
      end
    end
  end

  return ''
end

---What a filter gets for a match: `prev` and `next` are the tokens around it.
local function match_info(ctx, m)
  local binds = {}

  for name, b in pairs(m.binds) do
    binds[name] = engine.span_text(ctx, b.s, b.e)
  end

  return {
    text = engine.span_text(ctx, m.s, m.e),
    binds = binds,
    file_text = ctx.text,
    method = enclosing_method(ctx, m.s),
    prev = ctx.toks[m.s - 1] and ctx.toks[m.s - 1].v or '',
    next = ctx.toks[m.e + 1] and ctx.toks[m.e + 1].v or '',
  }
end

---Scans `files` in slices and calls back with the results.
---@param job java-tools.ssr.Job
---@param files string[]
---@param done fun(results: java-tools.ssr.Result[], ctxs: table<string, java-tools.ssr.Ctx>)
function M.scan(job, files, done)
  local results = {}
  local ctxs = {}
  local i = 1

  local function step()
    local t0 = vim.uv.hrtime()

    while i <= #files do
      local path = files[i]
      i = i + 1
      local text = util.file_text(path)

      if text and text ~= '' then
        local ctx

        for ri, rule in ipairs(job.rules) do
          -- Cheap check before tokenizing: every literal identifier must appear.
          local ok = true

          for _, item in ipairs(rule.pattern.items) do
            if item.lit and item.lit.t == 'ident' and not text:find(item.lit.v, 1, true) then
              ok = false
              break
            end
          end

          if ok then
            ctx = ctx or engine.context(text)

            for _, m in ipairs(engine.find_all(ctx, rule.pattern)) do
              local info = (job.filter or rule.filter or type(rule.replace) == 'function') and match_info(ctx, m)

              if not info or ((not job.filter or job.filter(info)) and (not rule.filter or rule.filter(info))) then
                local row, col = util.offset_to_pos(text, ctx.toks[m.s].s)
                local replacement

                if type(rule.replace) == 'function' then
                  replacement = rule.replace(info.binds)
                elseif rule.replace then
                  replacement = engine.render(rule.replace, ctx, m)
                end

                results[#results + 1] = {
                  path = path,
                  rule = ri,
                  match = m,
                  ctx = ctx,
                  row = row,
                  col = col,
                  text = engine.span_text(ctx, m.s, m.e),
                  replacement = replacement,
                  severity = rule.severity,
                }
              end
            end
          end
        end

        if ctx then
          ctxs[path] = ctx
        end
      end

      if (vim.uv.hrtime() - t0) / 1e6 > SLICE_MS then
        vim.schedule(step)
        return
      end
    end

    done(results, ctxs)
  end

  step()
end

return M
