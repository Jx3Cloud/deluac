---@mod java-tools.tools.spring.openapi.actions.generate OpenAPI generate action
---
---@brief [[
---Generates controller interfaces and models from a spec with OpenAPI Generator.
---@brief ]]

local common = require('java-tools.tools.spring.openapi.actions.common')
local source = require('java-tools.tools.spring.openapi.source')
local ui = require('java-tools.core.ui')

local M = {}

---The base package of the app: the package of its @SpringBootApplication class.
---@param r string
---@return string|nil
local function app_package(r)
  for _, list in pairs(require('java-tools.java.index').model(r).types) do
    for _, entry in ipairs(list) do
      for _, a in ipairs(entry.type.annotations) do
        if a.name == 'SpringBootApplication' then
          return entry.file.package
        end
      end
    end
  end
end

function M.generate(args)
  local r = common.root()

  local function run(spec_file, package)
    local progress = require('java-tools.core.progress')
    local token = progress.begin('OpenAPI Generator: ' .. vim.fs.basename(spec_file))

    require('java-tools.tools.spring.openapi.generator').generate(r, spec_file, package, function(written, rest)
      if not written then
        progress.finish(token, 'OpenAPI Generator failed: ' .. tostring(rest), true)
        return
      end

      local msg = ('Generated %d files in %s'):format(#written, package)

      if #rest > 0 then
        msg = msg .. (', left %d existing ones alone'):format(#rest)
      end

      progress.finish(token, msg)
    end)
  end

  local function ask_package(spec_file)
    if args[2] then
      return run(spec_file, args[2])
    end

    require('java-tools.java.index').ready(r, function()
      ui.prompt({ prompt = 'Package: ', default = (app_package(r) or 'com.example') .. '.openapi' }, function(pkg)
        if pkg and pkg ~= '' then
          run(spec_file, pkg)
        end
      end)
    end)
  end

  if args[1] then
    return ask_package(vim.fn.fnamemodify(args[1], ':p'))
  end

  common.ask_file('Spec file: ', source.files(r)[1] or '', ask_package)
end

return M
