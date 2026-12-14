---@mod java-tools.tools.spring.thymeleaf.provider.templates Thymeleaf template files
---
---@brief [[
---Where the templates of a project are: their folders, view names, fragments, and the
---message keys of the `messages*.properties` files.
---@brief ]]

local util = require('java-tools.core.util')
local watch = require('java-tools.core.watch')

local M = {}

---Folders with templates.
---@param root string
---@return string[]
function M.template_dirs(root)
  local prefix = require('java-tools.tools.flyway.schema').app_property(root, 'spring.thymeleaf.prefix')
    or 'classpath:/templates/'
  local rel = prefix:gsub('^classpath:/?', ''):gsub('/$', '')
  local dirs = {}

  for _, r in ipairs(require('java-tools.core.project').source_dirs(root, 'resources')) do
    local d = vim.fs.joinpath(r, rel)

    if util.is_dir(d) then
      dirs[#dirs + 1] = d
    end
  end

  return dirs
end

---File of a view name, or nil.
---@param root string
---@param view string like `jobs/list` or `redirect:/x`
---@return string|nil
function M.template(root, view)
  if view:match('^redirect:') or view:match('^forward:') then
    return nil
  end

  view = view:gsub('^/', ''):gsub('%s*::.*$', '')

  for _, d in ipairs(M.template_dirs(root)) do
    for _, suffix in ipairs { '.html', '', '.xhtml' } do
      local p = vim.fs.joinpath(d, view .. suffix)

      if suffix ~= '' or p:match('%.html$') then
        if util.exists(p) then
          return p
        end
      end
    end
  end
end

---View name of a template path.
---@param root string
---@param path string
---@return string|nil
function M.view_of(root, path)
  for _, d in ipairs(M.template_dirs(root)) do
    if vim.startswith(path, d .. '/') then
      return path:sub(#d + 2):gsub('%.html$', '')
    end
  end
end

---Every template view name. Kept until a file could have changed.
---@param root string
---@return string[]
function M.views(root)
  return watch.memo(root, 'thymeleaf.views', function()
    local out = {}

    for _, d in ipairs(M.template_dirs(root)) do
      for name, kind in vim.fs.dir(d, { depth = 10 }) do
        if kind == 'file' and name:match('%.html$') then
          out[#out + 1] = name:gsub('%.html$', '')
        end
      end
    end

    table.sort(out)

    return out, {}
  end)
end

---Message keys from messages*.properties. Kept until a file could have changed.
---@param root string
---@return { key: string, value: string, path: string, row: integer }[]
function M.messages(root)
  return watch.memo(root, 'thymeleaf.messages', function()
    local base = require('java-tools.tools.flyway.schema').app_property(root, 'spring.messages.basename') or 'messages'
    local out, seen, files = {}, {}, {}

    for b in base:gmatch('[^,]+') do
      b = vim.trim(b):gsub('^classpath:', '')

      for _, r in ipairs(require('java-tools.core.project').source_dirs(root, 'resources')) do
        local dir = vim.fs.joinpath(r, vim.fs.dirname(b) ~= '.' and vim.fs.dirname(b) or '')
        local stem = vim.fs.basename(b)

        if util.is_dir(dir) then
          for name in vim.fs.dir(dir) do
            if name:match('^' .. util.pesc(stem) .. '[_%w]*%.properties$') then
              local path = vim.fs.joinpath(dir, name)
              files[#files + 1] = vim.fs.normalize(path)

              for row, line in ipairs(util.lines(util.read_file(path) or '')) do
                local k, v = line:match('^%s*([^#!=:%s][^=:]-)%s*[=:]%s*(.*)$')

                if k and not seen[k] then
                  seen[k] = true
                  out[#out + 1] = { key = vim.trim(k), value = v, path = path, row = row - 1 }
                end
              end
            end
          end
        end
      end
    end

    return out, files
  end)
end

---Fragments a template declares.
---@param path string
---@return { name: string, row: integer, col: integer, sig: string }[]
function M.fragments(path)
  local out = {}

  for row, line in ipairs(util.lines(util.file_text(path) or '')) do
    for col, sig in line:gmatch('()th:fragment="([^"]+)"') do
      out[#out + 1] = { name = sig:match('^([%w_%-]+)'), sig = sig, row = row - 1, col = col - 1 }
    end
  end

  return out
end

return M
