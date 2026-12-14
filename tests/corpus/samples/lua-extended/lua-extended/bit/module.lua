---@meta
---Extends the `bit` library.

if not _LUAJIT_RUNTIME then return end

---@version 5.1, JIT
---
---Extracts a bit field from a given value.
---
---```lua
---local result = bit.bextract(170, 4, 4)
---print(result)
----- Input : 10101010 (170 in decimal)
----- Output: 1010 (10 in decimal)
---```
---
---@param x number
---@param offset number
---@param bits number
---@return number
function bit.bextract(x, offset, bits)
    assert_argument_type(x, "number", 1)
    assert_argument_type(offset, "number", 2)
    assert_argument_type(bits, "number", 3)

    local shifted_value = bit.rshift(x, offset)
    local mask = bit.rshift(math.U32_MAX, 32 - bits)
    local masked_value = bit.band(shifted_value, mask)

    return bit.band(masked_value, math.U32_MAX)
end

---@version 5.1, JIT
---
---Replaces a bit field in a value with a given new value.
---```lua
---local result = bit.breplace(170, 204, 2, 4)
---print(result)
----- Original value: 10101010 (170 in decimal)
----- New value: 11001100 (204 in decimal)
----- Output: 10101100 (172 in decimal)
---```
---
---@param x number
---@param y number
---@param offset number
---@param bits number
---@return number
function bit.breplace(x, y, offset, bits)
    assert_argument_type(x, "number", 1)
    assert_argument_type(y, "number", 2)
    assert_argument_type(offset, "number", 3)
    assert_argument_type(bits, "number", 4)

    local extracted = bit.bextract(y, 0, bits)
    local mask = bit.bnot(bit.lshift(bit.rshift(math.U32_MAX, 32 - bits), offset))
    local masked_value = bit.band(x, mask)
    local shifted_extract = bit.lshift(extracted, offset)

    return bit.bor(masked_value, shifted_extract)
end
