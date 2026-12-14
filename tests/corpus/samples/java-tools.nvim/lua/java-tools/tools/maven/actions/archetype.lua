---@mod java-tools.tools.maven.actions.archetype Maven archetypes
---
---@brief [[
---Generates a project from an archetype found on Maven Central.
---@brief ]]

local async = require('java-tools.core.async')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local central = require('java-tools.tools.maven.central')
local term = require('java-tools.core.term')

local M = {}

---Generates a project from an archetype.
---@param args string[] search words
function M.archetype(args)
  async.run(function()
    local q = table.concat(args, ' ')

    if q == '' then
      q = ui.input('Search archetypes', 'quickstart')
    end

    if not q then
      return
    end

    -- Central's search splits artifact names into words, so also ask for the standard
    -- archetypes and for artifact ids containing the text.
    local results, seen = {}, {}

    local function collect(query, rows)
      local found = async.await(function(cb)
        central.search(query, cb, { packaging = 'maven-archetype', rows = rows })
      end)

      for _, r in ipairs(found) do
        local id = r.g .. ':' .. r.a
        local hay = id:lower()

        if not seen[id] and (query ~= 'g:org.apache.maven.archetypes' or hay:find(q:lower(), 1, true)) then
          seen[id] = true
          table.insert(results, r)
        end
      end
    end

    collect('g:org.apache.maven.archetypes', 60)
    collect('a:*' .. q:gsub('%s+', '*') .. '*', 40)
    collect(q, 40)

    -- The standard ones first.
    table.sort(results, function(x, y)
      local xs, ys = x.g == 'org.apache.maven.archetypes', y.g == 'org.apache.maven.archetypes'

      if xs ~= ys then
        return xs
      end

      return x.g .. x.a < y.g .. y.a
    end)

    if #results == 0 then
      util.warn('No archetype matches ' .. q)
      return
    end

    local arch = ui.pick_one(results, 'Archetype', function(r)
      return r.g .. ':' .. r.a .. '  ' .. (r.v or '')
    end)

    if not arch then
      return
    end

    local group = ui.input('groupId', 'com.example')
    local artifact = group and ui.input('artifactId', 'demo')
    local package = artifact and ui.input('package', group .. '.' .. artifact:gsub('[^%w]', ''))
    local parent = package and ui.input('Create in folder', vim.fn.getcwd())

    if not parent then
      return
    end

    parent = vim.fn.fnamemodify(vim.fn.expand(parent), ':p'):gsub('/$', '')
    vim.fn.mkdir(parent, 'p')

    local dest = vim.fs.joinpath(parent, artifact)

    if util.exists(dest) then
      util.error(dest .. ' already exists')
      return
    end

    local cmd = {
      'mvn',
      '-B',
      '-ntp',
      'archetype:generate',
      '-DarchetypeGroupId=' .. arch.g,
      '-DarchetypeArtifactId=' .. arch.a,
      '-DarchetypeVersion=' .. arch.v,
      '-DgroupId=' .. group,
      '-DartifactId=' .. artifact,
      '-Dpackage=' .. package,
      '-Dversion=0.1.0-SNAPSHOT',
      '-DinteractiveMode=false',
    }

    term.background(cmd, parent, function(code, stdout)
      if code ~= 0 then
        local errs = vim.tbl_filter(function(l)
          return l:match('^%[ERROR%]')
        end, util.lines(stdout))
        util.error('archetype:generate failed:\n' .. table.concat(vim.list_slice(errs, 1, 8), '\n'))
        return
      end

      require('java-tools.tools.new').open_project(dest)
    end, 'Generating ' .. artifact .. ' from ' .. arch.a)
  end)
end

return M
