---@mod java-tools.tools.templates.live live templates
---
---@brief [[
---Live templates under their usual names, like sout and psvm, plus Spring and JUnit ones.
---Type the abbreviation and pick it from completion.
---
---In a method body:
---  sout soutv souf serr   print a line, a variable, a format, to stderr
---  iter                   for-each over the nearest list, set or array
---  itar                   indexed loop over the nearest array
---  ifn inn                if the nearest variable is null, is not null
---  thr todo               throw new ..., a TODO comment
---  ate atx                AssertJ: isEqualTo, assertThatThrownBy (test sources, with AssertJ)
---  whenr ver              Mockito: when().thenReturn(), verify() (test sources, with Mockito)
---
---In a class body:
---  psvm                   main method
---  psf psfs psfi prsf     constants
---  getm postm putm delm   Spring MVC handler methods
---  test before ptest      JUnit test, setup method, parameterized test (not on JUnit 4)
---  aaa                    test with Arrange, Act and Assert sections, in the project's JUnit
---  log                    a logger, or @Slf4j when the project uses Lombok
---
---jdtls brings its own (sysout, fori, foreach, main, ...), so those aren't repeated.
---@brief ]]

local context = require('java-tools.tools.templates.context')

local M = {}

---@class java-tools.templates.Env
---@field vars java-tools.templates.Variable[] In scope, nearest first.
---@field lombok boolean
---@field class_name string|nil
---@field class_row integer|nil 0-based row of the enclosing class declaration.
---@field lines string[]
---@field test_source boolean The file is under a test source folder.
---@field uses table<string, boolean> What the project depends on, like `mockito`.
---@field flavour 'junit4'|'junit5' The JUnit the project's tests are written with.
---@field java integer|nil Java major of the project.

---@class java-tools.templates.Template
---@field prefix string
---@field where 'statement'|'class'
---@field desc string
---@field tests? boolean Only offered in test sources, where JUnit is on the classpath.
---@field needs? string A project feature, like `assertj`, that the template is only offered with.
---@field body fun(env: java-tools.templates.Env): string|nil, string[]|nil, lsp.TextEdit[]|nil snippet, imports, extra
---edits

---Escapes text for an LSP snippet.
---@param s string
---@return string
local function esc(s)
  return (s:gsub('[%$}\\]', '\\%0'))
end

---@param env java-tools.templates.Env
---@param pred? fun(v: java-tools.templates.Variable): boolean
---@return string
local function nearest(env, pred, fallback)
  for _, v in ipairs(env.vars) do
    if not pred or pred(v) then
      return esc(v.name)
    end
  end

  return fallback
end

local function mapping(annotation, verb, with_body)
  return function()
    local params = with_body and '@RequestBody ${4:Object body}' or '$4'
    local snippet = '@'
      .. annotation
      .. '("${1:/path}")\npublic ${2:ResponseEntity<?>} ${3:'
      .. verb
      .. '}('
      .. params
      .. ') {\n\t$0return ResponseEntity.ok().build();\n}'
    local imports = {
      'org.springframework.web.bind.annotation.' .. annotation,
      'org.springframework.http.ResponseEntity',
    }

    if with_body then
      table.insert(imports, 'org.springframework.web.bind.annotation.RequestBody')
    end

    return snippet, imports
  end
end

