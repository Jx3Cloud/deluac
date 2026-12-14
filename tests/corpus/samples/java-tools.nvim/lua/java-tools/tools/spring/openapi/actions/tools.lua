---@mod java-tools.tools.spring.openapi.actions.tools OpenAPI tool actions
---
---@brief [[
---Writes the requests of the spec into an `.http` file and lints a spec with Redocly.
---@brief ]]

local common = require('java-tools.tools.spring.openapi.actions.common')
local source = require('java-tools.tools.spring.openapi.source')
local util = require('java-tools.core.util')
local writer = require('java-tools.tools.spring.http.writer')

local M = {}

function M.http(args)
  common.with_spec(function(spec, r)
    local function write(path)
      local requests, vars = require('java-tools.tools.spring.openapi.requests').build(spec.doc)
      local row = writer.write(path, requests, vars)

      if row then
        writer.open(path, row)
        util.notify(('%d requests from %s'):format(#requests, spec.origin))
      end
    end

    if args[1] then
      return write(vim.fn.fnamemodify(args[1], ':p'))
    end

    common.ask_file('Write requests to: ', vim.fs.joinpath(r, 'http', 'api.http'), write)
  end)
end

function M.validate(args)
  if vim.fn.executable('redocly') ~= 1 then
    util.warn('Redocly is not installed. npm install -g @redocly/cli adds it.')
    return
  end

  local r = common.root()

  local function lint(file)
    -- Redocly loads the plugins its config file names, so it runs only in a project that is trusted.
    if not require('java-tools.core.trust').allows(r) then
      return util.error(('%s is not trusted, so Redocly does not run. Run :Java trust'):format(vim.fs.basename(r)))
    end

    vim.system({ 'redocly', 'lint', '--format', 'stylish', file }, { text = true, cwd = r }, function(res)
      vim.schedule(function()
        local out = (res.stdout or '') .. (res.stderr or '')
        util.scratch('java-tools://openapi-lint', vim.split(out, '\n', { plain = true }))
      end)
    end)
  end

  if args[1] then
    return lint(vim.fn.fnamemodify(args[1], ':p'))
  end

  common.ask_file('Spec file: ', source.files(r)[1] or '', lint)
end

return M
