---@mod java-tools.server.providers the providers behind the in-process server
---
---@brief [[
---Collects the providers tools registered for the server and asks them: which filetypes
---they cover, which trigger characters and commands they add, and what they answer for
---one request.
---@brief ]]

local M = {}

---@return { tool: java-tools.Tool, provider: java-tools.ServerProvider }[]
function M.providers()
  local list = {}

  require('java-tools.core.tools').each('server', function(tool, provider)
    table.insert(list, { tool = tool, provider = provider })
  end)

  return list
end

---@param provider java-tools.ServerProvider
---@param ft string
function M.applies(provider, ft)
  return provider.filetypes == nil or vim.list_contains(provider.filetypes, ft)
end

---@return string[]
function M.filetypes()
  local fts = { java = true }

  for _, p in ipairs(M.providers()) do
    for _, ft in ipairs(p.provider.filetypes or {}) do
      fts[ft] = true
    end
  end

  return vim.tbl_keys(fts)
end

---Calls `field` on every provider for the buffer's filetype and joins the lists.
---@param field string
---@param ctx java-tools.server.Ctx
---@param ... any
---@return any[]
function M.gather(field, ctx, ...)
  local out = {}

  for _, p in ipairs(M.providers()) do
    local fn = p.provider[field]

    if fn and M.applies(p.provider, ctx.filetype) then
      local ok, res = pcall(fn, ctx, ...)

      if not ok then
        vim.notify(('java-tools: %s.server.%s: %s'):format(p.tool.name, field, res), vim.log.levels.DEBUG)
      elseif type(res) == 'table' then
        vim.list_extend(out, res)
      end
    end
  end

  return out
end

function M.trigger_characters()
  local chars = { '.', '"', "'", ':', '/', '{', '$', '@', '#', '*', ' ', '<', '(' }

  for _, p in ipairs(M.providers()) do
    for _, c in ipairs(p.provider.trigger_characters or {}) do
      if not vim.list_contains(chars, c) then
        table.insert(chars, c)
      end
    end
  end

  return chars
end

function M.command_ids()
  local ids = {}

  for _, p in ipairs(M.providers()) do
    for id in pairs(p.provider.commands or {}) do
      table.insert(ids, id)
    end
  end

  return ids
end

function M.run_command(params)
  for _, p in ipairs(M.providers()) do
    local fn = (p.provider.commands or {})[params.command]

    if fn then
      return fn(params.arguments or {}, params)
    end
  end
end

return M
