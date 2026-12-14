---@meta
---Extends the `string` library.

---@version 5.1, JIT
---
---Removes all leading and trailing occurrences of a specific pattern from the provided string.
---
---For example
---```lua
---local s = "Hello world"
---print(string.trim_start_matches(s, "Hello"))
---print(string.gsub(s, "^Hello+", ""))
---```
---
---Like the `string.gsub` function, this function returns a second result which is the number of times it
---made the substitution.
---
---For example
---```lua
---_, count = string.trim_matches(s, "%s") -- Counts number of leading and trailing whitespaces
---```
---
---@param s string
---@param pattern string
---@return string
---@return integer count
---@nodiscard
---@see string.gsub
function string.trim_matches(s, pattern)
    assert_argument_type(s, "string", 1)
    assert_argument_type(pattern, "string", 2)

    return s:gsub("^" .. pattern .. "*(.-)" .. pattern .. "*$", "%1")
end

---@version 5.1, JIT
---
---Removes leading occurrences of a specific pattern from the provided string.
---
---For example
---```lua
---local s = "Hello world"
---print(string.trim_start_matches(s, "Hello"))
---print(string.gsub(s, "^Hello+", ""))
---```
---
---Like the `string.gsub` function, this function returns a second result which is the number of times it
---made the substitution.
---
---For example
---```lua
---_, count = string.trim_start_matches(s, "%s") -- Counts number of leading whitespaces
---```
---
---Note that the provided pattern will be wrapped with the `^` and `+` characters, in other words, when
---given the `%s` character, it will be like the following `^%s+` under the hood.
---
---@param s string
---@param pattern string
---@return string
---@return integer count
---@nodiscard
---@see string.gsub
function string.trim_start_matches(s, pattern)
    assert_argument_type(s, "string", 1)
    assert_argument_type(pattern, "string", 2)

    return s:gsub("^" .. pattern .. "+", "")
end

---@version 5.1, JIT
---
---Removes trailing occurrences of a specific pattern from the provided string.
---
---For example
---```lua
---local s = "Hello world"
---print(string.trim_end_matches(s, "Hello"))
---print(string.gsub(s, "Hello+$", ""))
---```
---
---Like the `string.gsub` function, this function returns a second result which is the number of times it
---made the substitution.
---
---For example
---```lua
---_, count = string.trim_end_matches(s, "%s") -- Counts number of trailing whitespaces
---```
---
---Note that the provided pattern will be suffixed with the `+` and `$` characters, in other words, when
---given the `%s` character, it will be like the following `%s+$` under the hood.
---
---@param s string
---@param pattern string
---@return string
---@return integer count
---@nodiscard
---@see string.gsub
function string.trim_end_matches(s, pattern)
    assert_argument_type(s, "string", 1)
    assert_argument_type(pattern, "string", 2)

    return s:gsub(pattern .. "+$", "")
end

---@version 5.1, JIT
---
---Removes leading whitespaces from the provided string.
---
---```lua
---print(string.trim_start("\n\r\f\v   Hello\tworld\t \n ")) -- Prints `Hello\tworld\t \n `
---```
---
---It should be noted that `WhiteSpace` is defined according to the terms of the Unicode Derived Core
---Property White_Space, which includes characters such as Tab, Carriage Return, Line feed, Space, etc..
---
---Like the `string.gsub` function, this function returns a second result which is the number of times it
---made the substitution.
---
---For example
---```lua
---_, count = string.trim_start(s) -- Counts number of leading whitespaces
---```
---
---This function does not perform any text directionality-specific operations, to handle this, additional
---techniques or libraries specifically designed for RTL text handling should be used.
---
---@param s string
---@return string
---@return integer count
---@nodiscard
---@see string.trim_start_matches
function string.trim_start(s)
    assert_argument_type(s, "string", 1)

    return s:trim_start_matches("%s")
end

---@version 5.1, JIT
---
---Removes trailing whitespaces from the provided string.
---
---```lua
---print(string.trim_end("\n\r\f\v   Hello\tworld\t \n ")) -- Prints `\n\r\f\v   Hello\tworld`
---```
---
---It should be noted that `WhiteSpace` is defined according to the terms of the Unicode Derived Core
---Property White_Space, which includes characters such as Tab, Carriage Return, Line feed, Space, etc..
---
---Like the `string.gsub` function, this function returns a second result which is the number of times it
---made the substitution.
---
---For example
---```lua
---_, count = string.trim_end(s) -- Counts number of leading whitespaces
---```
---
---This function does not perform any text directionality-specific operations, to handle this, additional
---techniques or libraries specifically designed for RTL text handling should be used.
---
---@param s string
---@return string
---@return integer count
---@nodiscard
---@see string.trim_end_matches
function string.trim_end(s)
    assert_argument_type(s, "string", 1)

    return s:trim_end_matches("%s")
