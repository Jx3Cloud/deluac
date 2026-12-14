---@mod java-tools.tools.test.runner.rerun running tests again
---
---@brief [[
---Runs the last run again, only its failed tests, or one result picked in the panel.
---@brief ]]

local async = require('java-tools.core.async')
local discover = require('java-tools.tools.test.runner.discover')
local jdtls = require('java-tools.core.jdtls')
local levels = require('java-tools.tools.test.runner.level')
local util = require('java-tools.core.util')

local M = {}

function M.run_last()
  local runner = require('java-tools.tools.test.runner')
  local last = runner.last

  if not last then
    util.warn('No test has run yet')
    return
  end

  local client = jdtls.client(last.buf)

  if not client then
    util.warn('jdtls is not running')
    return
  end

  vim.cmd('silent! wall')

  async.run(function()
    runner.start({
      scope = last.scope,
      items = last.items,
      level = last.level,
      root = last.root,
      buf = last.buf,
      opts = last.opts,
    }, client)
  end)
end

function M.run_failed()
  local runner = require('java-tools.tools.test.runner')
  local last = runner.last

  if not last or not last.parser then
    util.warn('No test has run yet')
    return
  end

  local failed = {}

  for _, r in ipairs(last.parser:tests()) do
    if r.status == 'failed' then
      failed[require('java-tools.tools.test.results').key(r.class, r.method)] = true
    end
  end

  if vim.tbl_isempty(failed) then
    util.notify('No failed tests to rerun')
    return
  end

  local client = jdtls.client(last.buf)

  if not client then
    return
  end

  async.run(function()
    local results = require('java-tools.tools.test.results')
    -- Methods of the failed tests, found again from their files.
    local items = {}
    local seen_uri = {}

    for key in pairs(failed) do
      local loc = results.locations[key]

      if loc and not seen_uri[loc.uri] then
        seen_uri[loc.uri] = true
        local found = discover.find_items(client, loc.uri, last.buf) or {}
        local _, methods = discover.flatten(found)

        for _, m in ipairs(methods) do
          local class, method = m.fullName:match('^(.-)#(.*)$')

          if class and failed[results.key(class, method)] then
            table.insert(items, m)
          end
        end
      end
    end

    if #items == 0 then
      util.warn('Could not find the failed tests again')
      return
    end

    runner.start(
      { scope = 'failed', items = items, level = levels.Method, root = last.root, buf = last.buf, opts = {} },
      client
    )
  end)
end

---Runs one result again, from the panel.
---@param r java-tools.test.Result
---@param o? table
function M.run_result(r, o)
  local runner = require('java-tools.tools.test.runner')
  local results = require('java-tools.tools.test.results')
  local loc = results.locations[results.key(r.class, r.method)]

  if not loc then
    util.warn('Do not know where ' .. r.class .. '#' .. r.method .. ' is')
    return
  end

  local buf = vim.uri_to_bufnr(loc.uri)
  vim.fn.bufload(buf)
  local client = jdtls.client(buf)

  if not client then
    return
  end

  async.run(function()
    local items = discover.find_items(client, loc.uri, buf) or {}
    local _, methods = discover.flatten(items)

    for _, m in ipairs(methods) do
      local class, method = m.fullName:match('^(.-)#(.*)$')

      if class == r.class and results.method_key(method) == results.method_key(r.method) then
        runner.start({
          scope = 'nearest',
          items = { m },
          level = levels.Method,
          root = client.root_dir,
          buf = buf,
          opts = o or {},
        }, client)
        return
      end
    end
  end)
end

return M
