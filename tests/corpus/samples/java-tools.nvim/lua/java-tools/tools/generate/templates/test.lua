---@mod java-tools.tools.generate.templates.test the test template
---
---@brief [[
---The source of a new test class. The shape follows what the class under test is: a
---controller slice, a repository slice, a service with Mockito or a plain test. The
---test follows the project's JUnit: Jupiter by default, JUnit 4 with `junit4`, where
---the class and its methods are public and the Spring slices run with SpringRunner.
---@brief ]]

local blocks = require('java-tools.tools.generate.templates.lines')

local header, body, strip = blocks.header, blocks.body, blocks.strip

---@param o java-tools.generate.Opts
---@return string[]
return function(o)
  local subject = o.subject or strip(o.cls, { 'Tests', 'Test', 'IT' })
  local var = subject:sub(1, 1):lower() .. subject:sub(2)
  local kind = o.subject_kind or 'plain'
  local junit4 = o.junit4
  local class_decl = (junit4 and 'public class ' or 'class ') .. o.cls
  local void = junit4 and 'public void ' or 'void '
  local test_import = junit4 and 'org.junit.Test' or 'org.junit.jupiter.api.Test'

  -- spring-boot-starter-test ships AssertJ, and organize imports never adds static ones.
  local assertj = o.boot_major and 'static org.assertj.core.api.Assertions.assertThat' or nil

  ---The imports and annotations of a Spring test slice, which JUnit 4 runs with SpringRunner.
  ---@param imports string[]
  ---@param slice string
  ---@return string[]
  local function spring_header(imports, slice)
    vim.list_extend(imports, { test_import, 'org.springframework.beans.factory.annotation.Autowired', assertj })

    if junit4 then
      vim.list_extend(imports, { 'org.junit.runner.RunWith', 'org.springframework.test.context.junit4.SpringRunner' })
    end

    local lines = header(o, imports)

    if junit4 then
      table.insert(lines, '@RunWith(SpringRunner.class)')
    end

    table.insert(lines, slice)

    return lines
  end

  if kind == 'controller' then
    local lines = spring_header({
      (o.boot_major or 3) >= 4 and 'org.springframework.boot.webmvc.test.autoconfigure.WebMvcTest'
        or 'org.springframework.boot.test.autoconfigure.web.servlet.WebMvcTest',
      'org.springframework.test.web.servlet.MockMvc',
    }, '@WebMvcTest(' .. subject .. '.class)')

    return body(lines, class_decl, {
      '@Autowired',
      'private MockMvc mockMvc;',
      '',
      '@Test',
      void .. 'contextLoads() throws Exception {',
      '}',
    })
  elseif kind == 'repository' then
    local lines = spring_header({
      (o.boot_major or 3) >= 4 and 'org.springframework.boot.data.jpa.test.autoconfigure.DataJpaTest'
        or 'org.springframework.boot.test.autoconfigure.orm.jpa.DataJpaTest',
    }, '@DataJpaTest')

    return body(lines, class_decl, {
      '@Autowired',
      'private ' .. subject .. ' ' .. var .. ';',
      '',
      '@Test',
      void .. 'savesAndFinds() {',
      '}',
    })
  elseif kind == 'service' then
    local deps = o.deps or {}
    local imports = {
      test_import,
      junit4 and 'org.junit.runner.RunWith' or 'org.junit.jupiter.api.extension.ExtendWith',
      'org.mockito.InjectMocks',
      junit4 and 'org.mockito.junit.MockitoJUnitRunner' or 'org.mockito.junit.jupiter.MockitoExtension',
      assertj,
    }
    local inner = {}

    if #deps > 0 then
      table.insert(imports, 'org.mockito.Mock')
    end

    for _, dep in ipairs(deps) do
      vim.list_extend(imports, dep.imports)
      vim.list_extend(inner, { '@Mock', 'private ' .. dep.type .. ' ' .. dep.name .. ';', '' })
    end

    local lines = header(o, imports)
    table.insert(lines, junit4 and '@RunWith(MockitoJUnitRunner.class)' or '@ExtendWith(MockitoExtension.class)')

    vim.list_extend(inner, {
      '@InjectMocks',
      'private ' .. subject .. ' ' .. var .. ';',
      '',
      '@Test',
      void .. 'works() {',
      '}',
    })

    return body(lines, class_decl, inner)
  end

  local lines = header(o, {
    test_import,
    junit4 and 'static org.junit.Assert.*' or 'static org.junit.jupiter.api.Assertions.*',
  })

  return body(lines, class_decl, {
    '@Test',
    void .. 'works() {',
    '}',
  })
end
