---@mod java-tools.java.scanner Java declaration scanner
---
---@brief [[
---A fast, forgiving Java scanner written in Lua. It needs no parser and copes with
---code that does not compile yet.
---
---`tokenize(text)` gives tokens with byte positions. Comments are dropped, and string
---literals and text blocks keep their raw content, so JPQL and SQL inside them can be
---mapped back to buffer positions.
---
---`scan(text)` gives the package, imports and every type with its annotations,
---fields, methods, record components and enum constants. Method bodies are skipped,
---but what tools need from them is kept: returned string literals (view names) and
---model attributes added with `addAttribute` or `addObject`.
---
---Positions are 0-based rows and byte columns.
---@brief ]]

local tokens = require('java-tools.java.scanner.tokens')
local parse = require('java-tools.java.scanner.parse')
local types = require('java-tools.java.scanner.types')

local M = {}

M.tokenize = tokens.tokenize
M.line_starts = tokens.line_starts
M.rc = tokens.rc
M.offset = tokens.offset

M.scan = parse.scan

M.find = types.find
M.find_any = types.find_any
M.arg_string = types.arg_string
M.arg_strings = types.arg_strings
M.arg_text = types.arg_text
M.type_args = types.type_args
M.simple = types.simple
M.element = types.element
M.is_collection = types.is_collection

return M
