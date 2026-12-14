---@mod java-tools.tools.migrate.patch OpenRewrite patch files
---
---@brief [[
---Reads the `rewrite.patch` a dry run writes: a git style diff with one block per file.
---Each block stays whole, so the blocks a person accepts can be joined and handed to
---`git apply` as they are.
---@brief ]]

local M = {}

---@class java-tools.migrate.File
---@field path string Path after the change, relative to `base`.
---@field old_path string Path before it, the same unless the file was renamed.
---@field kind 'modified'|'added'|'deleted'|'renamed'
---@field text string The block exactly as the patch has it.
---@field added integer Lines the block adds.
---@field removed integer Lines the block removes.
---@field base string Directory the paths are relative to.

---@param line string
---@return string|nil
local function header_path(line)
  return line:match('^[-+][-+][-+] [ab]/(.-)\t?$')
end

---Turns the lines of one block into a file.
---@param lines string[]
---@param base string
---@return java-tools.migrate.File
local function block(lines, base)
  local file = { kind = 'modified', added = 0, removed = 0, base = base }
  local in_hunk = false
  local from, to

  for _, line in ipairs(lines) do
    if in_hunk then
      local sign = line:sub(1, 1)

      if sign == '+' then
        file.added = file.added + 1
      elseif sign == '-' then
        file.removed = file.removed + 1
      end
    elseif line:sub(1, 2) == '@@' then
      in_hunk = true
    elseif line:match('^new file mode') then
      file.kind = 'added'
    elseif line:match('^deleted file mode') then
      file.kind = 'deleted'
    elseif line:match('^rename from ') then
      file.kind = 'renamed'
      from = line:match('^rename from (.+)$')
    elseif line:match('^rename to ') then
      to = line:match('^rename to (.+)$')
    elseif line:sub(1, 4) == '--- ' then
      from = from or header_path(line)
    elseif line:sub(1, 4) == '+++ ' then
      to = to or header_path(line)
    end
  end

  local a, b = lines[1]:match('^diff %-%-git a/(.+) b/(.+)$')

  file.old_path = from or a or ''
  file.path = to or b or file.old_path

  if file.kind == 'deleted' then
    file.path = file.old_path
  end

  file.text = table.concat(lines, '\n') .. '\n'

  return file
end

---Splits a patch into its files.
---@param text string
---@param base string Directory the patch paths are relative to.
---@return java-tools.migrate.File[]
function M.parse(text, base)
  local files = {}
  local current

  local function close()
    if current then
      table.insert(files, block(current, base))
    end
  end

  for line in (text .. '\n'):gmatch('(.-)\r?\n') do
    if line:match('^diff %-%-git ') then
      close()
      current = { line }
    elseif current then
      table.insert(current, line)
    end
  end

  close()

  -- The last line of the text is the empty one the split adds.
  for _, f in ipairs(files) do
    f.text = f.text:gsub('\n+$', '\n')
  end

  return files
end

---What `git apply` should read to make the accepted changes and no others.
---@param files java-tools.migrate.File[]
---@param accepted table<string, boolean> by path
---@return string
function M.apply_input(files, accepted)
  local parts = {}

  for _, f in ipairs(files) do
    if accepted[f.path] then
      table.insert(parts, f.text)
    end
  end

  return table.concat(parts)
end

---The files a patch touches that are among `changed`, the paths with uncommitted changes.
---@param files java-tools.migrate.File[]
---@param changed string[]
---@return string[] paths
function M.dirty(files, changed)
  local set = {}

  for _, path in ipairs(changed) do
    set[path] = true
  end

  local out = {}

  for _, f in ipairs(files) do
    if set[f.path] or set[f.old_path] then
      table.insert(out, f.path)
    end
  end

  return out
end

return M
