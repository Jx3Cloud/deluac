---@mod java-tools.tools.spring.openapi.actions.spec OpenAPI spec actions
---
---@brief [[
---Opens, previews, compares and saves the project's OpenAPI spec.
---@brief ]]

local common = require('java-tools.tools.spring.openapi.actions.common')
local source = require('java-tools.tools.spring.openapi.source')
local subset = require('java-tools.tools.spring.openapi.subset')
local util = require('java-tools.core.util')
local yaml = require('java-tools.tools.spring.openapi.yaml')

local M = {}

---Shows the comparison of two specs, with `d` for a side by side diff.
---@param a table
---@param b table
---@param names string[]
local function show_comparison(a, b, names)
  local compare = require('java-tools.tools.spring.openapi.compare')
  local lines, count = compare.report(a, b, names)
  table.insert(lines, 1, '# ' .. names[1] .. ' against ' .. names[2] .. '. d shows both side by side, q closes.')
  local buf = util.scratch('java-tools://openapi-compare', lines, { filetype = 'diff' })

  vim.keymap.set('n', 'd', function()
    vim.cmd('tabnew')
    common.show_yaml('openapi-a.yaml', compare.plain(a), 'enew')
    vim.cmd('diffthis')
    common.show_yaml('openapi-b.yaml', compare.plain(b), 'vertical new')
    vim.cmd('diffthis')
  end, { buffer = buf, nowait = true, desc = 'Both specs side by side' })

  util.notify(('%d differences'):format(count))
end

function M.spec()
  common.with_spec(function(spec)
    common.show_yaml('openapi.yaml', spec.doc, 'vertical new')
    util.notify('OpenAPI from ' .. spec.origin)
  end)
end

function M.preview()
  common.with_spec(function(spec, r)
    require('java-tools.java.index').ready(r, function()
      local part = subset.subset(spec.doc, subset.endpoints_here(r))

      if not part then
        util.notify('The spec has no endpoint of this file')
        return
      end

      common.show_yaml('openapi-preview.yaml', part, 'vertical new')
    end)
  end)
end

function M.diff(args)
  local r = common.root()

  source.fetch_live(r, function(live, err)
    if not live then
      util.warn('No running app to compare with: ' .. tostring(err))
      return
    end

    local function compare_with(file)
      local other, rerr = source.read_file(file)

      if not other then
        util.error(rerr --[[@as string]])
        return
      end

      show_comparison(live.doc, other.doc, { 'the app', vim.fs.basename(file) })
    end

    if args[1] then
      return compare_with(vim.fn.fnamemodify(args[1], ':p'))
    end

    common.ask_file('Compare with: ', source.files(r)[1] or '', compare_with)
  end)
end

function M.save(args)
  local r = common.root()

  source.fetch_live(r, function(live, err)
    if not live then
      util.warn('No running app: ' .. tostring(err))
      return
    end

    local function write(path)
      local text = path:match('%.json$') and yaml.encode_json(live.doc) or yaml.encode(live.doc)
      util.write_file(path, text)
      vim.cmd.edit(vim.fn.fnameescape(path))
      util.notify('Saved the spec of ' .. live.origin)
    end

    if args[1] then
      return write(vim.fn.fnamemodify(args[1], ':p'))
    end

    common.ask_file('Save to: ', vim.fs.joinpath(r, 'src', 'main', 'resources', 'static', 'openapi.yaml'), write)
  end)
end

return M
