---@mod java-tools.tools.format.idea the default style of projects with a .idea folder
---
---@brief [[
---A project with a `.idea` folder is formatted in the style its team gets from that
---IDE, so a save never reformats their code against their convention. Without
---`.idea/codeStyles/Project.xml` that is the IDE's built-in default. With it, the
---file's options sit on top of that default instead of on top of Eclipse's.
---
---Imports follow too: the order and the class counts that turn into `*` imports.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

local P = 'org.eclipse.jdt.core.formatter.'

---The built-in default style, as Eclipse formatter settings: four-space indent and
---eight for continuation lines, a 120 column margin, line breaks and comments kept
---as written, operators at the end of a wrapped line, two blank lines at most.
M.DEFAULTS = {
  [P .. 'tabulation.char'] = 'space',
  [P .. 'tabulation.size'] = '4',
  [P .. 'indentation.size'] = '4',
  [P .. 'continuation_indentation'] = '2',
  [P .. 'continuation_indentation_for_array_initializer'] = '2',
  [P .. 'lineSplit'] = '120',
  [P .. 'comment.line_length'] = '120',
  [P .. 'comment.format_line_comments'] = 'false',
  [P .. 'comment.format_block_comments'] = 'false',
  [P .. 'comment.format_javadoc_comments'] = 'false',
  [P .. 'join_wrapped_lines'] = 'false',
  [P .. 'join_lines_in_comments'] = 'false',
  [P .. 'wrap_before_binary_operator'] = 'false',
  [P .. 'number_of_empty_lines_to_preserve'] = '2',
  [P .. 'blank_lines_before_first_class_body_declaration'] = '0',
  [P .. 'blank_lines_between_import_groups'] = '1',
  [P .. 'indent_switchstatements_compare_to_switch'] = 'true',
  [P .. 'insert_new_line_at_end_of_file_if_missing'] = 'insert',
}

---The default import layout: everything else, then javax and java, then statics.
---Five imports from one package become `*`, three static ones from one class do.
M.IMPORTS = { order = { '', 'javax', 'java', '#' }, star = 5, static_star = 3 }

---Whether a project carries a .idea folder or an .iml file at its root.
---@param root string
---@return boolean
function M.applies(root)
  return util.is_dir(vim.fs.joinpath(root, '.idea')) or #util.glob(root, '*.iml') > 0
end

---The import layout of a project: its own when Project.xml sets one, else the default.
---@param xml string|nil text of .idea/codeStyles/Project.xml
---@return { order: string[], star: integer, static_star: integer }
function M.imports(xml)
  local out = vim.deepcopy(M.IMPORTS)

  if not xml then
    return out
  end

  local java = xml:match('<JavaCodeStyleSettings>(.-)</JavaCodeStyleSettings>') or xml

  local function count(name)
    return tonumber(java:match('<option%s+name="' .. name .. '"%s+value="(%d+)"'))
  end

  out.star = count('CLASS_COUNT_TO_USE_IMPORT_ON_DEMAND') or out.star
  out.static_star = count('NAMES_COUNT_TO_USE_IMPORT_ON_DEMAND') or out.static_star

  local layout = java:match('<option%s+name="IMPORT_LAYOUT_TABLE">(.-)</option>')

  if layout then
    local order = {}

    for attrs in layout:gmatch('<package%s+([^>]-)/>') do
      local name = attrs:match('name="([^"]*)"') or ''
      local static = attrs:match('static="true"') ~= nil
      table.insert(order, (static and '#' or '') .. name)
    end

    if #order > 0 then
      out.order = order
    end
  end

  return out
end

return M
