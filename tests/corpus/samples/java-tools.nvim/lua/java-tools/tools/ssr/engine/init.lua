---@mod java-tools.tools.ssr.engine structural matching
---
---@brief [[
---Matches a template against Java tokens. Whitespace, line breaks and comments never
---matter, brackets always balance, and the same variable twice must match the same code.
---
---Template variables:
---
---  $x$         an expression, the default
---  $x:ident$   one identifier
---  $x:type$    a type, like `Map<String, List<Job>>[]`
---  $x:mods$    modifiers, like `private static final`, maybe none
---  $x:stmts$   statements, maybe none
---  $x:any$     anything balanced, top-level `;` and `,` included
---  $x*$        zero or more, a comma-separated list for expressions
---  $x+$        one or more
---  $x?$        zero or one
---
---A variable alone between braces, like `{ $body$ }`, is statements.
---
---Constraints per variable: `regex` (a Vim regex the matched text must match), `not`
---(the regex must not match), `count` (`{ min, max }`), `kind`, and `type` (a regex on
---the expression's type, checked with jdtls after matching).
---@brief ]]

local match = require('java-tools.tools.ssr.engine.match')
local render = require('java-tools.tools.ssr.engine.render')
local spans = require('java-tools.tools.ssr.engine.spans')
local template = require('java-tools.tools.ssr.engine.template')

return {
  strip = template.strip,
  parse = template.parse,
  partners = spans.partners,
  candidates = spans.candidates,
  context = match.context,
  span_text = match.span_text,
  match_at = match.match_at,
  find_all = match.find_all,
  render = render.render,
  apply = render.apply,
}
