---@mod java-tools.tools.spring.modulith.verify the verification test
---
---@brief [[
---Runs the test that calls `ApplicationModules.of(App.class).verify()`, writing one
---first when the project has none.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---Test files that verify the module structure.
---@param root string
---@return string[]
function M.find(root)
  local out = {}

  for _, dir in ipairs(require('java-tools.core.project').source_dirs(root, 'test')) do
    for _, path in ipairs(util.find_files(dir, '%.java$')) do
      local text = util.file_text(path) or ''

      if text:find('ApplicationModules.of(', 1, true) then
        table.insert(out, path)
      end
    end
  end

  table.sort(out)

  return out
end

---Source of a verification test for an application class.
---@param base string
---@param app string
---@param root? string
---@return string[]
function M.source(base, app, root)
  local lines = require('java-tools.java.imports').header(base, {
    'org.junit.jupiter.api.Test',
    'org.springframework.modulith.core.ApplicationModules',
  }, { root = root })

  return vim.list_extend(lines, {
    'class ModularityTests {',
    '',
    '    @Test',
    '    void verifiesModularStructure() {',
    '        ApplicationModules.of(' .. app .. '.class).verify();',
    '    }',
    '}',
  })
end

---Writes the verification test, returning its path, or nil when there's nowhere to
---put it.
---@param root string
---@param structure java-tools.modulith.Structure
---@return string|nil
function M.generate(root, structure)
  local dirs = require('java-tools.core.project').source_dirs(root, 'test')
  local dir = dirs[1] or vim.fs.joinpath(root, 'src', 'test', 'java')
  local path = vim.fs.joinpath(dir, (structure.base:gsub('%.', '/')), 'ModularityTests.java')

  if util.exists(path) then
    return path
  end

  if not util.write_file(path, table.concat(M.source(structure.base, structure.app.name, root), '\n') .. '\n') then
    return nil
  end

  return path
end

---Opens the verification test, writing it if needed, and runs it.
---@param root string
---@param structure java-tools.modulith.Structure
function M.run(root, structure)
  local function start(path)
    vim.cmd.edit(vim.fn.fnameescape(path))
    local buf = vim.api.nvim_get_current_buf()
    local jdtls = require('java-tools.core.jdtls')

    if vim.lsp.get_clients({ bufnr = buf, name = jdtls.NAME })[1] then
      require('java-tools.tools.test.runner').run('class')
      return
    end

    -- A file just opened or written: run once jdtls has it.
    vim.api.nvim_create_autocmd('LspAttach', {
      buffer = buf,
      callback = function(args)
        local client = vim.lsp.get_client_by_id(args.data.client_id)

        -- Other servers attach too; wait for jdtls, then drop the autocmd.
        if client and client.name == jdtls.NAME then
          if vim.api.nvim_get_current_buf() == buf then
            require('java-tools.tools.test.runner').run('class')
          end

          return true
        end
      end,
    })
  end

  local found = M.find(root)

  if #found == 1 then
    start(found[1])
  elseif #found > 1 then
    vim.ui.select(found, {
      prompt = 'Verification test',
      format_item = function(p)
        return vim.fs.basename(p)
      end,
    }, function(p)
      if p then
        start(p)
      end
    end)
  else
    local path = M.generate(root, structure)

    if not path then
      util.error('Could not write the verification test')
      return
    end

    util.notify('Wrote ' .. vim.fn.fnamemodify(path, ':.'))
    start(path)
  end
end

return M
