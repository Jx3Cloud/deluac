---@meta
---Extends the `debug` library.

local inspect = require("inspect")

---@class inspect.options
---@field depth number
---@field newline string
---@field indent string
---@field process fun(item:any, path:any):any

local DEFAULT_DEBUG_DUMP_OPTIONS = {
    depth = math.huge,
    newline = "\n",
    indent = " ",
    process = function(item, _)
        return item
    end,
}

---@version 5.1, JIT
---
---Dumps the provided value as a human-readable string.
---This function converts the value to a string representation that is suitable for human consumption.
---
---It handles various Lua data types, including tables, strings, numbers, booleans, and nil.
---
---@param value any
---@param options? inspect.options
---@return string
function debug.dump(value, options)
    return inspect.inspect(value, options or DEFAULT_DEBUG_DUMP_OPTIONS)
end

---@version 5.1, JIT
---
---Behaves like the `debug.dump` function but prints the dumped value with the script calling and the
---location of the call. This function is useful for some quick and dirty debugging.
---
---For example (with `inspect` installed as a library):
---```lua
---debug.inspect({
---    FOO = 1+2+3+4,
---    BAR = "\72\101\108\108\111\32\119\111\114\108\100",
---})
----- Prints the following code:
-----main.lua:1 = {
-----    BAR = "Hello world",
-----    FOO = 10
-----  }
---```
---
---A callback can be passed as a parameter, by default it is the `print` function another one can be used
---for example when wrinting a mod and wanting to print the output to the screen instead of a the console
---or log file.
---
---@generic T
---@param value T
---@param options? inspect.options
---@param callback? fun(value:string)
---@return T
function debug.inspect(value, options, callback)
    local info = debug.getinfo(2, "Sl")
    local source = info.short_src
    local line_number = info.currentline
    local dump = debug.dump(value, options or DEFAULT_DEBUG_DUMP_OPTIONS)

    local func = callback or print
    func(string.format("%s:%s = %s", source, line_number, dump))

    return value
end
