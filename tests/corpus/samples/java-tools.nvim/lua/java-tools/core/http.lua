---@mod java-tools.http fetching with curl
---
---@brief [[
---Every request goes through curl and speaks https only, also across redirects, except
---plain http to this machine. A URL that came from a project file or a response can't
---turn a download into a `file://` read or a cleartext hop. Every request has a connect
---timeout and a total time limit.
---@brief ]]

local M = {}

---@class java-tools.http.Opts
---@field headers? table<string,string>
---@field output? string File to write the body to.
---@field method? string
---@field data? string Request body. It goes to curl on stdin, so it is neither in the arguments nor read as a file.
---@field max_time? integer Seconds for the whole request, two minutes by default.

---Whether a URL points at this machine, where plain http is fine.
---@param url string
---@return boolean
function M.is_local(url)
  local authority = url:match('^%a[%w+.-]*://([^/?#]*)') or ''

  -- `http://localhost:80@evil.example/` sends the request to evil.example.
  if authority:find('[@\\%s]') then
    return false
  end

  local host = authority:match('^%[([^%]]+)%]') or authority:match('^([^:]+)')

  return host == 'localhost' or host == '127.0.0.1' or host == '::1'
end

---The curl command of `get`, or nil and why the URL is refused.
---@param url string
---@param opts? java-tools.http.Opts
---@return string[]|nil cmd, string|nil err
function M.cmd(url, opts)
  opts = opts or {}

  local cmd = { 'curl', '-sSL', '--fail', '--retry', '2', '-A', 'java-tools.nvim' }
  local scheme = url:match('^(%a[%w+.-]*)://')

  if scheme == 'https' then
    vim.list_extend(cmd, { '--proto', '=https', '--proto-redir', '=https' })
  elseif scheme == 'http' and M.is_local(url) then
    vim.list_extend(cmd, { '--proto', '=http,https', '--proto-redir', '=https' })
  else
    return nil, 'Refusing to fetch ' .. url .. ': only https is allowed'
  end

  vim.list_extend(cmd, { '--connect-timeout', '15', '--max-time', tostring(opts.max_time or 120) })

  for k, v in pairs(opts.headers or {}) do
    vim.list_extend(cmd, { '-H', k .. ': ' .. v })
  end

  if opts.method then
    vim.list_extend(cmd, { '-X', opts.method })
  end

  if opts.data then
    vim.list_extend(cmd, { '--data-binary', '@-' })
  end

  if opts.output then
    vim.list_extend(cmd, { '-o', opts.output })
  end

  table.insert(cmd, url)

  return cmd
end

---Fetches a URL. Calls back on the main loop with the body (empty when written to a file) or an error.
---@param url string
---@param cb fun(body: string|nil, err: string|nil)
---@param opts? java-tools.http.Opts
function M.get(url, cb, opts)
  opts = opts or {}
  local cmd, refused = M.cmd(url, opts)

  if not cmd then
    vim.schedule(function()
      cb(nil, refused)
    end)

    return
  end

  require('java-tools.core.children').system(cmd, { text = not opts.output, stdin = opts.data }, function(res)
    vim.schedule(function()
      if res.code ~= 0 then
        cb(nil, vim.trim(res.stderr or ('curl exited with ' .. res.code)))
      else
        cb(res.stdout or '')
      end
    end)
  end)
end

return M
