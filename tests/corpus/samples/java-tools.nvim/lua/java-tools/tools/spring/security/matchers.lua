---@mod java-tools.tools.spring.security.matchers request matcher paths
---
---@brief [[
---Inside requestMatchers("..."), securityMatcher("...") and pathMatchers("...") of a
---security configuration, completion offers the paths of the project's request
---mappings, and the same with `/**` to match everything under them.
---@brief ]]

local literals = require('java-tools.java.literals')
local lsputil = require('java-tools.java.lsputil')
local scanner = require('java-tools.java.scanner')

local M = {}

local CALLS =
  { requestMatchers = true, securityMatcher = true, pathMatchers = true, antMatchers = true, mvcMatchers = true }

---String arguments of matcher calls in a buffer, one list of tokens per argument.
---@param text string
---@param tokens? java-tools.java.Token[] Tokens of `text`, when they are already at hand.
---@return java-tools.java.Token[][]
function M.find(text, tokens)
  local toks = tokens or scanner.tokenize(text)
  local out = {}

  for i, t in ipairs(toks) do
    if t.t == 'ident' and CALLS[t.v] and toks[i + 1] and toks[i + 1].v == '(' then
      local j = i + 2
      local depth = 0
      local current = {}

      while toks[j] do
        local x = toks[j]

        if x.v == '(' then
          depth = depth + 1
        elseif x.v == ')' then
          if depth == 0 then
            break
          end

          depth = depth - 1
        elseif x.v == ',' and depth == 0 then
          if #current > 0 then
            out[#out + 1] = current
          end

          current = {}
        elseif x.t == 'string' then
          current[#current + 1] = x
        end

        j = j + 1
      end

      if #current > 0 then
        out[#out + 1] = current
      end
    end
  end

  return out
end

---Completion inside a matcher string, or nil when the cursor isn't in one.
---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.complete(ctx)
  if not lsputil.maybe_in_string(ctx) then
    return nil
  end

  local starts = ctx.starts
  local pos = lsputil.cursor_offset(ctx, starts)

  for _, strings in ipairs(M.find(ctx.text, ctx.tokens)) do
    local off = literals.offset(strings, pos)

    if off then
      local prefix = literals.text(strings):sub(1, off - 1)
      local range = lsputil.range(starts, ctx.lines, literals.to_buffer(strings, 1), pos)
      local model = require('java-tools.java.index').model(ctx.root)
      local out = {}

      local paths = require('java-tools.tools.spring.security.paths')

      for _, path in ipairs(paths.of_model(model, paths.prefixes(ctx.root))) do
        if vim.startswith(path, prefix) then
          out[#out + 1] = lsputil.item({ label = path, kind = vim.lsp.protocol.CompletionItemKind.Value }, range)
        end
      end

      return out
    end
  end
end

return M
