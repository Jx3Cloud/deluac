---@mod java-tools.tools.spring.security.paths request matcher paths
---
---@brief [[
---Path patterns as request matchers read them: `*` matches within one segment, `**`
---matches any number of segments, and `{name}` is one segment. They are compared with
---the project's request mappings, and with each other to tell when one rule covers the
---next. See "Request Matchers" in
---https://docs.spring.io/spring-security/reference/servlet/authorization/authorize-http-requests.html
---@brief ]]

local M = {}

---Prefixes the project puts before its mappings with
---PathMatchConfigurer.addPathPrefix, like "/api". Cached until the index changes.
---@param root string
---@return string[]
function M.prefixes(root)
  return require('java-tools.tools.spring.security.project').fold(root, 'path-prefixes', {
    init = function()
      return {}
    end,
    read = function(text)
      local found = {}

      for prefix in text:gmatch('addPathPrefix%s*%(%s*"([^"]*)"') do
        found[#found + 1] = '/' .. prefix:gsub('^/+', ''):gsub('/+$', '')
      end

      return #found > 0 and found or nil
    end,
    merge = function(acc, found)
      vim.list_extend(acc, found)
    end,
  })
end

---The paths requests reach the project's mappings on: each mapping's path, and the
---same behind each prefix.
---@param model java-tools.index.Model
---@param prefixes string[]
---@return string[]
function M.served(model, prefixes)
  local out = {}

  for _, m in ipairs(model.mappings or {}) do
    if m.path and m.path ~= '' then
      out[#out + 1] = m.path

      for _, prefix in ipairs(prefixes) do
        out[#out + 1] = prefix .. m.path
      end
    end
  end

  return out
end

---Paths to offer in a matcher: each served path, with a `/**` form of each.
---@param model java-tools.index.Model
---@param prefixes string[]
---@return string[]
function M.of_model(model, prefixes)
  local seen = {}

  for _, path in ipairs(M.served(model, prefixes)) do
    seen[path] = true
    local base = path:gsub('/{[^}]*}.*$', ''):gsub('/$', '')

    if base ~= '' then
      seen[base .. '/**'] = true
    end
  end

  local out = vim.tbl_keys(seen)
  table.sort(out)

  return out
end

---@param path string
---@return string[]
local function segments(path)
  return vim.split(path, '/', { trimempty = true })
end

---Whether one pattern segment matches one path segment. A `{var}` on either side
---stands for any value.
---@param pat string
---@param seg string
local function segment_matches(pat, seg)
  if pat:match('^{.*}$') or seg:match('^{.*}$') then
    return true
  end

  local lua = '^' .. pat:gsub('[%^%$%(%)%%%.%[%]%+%-]', '%%%0'):gsub('%*', '[^/]*'):gsub('%?', '.') .. '$'

  return seg:match(lua) ~= nil
end

---Whether `pattern` matches the request mapping `path`.
---@param pattern string
---@param path string
---@return boolean
function M.matches(pattern, path)
  local p, s = segments(pattern), segments(path)

  local function from(pi, si)
    if pi > #p then
      return si > #s
    end

    if p[pi] == '**' then
      for k = si, #s + 1 do
        if from(pi + 1, k) then
          return true
        end
      end

      return false
    end

    return si <= #s and segment_matches(p[pi], s[si]) and from(pi + 1, si + 1)
  end

  return from(1, 1)
end

---Whether every request `narrow` matches is matched by `broad` already, as far as a
---plain prefix tells: `/api/**` covers `/api` and `/api/admin/**`, and `/**` covers all.
---@param broad string
---@param narrow string
---@return boolean
function M.covers(broad, narrow)
  if broad == narrow or broad == '/**' or broad == '**' then
    return true
  end

  local prefix = broad:match('^(.*)/%*%*$')

  if not prefix or prefix:find('[*?{]') then
    return false
  end

  return narrow == prefix or vim.startswith(narrow, prefix .. '/')
end

-- First segments the framework or static files serve, not a controller.
local SERVED_ELSEWHERE = {
  actuator = true,
  assets = true,
  css = true,
  error = true,
  favicon = true,
  fonts = true,
  ['h2-console'] = true,
  images = true,
  img = true,
  js = true,
  login = true,
  logout = true,
  oauth2 = true,
  saml2 = true,
  static = true,
  ['swagger-ui'] = true,
  ['swagger-ui.html'] = true,
  ['api-docs'] = true,
  v3 = true,
  webjars = true,
  ws = true,
}

local STATIC_DIRS = { 'static', 'public', 'resources', 'META-INF/resources' }

---First segment of the actuator base path when the project moves it, like `management`
---for `management.endpoints.web.base-path=/management`.
---@param root string
---@return string|nil
local function actuator_base(root)
  local util = require('java-tools.core.util')

  local resources = vim.fs.joinpath(root, 'src', 'main', 'resources')
  local files = util.glob(resources, 'application*.{properties,yml,yaml}')

  -- Spring Boot also reads config/, where JHipster keeps its files.
  vim.list_extend(files, util.glob(resources, 'config/application*.{properties,yml,yaml}'))

  for _, f in ipairs(files) do
    local text = util.read_file(f) or ''
    local base = text:match('management%.endpoints%.web%.base%-path%s*[=:]%s*([^%s#]+)')
      or text:match('management:.-endpoints:.-web:.-base%-path:%s*["\']?([^%s#"\']+)')

    if base then
      return base:match('^/?([^/]+)')
    end
  end
end

---Whether a pattern is for something other than a request mapping: static files,
---Spring Security's own login and logout, actuator (under its own base path too),
---docs, or everything.
---@param root string
---@param pattern string
---@return boolean
function M.served_elsewhere(root, pattern)
  local segs = segments(pattern)
  local first = segs[1]

  if not first or first:find('[*?{]') or SERVED_ELSEWHERE[first] or SERVED_ELSEWHERE[first:match('^[^.]+')] then
    return true
  end

  -- A file name, like /robots.txt or /*.html.
  if segs[#segs]:find('.', 1, true) then
    return true
  end

  if first == actuator_base(root) then
    return true
  end

  for _, dir in ipairs(STATIC_DIRS) do
    if vim.uv.fs_stat(vim.fs.joinpath(root, 'src', 'main', 'resources', dir, first)) then
      return true
    end
  end

  -- War-style projects, JHipster among them, keep static files in src/main/webapp.
  return vim.uv.fs_stat(vim.fs.joinpath(root, 'src', 'main', 'webapp', first)) ~= nil
end

return M
