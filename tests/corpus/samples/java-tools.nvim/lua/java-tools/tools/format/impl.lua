---@mod java-tools.tools.format.impl code styles and format on save

local config = require('java-tools.config.internal')
local idea = require('java-tools.tools.format.idea')
local util = require('java-tools.core.util')

local M = {}

local STATE = vim.fs.joinpath(vim.fn.stdpath('state') --[[@as string]], 'java-tools-format.json')
local P = 'org.eclipse.jdt.core.formatter.'

---@return table<string, { path: string, profile?: string }>
local function read_state()
  return util.json(util.read_file(STATE)) or {}
end

---Settings a .idea code style XML sets, as Eclipse formatter settings. Pure.
---@param xml string
---@return table<string, string>
function M.idea_to_eclipse(xml)
  -- Options in the Java section win over the general ones.
  local java = xml:match('<codeStyleSettings%s+language="JAVA">(.-)</codeStyleSettings>') or ''

  local function opt(name)
    local pat = '<option%s+name="' .. name .. '"%s+value="([^"]*)"'
    return java:match(pat) or xml:match(pat)
  end

  local out = {}
  local indent = opt('INDENT_SIZE')
  local tab = opt('TAB_SIZE')
  local cont = opt('CONTINUATION_INDENT_SIZE')
  local use_tab = opt('USE_TAB_CHARACTER')

  if indent then
    out[P .. 'indentation.size'] = indent
    out[P .. 'tabulation.size'] = tab or indent
  end

  if use_tab then
    out[P .. 'tabulation.char'] = use_tab == 'true' and 'tab' or 'space'
  end

  if cont and indent and tonumber(indent) and tonumber(indent) > 0 then
    out[P .. 'continuation_indentation'] = tostring(math.max(1, math.floor(tonumber(cont) / tonumber(indent))))
  end

  local margin = opt('RIGHT_MARGIN')

  if margin then
    out[P .. 'lineSplit'] = margin
    out[P .. 'comment.line_length'] = margin
  end

  local map = {
    BLANK_LINES_AROUND_METHOD = 'blank_lines_before_method',
    BLANK_LINES_AROUND_FIELD = 'blank_lines_before_field',
    BLANK_LINES_AFTER_IMPORTS = 'blank_lines_after_imports',
    BLANK_LINES_BEFORE_IMPORTS = 'blank_lines_before_imports',
    BLANK_LINES_AFTER_PACKAGE = 'blank_lines_after_package',
    KEEP_BLANK_LINES_IN_CODE = 'number_of_empty_lines_to_preserve',
  }

  for ij, ec in pairs(map) do
    local v = opt(ij)

    if v then
      out[P .. ec] = v
    end
  end

  return out
end

---An Eclipse formatter profile XML from settings. Pure.
---@param name string
---@param settings table<string, string>
---@return string
function M.eclipse_xml(name, settings)
  local keys = vim.tbl_keys(settings)
  table.sort(keys)
  local lines = {
    '<?xml version="1.0" encoding="UTF-8" standalone="no"?>',
    '<profiles version="23">',
    ('<profile kind="CodeFormatterProfile" name="%s" version="23">'):format(name),
  }

  for _, k in ipairs(keys) do
    table.insert(lines, ('<setting id="%s" value="%s"/>'):format(k, settings[k]))
  end

  table.insert(lines, '</profile>')
  table.insert(lines, '</profiles>')

  return table.concat(lines, '\n')
end

---Whether an XML file is a .idea code style.
---@param text string
---@return boolean
function M.is_idea(text)
  return text:find('<code_scheme', 1, true) ~= nil or text:find('<codeStyleSettings', 1, true) ~= nil
end

---First profile name in an Eclipse formatter XML.
---@param text string
---@return string|nil
function M.first_profile(text)
  return text:match('<profile[^>]-kind="CodeFormatterProfile"[^>]-name="([^"]+)"')
    or text:match('<profile[^>]-name="([^"]+)"[^>]-kind="CodeFormatterProfile"')
end

---Writes an Eclipse profile with the .idea default style under `settings`, and returns
---the URL and profile name jdtls reads it by.
---@param root string
---@param key string what the profile is made from, to name its file
---@param settings table<string, string>
---@return string url, string profile
local function idea_profile(root, key, settings)
  local name = 'idea ' .. vim.fs.basename(root)
  local out = vim.fs.joinpath(
    vim.fn.stdpath('cache') --[[@as string]],
    'java-tools',
    'styles',
    vim.fn.sha256(key):sub(1, 12) .. '.xml'
  )
  util.write_file(out, M.eclipse_xml(name, vim.tbl_extend('force', idea.DEFAULTS, settings)))

  return vim.uri_from_fname(out), name
