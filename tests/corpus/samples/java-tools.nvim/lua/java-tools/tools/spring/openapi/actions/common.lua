---@mod java-tools.tools.spring.openapi.actions.common OpenAPI action helpers
---
---@brief [[
---What the actions share: finding the project root, running with the project's spec,
---showing a spec as YAML and asking for a file.
---@brief ]]

local source = require('java-tools.tools.spring.openapi.source')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')
local yaml = require('java-tools.tools.spring.openapi.yaml')

local M = {}

function M.root()
  local path = vim.api.nvim_buf_get_name(0)
  return require('java-tools.core.jdtls').root(path ~= '' and path or vim.fs.joinpath(vim.fn.getcwd(), 'x'))
end

---Runs `fn` with the project's spec, or reports why there is none.
---@param fn fun(spec: java-tools.openapi.Spec, r: string)
function M.with_spec(fn)
  local r = M.root()

  source.get(r, function(spec, err)
    if not spec then
      util.warn(err --[[@as string]])
      return
    end

    fn(spec, r)
  end)
end

---Opens a spec in a scratch buffer as YAML.
---@param name string
---@param doc table
---@param split? string
function M.show_yaml(name, doc, split)
  local text = yaml.encode(doc)
  util.scratch('java-tools://' .. name, vim.split(text, '\n', { plain = true }), { filetype = 'yaml', split = split })
end

---Asks for a file, offering the first one given.
---@param title string
---@param default string
---@param fn fun(path: string)
function M.ask_file(title, default, fn)
  ui.prompt({ prompt = title, default = default, completion = 'file' }, function(path)
    if path and path ~= '' then
      fn(vim.fn.fnamemodify(path, ':p'))
    end
  end)
end

return M
