---@mod java-tools.tools.spring.http .http requests, run with rest.nvim or kulala.nvim
---
---@brief [[
---The requests the spring and openapi tools write run as they are in rest.nvim and in
---kulala.nvim. Both are optional: they are only looked for when a request runs or a code
---lens is asked for. Without either the files are still written, and `:checkhealth
---java-tools` says what would run them. Nothing here sends a request itself.
---
---Set `tools.http.runner` to 'rest' or 'kulala' to choose. By default rest.nvim is used
---when installed, else kulala.nvim.
---
---Next to the requests, `http-client.env.json` gets a `local` environment with `host`
---(the port of the running app, else `server.port`) and an empty `token` when the project
---uses Spring Security. Keys the user already has in that file are never changed.
---kulala.nvim reads that file itself. For rest.nvim, which reads `.env` files, the `local`
---environment is loaded into the session when a request runs.
---
---With a runner installed, controller methods show a "Send request" code lens.
---
---Actions (`:Java http {action}`), keys under the prefix:
---  run      h r   Send the request under the cursor of an .http file
---  run_all  h a   Send every request of the .http file
---@brief ]]

local M = {
  desc = 'Run .http requests with rest.nvim or kulala.nvim, with a Send request code lens on controller methods',
}

local function runner()
  return require('java-tools.tools.spring.http.runner')
end

local function lens()
  return require('java-tools.tools.spring.http.lens')
end

M.actions = {
  run = {
    desc = 'Send the request under the cursor',
    impl = function()
      runner().run()
    end,
    ft = { 'http' },
  },
  run_all = {
    desc = 'Send every request of this .http file',
    impl = function()
      runner().run_all()
    end,
    ft = { 'http' },
  },
}

M.keys = {
  { 'Hr', 'run', ft = { 'http' } },
  { 'Ha', 'run_all', ft = { 'http' } },
}

M.server = {
  filetypes = { 'java' },
  code_lens = function(ctx)
    return lens().code_lens(ctx)
  end,
  commands = {
    ['java-tools.http.send'] = function(args)
      lens().send(args)
    end,
  },
}

function M.health()
  local h = vim.health
  local found = runner().pick()

  if found then
    h.ok(found.PLUGIN .. ' found, it runs the .http files')
  else
    h.info('rest.nvim or kulala.nvim would run the .http files and add a Send request code lens')
  end
end

return M