end

---@version 5.1, JIT
---
---Returns a copy of the string with any leading or trailing whitespace stripped from it.
---
---```lua
---print(string.trim("\n\r\f\v   Hello\tworld\t \n ")) -- Prints `Hello\tworld`
---```
---
---It should be noted that `WhiteSpace` is defined according to the terms of the Unicode Derived Core
---Property White_Space, which includes characters such as Tab, Carriage Return, Line feed, Space, etc..
---
---Like the `string.gsub` function, this function returns a second result which is the number of times it
---made the substitution.
---
---For example
---```lua
---_, count = string.trim(s) -- Counts number of leading and trailing whitespaces
---```
---
---@param s string
---@return string
---@return integer count
---@nodiscard
---@see string.trim_matches
function string.trim(s)
    assert_argument_type(s, "string", 1)

    return s:trim_matches("%s")
end

---@version 5.1, JIT
---
---Returns `true` if a string starts with a given pattern which can be a plain (i.e., default) or a Lua pattern.
---
---@param s string
---@param pattern string
---@param plain? boolean
---@return boolean
---@nodiscard
---@see string.find
function string.starts_with(s, pattern, plain)
    assert_argument_type(s, "string", 1)
    assert_argument_type(pattern, "string", 2)

    return s:find(pattern, 1, plain == true) == 1
end

---@version 5.1, JIT
---
---Returns `true` if a string ends with a given pattern which can be a plain (i.e., default) or a Lua pattern.
---
---@param s string
---@param pattern string
---@param plain? boolean
---@return boolean
---@nodiscard
---@see string.find
function string.ends_with(s, pattern, plain)
    assert_argument_type(s, "string", 1)
    assert_argument_type(pattern, "string", 2)

    return #s >= #pattern and s:find(pattern, #s - #pattern + 1, plain == true) and true or false
end

---@version 5.1, JIT
---
---Returns `true` if a substring is contained inside the provided string.
---
---@param s string
---@param substring string
---@return boolean
---@nodiscard
---@see string.find
function string.contains(s, substring)
    assert_argument_type(s, "string", 1)
    assert_argument_type(substring, "string", 2)

    return s and s:find(substring, 1, true) ~= nil
end

---@version 5.1, JIT
---
---Returns `true` whether a string is empty.
---
---@param s string
---@return boolean
---@nodiscard
---@see string.find
function string.is_empty(s)
    assert_argument_type(s, "string", 1)

    return s:len() == 0
end

---@version 5.1, JIT
---
---Returns `true` if the string only contain alphabetic characters.
---
---@param s string
---@nodiscard
---@see string.find
function string.is_alpha(s)
    assert_argument_type(s, "string", 1)

    return s:find("^%a+$") == 1
end

---@version 5.1, JIT
---
---Returns `true` if the string only contain digits.
---
---@param s string
---@nodiscard
---@see string.find
function string.is_digit(s)
    assert_argument_type(s, "string", 1)

    return s:find("^%d+$") == 1
end

---@version 5.1, JIT
---
---Returns `true` if the string only contain alphanumeric characters.
---
---@param s string
---@nodiscard
---@see string.find
function string.is_alphanumeric(s)
    assert_argument_type(s, "string", 1)

    return s:find("^%w+$") == 1
end

---@version 5.1, JIT
---
---Returns `true` if the string only contain spaces.
---
---@param s string
---@nodiscard
---@see string.find
function string.is_space(s)
    assert_argument_type(s, "string", 1)

    return s:find("^%s+$") == 1
end

---@version 5.1, JIT
---
---Returns `true` if the string only contain lower case characters.
---
---@param s string
---@nodiscard
---@see string.find
function string.is_lower(s)
    assert_argument_type(s, "string", 1)

    return s:find("^[%l%s]+$") == 1
end

---@version 5.1, JIT
---
---Returns `true` if the string only contain upper case characters.
---
---@param s string
---@nodiscard
---@see string.find
function string.is_upper(s)
    assert_argument_type(s, "string", 1)

    return s:find("^[%u%s]+$") == 1
