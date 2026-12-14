---@mod java-tools.tools.xml.schemas schemas LemMinX reads from disk
---
---@brief [[
---LemMinX can download any schema an XML file names, which sends a request to whatever
---host the file picks. So that download is off. The schemas of pom.xml, settings.xml and
---persistence.xml are fetched here instead, once, from their own https hosts that this
---list names, and handed to LemMinX through a catalog of local files. After the first run
---they work offline.
---@brief ]]

local download = require('java-tools.core.download')

local M = {}

---@class java-tools.xml.Schema
---@field url string The systemId the XML files use.
---@field file string

---@type java-tools.xml.Schema[]
M.KNOWN = {
  { url = 'https://maven.apache.org/xsd/maven-4.0.0.xsd', file = 'maven-4.0.0.xsd' },
  { url = 'https://maven.apache.org/xsd/settings-1.2.0.xsd', file = 'settings-1.2.0.xsd' },
  { url = 'https://jakarta.ee/xml/ns/persistence/persistence_3_0.xsd', file = 'persistence_3_0.xsd' },
}

---@return string
function M.dir()
  return vim.fs.joinpath(vim.fn.stdpath('cache') --[[@as string]], 'java-tools', 'xml')
end

---An OASIS catalog mapping each schema's URL, with the http spelling old poms use, to its local file.
---@param present java-tools.xml.Schema[]
---@param dir string
---@return string
function M.catalog_text(present, dir)
  local lines = { '<?xml version="1.0"?>', '<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">' }

  for _, s in ipairs(present) do
    local target = vim.uri_from_fname(vim.fs.joinpath(dir, s.file))

    for _, url in ipairs { s.url, (s.url:gsub('^https:', 'http:')) } do
      table.insert(lines, ('  <system systemId="%s" uri="%s"/>'):format(url, target))
      table.insert(lines, ('  <uri name="%s" uri="%s"/>'):format(url, target))
    end
  end

  table.insert(lines, '</catalog>')

  return table.concat(lines, '\n') .. '\n'
end

---Fetches the schemas that are missing and writes the catalog of those present. Calls back
---with the catalog's path, or nil when no schema is available yet.
---@param cb fun(catalog: string|nil)
function M.ensure(cb)
  local dir = M.dir()
  local left = #M.KNOWN

  local function done()
    local present = vim.tbl_filter(function(s)
      return vim.uv.fs_stat(vim.fs.joinpath(dir, s.file)) ~= nil
    end, M.KNOWN)

    if #present == 0 then
      return cb(nil)
    end

    local catalog = vim.fs.joinpath(dir, 'catalog.xml')
    cb(require('java-tools.core.util').write_file(catalog, M.catalog_text(present, dir)) and catalog or nil)
  end

  for _, s in ipairs(M.KNOWN) do
    local dest = vim.fs.joinpath(dir, s.file)

    if vim.uv.fs_stat(dest) then
      left = left - 1
    else
      -- These schemas come from the host named in this file, over https. Their sources publish no checksum.
      download.file(s.url, dest, { unverified = true, max_time = 60 }, function()
        left = left - 1

        if left == 0 then
          done()
        end
      end)
    end
  end

  if left == 0 then
    done()
  end
end

return M
