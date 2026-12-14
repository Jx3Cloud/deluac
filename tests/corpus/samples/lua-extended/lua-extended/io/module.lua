---@meta
---Extends the `io` library.

---@version 5.1, JIT
---
---Reads the content of the provided filename to a string.
---If the reading fails, the function returns an error (e.g., the file does not exist).
---
---@param filename string
---@return string?
---@return string? errmsg
---@see io.open
---@see file*.read
---@see file*.close
function io.read_to_string(filename)
    assert_argument_type(filename, "string", 1)

    local file, errmsg = io.open(filename, "r")

    if file == nil or errmsg then return nil, errmsg end

    local content = file:read("*a")
    file:close()

    return content
end

---@version 5.1, JIT
---
---Reads the content of the provided filename to a table containing its bytes.
---If the reading fails, the function returns an error (e.g., the file does not exist).
---
---@param filename string
---@return integer[]?
---@return string? errmsg
---@see io.open
---@see file*.read
---@see file*.close
function io.read_to_bytes(filename)
    assert_argument_type(filename, "string", 1)

    local file, errmsg = io.open(filename, "rb")

    if file == nil or errmsg then return nil, errmsg end

    local bytes = {}

    repeat
        local block = file:read(4 * 1024) -- Reads 4KB

        for c in string.gmatch(block or "", ".") do -- or "" in case the block is nil
            bytes[#bytes + 1] = string.byte(c)
        end

    until not block

    file:close()

    return bytes
end
