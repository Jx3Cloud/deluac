---@meta
---Extends the `_G` library.

---A convenience boolean that indicates if the current runtime is a `Lua 5.1` one using the 
---`_VERSION` global variable.
---
---@type boolean
---@see _VERSION
_LUA51_RUNTIME = (string.match(_VERSION or "", "[%d.]*$") or "") == "5.1"

---Indicates that the runtime is a LuaJIT runtime.
---
---@type boolean
_LUAJIT_RUNTIME = string.sub(string.dump(function() end) or "", 1, 3) == "\027LJ"

---@version 5.1, JIT
---
---Receives any number of arguments and prints their values to standard output stream, converting each
---argument to a string following the same rules of tostring.
---
---In order to have a formatting enable check the `printf` function in order to have more control over
---the printed output.
---
---@param ... any
---@see tostring
---@see printf
function print(...)
    local args = { ... }

    if #args == 0 then return "" end

    local s = tostring(args[1])

    for i = 2, #args do
        s = s .. " " .. tostring(args[i])
    end

    io.stdout:write(string.format("%s\n", s))
end

---@version 5.1, JIT
---
---Receives any number of arguments and prints their values to standard error stream, converting each
---argument to a string following the same rules of tostring.
---
---In order to have a formatting enable check the `eprintf` function in order to have more control over
---the printed output.
---
---@param ... any
---@see tostring
---@see eprintf
function eprint(...)
    local args = { ... }

    if #args == 0 then return "" end

    local s = tostring(args[1])

    for i = 2, #args do
        s = s .. " " .. tostring(args[i])
    end

    io.stderr:write(string.format("%s\n", s))
end

---@version 5.1, JIT
---
---Receives a format string and any number of arguments and prints their values to standard output stream,
---converting each argument to a string following the same rules of tostring. Allowing one to have more
---control over the generated output thanks to the format string.
---
---This code:
---```lua
---printf("Hex value of 255 is 0x%06X", 255)
---```
---Is the same as:
---```lua
---print(string.format("Hex value of 255 is 0x%06X", 255))
---```
---
---Which prints `Hex value of 255 is 0x0000FF`
---
---@param format string
---@param ... any
---@see tostring
---@see string.format
function printf(format, ...)
    assert_argument_type(format, "string", 1)

    print(string.format(format, ...))
end

---@version 5.1, JIT
---
---Receives a format string and any number of arguments and prints their values to standard error stream,
---converting each argument to a string following the same rules of tostring. Allowing one to have more
---control over the generated output thanks to the format string.
---
---This code:
---```lua
---eprintf("Printing message to the user %q", os.getenv("USER") or "nil")
---```
---Is the same as:
---```lua
---eprint(string.format("Printing message to the user %q", os.getenv("USER") or "nil"))
---```
---
---Which prints `Printing message to the user "username"`
---or `Printing message to the user "nil"` if the value is nil
---
---@param format string
---@param ... any
---@see tostring
---@see string.format
function eprintf(format, ...)
    assert_argument_type(format, "string", 1)

    eprint(string.format(format, ...))
end

---@version 5.1, JIT
---
---Asserts that a given value is of a specific type.
---
---If the value's type does not match the specified kind, an error message is generated with information
---about the expected type and the actual type, and an error is thrown.
---
---@generic T
---@param argument T
---@param kind type
---@param position integer
---@return T
function assert_argument_type(argument, kind, position)
    local caller = debug.getinfo(2).name or "function"
    local type_value = type(argument)

    if type_value == kind then return argument end

    local message = string.format(
        "Bad argument #%s to '%s' (%s expected, got %s)",
        position,
        caller,
        kind,
        type_value
    )

    return error(message)
end

---@version 5.1, JIT
---
---Asserts that a given value is one of a specific values.
---
---If the value's type does not match the specified kind, an error message is generated with information
---about the expected type and the actual type, and an error is thrown.
---
---@generic T
---@param argument T
---@param values T[]
---@param position integer
---@return T
function assert_argument_one_of(argument, values, position)
    local caller = debug.getinfo(2).name or "function"
    local type_value = type(argument)

    for _, v in pairs(values) do
        if argument == v then return argument end
    end

    local possible_values = table.concat(values, ", ")

    local message = string.format(
        "Bad argument #%s to '%s' (one of [%s] expected, got %s: %s)",
        position,
        caller,
        possible_values,
        type_value,
        argument
    )

    return error(message)
end

---@version 5.1, JIT
---
---Receives a value of any type and converts it as a boolean returning false for any value that do not
---match a boolish value.
---
---@alias trueish "on" | "true" | "enable" | "yes" | "1" | 1
---@alias falsey "off" | "false" | "disable" | "no" | "0" | 0
---@param value trueish | falsey | any
---@return boolean
function toboolean(value)
    if type(value) == "boolean" then
        return value
    elseif type(value) == "number" then
        if value == 1 then
            return true
        elseif value == 0 then
            return false
        end
    elseif type(value) == "string" then
        local true_values = { "on", "true", "enable", "yes", "1" }
        local false_values = { "off", "false", "disable", "no", "0" }

        if table.contains(true_values, string.lower(tostring(value))) then
            return true
        elseif table.contains(false_values, string.lower(tostring(value))) then
            return false
        end
    end

    return falsegit
end
