---@mod java-tools.tools.spring.security.context method security expressions
---
---@brief [[
---The SpEL context of @PreAuthorize, @PostAuthorize, @PreFilter and @PostFilter, and
---the role names of @Secured and @RolesAllowed. Functions and fields follow
---"Using Authorization Expression Fields and Methods" in
---https://docs.spring.io/spring-security/reference/servlet/authorization/method-security.html
---@brief ]]

local M = { name = 'security', source = 'security' }

local EXPR = 'expression'

M.annotations = {
  PreAuthorize = { value = EXPR },
  PostAuthorize = { value = EXPR },
  PreFilter = { value = EXPR },
  PostFilter = { value = EXPR },
  Secured = { value = 'plain' },
  RolesAllowed = { value = 'plain' },
}

local FUNCTIONS = {
  hasRole = {
    min = 1,
    max = 1,
    signature = 'hasRole(String role)',
    doc = 'True when the user has the role. The ROLE_ prefix is added for you.',
  },
  hasAnyRole = {
    min = 1,
    signature = 'hasAnyRole(String... roles)',
    doc = 'True when the user has any of the roles. The ROLE_ prefix is added for you.',
  },
  hasAllRoles = {
    min = 1,
    signature = 'hasAllRoles(String... roles)',
    doc = 'True when the user has all of the roles. The ROLE_ prefix is added for you.',
  },
  hasAuthority = {
    min = 1,
    max = 1,
    signature = 'hasAuthority(String authority)',
    doc = 'True when the user has the authority, compared as written.',
  },
  hasAnyAuthority = {
    min = 1,
    signature = 'hasAnyAuthority(String... authorities)',
    doc = 'True when the user has any of the authorities.',
  },
  hasAllAuthorities = {
    min = 1,
    signature = 'hasAllAuthorities(String... authorities)',
    doc = 'True when the user has all of the authorities.',
  },
  hasPermission = {
    min = 2,
    max = 3,
    signature = 'hasPermission(Object target, Object permission) or hasPermission(Object id, String type, Object '
      .. 'permission)',
    doc = 'Asks your PermissionEvaluator for object-level access.',
  },
  permitAll = { min = 0, max = 0, signature = 'permitAll()', doc = 'Always true.' },
  denyAll = { min = 0, max = 0, signature = 'denyAll()', doc = 'Always false.' },
  isAnonymous = { min = 0, max = 0, signature = 'isAnonymous()', doc = 'True for an anonymous user.' },
  isAuthenticated = { min = 0, max = 0, signature = 'isAuthenticated()', doc = 'True when the user is not anonymous.' },
  isFullyAuthenticated = {
    min = 0,
    max = 0,
    signature = 'isFullyAuthenticated()',
    doc = 'True when the user is neither anonymous nor remembered.',
  },
  isRememberMe = {
    min = 0,
    max = 0,
    signature = 'isRememberMe()',
    doc = 'True when the user logged in with remember-me.',
  },
}

local PROPERTIES = {
  authentication = 'The Authentication of the call.',
  principal = 'Authentication#getPrincipal of the call, often a UserDetails.',
  permitAll = 'Always true.',
  denyAll = 'Always false.',
}

local RETURN_OBJECT = 'The value the method returned.'
local FILTER_OBJECT = 'The element of the collection being filtered.'

---@param project java-tools.Project
---@return boolean
function M.applies(project)
  return project.uses.security == true
end

---@param site java-tools.spel.Site
---@return java-tools.spel.Scope
function M.scope(site)
  local properties = vim.tbl_extend('force', {}, PROPERTIES)
  local unavailable = {}
  local ann = site.ann.name

  if ann == 'PostAuthorize' then
    properties.returnObject = RETURN_OBJECT
  else
    unavailable.returnObject = "'returnObject' is only set in @PostAuthorize"
  end

  if ann == 'PreFilter' or ann == 'PostFilter' then
    properties.filterObject = FILTER_OBJECT
  else
    unavailable.filterObject = "'filterObject' is only set in @PreFilter and @PostFilter"
  end

  return {
    functions = FUNCTIONS,
    properties = properties,
    variables = {},
    unavailable_properties = unavailable,
    params = true,
    strict = true,
  }
end

local ROLE_FUNCTIONS = { hasRole = true, hasAnyRole = true, hasAllRoles = true }
local AUTHORITY_FUNCTIONS = { hasAuthority = true, hasAnyAuthority = true, hasAllAuthorities = true }

---Role and authority names for a string, by what takes it.
---@param site java-tools.spel.Site
---@param fn string|nil The function the string is passed to, nil for @Secured and @RolesAllowed.
---@param prefix string
---@return { label: string, doc?: string }[]
function M.complete_string(site, _, fn, prefix)
  local found = require('java-tools.tools.spring.security.roles').of(site.root)
  local names = {}

  if fn and ROLE_FUNCTIONS[fn] or (not fn and site.ann.name == 'RolesAllowed') then
    names = found.roles
  elseif fn and AUTHORITY_FUNCTIONS[fn] then
    names = found.authorities
  elseif not fn and site.ann.name == 'Secured' then
    -- @Secured compares authorities as written, so roles need their prefix here.
    local seen = {}

    for _, a in ipairs(found.authorities) do
      seen[a] = true
    end

    for _, r in ipairs(found.roles) do
      seen['ROLE_' .. r] = true
    end

    names = vim.tbl_keys(seen)
    table.sort(names)
  end

  return vim.tbl_map(
    function(name)
      return { label = name }
    end,
    vim.tbl_filter(function(name)
      return vim.startswith(name, prefix)
    end, names)
  )
end

---Role strings that won't match what the author meant, with the value that would.
---@param site java-tools.spel.Site
---@param fn string|nil
---@param value string
---@return java-tools.spel.StringProblem|nil
function M.check_string(site, _, fn, value)
  local bare = value:match('^ROLE_(.+)$')

  -- SecurityExpressionRoot skips the prefix when it's already there, so this works,
  -- but it reads as if the role were called ROLE_X.
  if fn and ROLE_FUNCTIONS[fn] and bare then
    return {
      message = ("%s adds ROLE_ for you, so write the role as '%s'"):format(fn, bare),
      replace = bare,
    }
  end

  if not fn and site.ann.name == 'Secured' and not bare then
    local roles = require('java-tools.tools.spring.security.roles').of(site.root).roles

    if vim.list_contains(roles, value) then
      local said = "@Secured compares authorities as written, so this checks '%s', not the role. Use 'ROLE_%s'."

      return {
        message = said:format(value, value),
        replace = 'ROLE_' .. value,
      }
    end
  end
end

return M
