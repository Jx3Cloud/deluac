---@mod java-tools.tools.spring.aop Spring AOP
---
---@brief [[
---Pointcut expressions get completion, hover, checks and navigation, and the advice
---shows which methods it applies to.
---
---Every AspectJ designator Spring AOP supports is understood: `execution`, `within`,
---`this`, `target`, `args`, `@annotation`, `@within`, `@target`, `@args` and `bean`,
---joined with `&&`, `||` and `!`, with wildcards, `+`, and references to named
---@Pointcut methods. Matching runs on the project's sources against the beans only,
---like Spring AOP does, and a type that comes from a library is unknown and never
---wrong.
---
---  - completion of designators, packages, types, annotations, named pointcuts and
---    the `returning`, `throwing` and `argNames` values
---  - hover with how many methods a pointcut applies to, and what a designator means
---  - checks for syntax errors, unknown named pointcuts, a pointcut that matches
---    nothing, advice that only reaches private, final or static methods or final
---    classes, a call from inside a bean to its own advised method, an @Aspect that
---    isn't a bean, an @Around that doesn't use proceed() right, and a `returning`
---    or `throwing` with no such parameter
---  - quick fixes to add @Component to an aspect and the missing parameter
---  - from a named pointcut to its definition, and a code lens on every advised
---    method that jumps to the advice
---
---It only wakes up in projects with spring-boot-starter-aop, spring-aop or AspectJ.
---
---Actions:
---  `:Java aop advised`  methods the advice under the cursor applies to
---@brief ]]

local M = {
  desc = 'Spring AOP: pointcut expressions, advised methods and aspect checks',
}

local function provider()
  return require('java-tools.tools.spring.aop.provider')
end

M.server = {
  filetypes = { 'java' },
  completion = function(ctx)
    return provider().completion(ctx)
  end,
  hover = function(ctx)
    return provider().hover(ctx)
  end,
  definition = function(ctx)
    return provider().definition(ctx)
  end,
  diagnostics = function(ctx)
    return provider().diagnostics(ctx)
  end,
  code_actions = function(ctx, range)
    return provider().code_actions(ctx, range)
  end,
  code_lens = function(ctx)
    return provider().code_lens(ctx)
  end,
  commands = {
    ['java-tools.aop.goto'] = function(args, params)
      return provider().commands['java-tools.aop.goto'](args, params)
    end,
  },
}

M.actions = {
  advised = {
    desc = 'Methods the advice under the cursor applies to',
    impl = function()
      require('java-tools.tools.spring.aop.navigate').advised()
    end,
  },
}

M.keys = {
  { 'Oa', 'advised' },
}

return M
