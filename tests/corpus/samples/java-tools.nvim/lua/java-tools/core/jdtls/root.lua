---@mod java-tools.jdtls.root project roots and workspace folders
---
---@brief [[
---Finds the root jdtls should use for a file, and the folder where jdtls keeps the
---data of that project. The root is the top of a Maven or Gradle build, so every module
---of a multi-module build shares one server.
---@brief ]]

local config = require('java-tools.config.internal')
local util = require('java-tools.core.util')

local M = {}

local TOP_MARKERS = { 'mvnw', 'gradlew', 'settings.gradle', 'settings.gradle.kts' }
local BUILD_FILES = { 'pom.xml', 'build.gradle', 'build.gradle.kts' }

---The project root for a file: the top of its build, so modules share one server.
---@param path string
---@return string
local function find(path)
  local dir = vim.fs.dirname(path)

  -- A wrapper or settings file marks the top of a build.
  local top = vim.fs.root(dir, TOP_MARKERS)

  if top then
    -- A wrapper inside a module still belongs to the parent build when the parent lists it.
    local parent = vim.fs.root(vim.fs.dirname(top), TOP_MARKERS)

    if parent and util.exists(vim.fs.joinpath(parent, 'settings.gradle')) then
      return parent
    end

    return top
  end

  -- Without one, walk up through consecutive folders that have a build file.
  local nearest = vim.fs.root(dir, BUILD_FILES)

  if nearest then
    local root = nearest

    while true do
      local up = vim.fs.dirname(root)

      if up == root then
        break
      end

      local has = false

      for _, f in ipairs(BUILD_FILES) do
        if util.exists(vim.fs.joinpath(up, f)) then
          has = true
        end
      end

      if not has then
        break
      end

      root = up
    end

    return root
  end

  return vim.fs.root(dir, config.jdtls.root_markers) or dir
end

-- Finding a root walks up the folders and stats the markers of each, which is too much for a
-- status line redraw or a keystroke. A root found a moment ago is trusted, per folder.
local TTL_MS = 5000
local LIMIT = 256

local roots = {} ---@type table<string, { root: string, at: number }>
local count = 0

---The project root for a file: the top of its build, so modules share one server. Remembered
---per folder for a few seconds.
---@param path string
---@return string
function M.root(path)
  local dir = vim.fs.dirname(path)
  local now = vim.uv.hrtime() / 1e6
  local hit = roots[dir]

  if hit and now - hit.at < TTL_MS then
    return hit.root
  end

  if not hit then
    if count >= LIMIT then
      roots, count = {}, 0
    end

    count = count + 1
  end

  local root = find(path)
  roots[dir] = { root = root, at = now }

  return root
end

---Forgets the roots found so far, as when a build file appears.
function M.forget()
  roots, count = {}, 0
end

---Where jdtls keeps the data of a project.
---@param root string
---@return string
function M.workspace(root)
  local name = vim.fs.basename(root):gsub('[^%w._-]', '_')
  local hash = vim.fn.sha256(root):sub(1, 8)

  return vim.fs.joinpath(config.jdtls.workspace_dir, name .. '-' .. hash)
end

return M
