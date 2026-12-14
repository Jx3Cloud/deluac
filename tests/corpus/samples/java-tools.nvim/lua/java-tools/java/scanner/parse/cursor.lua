---@mod java-tools.java.scanner.parse.cursor Token cursor of the parser
---
---@brief [[
---The state one `scan` call shares between the parser modules: the tokens, the position in
---them and the file being built. The helpers read and move the position.
---@brief ]]

local tokens = require('java-tools.java.scanner.tokens')

local rc = tokens.rc

local M = {}

---@class java-tools.java.scanner.State
---@field toks java-tools.java.Token[]
---@field n integer Number of tokens.
---@field p integer Position of the current token.
---@field starts integer[] Line starts, to turn offsets into rows and columns.
---@field nesting integer How deep annotation values nest right now.
---@field result java-tools.java.File

---@param toks java-tools.java.Token[]
---@param starts integer[]
---@return java-tools.java.scanner.State
function M.new(toks, starts)
  return {
    toks = toks,
    n = #toks,
    p = 1,
    starts = starts,
    nesting = 0,
    result = { package = nil, imports = {}, static_imports = {}, types = {}, all_types = {} },
  }
end

---Whether the token `k` places after the current one is the operator or identifier `v`.
---@param st java-tools.java.scanner.State
---@param v string
---@param k? integer
---@return boolean
function M.is(st, v, k)
  local t = st.toks[st.p + (k or 0)]

  return t ~= nil and t.v == v and (t.t == 'op' or t.t == 'ident')
end

---@param st java-tools.java.scanner.State
---@param t java-tools.java.Token
---@return integer row
---@return integer col
function M.rowcol(st, t)
  return rc(st.starts, t.s)
end

---Skips a balanced group starting at the current token (which must be `open`).
---@param st java-tools.java.scanner.State
---@param open string
---@param close string
function M.skip_group(st, open, close)
  local toks, n, p = st.toks, st.n, st.p
  local depth = 0

  while p <= n do
    local t = toks[p]

    if t.t == 'op' then
      if t.v == open then
        depth = depth + 1
      elseif t.v == close then
        depth = depth - 1

        if depth == 0 then
          st.p = p + 1
          return
        end
      end
    end

    p = p + 1
  end

  st.p = p
end

---A dotted name, like `jakarta.persistence.Entity`.
---@param st java-tools.java.scanner.State
---@return string
function M.qualified_name(st)
  local toks, n = st.toks, st.n
  local parts = {}

  while st.p <= n and toks[st.p].t == 'ident' do
    parts[#parts + 1] = toks[st.p].v
    st.p = st.p + 1

    if M.is(st, '.') and toks[st.p + 1] and toks[st.p + 1].t == 'ident' then
      st.p = st.p + 1
    else
      break
    end
  end

  return table.concat(parts, '.')
end

return M
