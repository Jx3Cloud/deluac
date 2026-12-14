---@mod java-tools.tools.spring.actions.usages Spring property usages
---
---@brief [[
---Finds where a property is used, starting from the key under the cursor, and fills
---the quickfix list.
---@brief ]]

local util = require('java-tools.core.util')
local index = require('java-tools.java.index')

local M = {}

---Key under the cursor in a properties or YAML file, or in @Value("${...}").
---@return string|nil
local function property_at_cursor()
  local line = vim.api.nvim_get_current_line()
  local ft = vim.bo.filetype

  if ft == 'jproperties' then
    return line:match('^%s*([%w%.%-_%[%]]+)%s*[=:]')
  end

  if ft == 'yaml' then
    -- Build the dotted path from the indentation of the lines above.
    local row = vim.fn.line('.')
    local key = line:match('^%s*([%w%-_]+):')

    if not key then
      return nil
    end

    local parts = { key }
    local indent = #line:match('^(%s*)')

    for r = row - 1, 1, -1 do
      local l = vim.fn.getline(r)
      local ind = #l:match('^(%s*)')
      local k = l:match('^%s*([%w%-_]+):')

      if k and ind < indent then
        table.insert(parts, 1, k)
        indent = ind

        if ind == 0 then
          break
        end
      end
    end

    return table.concat(parts, '.')
  end

  local col = vim.fn.col('.')

  for s, key, e in line:gmatch('()%${([^}:]+)[^}]*}()') do
    if col >= s and col <= e then
      return key
    end
  end

  return line:match('%${([^}:]+)')
end

---Finds where a property is used: @Value, ${...} placeholders, @ConfigurationProperties
---fields and the config files. Results go to the quickfix list.
---@param root string
---@param key? string
function M.usages(root, key)
  key = key or property_at_cursor()

  if not key then
    util.warn('No property under the cursor')
    return
  end

  local items = {}
  local relaxed = key:gsub('%-', ''):lower()

  -- @ConfigurationProperties bindings.
  index.ready(root, function()
    for _, cp in ipairs(index.model(root).config_props) do
      for _, k in ipairs(cp.keys) do
        if k.key:gsub('%-', ''):lower() == relaxed then
          items[#items + 1] = {
            filename = cp.path,
            lnum = k.field.row + 1,
            col = k.field.col + 1,
            text = '@ConfigurationProperties ' .. cp.type.name .. '.' .. k.field.name,
          }
        end
      end
    end

    local rg = vim.fn.executable('rg') == 1
    local pattern = util.pesc(key)
    -- `--` and `-e` keep a key from a project file from being read as an option.
    local cmd = rg
        and { 'rg', '--vimgrep', '--fixed-strings', '-g', '*.{java,properties,yml,yaml,xml,html}', '--', key, root }
      or {
        'grep',
        '-rnF',
        '--include=*.java',
        '--include=*.properties',
        '--include=*.yml',
        '--include=*.yaml',
        '-e',
        key,
        '--',
        root,
      }

    require('java-tools.core.children').system(cmd, { text = true }, function(res)
      vim.schedule(function()
        for _, l in ipairs(vim.split(res.stdout or '', '\n', { trimempty = true })) do
          local file, lnum, col, text

          if rg then
            file, lnum, col, text = l:match('^(.-):(%d+):(%d+):(.*)$')
          else
            file, lnum, text = l:match('^(.-):(%d+):(.*)$')
            col = 1
          end

          if file and not file:find('/target/', 1, true) and not file:find('/build/', 1, true) then
            -- Keep whole-key matches, not keys that only start the same.
            local after = text:match(pattern .. '(.?)')

            if after == '' or not after or not after:match('[%w%-_]') then
              items[#items + 1] = { filename = file, lnum = tonumber(lnum), col = tonumber(col), text = vim.trim(text) }
            end
          end
        end

        vim.fn.setqflist({}, ' ', { title = 'Usages of ' .. key, items = items })

        if #items == 0 then
          util.notify('No usages of ' .. key)
        else
          vim.cmd('botright copen')
        end
      end)
    end)
  end)
end

return M