---@type java-tools.templates.Template[]
M.LIST = {
  {
    prefix = 'sout',
    where = 'statement',
    desc = 'System.out.println()',
    body = function()
      return 'System.out.println($0);'
    end,
  },
  {
    prefix = 'soutv',
    where = 'statement',
    desc = 'Print the nearest variable with its name',
    body = function(env)
      local v = nearest(env, nil, 'value')
      return 'System.out.println("${1:' .. v .. '} = " + $1);$0'
    end,
  },
  {
    prefix = 'souf',
    where = 'statement',
    desc = 'System.out.printf()',
    body = function()
      return 'System.out.printf("$1%n"$0);'
    end,
  },
  {
    prefix = 'serr',
    where = 'statement',
    desc = 'System.err.println()',
    body = function()
      return 'System.err.println($0);'
    end,
  },
  {
    prefix = 'iter',
    where = 'statement',
    desc = 'For-each over the nearest list, set or array',
    body = function(env)
      local v = nearest(env, function(x)
        return context.iterable(x.type)
      end, 'items')
      return 'for (var ${2:item} : ${1:' .. v .. '}) {\n\t$0\n}'
    end,
  },
  {
    prefix = 'itar',
    where = 'statement',
    desc = 'Indexed loop over the nearest array',
    body = function(env)
      local v = nearest(env, function(x)
        return x.type:find('%[%]$') ~= nil
      end, 'array')
      return 'for (int ${2:i} = 0; $2 < ${1:' .. v .. '}.length; $2++) {\n\tvar ${3:element} = $1[$2];\n\t$0\n}'
    end,
  },
  {
    prefix = 'ifn',
    where = 'statement',
    desc = 'If the nearest variable is null',
    body = function(env)
      local v = nearest(env, function(x)
        return context.nullable(x.type)
      end, 'value')
      return 'if (${1:' .. v .. '} == null) {\n\t$0\n}'
    end,
  },
  {
    prefix = 'inn',
    where = 'statement',
    desc = 'If the nearest variable is not null',
    body = function(env)
      local v = nearest(env, function(x)
        return context.nullable(x.type)
      end, 'value')
      return 'if (${1:' .. v .. '} != null) {\n\t$0\n}'
    end,
  },
  {
    prefix = 'thr',
    where = 'statement',
    desc = 'throw new ...',
    body = function()
      return 'throw new ${1:IllegalStateException}("$2");$0'
    end,
  },
  {
    prefix = 'todo',
    where = 'statement',
    desc = 'TODO comment',
    body = function()
      return '// TODO: $0'
    end,
  },
  {
    prefix = 'psvm',
    where = 'class',
    desc = 'public static void main',
    body = function()
      return 'public static void main(String[] args) {\n\t$0\n}'
    end,
  },
  {
    prefix = 'psf',
    where = 'class',
    desc = 'public static final',
    body = function()
      return 'public static final $0'
    end,
  },
  {
    prefix = 'psfs',
    where = 'class',
    desc = 'public static final String',
    body = function()
      return 'public static final String ${1:NAME} = "$2";$0'
    end,
  },
  {
    prefix = 'psfi',
    where = 'class',
    desc = 'public static final int',
    body = function()
      return 'public static final int ${1:NAME} = ${2:0};$0'
    end,
  },
  {
    prefix = 'prsf',
    where = 'class',
    desc = 'private static final',
    body = function()
      return 'private static final $0'
    end,
  },
  { prefix = 'getm', where = 'class', desc = '@GetMapping handler', body = mapping('GetMapping', 'get', false) },
  { prefix = 'postm', where = 'class', desc = '@PostMapping handler', body = mapping('PostMapping', 'create', true) },
  { prefix = 'putm', where = 'class', desc = '@PutMapping handler', body = mapping('PutMapping', 'update', true) },
  {
    prefix = 'delm',
    where = 'class',
    desc = '@DeleteMapping handler',
    body = mapping('DeleteMapping', 'delete', false),
  },
  {
    prefix = 'test',
    where = 'class',
    tests = true,
    desc = 'JUnit test method',
    body = function(env)
      if env.flavour == 'junit4' then
        return '@Test\npublic void ${1:name}() {\n\t$0\n}', { 'org.junit.Test' }
      end

      return '@Test\nvoid ${1:name}() {\n\t$0\n}', { 'org.junit.jupiter.api.Test' }
    end,
  },
  {
    prefix = 'before',
    where = 'class',
    tests = true,
    desc = 'JUnit @BeforeEach method, @Before on JUnit 4',
    body = function(env)
      if env.flavour == 'junit4' then
        return '@Before\npublic void ${1:setUp}() {\n\t$0\n}', { 'org.junit.Before' }
      end

      return '@BeforeEach\nvoid ${1:setUp}() {\n\t$0\n}', { 'org.junit.jupiter.api.BeforeEach' }
    end,
  },
  {
    prefix = 'ptest',
    where = 'class',
    tests = true,
    desc = 'Parameterized test with @CsvSource',
    body = function(env)
      if env.flavour == 'junit4' then
        return nil
      end

      return '@ParameterizedTest\n@CsvSource({\n\t"${1:input}, ${2:expected}",\n})\nvoid ${3:name}(${4:String input}, '
        .. '${5:String expected}) {\n\t$0\n}',
        { 'org.junit.jupiter.params.ParameterizedTest', 'org.junit.jupiter.params.provider.CsvSource' }
    end,
  },
  {
    prefix = 'log',
    where = 'class',
    desc = 'A logger (or @Slf4j with Lombok)',
    body = function(env)
      for _, line in ipairs(env.lines) do
        if line:match('^%s*@Slf4j') or line:match('Logger%s+log%s*=') then
          return nil
        end
      end

      if env.lombok and env.class_row then
        local pos = { line = env.class_row, character = 0 }
        local edit = { range = { start = pos, ['end'] = pos }, newText = '@Slf4j\n' }
        return '', { 'lombok.extern.slf4j.Slf4j' }, { edit }
      end

      local cls = esc(env.class_name or 'Owner')
      return 'private static final Logger log = LoggerFactory.getLogger(' .. cls .. '.class);$0',
        { 'org.slf4j.Logger', 'org.slf4j.LoggerFactory' }
    end,
  },
}

-- Test snippets, for test sources only.
vim.list_extend(M.LIST, require('java-tools.tools.test.templates').LIST)

-- Templates of the concurrency tool, written for the project's Java.
vim.list_extend(M.LIST, require('java-tools.tools.concurrency.templates').LIST)

return M
