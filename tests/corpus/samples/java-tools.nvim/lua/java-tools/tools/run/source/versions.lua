---@mod java-tools.tools.run.source.versions what each Java version can run
---
---@brief [[
---The facts about running a source file, by Java version:
---
---  Java 11   `java File.java` runs one file (JEP 330); the class it uses must be in it
---  Java 21   unnamed classes and instance main methods, preview (JEP 445)
---  Java 22   second preview (JEP 463); the launcher compiles the other files of the
---            directory tree it uses (JEP 458)
---  Java 23   third preview (JEP 477); module imports, preview (JEP 476)
---  Java 24   fourth preview (JEP 495); module imports, preview (JEP 494)
---  Java 25   compact source files and instance main methods (JEP 512), module imports
---            (JEP 511) and `IO.println` are final
---
---A preview feature runs with `--enable-preview --source N` on exactly JDK N. Java 8 and
---10 have no source launcher, so their files go through javac.
---@brief ]]

local M = {}

---@class java-tools.run.source.Feature
---@field name string
---@field final integer First Java version where it needs no flag.
---@field preview? integer[] First and last Java version where it runs as a preview.

---@type table<string, java-tools.run.source.Feature>
M.FEATURES = {
  modern = {
    name = 'compact source files and instance main methods',
    final = 25,
    preview = { 21, 24 },
  },
  modules = { name = 'module imports (import module)', final = 25, preview = { 23, 24 } },
  io = { name = 'IO.println, which Java 25 imports', final = 25 },
}

---First Java version with a source launcher.
M.LAUNCHER = 11

---First Java version whose launcher compiles the other files it uses.
M.MULTI_FILE = 22

---The features a file uses, by key of `FEATURES`.
---@param f java-tools.run.source.Features
---@return string[]
function M.used(f)
  local keys = {}

  if f.compact or f.main == 'modern' then
    table.insert(keys, 'modern')
  end

  if f.modules then
    table.insert(keys, 'modules')
  end

  if f.io then
    table.insert(keys, 'io')
  end

  return keys
end

---Whether Java `major` runs the features, and whether as a preview.
---@param keys string[]
---@param major integer
---@return boolean ok, boolean preview
function M.fits(keys, major)
  local preview = false

  for _, key in ipairs(keys) do
    local feat = M.FEATURES[key]

    if major < feat.final then
      local range = feat.preview

      if not range or major < range[1] or major > range[2] then
        return false, false
      end

      preview = true
    end
  end

  return true, preview
end

---Whether the file runs through the source launcher on Java `major`. Older Javas, and a file
---with sibling files before Java 22, compile with javac first. So does a file whose main
---class is not the first one, which Java 21 and older launch.
---@param f java-tools.run.source.Features
---@param major integer
---@return boolean
function M.launches(f, major)
  if major < M.LAUNCHER then
    return false
  end

  return major >= M.MULTI_FILE or (#f.siblings == 0 and f.first)
end

---Picks a JDK: the one the user gets by default when it runs the file without a flag, else
---the lowest that does, else the lowest that runs it as a preview.
---@param keys string[]
---@param jdks java-tools.Jdk[]
---@param default? java-tools.Jdk
---@return java-tools.Jdk|nil jdk, boolean preview
function M.choose(keys, jdks, default)
  if default then
    local ok, preview = M.fits(keys, default.major)

    if ok and not preview then
      return default, false
    end
  end

  local best, best_preview

  for _, jdk in ipairs(jdks) do
    local ok, preview = M.fits(keys, jdk.major)

    if ok and not preview and (not best or jdk.major < best.major) then
      best = jdk
    elseif ok and preview and (not best_preview or jdk.major < best_preview.major) then
      best_preview = jdk
    end
  end

  if best then
    return best, false
  end

  return best_preview, best_preview ~= nil
end

---Says which Java a file needs, for when no installed JDK runs it.
---@param f java-tools.run.source.Features
---@param keys string[]
---@return string
function M.explain(f, keys)
  local names = {}
  local final = 0

  for _, key in ipairs(keys) do
    table.insert(names, M.FEATURES[key].name)
    final = math.max(final, M.FEATURES[key].final)
  end

  local first, last

  for major = M.LAUNCHER - 3, final - 1 do
    if M.fits(keys, major) then
      first = first or major
      last = major
    end
  end

  local need = ('Java %d or newer'):format(final)

  if first then
    need = ('Java %s with --enable-preview, or Java %d or newer'):format(
      first == last and first or (first .. ' to ' .. last),
      final
    )
  end

  return ('%s uses %s and needs %s.'):format(vim.fs.basename(f.file), table.concat(names, ' and '), need)
end

return M
