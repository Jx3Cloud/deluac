---@meta
---Extends the `os` library.

local has_lfs, lfs = pcall(require, "lfs")

---Flag to determine if the operating system used at runtime is Windows using the directory separator.
---
---@type boolean
os._IS_WINDOWS = package.get_config("LUA_DIRSEP") == package.LUA_DIRSEP_WINDOWS

---Flag to determine if the operating system used at runtime is Unix based using the directory separator.
---
---@type boolean
os._IS_UNIX = package.get_config("LUA_DIRSEP") == package.LUA_DIRSEP_UNIX

---@alias os_name
---|>"bsd"
---|"linux"
---|"osx"
---|"posix"
---|"windows"
---|"other"

---The name of the operating system used at runtime.
---It should be noted that the value will be set to `other` if the runtime is not a LuaJIT runtime.
---TODO: Write implementation in raw Lua
---
---@type os_name
---@see jit
_OS = _LUAJIT_RUNTIME == true and string.lower(jit.os) or "other"

---@alias os_arch
---|>'x86'
---|'x64'
---|'arm'
---|'arm64'
---|'arm64be'
---|'ppc'
---|'ppc64'
---|'ppc64le'
---|'mips'
---|'mipsel'
---|'mips64'
---|'mips64el'
---|'unknown'

---The name of the operating system used at runtime.
---It should be noted that the value will be set to `unknown` if the runtime is not a LuaJIT runtime.
---TODO: Write implementation in raw Lua
---
---@type os_arch
---@see jit
_ARCH = _LUAJIT_RUNTIME == true and string.lower(jit.arch) or "unknown"

---Returns the current directory using `lfs` if it is available otherwise, it uses the `PWD` or `CD`
---environement variables to retrive it, returing a dot if the prior ways to retrieve those fail.
---
---@return string
function os.current_directory()
    if has_lfs and lfs.currentdir then return lfs.currentdir() end
    return os.getenv("PWD") or os.getenv("CD") or "."
end

---Pauses the thread for a specified amount of seconds.
---@param seconds number
function os.sleep(seconds)
    assert_argument_type(seconds, "number", 1)

    local start = os.clock()
    while os.clock() - start < seconds do
    end
end
