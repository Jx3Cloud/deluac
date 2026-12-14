---@meta
---Extends the `package` library.

---@alias search_path
---|>"package.path"      # The path used to retrieve Lua modules.
---| "package.cpath"     # The path used to retrieve C modules.

---The compile-time primary separator of directories for the windows platform.
---In order to retrieve the value at runtime use the `package.get_config` function.
---
---@type "\\"
---@see package.config
package.LUA_DIRSEP_WINDOWS = "\\"

---The compile-time primary separator of directories for the unix platform.
---In order to retrieve the value at runtime use the `package.get_config` function.
---
---@type "/"
---@see package.config
package.LUA_DIRSEP_UNIX = "/"

---This constant represents the character used to separate multiple template paths in a package.(c)path.
---In order to retrieve the value at runtime use the `package.get_config` function.
---
---@type ";"
---@see package.config
package.LUA_PATHSEP = ";"

---The compile-time character that marks substitution points in package.(c)path.
---In order to retrieve the value at runtime use the `package.get_config` function.
---
---@type "?"
---@see package.config
package.LUA_PATH_MARK = "?"

---In a Windows path, the placeholder character is replaced by the executable's directory.
---In order to retrieve the value at runtime use the `package.get_config` function.
---
---@type "!"
---@see package.config
package.LUA_EXECDIR = "!"

---This is a mark to ignore all before it when bulding the `luaopen_` function name.
---In order to retrieve the value at runtime use the `package.get_config` function.
---
---@type "-"
---@see package.config
package.LUA_IGMARK = "-"

local CONFIG_MAPPING = {
    LUA_DIRSEP = 1,
    LUA_PATHSEP = 3,
    LUA_PATH_MARK = 5,
    LUA_EXECDIR = 7,
    LUA_IGMARK = 9,
}

---@alias package.config_field
---|>"LUA_DIRSEP"    # Separator of path for the current platform (i.e., `/` on Unix and `\` on Windows).
---| "LUA_PATHSEP"   # The character used to separate multiple template paths in a package.(c)path.
---| "LUA_PATH_MARK" # The character that marks substitution points in package.(c)path.
---| "LUA_EXECDIR"   # The placeholder character is replaced by the executable's directory.
---| "LUA_IGMARK"    # This is a mark to ignore all before it when bulding the `luaopen_` function name.

local CONFIG_FIELDS = {
    "LUA_DIRSEP",
    "LUA_PATHSEP",
    "LUA_PATH_MARK",
    "LUA_EXECDIR",
    "LUA_IGMARK",
}

---@version 5.1, JIT
---
---Retrieves the value of a configuration field from the package configuration.
---
---@param field package.config_field
---@return string?
---@see package.config
function package.get_config(field)
    assert_argument_one_of(field, CONFIG_FIELDS, 1)

    local index = CONFIG_MAPPING[field]
    local config = package.config

    return string.sub(config, index, index)
end
