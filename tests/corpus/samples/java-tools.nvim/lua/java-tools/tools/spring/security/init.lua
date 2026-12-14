---@mod java-tools.tools.spring.security Spring Security
---
---@brief [[
---Method security expressions get completion, hover and checks: the functions and
---fields of @PreAuthorize, @PostAuthorize, @PreFilter and @PostFilter, the method's
---parameters as `#name`, `returnObject` and `filterObject` where they are set, beans
---as `@name`, and role names already used in the project. @Secured and @RolesAllowed
---complete role names, and @Secured warns when a role misses its ROLE_ prefix.
---
---requestMatchers("...") completes the paths of the project's request mappings.
---
---The security configuration is checked, with a quick fix where the change is
---mechanical:
---  - a rule a broader one above already matches, and anyRequest() that isn't last
---  - APIs removed in 6.0 or 7.0: authorizeRequests, antMatchers, mvcMatchers,
---    regexMatchers, WebSecurityConfigurerAdapter, and(), configurers without a lambda,
---    @EnableGlobalMethodSecurity
---  - CSRF turned off where browsers log in with a session cookie
---  - permitAll on admin pages, the H2 console and actuator endpoints
---  - hasRole("ROLE_X"), which fails at startup, and hasRole('ROLE_X') in expressions
---  - matcher paths that no request mapping serves
---  - method security annotations without @EnableMethodSecurity, or without the
---    securedEnabled or jsr250Enabled they need
---
---It only wakes up in projects that use Spring Security.
---
---Actions:
---  `:Java security roles`  roles and authorities the project uses
---@brief ]]

local M = {
  desc = 'Spring Security: method security expressions, roles and request matchers',
}

local function provider()
  return require('java-tools.tools.spring.security.provider')
end

M.server = {
  filetypes = { 'java' },
  completion = function(ctx)
    return provider().completion(ctx)
  end,
  hover = function(ctx)
    return provider().hover(ctx)
  end,
  diagnostics = function(ctx)
    return provider().diagnostics(ctx)
  end,
  code_actions = function(ctx, range)
    return provider().code_actions(ctx, range)
  end,
}

M.actions = {
  roles = {
    desc = 'Roles and authorities the project uses',
    impl = function()
      local root = require('java-tools.core.project').root_of(0)
      local found = require('java-tools.tools.spring.security.roles').of(root)
      local lines = { '# Roles', '' }

      for _, r in ipairs(found.roles) do
        table.insert(lines, '- ' .. r)
      end

      vim.list_extend(lines, { '', '# Authorities', '' })

      for _, a in ipairs(found.authorities) do
        table.insert(lines, '- ' .. a)
      end

      require('java-tools.core.util').scratch('java-tools://security-roles', lines, { filetype = 'markdown' })
    end,
  },
}

M.keys = {
  { 'Ar', 'roles' },
}

return M
