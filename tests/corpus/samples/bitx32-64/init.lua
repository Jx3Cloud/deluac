local path = ...
local V <const> = _VERSION
local require <const> = require

if V == "Lua 5.3" then
    return {require(path..".Bit32-53"), require(path..".Bit64-53")}
elseif V == "Lua 5.4" or V == "Lua 5.5" then
    return {require(path..".Bit32-54"), require(path..".Bit64-54")}
else
    error("Unsupported Lua version: "..tostring(V), 2)
end