end

---@version 5.1, JIT
---
---Returns a copy a the provided string with all the first letters capitalized.
---
---Like the `string.gsub` function, this function returns a second result which is the number of times it
---made the substitution.
---
---@param s string
---@return string
---@return integer count
---@nodiscard
function string.title(s)
    assert_argument_type(s, "string", 1)

    return s:gsub([[(%S)(%S*)]], function(f, r)
        return f:upper() .. r:lower()
    end)
end

---@version 5.1, JIT
---
---Return a shortened version of a string, fitting within the bounds of `size`.
---
---@param s string
---@param size number
---@param tail? boolean
---@return string
---@nodiscard
function string.shorten(s, size, tail)
    assert_argument_type(s, "string", 1)
    assert_argument_type(size, "number", 2)

    local ELLIPSIS = "..."
    local LEN_ELLIPSIS = #ELLIPSIS

    if #s > size then
        if size < LEN_ELLIPSIS then return ELLIPSIS:sub(1, size) end
        if tail then
            local i = #s - size + 1 + LEN_ELLIPSIS
            return ELLIPSIS .. s:sub(i)
        else
            return s:sub(1, size - LEN_ELLIPSIS) .. ELLIPSIS
        end
    end

    return s
end

---@version 5.1, JIT
---
---Returns the provided value to a quoted string.
---
---@param s string
---@nodiscard
function string.in_quotes(s)
    assert_argument_type(s, "string", 1)

    if s:match("\"") and not s:match("'") then
        return "'" .. s .. "'"
    else
        return "\"" .. s:gsub("\"", "\\\"") .. "\""
    end
end

---Table containing control characters and their escaped representations, in order to display them when
---needed.
---
---@alias control_char
---|"\\00"  #  Null character
---|"\\01"  #  Start of Heading
---|"\\02"  #  Start of Text
---|"\\03"  #  End of Text
---|"\\04"  #  End of Transmission
---|"\\05"  #  Enquiry
---|"\\06"  #  Acknowledge
---|"\\07"  #  Bell
---|"\\08"  #  Backspace
---|"\\09"  #  Horizontal Tab
---|"\\10"  #  Line Feed
---|"\\11"  #  Vertical Tab
---|"\\12"  #  Form Feed
---|"\\13"  #  Carriage Return
---|"\\14"  #  Shift Out
---|"\\15"  #  Shift In
---|"\\16"  #  Data Link Escape
---|"\\17"  #  Device Control 1
---|"\\18"  #  Device Control 2
---|"\\19"  #  Device Control 3
---|"\\20"  #  Device Control 4
---|"\\21"  #  Negative Acknowledge
---|"\\22"  #  Synchronous Idle
---|"\\23"  #  End of Transmission Block
---|"\\24"  #  Cancel
---|"\\25"  #  End of Medium
---|"\\26"  #  Substitute
---|"\\27"  #  Escape
---|"\\28"  #  File Separator
---|"\\29"  #  Group Separator
---|"\\30"  #  Record Separator
---|"\\31"  #  Unit Separator
---|"\\127" #  Delete
---
---@type table<control_char, string>
local CONTROL_CHARACTERS = {
    ["\00"] = "\\00",
    ["\01"] = "\\01",
    ["\02"] = "\\02",
    ["\03"] = "\\03",
    ["\04"] = "\\04",
    ["\05"] = "\\05",
    ["\06"] = "\\06",
    ["\07"] = "\\a",
    ["\08"] = "\\b",
    ["\09"] = "\\t",
    ["\10"] = "\\n",
    ["\11"] = "\\v",
    ["\12"] = "\\f",
    ["\13"] = "\\r",
    ["\14"] = "\\14",
    ["\15"] = "\\15",
    ["\16"] = "\\16",
    ["\17"] = "\\17",
    ["\18"] = "\\18",
    ["\19"] = "\\19",
    ["\20"] = "\\20",
    ["\21"] = "\\21",
    ["\22"] = "\\22",
    ["\23"] = "\\23",
    ["\24"] = "\\24",
    ["\25"] = "\\25",
    ["\26"] = "\\26",
    ["\27"] = "\\27",
    ["\28"] = "\\28",
    ["\29"] = "\\29",
    ["\30"] = "\\30",
    ["\31"] = "\\31",
    ["\127"] = "\\127",
}

