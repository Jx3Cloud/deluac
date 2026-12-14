---@mod java-tools.tools.ssr.catalog.entries the built-in fixes
---
---@brief [[
---The list of built-in inspections, each with the structural templates that find the code
---and, when there is one, the template that rewrites it. The first ones are here, the themed
---groups live in the files named at the end of the list.
---@brief ]]

local edits = require('java-tools.tools.ssr.catalog.edits')
local hooks = require('java-tools.tools.ssr.catalog.hooks')

---@alias java-tools.ssr.Severity 'hint'|'info'|'warning'|'error'

---A level, or a table from the Java major a level starts at to the level, 0 being every older Java.
---@alias java-tools.ssr.SeveritySpec java-tools.ssr.Severity|table<integer, java-tools.ssr.Severity>

---@class java-tools.ssr.Rule
---@field search string
---@field replace? string|fun(binds: table<string, string>): string A template, or a function of the matches.
---@field constraints? table<string, java-tools.ssr.Constraint>
---@field severity? java-tools.ssr.SeveritySpec Overrides the entry's.
---@field since? integer The Java major it needs. The rule stays out on older or unknown projects.
---@field filter? fun(m: table): boolean Drops a match. Gets the same table as the entry's filter, plus `prev` and
---`next`, the tokens around the match.

---@class java-tools.ssr.Entry
---@field id string
---@field name string
---@field desc string
---@field rules java-tools.ssr.Rule[]
---@field scope? 'main'|'test'|'all' Which sources it looks at. All by default.
---@field types? boolean Needs jdtls for type constraints.
---@field severity? java-tools.ssr.SeveritySpec How serious a finding is. None by default.
---@field filter? fun(m: table): boolean
---@field post? fun(text: string, info: table): string

local STRING_LITERAL = { regex = [[^".*"$]] }

