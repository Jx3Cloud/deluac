---@mod java-tools.tools.templates.postfix postfix completion
---
---@brief [[
---Type an expression, a dot and the template: `user.getName().nn` becomes
---`if (user.getName() != null) { }`.
---
---  .val       final var x = expr;          .not      !expr
---  .nn        if (expr != null)            .notnull  same as .nn
---  .iter      for (var item : expr)        .return   return expr;
---  .sout      System.out.println(expr)     .soutv    prints "expr = " + expr
---  .par       (expr)                       .opt      Optional.ofNullable(expr)
---  .stream    expr.stream()                .try      try { expr; } catch
---  .switch    switch (expr) { }            .lambda   () -> expr
---  .format    String.format(expr, ...)
---
---jdtls already offers .var, .if, .null, .for, .fori, .forr, .cast and .sysout with
---the real types, so those come from it.
---@brief ]]

local M = {}

---Where the expression ending at `last` (1-based) starts in `line`, or nil when
---there's no expression there. Walks back over names, dots, calls, indexing,
---generics on calls, string literals and a leading `new`.
---@param line string
---@param last integer
---@return integer|nil
function M.expression_start(line, last)
  local i = last
  local closers = { [')'] = '(', [']'] = '[' }

  while i >= 1 do
    local c = line:sub(i, i)

    if closers[c] then
      local open, depth = closers[c], 0

      while i >= 1 do
        local d = line:sub(i, i)

        if d == c then
          depth = depth + 1
        elseif d == open then
          depth = depth - 1

          if depth == 0 then
            break
          end
        end

        i = i - 1
      end

      if i < 1 then
        return nil
      end

      i = i - 1
    elseif c == '"' then
      local open = i - 1

      while open >= 1 and not (line:sub(open, open) == '"' and line:sub(open - 1, open - 1) ~= '\\') do
        open = open - 1
      end

      if open < 1 then
        return nil
      end

      i = open - 1
    elseif c:match('[%w_.$]') then
      i = i - 1
    else
      break
    end
  end

  local start = i + 1

  -- `new Foo(...)` keeps its `new`.
  local before = line:sub(1, start - 1)

  if before:match('new%s+$') then
    start = #before:match('^(.-)new%s+$') + 1
  end

  if start > last or line:sub(start, start) == '.' then
    return nil
  end

  return start
end

---A name for a variable holding `expr`: `user.getName()` gives `name`.
---@param expr string
---@return string
local function name_for(expr)
  local last = expr:match('([%a_][%w_]*)%s*%b()%s*$') or expr:match('([%a_][%w_]*)%s*$') or 'value'
  last = last:gsub('^get', ''):gsub('^is', '')

  if last == '' then
    return 'value'
  end

  return last:sub(1, 1):lower() .. last:sub(2)
end

---Whether an expression needs parentheses before `!` or a cast.
---@param expr string
---@return string
local function wrapped(expr)
  if expr:match('^[%w_.$]+$') or expr:match('^[%w_.$]+%b()$') then
    return expr
  end

  return '(' .. expr .. ')'
end

local function esc(s)
  return (s:gsub('[%$}\\]', '\\%0'))
end

---@class java-tools.templates.Postfix
---@field label string
---@field desc string
---@field body fun(expr: string): string, string[]|nil snippet, imports

---@type java-tools.templates.Postfix[]
M.LIST = {
  {
    label = 'val',
    desc = 'final var x = expr;',
    body = function(e)
      return 'final var ${1:' .. esc(name_for(e)) .. '} = ' .. esc(e) .. ';$0'
    end,
  },
  {
    label = 'not',
    desc = '!expr',
    body = function(e)
      return '!' .. esc(wrapped(e)) .. '$0'
    end,
  },
  {
    label = 'nn',
    desc = 'if (expr != null)',
    body = function(e)
      return 'if (' .. esc(e) .. ' != null) {\n\t$0\n}'
    end,
  },
  {
    label = 'notnull',
    desc = 'if (expr != null)',
    body = function(e)
      return 'if (' .. esc(e) .. ' != null) {\n\t$0\n}'
    end,
  },
  {
    label = 'iter',
    desc = 'for (var item : expr)',
    body = function(e)
      return 'for (var ${1:item} : ' .. esc(e) .. ') {\n\t$0\n}'
    end,
  },
  {
    label = 'return',
    desc = 'return expr;',
    body = function(e)
      return 'return ' .. esc(e) .. ';$0'
    end,
  },
  {
    label = 'sout',
    desc = 'System.out.println(expr)',
    body = function(e)
      return 'System.out.println(' .. esc(e) .. ');$0'
    end,
  },
  {
    label = 'soutv',
    desc = 'System.out.println("expr = " + expr)',
    body = function(e)
      local label = e:gsub('\\', '\\\\'):gsub('"', '\\"')
      return 'System.out.println("' .. esc(label) .. ' = " + ' .. esc(e) .. ');$0'
    end,
  },
  {
    label = 'par',
    desc = '(expr)',
    body = function(e)
      return '(' .. esc(e) .. ')$0'
    end,
  },
  {
    label = 'opt',
    desc = 'Optional.ofNullable(expr)',
    body = function(e)
      return 'Optional.ofNullable(' .. esc(e) .. ')$0', { 'java.util.Optional' }
    end,
  },
  {
    label = 'stream',
    desc = 'expr.stream()',
    body = function(e)
      return esc(e) .. '.stream()$0'
    end,
  },
  {
    label = 'try',
    desc = 'try { expr; } catch',
    body = function(e)
      return 'try {\n\t' .. esc(e) .. ';\n} catch (${1:Exception} ${2:e}) {\n\t$0\n}'
    end,
  },
  {
    label = 'switch',
    desc = 'switch (expr)',
    body = function(e)
      return 'switch (' .. esc(e) .. ') {\n\tcase ${1:value} -> $0\n}'
    end,
  },
  {
    label = 'lambda',
    desc = '() -> expr',
    body = function(e)
      return '() -> ' .. esc(e) .. '$0'
    end,
  },
  {
    label = 'format',
    desc = 'String.format(expr, ...)',
    body = function(e)
      return 'String.format(' .. esc(e) .. ', $1)$0'
    end,
  },
}

return M