---@version 5.1, JIT
---
---Escapes the provided string by replacing all backslashes with their escaped counterparts in other words
---prefixed with another one and all control characters represented with a backslash and its ASCII code
---like for example `\r` for carriage returns or `\30` for a record separator.
---
---Like the `string.gsub` function, this function returns a second result which is the number of times it
---made the substitution.
---
---@param s any
---@return string
---@return integer count
---@nodiscard
---@see control_char
function string.escape(s)
    assert_argument_type(s, "string", 1)

    local escaped, count = s, 0

    local backslashes, bcount = escaped:gsub("\\", "\\\\") -- Backslashes
    escaped = backslashes
    count = count + bcount

    local control_chars, ccount = escaped:gsub("%c", CONTROL_CHARACTERS) -- Control chars
    escaped = control_chars
    count = count + ccount

    return escaped, count
end

---@version 5.1, JIT
---
---Converts a provided string into a slug.
---
---Like the `string.gsub` function, this function returns a second result which is the number of times it
---made the substitution.
---
---@param s any
---@return string
---@return integer count
---@nodiscard
---@see string.gsub
function string.slugify(s)
    local result = ""

    for word in s:lower():gmatch("(%w+)") do
        result = result .. word .. "-"
    end

    return result:gsub("-" .. "$", "")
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
---@see string.trim_end_matches
---@see string.trim_end
function string.split(s, separator)
    assert_argument_type(s, "string", 1)
    assert_argument_type(separator, "string", 2)

    if s:ends_with(separator, true) then s = s:trim_end_matches(separator) end

    local i = 0
    local j = 1
    local result = {}

    while true do
        i = s:find(separator, i + 1)

        if i == nil then
            result[#result + 1] = s:sub(j, -1)
            break
        end

        result[#result + 1] = s:sub(j, i - 1)

        j = i + #separator
    end

    return result
end

---@version 5.1, JIT
---
---Escape a string so it can safely be used as a Lua pattern without triggering
---special semantics. This means prepending any "magic" character ^$()%.[]*+-?
---with a percent sign. Note: We DON'T expect embedded NUL chars, and thus
---won't escape those (%z) for Lua 5.1.
---
---Like the `string.gsub` function, this function returns a second result which is the number of times it
---made the substitution.
---
---@param s string
---@return string
---@return number
---@see string.gsub
function string.escape_lua_pattern(s)
    assert_argument_type(s, "string", 1)

    return s:gsub("[%^%$%(%)%%%.%[%]%*%+%-%?]", "%%%1") -- substitute with '%' + matched char
end

---@version 5.1, JIT
---
---Escape a string so it can safely be used as a Lua pattern without triggering
---special semantics. This means prepending any "magic" character ^$()%.[]*+-?
---with a percent sign. Note: We DON'T expect embedded NUL chars, and thus
---won't escape those (%z) for Lua 5.1.
---
---Like the `string.gsub` function, this function returns a second result which is the number of times it
---made the substitution.
---
---@param s string
---@return string
---@return number
---@see string.gsub
function string.escape_lua_pattern(s)
    assert_argument_type(s, "string", 1)

    return s:gsub("[%^%$%(%)%%%.%[%]%*%+%-%?]", "%%%1") -- substitute with '%' + matched char
end

---@version 5.1, JIT
---
---Splits a given string into an array of its individual characters.
---This function treats the input string as a sequence of bytes, regardless of character encoding.
---
---@param s string The input string to be split.
---@return string[] An array containing individual characters of the input string.
---@see string.utf8_chars
function string.chars(s)
    assert_argument_type(s, "string", 1)

    local result = {}

    for i = 1, #s do
        result[#result + 1] = string.sub(s, i, i)
    end

    return result
end

local function get_bytes(byte)
    local mask = 128
    local bytes = 1

    while byte >= mask do
        mask = mask * 2 + 128
        bytes = bytes + 1
    end

    return bytes
end

---@version 5.1, JIT
---
---Splits a given UTF-8 encoded string into an array of its individual characters.
---This function correctly handles multi-byte UTF-8 characters.
---
---@param s string The input UTF-8 encoded string to be split.
---@return string[] An array containing individual characters of the input string.
---@see string.chars
function string.utf8_chars(s)
    assert_argument_type(s, "string", 1)

    local chars = {}
    local index = 1

    while index <= #s do
        local byte = string.byte(s, index)
        local char_bytes = get_bytes(byte)

        chars[#chars + 1] = string.sub(s, index, index + char_bytes - 1)
        index = index + char_bytes
    end

    return chars
end
