---@mod java-tools.tools.testcontainers.provider language features of Testcontainers code
---
---@brief [[
---Diagnostics and quick fixes from |java-tools.tools.testcontainers.inspect|, and hover on
---container declarations. It only wakes up in projects that use Testcontainers.
---@brief ]]

local declared = require('java-tools.tools.testcontainers.declared')
local docker = require('java-tools.tools.testcontainers.docker')
local hover = require('java-tools.tools.testcontainers.hover')
local inspect = require('java-tools.tools.testcontainers.inspect')
local lsputil = require('java-tools.java.lsputil')

local M = {}

---@param ctx java-tools.server.Ctx
---@return boolean
local function active(ctx)
  return ctx.filetype == 'java' and require('java-tools.core.project').get(ctx.root).uses.testcontainers == true
end

---Whether the project's Spring Boot has `@ServiceConnection`: 3.1 and newer. Nil when unknown.
---@param root string
---@return boolean|nil
function M.supports_service_connection(root)
  local v = require('java-tools.core.version').parse(require('java-tools.core.project').get(root).spring_boot)

  if not v then
    return nil
  end

  return v.major > 3 or (v.major == 3 and v.minor >= 1)
end

---@param ctx java-tools.server.Ctx
---@return java-tools.tc.Problem[]
local function problems(ctx)
  return inspect.check(ctx.text, ctx.scan, M.supports_service_connection(ctx.root))
end

---@param ctx java-tools.server.Ctx
---@param p java-tools.tc.Problem
---@return lsp.Diagnostic
local function diagnostic(ctx, p)
  return {
    range = lsputil.range(ctx.starts, ctx.lines, p.s, p.e + 1),
    severity = p.severity,
    message = p.message,
    code = p.code,
    source = 'testcontainers',
  }
end

---@param ctx java-tools.server.Ctx
---@return lsp.Diagnostic[]|nil
function M.diagnostics(ctx)
  if not active(ctx) then
    return nil
  end

  return vim.tbl_map(function(p)
    return diagnostic(ctx, p)
  end, problems(ctx))
end

---@param ctx java-tools.server.Ctx
---@param range lsp.Range
---@return lsp.CodeAction[]|nil
function M.code_actions(ctx, range)
  if not active(ctx) then
    return nil
  end

  local out = {}

  for _, p in ipairs(problems(ctx)) do
    local d = diagnostic(ctx, p)

    if p.fix and lsputil.overlaps(d.range, range) then
      local whole = lsputil.range(ctx.starts, ctx.lines, 1, #ctx.text + 1)
      local change = { range = whole, newText = p.fix.apply(ctx.text) }

      out[#out + 1] = {
        title = p.fix.title,
        kind = 'quickfix',
        diagnostics = { d },
        edit = { changes = { [vim.uri_from_fname(ctx.path)] = { change } } },
      }
    end
  end

  return out
end

---Hover on a container declaration. Docker is asked without blocking the editor.
---@param ctx java-tools.server.Ctx
---@return (fun(done: fun(markdown: string|nil)))|nil
function M.hover(ctx)
  if not active(ctx) then
    return nil
  end

  local c = hover.at(declared.of_text(ctx.text, ctx.scan, ctx.path).containers, lsputil.cursor_offset(ctx, ctx.starts))

  if not c then
    return nil
  end

  local supported = M.supports_service_connection(ctx.root)
  local trusted = require('java-tools.core.trust').trusted(ctx.root)

  return function(done)
    docker.check(function(ok, err)
      local function answer(list)
        local state = { ok = ok, err = err }

        for _, r in ipairs(list or {}) do
          if r.name == docker.container_name(ctx.root, c.name) then
            state.running = r
          end
        end

        done(hover.markdown(c, supported, state))
      end

      if ok and trusted then
        docker.running(ctx.root, answer)
      else
        answer {}
      end
    end)
  end
end

return M
