---@meta
---Extends the `table` library.

local json = require("rxi-json-lua")
local toml = require("toml")
local tprint = require("tprint")
local yaml = require("tinyyaml")

table.unpack = unpack

---@version 5.1, JIT
---
---Returns the keys of the provided table (e.g., index number or field names).
---
---@generic T: table, K, V
---@param t V
---@return K[]
function table.keys(t)
    assert_argument_type(t, "table", 1)

    local result = {}

    for k, _ in pairs(t) do
        result[#result + 1] = k
    end

    return result
end

---@version 5.1, JIT
---
---Checks if a value exists in the table in other words if the index of the provided `value` is not equal
---to `-1`.
---
---@generic T
---@param list T[]
---@param value T
---@return boolean
---@see table.indexof
function table.contains(list, value)
    assert_argument_type(list, "table", 1)

    return table.indexof(list, value) ~= -1
end

---@version 5.1, JIT
---
---Returns the index of an element in the provided `list`, -1 if the `value` cannot be retrieved.
---
---@generic V
---@param list V[]
---@param value V
---@return integer | -1
function table.indexof(list, value)
    assert_argument_type(list, "table", 1)

    for i = 1, #list do
        if list[i] == value then return i end
    end

    return -1
end

---@version 5.1, JIT
---
---Creates a shallow copy of the provided table.
---
---@generic T: table, K, V
---@param list T
---@return T
function table.copy(list)
    assert_argument_type(list, "table", 1)

    return table.map(list, function(_, v)
        return v
    end)
end

---@version 5.1, JIT
---
---Removes all elements from the table.
---
---@param list table
function table.clear(list)
    assert_argument_type(list, "table", 1)

    for k in pairs(list) do
        list[k] = nil
    end
end

---@version 5.1, JIT
---
---Applies a function to each element of the table and returns a new table with the results.
---
---@generic T: table, K, V
---@param list table<K,V>
---@param callback fun(k:K, v:V):T
---@return T
function table.map(list, callback)
    assert_argument_type(list, "table", 1)
    assert_argument_type(callback, "function", 2)

    local result = {}

    for k, v in pairs(list) do
        result[k] = callback(k, v)
    end

    return result
end

---@version 5.1, JIT
---
---Filters the table based on a predicate function and returns a new table with the filtered values.
---
---@generic T: table, K, V
---@param list T
---@param predicate fun(v:V):boolean
---@return T
function table.filter(list, predicate)
    assert_argument_type(list, "table", 1)
    assert_argument_type(predicate, "function", 2)

    local result = {}

    for k, v in pairs(list) do
        if predicate(v) then result[k] = v end
    end

    return result
end

---@version 5.1, JIT
---
---Returns a new table of provided `size` filled with `value`.
---
---@generic T
---@param value T
---@param size integer
---@return T[]
function table.fill(value, size)
    assert_argument_type(value, "number", 1)
    assert_argument_type(size, "number", 2)

    local result = {}

    for _ = 1, size do
        result[#result + 1] = value
    end

    return result
end

---@version 5.1, JIT
---
---Reduces the elements to a single one, by repeatedly applying a reducing operation to the provided `list`.
---If the provided table is empty is returns the `init` value which can be nil.
---
---@generic T: table, K, V
---@param list T
---@param callback fun(acc:V,value:V,index?:K):V
---@param init? V
---@return V
function table.reduce(list, callback, init)
    assert_argument_type(list, "table", 1)
    assert_argument_type(callback, "function", 2)

    if #list == 0 then return init end

    local acc = init

    for k, v in pairs(list) do
        if k == 1 and not init then
            acc = v
        else
            acc = callback(acc, v, k)
        end
    end

    return acc
end

---@version 5.1, JIT
---
---Splits the provided string and converts it as a list of string. It should be noted that if the string
---ends with the separator, it will be removed in order to avoid an empty string being pushed at the end.
---
---@param s string
---@param separator string
---@return string[]
---@nodiscard
---@see string.split
function table.split_string(s, separator)
    assert_argument_type(s, "string", 1)
    assert_argument_type(separator, "string", 2)

    return string.split(s, separator)
end

---@version 5.1, JIT
---
---Prints the provided table in a human-readable way for some quick and easy debugging.
---An additional process function can be passed in order to stringify the value of the provided table.
---A callback can be passed in order to print the output.
---
---@generic T: table, K, V
---@param list T
---@param process? fun(value:V):string
---@param callback? fun(value:string)
function table.vizualize(list, process, callback)
    assert_argument_type(list, "table", 1)

    if type(process) ~= "function" then process = tostring end
    if type(callback) ~= "function" then callback = print end

    local columns = { "index", "value" }
    local output = {}

    for key, value in pairs(list) do
        output[#output + 1] = { index = key, value = process(value) }
    end

    callback(tostring(tprint.new(output, { column = columns })))
end

---Parses a provided toml formatted string and converts it into a table. If the parsing fails, it returns
---a `nil` value.
---
---@param s string
---@return table?
---@see io.read_to_string
function table.from_toml(s)
    assert_argument_type(s, "string", 1)

    local has_parsed, value = pcall(toml.parse, s)

    if has_parsed then return value end

    return nil
end

---Parses a provided json formatted string and converts it into a table. If the parsing fails, it returns
---a `nil` value.
---
---@param s string
---@return table?
---@see io.read_to_string
function table.from_json(s)
    assert_argument_type(s, "string", 1)

    local has_parsed, value = pcall(json.decode, s)

    if has_parsed then return value end

    return nil
end

---Parses a provided yaml formatted string and converts it into a table. If the parsing fails, it returns
---a `nil` value.
---
---@param s string
---@return table?
---@see io.read_to_string
function table.from_yaml(s)
    assert_argument_type(s, "string", 1)

    local has_parsed, value = pcall(yaml.parse, s)

    if has_parsed then return value end

    return nil
end
