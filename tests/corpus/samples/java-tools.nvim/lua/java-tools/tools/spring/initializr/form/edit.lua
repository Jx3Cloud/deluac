---@mod java-tools.tools.spring.initializr.form.edit Initializr field editing
---
---@brief [[
---Changes one field of the form: a choice from the metadata or a typed value, with name
---and package following the artifact until edited by hand.
---@brief ]]

local metadata = require('java-tools.tools.spring.initializr.metadata')
local render = require('java-tools.tools.spring.initializr.form.render')
local fields = require('java-tools.tools.spring.initializr.form.fields')

local M = {}

---Package from group and artifact, the way Initializr derives it.
---@param group string
---@param artifact string
---@return string
local function package_of(group, artifact)
  return (group .. '.' .. artifact):gsub('[^%w.]', ''):lower()
end

---@param s java-tools.initializr.State
---@param key string
function M.edit_field(s, key)
  local function done()
    render.render(s)
  end

  local function choose(values, fmt)
    vim.ui.select(values, {
      prompt = key,
      format_item = fmt,
    }, function(v)
      if v then
        s.req[key] = type(v) == 'table' and v.id or v

        if key == 'bootVersion' then
          -- Drop what the new version does not support.
          local by_id = {}

          for _, group in ipairs(s.meta.dependencies.values) do
            for _, d in ipairs(group.values) do
              by_id[d.id] = d
            end
          end

          s.req.dependencies = vim.tbl_filter(function(id)
            return not by_id[id] or metadata.in_range(by_id[id].versionRange, s.req.bootVersion)
          end, s.req.dependencies)
        end
      end

      done()
    end)
  end

  if key == 'type' then
    vim.ui.select(fields.TYPES, {
      prompt = 'Project',
      format_item = function(t)
        return t[2]
      end,
    }, function(t)
      if t then
        s.req.type = t[1]
      end

      done()
    end)
  elseif key == 'configurationFileFormat' then
    choose({ 'properties', 'yaml' }, function(v)
      return v == 'yaml' and 'application.yaml' or 'application.properties'
    end)
  elseif key == 'bootVersion' or key == 'javaVersion' or key == 'packaging' or key == 'language' then
    local values = s.meta[key].values
    choose(values, function(v)
      return v.name .. (v.id == s.meta[key].default and '  (default)' or '')
    end)
  else
    require('java-tools.core.ui').prompt({ prompt = key .. ': ', default = s.req[key] }, function(v)
      if v and v ~= '' then
        s.req[key] = v

        if key == 'name' then
          s.name_touched = true
        elseif key == 'packageName' then
          s.package_touched = true
        end

        -- Name and package follow the artifact until edited by hand.
        if key == 'artifactId' or key == 'groupId' then
          if not s.name_touched and key == 'artifactId' then
            s.req.name = v
          end

          if not s.package_touched then
            s.req.packageName = package_of(s.req.groupId, s.req.artifactId)
          end
        end
      end

      done()
    end)
  end
end

return M
