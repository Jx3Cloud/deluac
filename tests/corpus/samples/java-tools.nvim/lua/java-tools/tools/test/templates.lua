---@mod java-tools.tools.test.templates live templates for tests
---
---@brief [[
---Snippets for the live template machinery of the templates tool. They only show in test sources, and the
---ones for a library only show when the build has it:
---
---  aaa    a test method with Arrange, Act and Assert sections, for the project's JUnit
---  ate    assertThat(actual).isEqualTo(expected), with AssertJ
---  atx    assertThatThrownBy(...).isInstanceOf(...), with AssertJ
---  whenr  when(mock.call()).thenReturn(value), with Mockito
---  ver    verify(mock).call(), with Mockito
---@brief ]]

local M = {}

local ARRANGE_ACT_ASSERT = '\t// Arrange\n\t$2\n\n\t// Act\n\t$3\n\n\t// Assert\n\t$0\n}'

---@param env java-tools.templates.Env
---@return string, string[]
local function aaa(env)
  if env.flavour == 'junit4' then
    return '@Test\npublic void ${1:name}() {\n' .. ARRANGE_ACT_ASSERT, { 'org.junit.Test' }
  end

  return '@Test\nvoid ${1:name}() {\n' .. ARRANGE_ACT_ASSERT, { 'org.junit.jupiter.api.Test' }
end

---@type java-tools.templates.Template[]
M.LIST = {
  {
    prefix = 'aaa',
    where = 'class',
    tests = true,
    desc = 'Test method with Arrange, Act and Assert',
    body = aaa,
  },
  {
    prefix = 'ate',
    where = 'statement',
    tests = true,
    needs = 'assertj',
    desc = 'assertThat(actual).isEqualTo(expected)',
    body = function()
      return 'assertThat(${1:actual}).isEqualTo(${2:expected});$0',
        { 'static org.assertj.core.api.Assertions.assertThat' }
    end,
  },
  {
    prefix = 'atx',
    where = 'statement',
    tests = true,
    needs = 'assertj',
    desc = 'assertThatThrownBy(...).isInstanceOf(...)',
    body = function()
      return 'assertThatThrownBy(() -> ${1:call()}).isInstanceOf(${2:IllegalArgumentException}.class);$0',
        { 'static org.assertj.core.api.Assertions.assertThatThrownBy' }
    end,
  },
  {
    prefix = 'whenr',
    where = 'statement',
    tests = true,
    needs = 'mockito',
    desc = 'when(mock.call()).thenReturn(value)',
    body = function()
      return 'when(${1:mock}.${2:call()}).thenReturn(${3:value});$0', { 'static org.mockito.Mockito.when' }
    end,
  },
  {
    prefix = 'ver',
    where = 'statement',
    tests = true,
    needs = 'mockito',
    desc = 'verify(mock).call()',
    body = function()
      return 'verify(${1:mock}).${2:call()};$0', { 'static org.mockito.Mockito.verify' }
    end,
  },
}

return M
