---@meta
---Extends the `ffi` library.

if not _LUAJIT_RUNTIME then return end

ffi = require("ffi")

if not os._IS_WINDOWS then return end

ffi.jump_hook = { hooks = {}, buffer = { free = {} }, shutdown = nil }

--stylua: ignore
ffi.cdef[[
    int VirtualProtect(void* lpAddress, unsigned long dwSize, unsigned long flNewProtect, unsigned long* lpflOldProtect);
    void* VirtualAlloc(void* lpAddress, unsigned long dwSize, unsigned long  flAllocationType, unsigned long flProtect);
    int VirtualFree(void* lpAddress, unsigned long dwSize, unsigned long dwFreeType);
]]

local function copy(dst, src, len)
    return ffi.copy(ffi.cast("void*", dst), ffi.cast("const void*", src), len)
end

local function VirtualProtect(lpAddress, dwSize, flNewProtect, lpflOldProtect)
    return ffi.C.VirtualProtect(ffi.cast("void*", lpAddress), dwSize, flNewProtect, lpflOldProtect)
end

local function VirtualAlloc(lpAddress, dwSize, flAllocationType, flProtect, blFree)
    local alloc = ffi.C.VirtualAlloc(lpAddress, dwSize, flAllocationType, flProtect)
    if blFree then
        table.insert(ffi.jump_hook.buffer.free, function()
            ffi.C.VirtualFree(alloc, 0, 0x8000)
        end)
    end
    return ffi.cast("intptr_t", alloc)
end

---@version 5.1, JIT
---
--- Creates a new jump hook for function detouring.
---
---@param cast ffi.ct*
---@param callback function
---@param address number
---@param size number
---@param trampoline? boolean
---@return table?
function ffi.jump_hook.new(cast, callback, address, size, trampoline)
    assert_argument_type(cast, "string", 1)
    assert_argument_type(callback, "function", 2)
    assert_argument_type(address, "number", 3)
    assert_argument_type(size, "number", 4)

    if type(callback) ~= "function" then return nil end

    jit.off(callback, true) --off jit compilation | thx FYP

    local new_hook, mt = {}, {}
    local detour_addr = tonumber(ffi.cast("intptr_t", ffi.cast(cast, callback)))
    local old_prot = ffi.new("unsigned long[1]")
    local org_bytes = ffi.new("uint8_t[?]", size)

    copy(org_bytes, address, size)

    if trampoline then
        local alloc_addr = VirtualAlloc(nil, size + 5, 0x1000, 0x40, true)
        local trampoline_bytes = ffi.new("uint8_t[?]", size + 5, 0x90)

        copy(trampoline_bytes, org_bytes, size)

        trampoline_bytes[size] = 0xE9

        ffi.cast("int32_t*", trampoline_bytes + size + 1)[0] = address
            - tonumber(alloc_addr)
            - size
            + (size - 5)

        copy(alloc_addr, trampoline_bytes, size + 5)

        new_hook.call = ffi.cast(cast, alloc_addr)

        mt = {
            __call = function(self, ...)
                return self.call(...)
            end,
        }
    else
        new_hook.call = ffi.cast(cast, address)

        mt = {
            __call = function(self, ...)
                self.stop()
                local res = self.call(...)
                self.start()
                return res
            end,
        }
    end

    local hook_bytes = ffi.new("uint8_t[?]", size, 0x90)

    hook_bytes[0] = 0xE9

    ffi.cast("int32_t*", hook_bytes + 1)[0] = detour_addr - address - 5
    new_hook.status = false

    local function set_status(bool)
        new_hook.status = bool
        VirtualProtect(address, size, 0x40, old_prot)
        copy(address, bool and hook_bytes or org_bytes, size)
        VirtualProtect(address, size, old_prot[0], old_prot)
    end

    new_hook.stop = function()
        set_status(false)
    end

    new_hook.start = function()
        set_status(true)
    end

    new_hook.start()

    table.insert(ffi.jump_hook.hooks, new_hook)

    return setmetatable(new_hook, mt)
end

---@version 5.1, JIT
---
--- Shuts down the hooking system by stopping all active hooks.
ffi.jump_hook.shutdown = function()
    for _, hook in ipairs(ffi.jump_hook.hooks) do
        if hook.status then hook.stop() end
    end
    for _, free in ipairs(ffi.jump_hook.buffer.free) do
        free()
    end
end
