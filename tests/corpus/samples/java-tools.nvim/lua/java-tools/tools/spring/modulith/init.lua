---@mod java-tools.tools.spring.modulith Spring Modulith
---
---@brief [[
---For projects that depend on Spring Modulith:
---
---  - diagnostics on imports that reach into another module's internal packages,
---    break its allowedDependencies, or close a cycle between modules
---  - a panel with every module: API, named interfaces, internal types, events,
---    dependencies and problems
---  - from a publishEvent call to its listeners, and from a listener to the code
---    that publishes its event
---  - runs the `ApplicationModules.of(...).verify()` test, writing it if missing
---
---Actions (`:Java modulith {action}`):
---  modules  Panel of the application modules             <leader>jMm
---  events   Listeners or publishers of the event here     <leader>jMe
---  verify   Run the module verification test             <leader>jMv
---@brief ]]

local util = require('java-tools.core.util')

local M = {
  desc = 'Spring Modulith: module boundaries, events and verification',
}

local function root()
  return require('java-tools.core.project').root_of(0)
end

---Calls `fn` with the module structure once the index is built, or says why not.
---@param r string
---@param fn fun(structure: java-tools.modulith.Structure, model: java-tools.index.Model)
local function with_structure(r, fn)
  if not require('java-tools.core.project').get(r).uses.modulith then
    util.warn('This project does not use Spring Modulith')
    return
  end

  local idx = require('java-tools.java.index')

  idx.ready(r, function()
    local model = idx.model(r)
    local structure = require('java-tools.tools.spring.modulith.model').of(model)

    if not structure then
      util.warn('No @SpringBootApplication or @Modulithic class found')
      return
    end

    fn(structure, model)
  end)
end

---Shows event sites, jumping straight to a single one.
---@param list java-tools.modulith.EventSite[]
---@param prompt string
local function pick_sites(list, prompt)
  if #list == 0 then
    util.notify(prompt .. ': none')
  elseif #list == 1 then
    util.jump(list[1].path, list[1].row, list[1].col)
  else
    vim.ui.select(list, {
      prompt = prompt,
      format_item = function(s)
        return ('%s  %s:%d'):format(s.where, vim.fs.basename(s.path), s.row + 1)
      end,
    }, function(s)
      if s then
        util.jump(s.path, s.row, s.col)
      end
    end)
  end
end

local function events_here()
  local r = root()
  local path = vim.api.nvim_buf_get_name(0)
  local row = vim.api.nvim_win_get_cursor(0)[1] - 1
  local line = vim.api.nvim_get_current_line()

  with_structure(r, function(_, model)
    local ev = require('java-tools.tools.spring.modulith.events')
    local sites = ev.sites(r, model)
    local event, side = ev.at(sites, path, row, line)

    if event and side then
      pick_sites(
        ev.of(sites, event, side),
        side == 'listen' and ('Listeners of ' .. event) or ('Publishers of ' .. event)
      )
      return
    end

    -- Anywhere else: every event, then where it's published or heard.
    local names, seen = {}, {}

    for _, s in ipairs(sites) do
      if not seen[s.event] then
        seen[s.event] = true
        table.insert(names, s.event)
      end
    end

    if event then
      names = { event }
    end

    vim.ui.select(names, {
      prompt = 'Event',
      format_item = function(n)
        return ('%s  (%d published, %d listeners)'):format(n, #ev.of(sites, n, 'publish'), #ev.of(sites, n, 'listen'))
      end,
    }, function(n)
      if n then
        local all = vim.list_extend(ev.of(sites, n, 'publish'), ev.of(sites, n, 'listen'))
        pick_sites(all, n)
      end
    end)
  end)
end

M.actions = {
  modules = {
    desc = 'Panel of the application modules',
    impl = function()
      local r = root()

      with_structure(r, function()
        require('java-tools.tools.spring.modulith.panel').open(r)
      end)
    end,
  },
  events = {
    desc = 'Listeners of the event published here, or publishers of the event heard here',
    impl = events_here,
  },
  verify = {
    desc = 'Run the module verification test, writing it if missing',
    impl = function()
      local r = root()

      with_structure(r, function(structure)
        require('java-tools.tools.spring.modulith.verify').run(r, structure)
      end)
    end,
  },
}

M.keys = {
  { 'Mm', 'modules' },
  { 'Me', 'events' },
  { 'Mv', 'verify' },
}

---Whether diagnostics apply: a main Java file of a Modulith project, index built.
---@param ctx java-tools.server.Ctx
---@return boolean
local function applies(ctx)
  return ctx.filetype == 'java'
    and ctx.path:find('/src/main/', 1, true) ~= nil
    and require('java-tools.core.project').get(ctx.root).uses.modulith == true
    and require('java-tools.java.index').is_built(ctx.root)
end

M.server = {
  filetypes = { 'java' },
  diagnostics = function(ctx)
    if not applies(ctx) then
      return nil
    end

    local idx = require('java-tools.java.index')
    local structure = require('java-tools.tools.spring.modulith.model').of(idx.model(ctx.root))
    local file = idx.file(ctx.path)

    if not structure or not file then
      return nil
    end

    local list =
      require('java-tools.tools.spring.modulith.inspect').file(ctx.root, structure, file, ctx.path, ctx.lines)
    return require('java-tools.java.lsputil').diagnostics(ctx.lines, list, 'modulith')
  end,
}

return M
