---@mod java-tools.tools.test.navigate test and subject
---
---@brief [[
---Jumps from a class to its test and back. jdtls answers first; when it finds
---nothing, the names decide: `Foo` has `FooTest`, `FooTests`, `FooIT` or `TestFoo`
---in the same package under src/test/java. When there is no test, it offers to
---create one.
---@brief ]]

local jdtls = require('java-tools.core.jdtls')
local util = require('java-tools.core.util')

local M = {}

local SUFFIXES = { 'Test', 'Tests', 'IT', 'ITCase', 'Spec' }

---Package and class of a Java file path, from its source folder.
---@param path string
---@return string|nil pkg_path, string name, string|nil src_root, string|nil kind
function M.split(path)
  local root, kind, rel = path:match('^(.*)/src/(%w+)/java/(.+)%.java$')
  local name = vim.fn.fnamemodify(path, ':t:r')

  if not rel then
    return nil, name
  end

  local pkg = vim.fs.dirname(rel)

  return pkg == '.' and '' or pkg, name, root, kind
end

---Candidate counterpart paths of a file by naming convention.
---@param path string
---@return string[] existing, string suggested
function M.candidates(path)
  local pkg, name, root, kind = M.split(path)

  if not root then
    return {}, ''
  end

  local found = {}

  local function add(p)
    if util.exists(p) then
      table.insert(found, p)
    end
  end

  if kind == 'test' then
    local subject = name

    for _, s in ipairs(SUFFIXES) do
      if vim.endswith(name, s) and #name > #s then
        subject = name:sub(1, #name - #s)
        break
      end
    end

    if subject == name and vim.startswith(name, 'Test') then
      subject = name:sub(5)
    end

    add(vim.fs.joinpath(root, 'src', 'main', 'java', pkg, subject .. '.java'))

    return found, vim.fs.joinpath(root, 'src', 'main', 'java', pkg, subject .. '.java')
  end

  for _, s in ipairs(SUFFIXES) do
    add(vim.fs.joinpath(root, 'src', 'test', 'java', pkg, name .. s .. '.java'))
  end

  add(vim.fs.joinpath(root, 'src', 'test', 'java', pkg, 'Test' .. name .. '.java'))

  return found, vim.fs.joinpath(root, 'src', 'test', 'java', pkg, name .. 'Test.java')
end

---Text of a new JUnit 5 test for a class.
---@param pkg string dotted package
---@param subject string
---@param project java-tools.Project
---@return string[]
function M.template(pkg, subject, project)
  local spring = project.uses.spring_boot
  local imports = { 'static org.assertj.core.api.Assertions.assertThat', 'org.junit.jupiter.api.Test' }

  if spring then
    vim.list_extend(imports, {
      'org.springframework.beans.factory.annotation.Autowired',
      'org.springframework.boot.test.context.SpringBootTest',
    })
  end

  local lines = require('java-tools.java.imports').header(pkg, imports, { root = project.root })

  if spring then
    table.insert(lines, '@SpringBootTest')
  end

  table.insert(lines, ('class %sTest {'):format(subject))
  table.insert(lines, '')

  if spring then
    table.insert(lines, '    @Autowired')
    table.insert(lines, ('    private %s %s;'):format(subject, util.lower_first(subject)))
  else
    table.insert(lines, ('    private final %s %s = new %s();'):format(subject, util.lower_first(subject), subject))
  end

  table.insert(lines, '')
  table.insert(lines, '    @Test')
  table.insert(lines, '    void works() {')
  table.insert(lines, ('        assertThat(%s).isNotNull();'):format(util.lower_first(subject)))
  table.insert(lines, '    }')
  table.insert(lines, '}')

  return lines
end

---@param path string
local function create(path)
  local pkg, name = M.split(path)
  local subject = name:gsub('Test$', '')
  local project = require('java-tools.core.project').of(path)
  local lines = M.template((pkg or ''):gsub('/', '.'), subject, project)

  util.write_file(path, table.concat(lines, '\n') .. '\n')
  vim.cmd.edit(vim.fn.fnameescape(path))
  vim.api.nvim_win_set_cursor(0, { #lines - 2, 8 })
end

---@param found string[]
---@param suggested string
local function go(found, suggested)
  if #found == 1 then
    vim.cmd.edit(vim.fn.fnameescape(found[1]))
  elseif #found > 1 then
    vim.ui.select(found, { prompt = 'Go to', format_item = vim.fn.fnamemodify }, function(p)
      if p then
        vim.cmd.edit(vim.fn.fnameescape(p))
      end
    end)
  elseif suggested ~= '' and suggested:find('/src/test/') then
    vim.ui.select({ 'Create ' .. vim.fs.basename(suggested), 'Cancel' }, { prompt = 'No test yet' }, function(c)
      if c and c:match('^Create') then
        create(suggested)
      end
    end)
  else
    util.notify('Found nothing to jump to')
  end
end

function M.toggle()
  local path = vim.api.nvim_buf_get_name(0)
  local found, suggested = M.candidates(path)

  if #found > 0 then
    go(found, suggested)
    return
  end

  local client = jdtls.client()

  if not client then
    go(found, suggested)
    return
  end

  jdtls.execute('vscode.java.test.navigateToTestOrTarget', { vim.uri_from_bufnr(0) }, function(err, res)
    local items = {}

    if not err and type(res) == 'table' then
      for _, item in ipairs(res.items or res) do
        local uri = type(item) == 'table' and (item.uri or (item.location and item.location.uri)) or nil

        if uri then
          table.insert(items, vim.uri_to_fname(uri))
        end
      end
    end

    go(items, suggested)
  end)
end

return M
