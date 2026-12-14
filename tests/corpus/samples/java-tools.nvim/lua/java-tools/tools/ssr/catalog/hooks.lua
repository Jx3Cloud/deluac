---@mod java-tools.tools.ssr.catalog.hooks hooks of the fixes
---
---@brief [[
---The filters and post edits some fixes need: field injection to constructor injection,
---and moving a file from JUnit 4 assertions to AssertJ.
---@brief ]]

local edits = require('java-tools.tools.ssr.catalog.edits')
local imports = require('java-tools.java.imports')

local M = {}

---Field injection to constructor injection: adds Lombok's @RequiredArgsConstructor
---when the project has Lombok, else writes the constructor.
function M.constructor_injection(text, info)
  local scanner = require('java-tools.java.scanner')
  local file = scanner.scan(text)

  for _, t in ipairs(file.all_types) do
    local finals = {}

    for _, f in ipairs(t.fields) do
      if f.modifiers.final and not f.modifiers.static then
        -- Only fields without an initializer need a constructor parameter.
        local tail = text:sub(f.s):match('^[^;]*')

        if not tail:find('=', 1, true) then
          finals[#finals + 1] = f
        end
      end
    end

    local has_ctor = false

    for _, m in ipairs(t.methods) do
      if m.constructor then
        has_ctor = true
      end
    end

    local lombok_ctor = scanner.find_any(t.annotations, { 'RequiredArgsConstructor', 'AllArgsConstructor' })

    if #finals > 0 and not has_ctor and not lombok_ctor then
      if info.lombok then
        text = edits.annotate_class(text, '@RequiredArgsConstructor', t.name)
        text = imports.add(text, { 'lombok.RequiredArgsConstructor' }, { root = info.root })
      else
        local params, assigns = {}, {}

        for _, f in ipairs(finals) do
          params[#params + 1] = f.type .. ' ' .. f.name
          assigns[#assigns + 1] = '        this.' .. f.name .. ' = ' .. f.name .. ';'
        end

        local ctor = ('\n    public %s(%s) {\n%s\n    }\n'):format(
          t.name,
          table.concat(params, ', '),
          table.concat(assigns, '\n')
        )
        -- After the last final field.
        local last = finals[#finals]
        local semi = text:find(';', last.s, true)

        if semi then
          local eol = text:find('\n', semi, true) or #text
          text = text:sub(1, eol) .. ctor .. text:sub(eol + 1)
        end
      end
    end
  end

  if not text:find('@Autowired', 1, true) then
    text = imports.drop_unused(text, { 'org.springframework.beans.factory.annotation.Autowired' })
  end

  return text
end

function M.uses_junit4(m)
  return m.file_text:find('import%s+static%s+org%.junit%.Assert%.') ~= nil
    or m.file_text:find('import%s+org%.junit%.Assert;') ~= nil
end

function M.junit4_post(text, info)
  text = imports.add(text, { 'static org.assertj.core.api.Assertions.assertThat' }, { root = info.root })

  return imports.drop_unused(text, {
    'org.junit.Assert.assertEquals',
    'org.junit.Assert.assertTrue',
    'org.junit.Assert.assertFalse',
    'org.junit.Assert.assertNull',
    'org.junit.Assert.assertNotNull',
    'org.junit.Assert.assertSame',
    'org.junit.Assert',
  })
end

return M
