---@mod java-tools.tools.ssr.catalog.platform platform API fixes
---
---@brief [[
---Calls that depend on the machine or are deprecated: the `URL` constructor, and the
---readers, writers and byte conversions that use the platform's charset.
---@brief ]]

local guards = require('java-tools.tools.ssr.catalog.guards')

local UTF8 = 'StandardCharsets.UTF_8'
local FILE_OR_NAME = { type = guards.FILE_OR_NAME }

local function import(name)
  return function(text, info)
    return require('java-tools.java.imports').add(text, { name }, { root = info.root })
  end
end

local function names_url(m)
  return m.file_text:find('import%s+java%.net%.URL;') ~= nil or m.file_text:find('import%s+java%.net%.%*;') ~= nil
end

local add_uri = import('java.net.URI')
local add_charset = import('java.nio.charset.StandardCharsets')

---@type java-tools.ssr.Entry[]
return {
  {
    id = 'url-constructor',
    name = 'new URL(spec)',
    desc = 'The URL constructors are deprecated since Java 20. URI.create(spec).toURL() works on any version.'
      .. ' It throws IllegalArgumentException where new URL threw MalformedURLException for a bad spec,'
      .. ' and toURL() can still throw MalformedURLException. Only the one-argument form changes',
    rules = {
      { search = 'new URL($s$)', replace = 'URI.create($s$).toURL()', filter = names_url },
    },
    post = function(text, info)
      return add_uri(text, info)
    end,
  },
  {
    id = 'missing-charset',
    name = 'Default charset',
    desc = 'getBytes(), new String(bytes), InputStreamReader, OutputStreamWriter, and FileReader and FileWriter'
      .. ' from Java 11 depend on the platform charset. These pass UTF-8. Java 18 and newer already default'
      .. ' to UTF-8 (JEP 400), so from there it is only a hint. A call that passes a charset is left alone',
    severity = { [18] = 'hint' },
    types = true,
    rules = {
      {
        search = '$s$.getBytes()',
        replace = '$s$.getBytes(' .. UTF8 .. ')',
        constraints = { s = { type = guards.STRING } },
      },
      {
        search = 'new String($b$)',
        replace = 'new String($b$, ' .. UTF8 .. ')',
        constraints = { b = { type = guards.BYTES } },
      },
      { search = 'new InputStreamReader($in$)', replace = 'new InputStreamReader($in$, ' .. UTF8 .. ')' },
      { search = 'new OutputStreamWriter($out$)', replace = 'new OutputStreamWriter($out$, ' .. UTF8 .. ')' },
      {
        search = 'new FileReader($f$)',
        replace = 'new FileReader($f$, ' .. UTF8 .. ')',
        constraints = { f = FILE_OR_NAME },
        since = 11,
      },
      {
        search = 'new FileWriter($f$)',
        replace = 'new FileWriter($f$, ' .. UTF8 .. ')',
        constraints = { f = FILE_OR_NAME },
        since = 11,
      },
    },
    post = add_charset,
  },
}
