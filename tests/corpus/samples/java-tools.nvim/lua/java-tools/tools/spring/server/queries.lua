---@mod java-tools.tools.spring.server.queries Spring server query guard
---
---@brief [[
---Keeps the server out of completion inside JPQL and SQL strings.
---@brief ]]

local M = {}

---Whether an LSP position sits inside a JPQL or SQL string the jpa tool knows about.
---@param params { textDocument: { uri: string }, position: lsp.Position }
---@return boolean
local function in_query(params)
  local ok, buf = pcall(vim.uri_to_bufnr, params.textDocument.uri)

  if not ok or not vim.api.nvim_buf_is_loaded(buf) or vim.bo[buf].filetype ~= 'java' then
    return false
  end

  local row = params.position.line
  local line = vim.api.nvim_buf_get_lines(buf, row, row + 1, false)[1] or ''
  local col_ok, col = pcall(vim.str_byteindex, line, 'utf-16', params.position.character, false)
  local before = line:sub(1, col_ok and col or params.position.character)

  -- Most requests are not in a string, and those need no look at the whole file.
  local text = require('java-tools.java.analysis').of(buf).text

  if not require('java-tools.java.lsputil').maybe_in_string { before = before, text = text } then
    return false
  end

  local queries = require('java-tools.tools.jpa.queries')
  local _, starts = queries.of_buffer(buf)

  return queries.at(buf, (starts[row + 1] or 1) + (col_ok and col or params.position.character)) ~= nil
end

---Keeps the server out of completion inside JPQL and SQL strings. It offers repository
---method names there (findBy, countBy, ...), which push the entity's attributes down.
---@param client vim.lsp.Client
function M.skip_queries(client)
  local request = client.request

  ---@diagnostic disable-next-line: duplicate-set-field
  client.request = function(self, method, params, handler, bufnr)
    if method == 'textDocument/completion' and handler and params and params.position then
      local ok, inside = pcall(in_query, params)

      if ok and inside then
        handler(nil, { isIncomplete = false, items = {} }, { method = method, client_id = self.id, bufnr = bufnr })
        return true, nil
      end
    end

    return request(self, method, params, handler, bufnr)
  end
end

return M
