---@mod java-tools.tools.jvm.recording flight recordings
---
---@brief [[
---Starts a flight recording on a running JVM, saves it to `<project>/.java-tools/jfr/` and
---opens one as a summary with the JDK's `jfr` tool. See |java-tools.tools.jvm.commands| for what
---each Java version can do.
---@brief ]]

local async = require('java-tools.core.async')
local commands = require('java-tools.tools.jvm.commands')
local jvms = require('java-tools.core.jvms')
local target = require('java-tools.tools.jvm.target')
local util = require('java-tools.core.util')

local M = {}

local NEEDS_11 = 'Flight recordings need Java 11 or newer, or Java 8 from 8u262, and this JVM is older.'
local NO_JFR = 'Java 8 has no jfr tool, so the recording stays a file. Open it with JDK Mission Control.'

---@param prompt string
---@return java-tools.jvm.Target|nil
local function pick(prompt)
  local t = target.pick(prompt)

  if t and not commands.recording(t.major, t.update) then
    util.warn(NEEDS_11)
    return nil
  end

  return t
end

function M.start()
  async.run(function()
    local t = pick('JVM to record')

    if not t then
      return
    end

    local out, err = jvms.run(commands.record_start(t.jcmd, t.pid))

    if not out then
      util.error(err or 'jcmd could not start the recording')
      return
    end

    util.notify(
      ('Recording pid %d. :Java jvm record_dump saves it, :Java jvm record_stop saves and ends it.'):format(t.pid)
    )
  end)
end

---Saves the recording, and ends it when `stop` is set.
---@param stop boolean
function M.save(stop)
  async.run(function()
    local t = pick('JVM to save the recording of')

    if not t then
      return
    end

    local file = commands.artifact(t.root, 'jfr', 'jfr')
    vim.fn.mkdir(vim.fs.dirname(file), 'p')

    local out, err = jvms.run(commands.record_dump(t.jcmd, t.pid, file))

    if not out then
      util.error(err or 'jcmd could not save the recording. Did :Java jvm record start one?')
      return
    end

    if stop then
      jvms.run(commands.record_stop(t.jcmd, t.pid))
    end

    local note = commands.recording(t.major, t.update) == 'file' and (' ' .. NO_JFR)
      or ' :Java jvm recordings opens it.'
    util.notify(('Saved the recording to %s.%s'):format(file, note))
  end)
end

---Runs the summary commands of a recording and returns the lines of the buffer.
---@param jfr string
---@param file string
---@param major integer|nil
---@return string[]
function M.summarise(jfr, file, major)
  local lines = { 'Flight recording ' .. file }

  for _, step in ipairs(commands.summary(jfr, file, major)) do
    local out, err = jvms.run(step.cmd)
    vim.list_extend(lines, { '', '== ' .. step.title .. ' ==', '' })

    if not out then
      table.insert(lines, 'jfr failed: ' .. (err or ''):gsub('\n.*', ''))
    elseif step.pauses then
      vim.list_extend(lines, commands.pause_lines(out))
    else
      vim.list_extend(lines, util.lines(out))
    end
  end

  return lines
end

---Opens a recording of the project as a summary. `file` is picked when it's not given.
---@param file? string
function M.open(file)
  async.run(function()
    local root = require('java-tools.core.project').root_of(0)
    local jdk = jvms.jdk(root)
    local major = jdk and jdk.major

    file = file
      or require('java-tools.core.ui').pick_one(target.files(root, 'jfr', 'jfr'), 'Recording', vim.fs.basename)

    if not file then
      util.notify('No recordings yet. :Java jvm record starts one.')
      return
    end

    local jfr = commands.recording(major) == 'full' and jvms.tool(root, 'jfr')

    if not jfr then
      util.warn(major == 8 and NO_JFR or ('The JDK of this project has no jfr tool. The recording is at ' .. file))
      return
    end

    local lines = M.summarise(jfr, file, major)

    vim.schedule(function()
      util.scratch('java-tools://jfr/' .. vim.fs.basename(file), lines)
    end)
  end)
end

return M
