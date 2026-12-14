---@mod java-tools.tools.maven.panel the Maven panel
---
---@brief [[
---A side panel for the Maven build of the current project:
---
---  each module
---    Lifecycle     <CR> runs the phase in that module
---    Plugins       open one to list its goals, <CR> runs a goal
---    Profiles      <Space> turns one on or off, `*` marks the active ones
---    Dependencies  what the pom declares, then the resolved tree on demand
---
---Panel keys besides the tree ones (`?` lists all):
---  r  run goals          R  run the last goals again
---  a  add a dependency   x  remove the dependency under the cursor
---  u  upgrades           e  effective POM
---  t  dependency tree    c  conflicts
---  O  offline on/off     S  skip tests on/off
---  gr reload in jdtls    gd go to the line in pom.xml
---@brief ]]

local actions = require('java-tools.tools.maven.actions')
local edit = require('java-tools.tools.maven.edit')
local goals = require('java-tools.tools.maven.panel.goals')
local nodes = require('java-tools.tools.maven.panel.nodes')
local pom = require('java-tools.tools.maven.pom')
local treeview = require('java-tools.tools.maven.treeview')
local util = require('java-tools.core.util')

local M = {
  KNOWN_GOALS = goals.KNOWN_GOALS,
  prefix = goals.prefix,
}

---Opens the panel for the project of the current buffer.
function M.open()
  local p = actions.current()

  if not p then
    return
  end

  local function header()
    local s = actions.settings(p.root)
    return {
      ' Maven  ' .. vim.fs.basename(p.root),
      (' offline %s · skip tests %s · %s'):format(
        s.offline and 'on' or 'off',
        s.skip_tests and 'on' or 'off',
        #s.profiles > 0 and ('-P' .. table.concat(s.profiles, ',')) or 'no profiles'
      ),
      ' ? keys',
      '',
    }
  end

  local function reopen_roots(view)
    view.roots = nodes.build_roots(require('java-tools.core.project').get(p.root))
    treeview.render(view)
  end

  local function from_source(fn)
    return function(node, view)
      local prev = vim.fn.win_getid(vim.fn.winnr('#'))

      if vim.api.nvim_win_is_valid(prev) then
        vim.api.nvim_set_current_win(prev)
      end

      fn(node, view)
    end
  end

  treeview.open('maven:' .. p.root, {
    title = 'Maven',
    roots = nodes.build_roots(p),
    header = header,
    refresh = reopen_roots,
    keys = {
      {
        '<Space>',
        'Toggle the profile under the cursor',
        function(node, view)
          if not (node and node.data and node.data.kind == 'profile') then
            return
          end

          local s = actions.settings(p.root)
          local id = node.data.id

          if vim.list_contains(s.profiles, id) then
            s.profiles = vim.tbl_filter(function(x)
              return x ~= id
            end, s.profiles)
          else
            table.insert(s.profiles, id)
          end

          local on = vim.list_contains(s.profiles, id)
          node.label = (on and '* ' or '  ') .. id
          node.hl = on and 'DiagnosticOk' or nil
          actions.save_settings()
          treeview.render(view)
        end,
      },
      {
        'r',
        'Run goals',
        from_source(function()
          actions.run {}
        end),
      },
      {
        'R',
        'Run the last goals again',
        from_source(function()
          actions.rerun()
        end),
      },
      {
        'a',
        'Add a dependency',
        from_source(function()
          actions.add {}
        end),
      },
      {
        'x',
        'Remove the dependency under the cursor',
        function(node, view)
          if not (node and node.data and node.data.kind == 'dep') then
            util.warn('Put the cursor on a declared dependency')
            return
          end

          local d = node.data.dep
          local e = pom.remove_dependency(edit.text(node.data.file), d.g, d.a)

          if e and edit.apply(node.data.file, { e }) then
            util.notify('Removed ' .. d.g .. ':' .. d.a)
            reopen_roots(view)
          end
        end,
      },
      {
        'gd',
        'Go to the line in pom.xml',
        function(node)
          local data = node and node.data

          if not data then
            return
          end

          local file = data.file or vim.fs.joinpath(p.root, 'pom.xml')
          local target = data.dep and data.dep.node

          vim.cmd.wincmd('p')
          vim.cmd.edit(vim.fn.fnameescape(file))

          if target then
            local text = edit.text(file)
            local row = util.offset_to_pos(text, target.open_s)
            vim.api.nvim_win_set_cursor(0, { row + 1, 0 })
            vim.cmd('normal! zz')
          end
        end,
      },
      {
        'u',
        'Upgrades',
        from_source(function()
          actions.upgrade()
        end),
      },
      {
        'e',
        'Effective POM',
        from_source(function()
          actions.effective_pom()
        end),
      },
      {
        't',
        'Dependency tree',
        from_source(function()
          actions.tree()
        end),
      },
      {
        'c',
        'Dependency conflicts',
        from_source(function()
          actions.analyze()
        end),
      },
      {
        'O',
        'Offline on/off',
        function(_, view)
          local s = actions.settings(p.root)
          s.offline = not s.offline
          actions.save_settings()
          treeview.render(view)
        end,
      },
      {
        'S',
        'Skip tests on/off',
        function(_, view)
          local s = actions.settings(p.root)
          s.skip_tests = not s.skip_tests
          actions.save_settings()
          treeview.render(view)
        end,
      },
      {
        'gr',
        'Reload the project in jdtls',
        function()
          edit.reload(vim.fs.joinpath(p.root, 'pom.xml'))
          edit.reload_all()
        end,
      },
    },
  })
end

return M