end

---Turns a style file into a URL and profile jdtls can read, converting .idea ones.
---@param path string
---@param profile? string
---@param root string
---@return string|nil url, string|nil profile
local function resolve(path, profile, root)
  if path:match('^%a+://') then
    return path, profile
  end

  if not vim.startswith(path, '/') then
    path = vim.fs.joinpath(root, path)
  end

  local text = util.read_file(path)

  if not text then
    return nil
  end

  if M.is_idea(text) then
    return idea_profile(root, path, M.idea_to_eclipse(text))
  end

  return vim.uri_from_fname(path), profile or M.first_profile(text)
end

local AUTO = { 'eclipse-formatter.xml', '.java-format.xml', 'formatter.xml', '.idea/codeStyles/Project.xml' }

---The code style of a project: picked, configured, or found at the root.
---@param root string
---@return string|nil url, string|nil profile
function M.style_for(root)
  local picked = read_state()[root]

  if picked then
    return resolve(picked.path, picked.profile, root)
  end

  local o = config.tool('format')

  if o.style then
    return resolve(o.style, o.profile, root)
  end

  for _, rel in ipairs(AUTO) do
    local p = vim.fs.joinpath(root, rel)

    if util.exists(p) then
      return resolve(p, nil, root)
    end
  end

  -- A .idea project that kept the built-in style.
  if idea.applies(root) then
    return idea_profile(root, root .. '#idea-default', {})
  end
end

---The import layout jdtls should use for a .idea project, or nil for any other.
---@param root string
---@return { order: string[], star: integer, static_star: integer }|nil
function M.imports_for(root)
  if not idea.applies(root) then
    return nil
  end

  return idea.imports(util.read_file(vim.fs.joinpath(root, '.idea', 'codeStyles', 'Project.xml')))
end

---Sets the code style of the current project and pushes it to jdtls.
---@param path? string
---@param profile? string
function M.pick_style(path, profile)
  local jdtls = require('java-tools.core.jdtls')
  local root = jdtls.root(vim.api.nvim_buf_get_name(0))

  local function apply(p)
    if not p or p == '' then
      return
    end

    p = vim.fn.fnamemodify(vim.fn.expand(p), ':p')

    if not util.exists(p) then
      util.error(p .. ' does not exist')
      return
    end

    local state = read_state()
    state[root] = { path = p, profile = profile }
    util.write_file(STATE, vim.json.encode(state))

    local url, prof = M.style_for(root)
    jdtls.push_settings()
    util.notify(
      ('Code style for %s: %s%s'):format(
        vim.fs.basename(root),
        vim.fs.basename(p),
        prof and (' (' .. prof .. ')') or ''
      )
    )

    return url
  end

  if path then
    apply(path)
    return
  end

  local found = {}

  for _, rel in ipairs(AUTO) do
    if util.exists(vim.fs.joinpath(root, rel)) then
      table.insert(found, vim.fs.joinpath(root, rel))
    end
  end

  table.insert(found, 'Other file...')

  vim.ui.select(found, { prompt = 'Code style file' }, function(choice)
    if choice == 'Other file...' then
      require('java-tools.core.ui').prompt({ prompt = 'Path to formatter XML: ', completion = 'file' }, apply)
    else
      apply(choice)
    end
  end)
end

---Organize imports and format before a write. Bounded waits: a slow server never holds the write long.
---@param buf integer
---@param organize boolean
---@param format boolean
function M.on_save(buf, organize, format)
  local client = vim.lsp.get_clients({ bufnr = buf, name = 'jdtls' })[1]

  if not client then
    return
  end

  if organize then
    local params = vim.lsp.util.make_range_params(0, 'utf-16')
    params.context = { diagnostics = {} }
    local res = client:request_sync('java/organizeImports', params, 1500, buf)

    if res and res.result then
      vim.lsp.util.apply_workspace_edit(res.result, 'utf-16')
    end
  end

  if format then
    vim.lsp.buf.format { bufnr = buf, name = 'jdtls', timeout_ms = 2000 }
  end
end

return M
