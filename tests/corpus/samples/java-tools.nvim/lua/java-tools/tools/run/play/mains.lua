---@mod java-tools.tools.run.play.mains the entry points of a Java file
---
---@brief [[
---Finds what can run in a Java file from its scan: a `public static void main(String[])`,
---an instance or no-arg main where the Java of the project allows it (21 to 24 with preview
---enabled, 25 and newer), the main of a compact source file, and a `@SpringBootApplication`
---class. Nothing here reads a file or starts a JDK, so it is cheap enough to run on every
---code lens request.
---@brief ]]

local features = require('java-tools.tools.run.source.features')
local scanner = require('java-tools.java.scanner')
local versions = require('java-tools.tools.run.source.versions')

local M = {}

---@class java-tools.run.Target
---@field root string
---@field path string
---@field name string
---@field class string
---@field kind 'main'|'boot'
---@field compact boolean

---@class java-tools.run.Main
---@field kind 'main'|'boot' A Spring Boot application is the class with `@SpringBootApplication`.
---@field name string Simple name of the class, or the file stem of a compact file.
---@field class string Binary name of the class to launch, like `com.shop.Shop$Inner`.
---@field row integer 0-based row of the lens: the main method, or the class line of a Boot app.
---@field col integer
---@field modern boolean An instance, no-arg or compact main, which older Javas cannot run.
---@field compact boolean The main of a compact source file.
---@field blocked? boolean The Java of the project cannot run it.

---Whether the Java of a project can run an instance, no-arg or compact main.
---Outside a build any installed JDK does, as the source launcher adds the preview flag.
---@param root string
---@return boolean
function M.runs_modern(root)
  local project = require('java-tools.core.project').get(root)
  local runtimes = require('java-tools.core.runtimes')

  if project.build == 'none' then
    local jdks = runtimes.find()

    for _, jdk in ipairs(jdks) do
      if versions.fits({ 'modern' }, jdk.major) then
        return true
      end
    end

    return #jdks == 0
  end

  local jdk = runtimes.jdk()
  local major = require('java-tools.core.version').java(project.java_version) or (jdk and jdk.major)

  if not major then
    return true
  end

  local ok, preview = versions.fits({ 'modern' }, major)

  return ok and (not preview or require('java-tools.tools.concurrency.preview').enabled(root))
end

---The binary name of a type: `Outer$Inner` after the package.
---@param file java-tools.java.File
---@param ty java-tools.java.Type
---@return string
local function binary(file, ty)
  local pkg = file.package

  if not pkg then
    return (ty.qualified:gsub('%.', '$'))
  end

  return pkg .. '.' .. ty.qualified:sub(#pkg + 2):gsub('%.', '$')
end

---The main method of a type: a classic one before any other.
---@param ty java-tools.java.Type
---@return java-tools.java.Method|nil, boolean modern
local function main_of(ty)
  local found, modern

  for _, m in ipairs(ty.methods) do
    local kind = features.class_main(m)

    if kind == 'classic' then
      return m, false
    elseif kind and not found then
      found, modern = m, true
    end
  end

  return found, modern or false
end

---Whether a type can be launched: top level, or a static nested type.
---@param ty java-tools.java.Type
---@return boolean
local function launchable(ty)
  return ty.kind ~= 'annotation' and (not ty.outer or ty.modifiers.static == true or ty.kind ~= 'class')
end

---The mains of the types of a scanned file.
---@param ctx { scan: java-tools.java.File, path: string, root: string }
---@param build string 'none' for a file outside any build
---@return java-tools.run.Main[]
local function of_types(ctx, build)
  local out = {}
  local types = ctx.scan.all_types

  if build == 'none' then
    -- The source launcher starts one class of the file, the one named like it, else the first.
    local first = features.launched(ctx.scan.types, vim.fn.fnamemodify(ctx.path, ':t:r'))
    types = first and { first } or {}
  end

  for _, ty in ipairs(types) do
    local main, modern
    if launchable(ty) then
      main, modern = main_of(ty)
    end

    if main then
      local boot = scanner.find(ty.annotations, 'SpringBootApplication') ~= nil

      out[#out + 1] = {
        kind = boot and 'boot' or 'main',
        name = ty.name,
        class = binary(ctx.scan, ty),
        row = boot and ty.row or main.row,
        col = boot and ty.col or main.col,
        modern = modern,
        compact = false,
      }
    end
  end

  return out
end

---The main of a compact source file, which has methods outside any class.
---@param ctx { tokens: java-tools.java.Token[], starts: integer[], path: string }
---@return java-tools.run.Main|nil
local function compact(ctx)
  for _, head in ipairs(features.loose_members(ctx.tokens)) do
    if features.loose_main(head) then
      for i, t in ipairs(head) do
        if t.v == 'main' and head[i + 1] and head[i + 1].v == '(' then
          local row, col = scanner.rc(ctx.starts, t.s)
          local name = vim.fn.fnamemodify(ctx.path, ':t:r')

          return { kind = 'main', name = name, class = name, row = row, col = col, modern = true, compact = true }
        end
      end
    end
  end
end

---Every entry point of a buffer's context, in order of position. The ones the Java of the
---project cannot run are marked `blocked`.
---@param ctx java-tools.server.Ctx
---@return java-tools.run.Main[]
function M.of(ctx)
  if ctx.filetype ~= 'java' or ctx.path == '' or not ctx.text:find('main', 1, true) then
    return {}
  end

  local out = of_types(ctx, require('java-tools.core.project').get(ctx.root).build)

  if #out == 0 and ctx.text:find('main%s*%(') then
    out = { compact(ctx) }
  end

  local runs_modern

  for _, m in ipairs(out) do
    if m.modern then
      if runs_modern == nil then
        runs_modern = M.runs_modern(ctx.root)
      end

      m.blocked = not runs_modern or nil
    end
  end

  table.sort(out, function(a, b)
    return a.row < b.row
  end)

  return out
end

---The entry point the cursor is in or after, else the first one that can run.
---@param mains java-tools.run.Main[]
---@param row integer 0-based cursor row
---@return java-tools.run.Main|nil
function M.at(mains, row)
  local best, first

  for _, m in ipairs(mains) do
    if not m.blocked then
      first = first or m

      if m.row <= row then
        best = m
      end
    end
  end

  return best or first
end

---What the lens and the run command hand over to start a main.
---@param ctx { root: string, path: string }
---@param m java-tools.run.Main
---@return java-tools.run.Target
function M.target(ctx, m)
  return { root = ctx.root, path = ctx.path, name = m.name, class = m.class, kind = m.kind, compact = m.compact }
end

---Why the Java of a project cannot run a main that needs a newer one.
---@param root string
---@return string
function M.blocked_reason(root)
  local java = require('java-tools.core.project').get(root).java_version

  local need = 'A main without `static` or `String[] args`, or a compact source file, needs Java 25 or newer, '
    .. 'or Java 21 to 24 with --enable-preview%s.'

  return need:format(java and (' (this project uses Java ' .. java .. ')') or '')
end

return M
