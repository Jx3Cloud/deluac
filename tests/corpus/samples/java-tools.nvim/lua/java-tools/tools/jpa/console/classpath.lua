---@mod java-tools.tools.jpa.console.classpath the runtime classpath of a project
---
---@brief [[
---Asks jdtls for the runtime classpath of the project, the way the run and test tools do,
---and tells the compiled classes of the project (folders under its root, where the
---entities are) from the jars.
---@brief ]]

local jdtls = require('java-tools.core.jdtls')

local M = {}

---@class java-tools.jpa.Classpath
---@field all string[] Everything the Hibernate helper needs on its classpath.
---@field classes string[] Compiled class folders of the project.

---@param root string
---@param buf integer A Java buffer of the project.
---@param cb fun(cp: java-tools.jpa.Classpath|nil, err: string|nil)
function M.resolve(root, buf, cb)
  local uri = vim.uri_from_bufnr(buf)

  jdtls.execute('java.project.getClasspaths', { uri, vim.json.encode { scope = 'runtime' } }, function(err, res)
    if err or not res then
      return cb(nil, 'jdtls could not resolve the classpath: ' .. (err and err.message or 'no answer'))
    end

    local cp = { all = {}, classes = {} }

    for _, list in ipairs { res.classpaths or {}, res.modulepaths or {} } do
      for _, p in ipairs(list) do
        local stat = vim.uv.fs_stat(p)

        if stat and not vim.list_contains(cp.all, p) then
          table.insert(cp.all, p)

          if stat.type == 'directory' and vim.startswith(p, root) then
            table.insert(cp.classes, p)
          end
        end
      end
    end

    cb(cp)
  end, buf)
end

return M
