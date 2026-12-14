---@mod java-tools.picker live search pickers
---
---@brief [[
---A floating picker whose results come from a search that runs as you type, like
---Maven Central or a running app. It uses Telescope when it's installed, and a
---floating prompt with a results list under it otherwise.
---
---Searches are debounced and stale answers are dropped, so typing never waits on
---the network.
---
--->lua
---  require('java-tools.core.picker').live {
---    title = 'Maven Central',
---    fetch = function(query, done) central.search(query, done) end,
---    format = function(item) return item.g .. ':' .. item.a end,
---    on_select = function(item) ... end,
---  }
---<
---@brief ]]

local M = {}

---@class java-tools.picker.Opts
---@field title string
---@field fetch fun(query: string, done: fun(items: any[], err?: string))
---@field format fun(item: any): string
---@field on_select fun(item: any)
---@field on_cancel? fun() Called when the picker closes without a pick.
---@field default? string Text the prompt starts with.
---@field debounce? integer Milliseconds of quiet before a search. Default 250.
---@field min_chars? integer Characters before the first search. Default 2.

---Runs `fetch` for the latest query only: a slower answer to an older query is dropped.
---@param opts java-tools.picker.Opts
---@param show fun(items: any[], status: string)
---@return fun(query: string) search, fun() stop Stops the timer for good when the picker closes.
local function searcher(opts, show)
  local generation = 0
  local timer = vim.uv.new_timer()

  return function(query)
    generation = generation + 1
    local mine = generation
    timer:stop()

    if #vim.trim(query) < (opts.min_chars or 2) then
      show({}, 'Type to search')
      return
    end

    show(nil, 'Searching…')

    timer:start(opts.debounce or 250, 0, function()
      vim.schedule(function()
        opts.fetch(query, function(items, err)
          if mine ~= generation then
            return
          end

          if err then
            show({}, 'Search failed: ' .. err)
          else
            show(items, #items == 0 and 'No results' or (#items .. ' results'))
          end
        end)
      end)
    end)
  end, function()
    generation = generation + 1

    if not timer:is_closing() then
      timer:stop()
      timer:close()
    end
  end
end

---@param opts java-tools.picker.Opts
---@return boolean shown
local function telescope(opts)
  local ok, pickers = pcall(require, 'telescope.pickers')

  if not ok then
    return false
  end

  local finders = require('telescope.finders')
  local actions = require('telescope.actions')
  local state = require('telescope.actions.state')

  local function finder(items)
    return finders.new_table {
      results = items,
      entry_maker = function(item)
        local text = opts.format(item)
        return { value = item, display = text, ordinal = text }
      end,
    }
  end

  local picker
  local search, stop = searcher(opts, function(items, status)
    if not picker or not picker.prompt_bufnr or not vim.api.nvim_buf_is_valid(picker.prompt_bufnr) then
      return
    end

    picker.results_border:change_title(opts.title .. ' (' .. status .. ')')

    if items then
      picker:refresh(finder(items), { reset_prompt = false })
    end
  end)

  picker = pickers.new({}, {
    prompt_title = opts.title,
    results_title = opts.title,
    default_text = opts.default,
    finder = finder {},
    -- The search already ranked the results. Keep its order.
    sorter = require('telescope.sorters').empty(),
    attach_mappings = function(bufnr)
      local chosen = false

      actions.select_default:replace(function()
        local entry = state.get_selected_entry()
        chosen = entry ~= nil
        actions.close(bufnr)

        if entry then
          opts.on_select(entry.value)
        end
      end)

      vim.api.nvim_create_autocmd('BufWipeout', {
        buffer = bufnr,
        once = true,
        callback = function()
          stop()

          if not chosen and opts.on_cancel then
            vim.schedule(opts.on_cancel)
          end
        end,
      })

      vim.api.nvim_buf_attach(bufnr, false, {
        on_lines = function()
          vim.schedule(function()
            if picker and vim.api.nvim_buf_is_valid(bufnr) then
              search(picker:_get_prompt())
            end
          end)
        end,
      })

      return true
    end,
  })

  picker:find()

  if opts.default and opts.default ~= '' then
    search(opts.default)
  end

  return true
end

---@param opts java-tools.picker.Opts
local function floating(opts)
  local ui = require('java-tools.core.ui')
  local width = ui.min_width()
  local height = math.min(15, vim.o.lines - 10)
  local col = math.floor((vim.o.columns - width) / 2)
  local row = math.floor((vim.o.lines - height - 4) / 2)

  local prompt_buf = vim.api.nvim_create_buf(false, true)
  local list_buf = vim.api.nvim_create_buf(false, true)
  vim.bo[prompt_buf].bufhidden = 'wipe'
  vim.bo[list_buf].bufhidden = 'wipe'

  local list_win = vim.api.nvim_open_win(list_buf, false, {
    relative = 'editor',
    style = 'minimal',
    border = 'rounded',
    width = width,
    height = height,
    row = row + 3,
    col = col,
    title = ' Type to search ',
    title_pos = 'center',
    footer = ' <C-n>/<C-p> move  <CR> pick  <Esc> cancel ',
    footer_pos = 'center',
    focusable = false,
  })
  vim.wo[list_win].cursorline = true

  local prompt_win = vim.api.nvim_open_win(prompt_buf, true, {
    relative = 'editor',
    style = 'minimal',
    border = 'rounded',
    width = width,
    height = 1,
    row = row,
    col = col,
    title = ' ' .. opts.title .. ' ',
    title_pos = 'center',
  })

  local items = {}
  local selected = 1
  local closed = false

  local chosen = false
  local stop_search

  local function close()
    if closed then
      return
    end

    closed = true
    stop_search()
    vim.cmd.stopinsert()
    pcall(vim.api.nvim_win_close, prompt_win, true)
    pcall(vim.api.nvim_win_close, list_win, true)

    if not chosen and opts.on_cancel then
      vim.schedule(opts.on_cancel)
    end
  end

  local function render(status)
    if closed then
      return
    end

    local lines = vim.tbl_map(opts.format, items)
    vim.api.nvim_buf_set_lines(list_buf, 0, -1, false, #lines > 0 and lines or { '' })
    vim.api.nvim_win_set_config(list_win, { title = ' ' .. status .. ' ', title_pos = 'center' })

    if #items > 0 then
      selected = math.min(math.max(selected, 1), #items)
      vim.api.nvim_win_set_cursor(list_win, { selected, 0 })
    end
  end

  local search
  search, stop_search = searcher(opts, function(found, status)
    if found then
      items = found
      selected = 1
    end

    render(status)
  end)

  local function move(delta)
    if #items > 0 then
      selected = (selected - 1 + delta) % #items + 1
      vim.api.nvim_win_set_cursor(list_win, { selected, 0 })
    end
  end

  local function pick()
    local item = items[selected]
    chosen = item ~= nil
    close()

    if item then
      vim.schedule(function()
        opts.on_select(item)
      end)
    end
  end

  local maps = {
    ['<CR>'] = pick,
    ['<C-n>'] = function()
      move(1)
    end,
    ['<Down>'] = function()
      move(1)
    end,
    ['<C-p>'] = function()
      move(-1)
    end,
    ['<Up>'] = function()
      move(-1)
    end,
    ['<Esc>'] = close,
    ['<C-c>'] = close,
  }

  for lhs, fn in pairs(maps) do
    vim.keymap.set({ 'i', 'n' }, lhs, fn, { buffer = prompt_buf, nowait = true })
  end

  vim.api.nvim_buf_attach(prompt_buf, false, {
    on_lines = function()
      vim.schedule(function()
        if not closed then
          search(vim.api.nvim_buf_get_lines(prompt_buf, 0, 1, false)[1] or '')
        end
      end)
    end,
  })

  vim.api.nvim_create_autocmd('WinLeave', { buffer = prompt_buf, once = true, callback = close })

  vim.api.nvim_buf_set_lines(prompt_buf, 0, -1, false, { opts.default or '' })
  vim.cmd.startinsert { bang = true }
  render('Type to search')
end

---Opens a live search picker.
---@param opts java-tools.picker.Opts
function M.live(opts)
  if not telescope(opts) then
    floating(opts)
  end
end

return M
