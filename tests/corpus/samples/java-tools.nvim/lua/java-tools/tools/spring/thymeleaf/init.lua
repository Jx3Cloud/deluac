---@mod java-tools.tools.spring.thymeleaf Thymeleaf templates
---
---@brief [[
---For Spring MVC projects that use Thymeleaf:
---
---  - `gd` on a view name in a controller opens its template, and on a fragment
---    reference, message key, URL or model attribute in a template jumps to it
---  - completion of th:* attributes, model attributes and their properties in ${...}
---    and *{...}, th:each variables, #{message} keys, @{/url} paths and fragments
---  - hover on th:* attributes and model attributes
---
---Actions (`:Java thymeleaf {action}`):
---  controller  Controller methods that render this template     <leader>jhc
---  template    Template of the view under the cursor, or pick one <leader>jht
---@brief ]]

local util = require('java-tools.core.util')

local M = {
  desc = 'Thymeleaf: views, model attributes, fragments, messages and URLs',
}

local function root()
  return require('java-tools.core.project').root_of(0)
end

local function provider()
  return require('java-tools.tools.spring.thymeleaf.provider')
end

M.actions = {
  controller = {
    desc = 'Controller methods that render this template',
    impl = function()
      local r = root()
      local p = provider()
      local view = p.view_of(r, vim.api.nvim_buf_get_name(0))

      if not view then
        util.warn('This file is not a template')
        return
      end

      require('java-tools.java.index').ready(r, function()
        local list = p.controllers_for(r, view)

        if #list == 0 then
          util.notify('No controller returns "' .. view .. '"')
        elseif #list == 1 then
          util.jump(list[1].path, list[1].method.row, list[1].method.col)
        else
          vim.ui.select(list, {
            prompt = 'Controllers of ' .. view,
            format_item = function(c)
              return c.type.name .. '#' .. c.method.name
            end,
          }, function(c)
            if c then
              util.jump(c.path, c.method.row, c.method.col)
            end
          end)
        end
      end)
    end,
    ft = { 'html' },
  },
  template = {
    desc = 'Open the template of the view under the cursor, or pick one',
    impl = function()
      local r = root()
      local p = provider()
      local line, col = vim.api.nvim_get_current_line(), vim.fn.col('.')

      for s, v, e in line:gmatch('()"([^"]*)"()') do
        if col > s and col < e then
          local file = p.template(r, v)

          if file then
            vim.cmd.edit(vim.fn.fnameescape(file))
            return
          end
        end
      end

      vim.ui.select(p.views(r), { prompt = 'Template' }, function(v)
        if v then
          vim.cmd.edit(vim.fn.fnameescape(p.template(r, v)))
        end
      end)
    end,
    ft = { 'java', 'html' },
  },
}

M.keys = {
  { 'hc', 'controller', ft = { 'html' } },
  { 'ht', 'template', ft = { 'java', 'html' } },
}

M.server = {
  filetypes = { 'html', 'java' },
  trigger_characters = { ':', '{', '.', '/', '"', ' ' },
  completion = function(ctx)
    return provider().completion(ctx)
  end,
  definition = function(ctx)
    return provider().definition(ctx)
  end,
  hover = function(ctx)
    return provider().hover(ctx)
  end,
}

return M