---@type java-tools.ssr.Entry[]
local entries = {
  {
    id = 'string-equals-empty',
    name = 'equals("") instead of isEmpty()',
    desc = 'str.equals("") reads better as str.isEmpty()',
    rules = {
      { search = '$x$.equals("")', replace = '$x$.isEmpty()' },
      { search = '"".equals($x$)', replace = '$x$.isEmpty()' },
    },
  },
  {
    id = 'size-zero',
    name = 'size() == 0 or length() == 0',
    desc = 'Collections and strings have isEmpty()',
    rules = {
      { search = '$x$.size() == 0', replace = '$x$.isEmpty()' },
      { search = '$x$.size() != 0', replace = '!$x$.isEmpty()' },
      { search = '$x$.size() > 0', replace = '!$x$.isEmpty()' },
      { search = '$x$.length() == 0', replace = '$x$.isEmpty()' },
    },
  },
  {
    id = 'string-identity',
    name = '== on strings',
    desc = 'Compares references, not text. Uses equals, null-safe with the literal first',
    rules = {
      { search = '$a$ == $s$', replace = '$s$.equals($a$)', constraints = { s = STRING_LITERAL } },
      { search = '$s$ == $a$', replace = '$s$.equals($a$)', constraints = { s = STRING_LITERAL } },
      { search = '$a$ != $s$', replace = '!$s$.equals($a$)', constraints = { s = STRING_LITERAL } },
      { search = '$s$ != $a$', replace = '!$s$.equals($a$)', constraints = { s = STRING_LITERAL } },
    },
  },
  {
    id = 'boxing-constructor',
    name = 'Boxing constructors',
    desc = 'new Integer(x) and friends are deprecated. valueOf caches',
    rules = {
      {
        search = 'new $W:ident$($x$)',
        replace = '$W$.valueOf($x$)',
        constraints = { W = { regex = [[^\(Integer\|Long\|Short\|Byte\|Double\|Float\|Boolean\|Character\)$]] } },
      },
    },
  },
  {
    id = 'redundant-unboxing',
    name = 'Redundant valueOf(...).xxxValue()',
    desc = 'Integer.valueOf(s).intValue() is Integer.parseInt(s)',
    rules = {
      { search = 'Integer.valueOf($x$).intValue()', replace = 'Integer.parseInt($x$)' },
      { search = 'Long.valueOf($x$).longValue()', replace = 'Long.parseLong($x$)' },
      { search = 'Double.valueOf($x$).doubleValue()', replace = 'Double.parseDouble($x$)' },
      { search = 'Boolean.valueOf($x$).booleanValue()', replace = 'Boolean.parseBoolean($x$)' },
    },
  },
  {
    id = 'field-injection',
    name = 'Field injection to constructor injection',
    desc = '@Autowired fields become final, with @RequiredArgsConstructor or a constructor',
    scope = 'all',
    rules = {
      { search = '@Autowired $m:mods$ $T:type$ $f:ident$;', replace = 'private final $T$ $f$;' },
    },
    post = hooks.constructor_injection,
  },
  {
    id = 'optional-get',
    name = 'Optional.get() without isPresent()',
    desc = 'Throws NoSuchElementException with no message. orElseThrow() says what it does',
    types = true,
    rules = {
      { search = '$o$.get()', replace = '$o$.orElseThrow()', constraints = { o = { type = [[\<Optional\>]] } } },
    },
    filter = function(m)
      local o = m.binds.o:gsub('%W', '%%%0')
      return not (m.method:find(o .. '%s*%.%s*isPresent%s*%(') or m.method:find(o .. '%s*%.%s*isEmpty%s*%('))
    end,
  },
  {
    id = 'string-concat-loop',
    name = 'String concatenation in a loop',
    desc = 'Each += copies the string. A StringBuilder does not',
    types = true,
    rules = {
      {
        search = 'for ($h:any$) { $a:stmts$ $s:ident$ += $x$; $b:stmts$ }',
        constraints = { s = { type = [[^\(java\.lang\.\)\?String$]] } },
      },
      {
        search = 'while ($c:any$) { $a:stmts$ $s:ident$ += $x$; $b:stmts$ }',
        constraints = { s = { type = [[^\(java\.lang\.\)\?String$]] } },
      },
    },
  },
  {
    id = 'empty-catch',
    name = 'Empty catch block',
    desc = 'The exception disappears without a trace',
    rules = {
      { search = 'catch ($T:any$ $e:ident$) { }' },
    },
  },
  {
    id = 'print-stack-trace',
    name = 'printStackTrace() in main code',
    desc = 'Goes to stderr, not to the log',
    scope = 'main',
    rules = {
      { search = '$e$.printStackTrace();' },
    },
  },
  {
    id = 'system-out',
    name = 'System.out.println in main code',
    desc = 'Use the logger. Adds @Slf4j when the project has Lombok',
    scope = 'main',
    rules = {
      {
        search = 'System.$s:ident$.println($args*$);',
        replace = 'log.info($args$);',
        constraints = { s = { regex = [[^\(out\|err\)$]] } },
      },
    },
    post = function(text, info)
      if not info.lombok or text:find('%f[%w_]log%s*=') or text:find('@Slf4j', 1, true) then
        return text
      end

      local scanner = require('java-tools.java.scanner')
      local file = scanner.scan(text)
      local top = file.types[1]

      if top then
        text = edits.annotate_class(text, '@Slf4j', top.name)
        text = require('java-tools.java.imports').add(text, { 'lombok.extern.slf4j.Slf4j' }, { root = info.root })
      end

      return text
    end,
  },
  {
    id = 'junit4-asserts',
    name = 'JUnit 4 asserts to AssertJ',
    desc = 'org.junit.Assert calls become assertThat(...) chains',
    scope = 'test',
    rules = {
      { search = 'assertEquals($e$, $a$);', replace = 'assertThat($a$).isEqualTo($e$);' },
      { search = 'Assert.assertEquals($e$, $a$);', replace = 'assertThat($a$).isEqualTo($e$);' },
      { search = 'assertTrue($a$);', replace = 'assertThat($a$).isTrue();' },
      { search = 'Assert.assertTrue($a$);', replace = 'assertThat($a$).isTrue();' },
      { search = 'assertFalse($a$);', replace = 'assertThat($a$).isFalse();' },
      { search = 'Assert.assertFalse($a$);', replace = 'assertThat($a$).isFalse();' },
      { search = 'assertNull($a$);', replace = 'assertThat($a$).isNull();' },
      { search = 'Assert.assertNull($a$);', replace = 'assertThat($a$).isNull();' },
      { search = 'assertNotNull($a$);', replace = 'assertThat($a$).isNotNull();' },
      { search = 'Assert.assertNotNull($a$);', replace = 'assertThat($a$).isNotNull();' },
    },
    filter = hooks.uses_junit4,
    post = hooks.junit4_post,
  },
  {
    id = 'new-collection',
    name = 'new ArrayList / HashMap with explicit type arguments',
    desc = 'The diamond <> infers them',
    rules = {
      {
        search = 'new $C:ident$<$T+$>()',
        replace = 'new $C$<>()',
        constraints = {
          C = {
            regex = [[^\(ArrayList\|LinkedList\|HashMap\|LinkedHashMap\|TreeMap\|HashSet\|LinkedHashSet\|]]
              .. [[TreeSet\|ArrayDeque\|ConcurrentHashMap\)$]],
          },
        },
      },
    },
  },
}

for _, group in ipairs { 'optional', 'maps', 'iteration', 'booleans', 'platform' } do
  local more = require('java-tools.tools.ssr.catalog.' .. group)

  -- A file gives one entry or a list of them.
  vim.list_extend(entries, more.id and { more } or more)
end

return entries
