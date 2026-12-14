---@mod java-tools.tools.new new projects
---
---@brief [[
---Starts a project of any kind. `:Java new` or <leader>jnN lists the kinds,
---`:Java new {java|spring|archetype|application|library|plain}` starts one, and
---<leader>jnn opens the Spring Initializr straight away.
---
---  Java project          Maven or Gradle, an application, a library or several modules that
---                        use each other, see |java-tools.tools.new.java|
---  Spring Boot           the Initializr screen, see |java-tools.tools.spring.initializr|
---  Maven archetype       any archetype on Maven Central, quickstart by default
---  Gradle application    `gradle init --type java-application`
---  Gradle library        `gradle init --type java-library`
---  Plain Java            a folder with src/Main.java and nothing else
---
---The new project opens in the current tab, with the tab's directory set to it.
---@brief ]]

local M = {
  desc = 'New projects: Java with Maven or Gradle, Spring Boot, Maven archetype, plain Java',
}

---Opens a project: sets the tab's directory and opens its main class or README.
---@param dir string
function M.open_project(dir)
  local util = require('java-tools.core.util')

  vim.cmd.tcd(vim.fn.fnameescape(dir))

  local candidates = util.find_files(dir, '%.java$')
  local main

  for _, f in ipairs(candidates) do
    if
      f:match('/src/main/') and (f:match('Application%.java$') or f:match('/App%.java$') or f:match('/Main%.java$'))
    then
      main = f
      break
    end
  end

  main = main or candidates[1]

  for _, f in ipairs { 'HELP.md', 'README.md' } do
    if not main and util.exists(vim.fs.joinpath(dir, f)) then
      main = vim.fs.joinpath(dir, f)
    end
  end

  if main then
    vim.cmd.edit(vim.fn.fnameescape(main))
  else
    vim.cmd.edit(vim.fn.fnameescape(dir))
  end

  util.notify('Opened ' .. vim.fs.basename(dir) .. '. jdtls is importing it.')
end

---Whether text can name a project folder and sit in a Java string: no slash, no quote, no
---leading dot, so the folder lands in the one the user picked.
---@param name string
---@return boolean
function M.plain_name(name)
  return name:match('^[%w][%w._-]*$') ~= nil
end

---A folder with src/Main.java, run with `java src/Main.java`.
local function plain_java()
  local async = require('java-tools.core.async')
  local ui = require('java-tools.core.ui')
  local util = require('java-tools.core.util')

  async.run(function()
    local name = ui.input('Project name', 'hello')

    if name and not M.plain_name(name) then
      return util.error(name .. ' is not a project name: use letters, digits, dots, dashes and underscores')
    end

    local parent = name and ui.input('Create in folder', vim.fn.getcwd())

    if not parent then
      return
    end

    local dest = vim.fs.joinpath(vim.fn.fnamemodify(vim.fn.expand(parent), ':p'):gsub('/$', ''), name)

    if util.exists(dest) then
      util.error(dest .. ' already exists')
      return
    end

    util.write_file(
      vim.fs.joinpath(dest, 'src', 'Main.java'),
      table.concat({
        'public class Main {',
        '',
        '    public static void main(String[] args) {',
        '        System.out.println("Hello from ' .. name .. '");',
        '    }',
        '}',
        '',
      }, '\n')
    )
    util.write_file(vim.fs.joinpath(dest, '.gitignore'), 'out/\n*.class\n')
    M.open_project(dest)
  end)
end

M.KINDS = {
  {
    'Java project with Maven or Gradle: application, library or several modules',
    function()
      require('java-tools.tools.new.java').start()
    end,
  },
  {
    'Spring Boot, from the Initializr',
    function()
      require('java-tools.tools.spring.initializr').open('new')
    end,
  },
  {
    'Maven archetype',
    function()
      require('java-tools.tools.maven.actions').archetype {}
    end,
  },
  {
    'Gradle application',
    function()
      require('java-tools.tools.gradle.actions').init('java-application')
    end,
  },
  {
    'Gradle library',
    function()
      require('java-tools.tools.gradle.actions').init('java-library')
    end,
  },
  { 'Plain Java, with no build tool', plain_java },
}

M.actions = {
  project = {
    desc = 'New project: Java with Maven or Gradle, Spring Boot, Maven archetype, plain Java',
    ft = { '*' },
    impl = function(args)
      local want = (args[1] or ''):lower()

      for _, k in ipairs(M.KINDS) do
        if want ~= '' and k[1]:lower():find(want, 1, true) then
          return k[2]()
        end
      end

      vim.ui.select(M.KINDS, {
        prompt = 'New project',
        format_item = function(k)
          return k[1]
        end,
      }, function(k)
        if k then
          k[2]()
        end
      end)
    end,
    complete = function()
      return { 'java', 'spring', 'maven', 'application', 'library', 'plain' }
    end,
  },
}

-- One action per kind, so `:Java new` alone lists them.
for i, kind in ipairs { 'java', 'spring', 'archetype', 'application', 'library', 'plain' } do
  M.actions[kind] = {
    desc = 'New project: ' .. M.KINDS[i][1],
    ft = { '*' },
    impl = function()
      M.KINDS[i][2]()
    end,
  }
end

M.keys = {
  { 'nN', 'project' },
}

return M
