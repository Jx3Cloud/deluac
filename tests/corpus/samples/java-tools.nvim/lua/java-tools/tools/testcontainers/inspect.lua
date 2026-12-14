---@mod java-tools.tools.testcontainers.inspect checks of Testcontainers code
---
---@brief [[
---Problems in how a file declares containers, with a quick fix where the change is
---mechanical:
---
---  `@ServiceConnection` on Spring Boot below 3.1, which has no such annotation
---  a `@DynamicPropertySource` that `@ServiceConnection` can replace on Boot 3.1 and up
---  an image without a tag or with `latest`, which changes under the build
---  a `@Container` in a class without `@Testcontainers`, so it never starts
---  a container in a `@Testcontainers` class without `@Container`, so it never starts
---  a `@Container` that is not static, so it restarts for every test
---@brief ]]

local declared = require('java-tools.tools.testcontainers.declared')
local fixes = require('java-tools.tools.testcontainers.fixes')
local modules = require('java-tools.tools.testcontainers.modules')

local M = {}

local ERROR, WARN, INFO, HINT = 1, 2, 3, 4

---@class java-tools.tc.Problem
---@field s integer
---@field e integer Last byte.
---@field severity integer
---@field code string
---@field message string
---@field fix? { title: string, apply: fun(text: string): string }

---@param list java-tools.tc.Problem[]
---@param s integer
---@param e integer
---@param severity integer
---@param code string
---@param message string
---@param fix? { title: string, apply: (fun(text: string): string)|nil }
local function add(list, s, e, severity, code, message, fix)
  local problem = { s = s, e = e, severity = severity, code = code, message = message }

  if fix and fix.apply then
    problem.fix = fix
  end

  list[#list + 1] = problem
end

---@param c java-tools.tc.Container
---@param sources java-tools.tc.DynamicSource[]
---@return boolean
local function read_by_dynamic(c, sources)
  for _, source in ipairs(sources) do
    if source.owner == c.owner and vim.list_contains(source.uses, c.name) then
      return true
    end
  end

  return false
end

---@param list java-tools.tc.Problem[]
---@param c java-tools.tc.Container
local function check_image(list, c)
  local image = c.image

  if not image or not c.image_s or image:find('${', 1, true) then
    return
  end

  local tag = modules.tag(image)

  if tag == nil or tag == 'latest' then
    local message = ('Image %s has no fixed version, so a rebuild can pull a different one. Pin a tag.'):format(image)

    add(list, c.image_s, c.image_e, WARN, 'tc-image-tag', message, {
      title = 'Pin the image to ' .. (c.kind and c.kind.tag or 'a tag'),
      apply = fixes.pin_image(c),
    })
  end
end

local REPLACEABLE_MESSAGE = '@ServiceConnection on %s can replace this @DynamicPropertySource: '
  .. 'Spring Boot sets %s itself.'

local SHARED_MESSAGE = '%s is read from a static @DynamicPropertySource, so it has to be static: '
  .. 'one container for the whole class.'

local PER_TEST_MESSAGE = '%s is not static, so JUnit starts a new container for every test method. '
  .. 'Make it static to share one container across the class, which is much faster.'

---@param list java-tools.tc.Problem[]
---@param c java-tools.tc.Container
---@param decl java-tools.tc.Declared
---@param file java-tools.java.File
---@param text string
local function check_lifecycle(list, c, decl, file, text)
  local managed = declared.testcontainers_class(c.owner, file)

  if c.container and not managed then
    local message = '@Container is only read in a class with @Testcontainers, so this container never starts.'

    add(list, c.container.s, c.container.e, WARN, 'tc-extension-missing', message, {
      title = 'Add @Testcontainers to ' .. c.owner.name,
      apply = fixes.annotate_class(c.owner, 'Testcontainers'),
    })
  elseif managed and not c.container and not c.bean and not text:find(c.name .. '%s*%.%s*start%s*%(') then
    local message = ('%s is never started: @Testcontainers only starts fields marked @Container.'):format(c.name)

    add(list, c.s, c.s + #c.name - 1, WARN, 'tc-container-missing', message, {
      title = 'Add @Container',
      apply = fixes.annotate(c, 'Container'),
    })
  elseif managed and c.container and not c.static and not c.owner.outer then
    local shared = read_by_dynamic(c, decl.dynamic)
    local message = shared and SHARED_MESSAGE or PER_TEST_MESSAGE

    message = message:format(c.name)

    add(list, c.s, c.s + #c.name - 1, shared and WARN or INFO, 'tc-container-static', message, {
      title = 'Make ' .. c.name .. ' static',
      apply = fixes.make_static(c),
    })
  end
end

---The containers a `@DynamicPropertySource` sets everything for, when one could do it.
---@param source java-tools.tc.DynamicSource
---@param containers java-tools.tc.Container[]
---@return java-tools.tc.Container|nil
local function replaceable_by(source, containers)
  local found

  for _, c in ipairs(containers) do
    if c.owner == source.owner and c.kind and not c.connection and vim.list_contains(source.uses, c.name) then
      if found then
        return nil
      end

      found = c
    end
  end

  if not found or #source.properties == 0 then
    return nil
  end

  local known = modules.property_names(found.kind)

  for _, prop in ipairs(source.properties) do
    if not vim.list_contains(known, prop) then
      return nil
    end
  end

  return found
end

---Problems of a file.
---@param text string
---@param file java-tools.java.File Scan of `text`.
---@param supported boolean|nil Whether Spring Boot is 3.1 or newer, where `@ServiceConnection` exists. Nil if unknown.
---@return java-tools.tc.Problem[]
function M.check(text, file, supported)
  local decl = declared.of_text(text, file)
  local list = {}

  for _, c in ipairs(decl.containers) do
    if c.connection and supported == false then
      local message = '@ServiceConnection needs Spring Boot 3.1 or newer. Register the properties with a '
        .. '@DynamicPropertySource method instead.'

      add(list, c.connection.s, c.connection.e, ERROR, 'tc-service-connection-boot', message, {
        title = 'Replace @ServiceConnection with a @DynamicPropertySource method',
        apply = fixes.to_dynamic(c) or fixes.bean_to_dynamic(c, text),
      })
    end

    check_image(list, c)
    check_lifecycle(list, c, decl, file, text)
  end

  for _, source in ipairs(supported and decl.dynamic or {}) do
    local c = replaceable_by(source, decl.containers)

    if c then
      local message = REPLACEABLE_MESSAGE:format(c.name, table.concat(source.properties, ', '))

      add(list, source.annotation.s, source.annotation.e, HINT, 'tc-dynamic-property', message, {
        title = 'Use @ServiceConnection on ' .. c.name,
        apply = fixes.to_service_connection(source, c),
      })
    end
  end

  return list
end

return M
