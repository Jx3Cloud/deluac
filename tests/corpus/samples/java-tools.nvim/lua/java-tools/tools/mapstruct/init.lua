---@mod java-tools.tools.mapstruct MapStruct
---
---@brief [[
---Gives MapStruct mappers the checks, completion and fixes the processor would only
---report at build time. It only wakes up in projects that depend on MapStruct.
---
---Checks on `@Mapper` interfaces and abstract classes:
---  - target properties nothing maps, as a warning, or what `unmappedTargetPolicy` on
---    `@Mapper` or `@MapperConfig`, or `-Amapstruct.unmappedTargetPolicy` in the build, says
---  - `@Mapping` targets and sources that name no property, nested paths included
---  - sources that no parameter qualifies, and names several sources share
---  - property types the processor cannot convert and no mapper method covers
---
---Quick fixes: ignore an unmapped property, map it from a source property picked from
---a list of compatible types with the closest names first, correct a misspelled name.
---
---Completion in `@Mapping(target = "")` and `source = ""` lists the properties of the
---target or source type with their types, nested paths too. Go-to-definition on those
---strings jumps to the field or getter. Hover on a mapping method lists how every target
---property gets its value.
---
---Actions (`:Java mapstruct {action}`):
---  new   Write a mapper between two types: MapStruct's when the project uses it, plain Java
---        in the style of today otherwise. Also a code action on a class or record.
---@brief ]]

local M = {
  desc = 'MapStruct: unmapped and unknown properties, type checks, completion and fixes in @Mapping',
}

local function provider()
  return require('java-tools.tools.mapstruct.provider')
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
  commands = {
    ['java-tools.mapstruct.map'] = function(args)
      require('java-tools.tools.mapstruct.fixes').pick(args)
    end,
    ['java-tools.mapstruct.new'] = function(args)
      vim.schedule(function()
        require('java-tools.tools.mapstruct.new').run { buf = vim.uri_to_bufnr(args[1]), row = args[2] }
      end)
    end,
  },
}

M.actions = {
  new = {
    desc = 'Write a mapper between two types',
    impl = function()
      require('java-tools.tools.mapstruct.new').run()
    end,
  },
}

M.keys = {
  { 'Gm', 'new' },
}

return M
