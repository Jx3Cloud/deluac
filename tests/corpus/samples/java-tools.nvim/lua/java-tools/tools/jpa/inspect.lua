---@mod java-tools.tools.jpa.inspect entity inspections
---
---@brief [[
---Checks entities for the mistakes JPA and Hibernate reject or misbehave on:
---
---  - an entity needs an @Id, a no-argument constructor and must not be final
---  - `mappedBy` must name a field of the target that points back
---  - relations must target an entity
---  - @OneToMany without mappedBy or @JoinColumn makes a join table (hint)
---  - Lombok @Data and @EqualsAndHashCode on entities, and @ToString over relations
---  - Hibernate pitfalls: EAGER to-many, @ManyToOne without LAZY, cascading removes
---    from the many side, GenerationType.AUTO on PostgreSQL, @Where (deprecated),
---    ORDINAL enums
---  - with migrations: tables and columns the schema does not have
---@brief ]]

local reserved = require('java-tools.sql.reserved')
local scanner = require('java-tools.java.scanner')

local M = {}

local ERROR, WARN, INFO, HINT = 1, 2, 3, 4

---@param d table list to add to
---@param row integer
---@param col integer
---@param len integer
---@param severity integer
---@param message string
---@param code? string
local function push(d, row, col, len, severity, message, code)
  d[#d + 1] = { row = row, col = col, end_col = col + len, severity = severity, message = message, code = code }
end

---Diagnostics for the entities declared in one file.
---@param model java-tools.index.Model
---@param file java-tools.java.File
---@param opts { schema?: java-tools.sql.Schema, dialect?: string, dialects?: string[], lombok?: boolean }
---@return { row: integer, col: integer, end_col: integer, severity: integer, message: string, code?: string }[]
function M.file(model, file, opts)
  local d = {}
  local jpql = require('java-tools.tools.jpa.jpql')
  local schema = opts.schema
  local has_schema = schema and next(schema.tables) ~= nil

  for _, t in ipairs(file.all_types) do
    local ent = model.entities[t.name]
    local is_entity = ent ~= nil and scanner.find(t.annotations, 'Entity') ~= nil

    if is_entity then
      -- @Id, inherited ones count.
      if not ent.id then
        push(d, t.row, t.col, #t.name, ERROR, ("Entity '%s' has no @Id"):format(t.name), 'jpa.no-id')
      end

      if t.modifiers.final then
        push(d, t.row, t.col, #t.name, ERROR, 'An entity must not be final: Hibernate cannot proxy it', 'jpa.final')
      end

      -- A no-argument constructor, written or from Lombok.
      local ctors, no_arg = 0, false

      for _, m in ipairs(t.methods) do
        if m.constructor then
          ctors = ctors + 1

          if #m.params == 0 then
            no_arg = true
          end
        end
      end

      if
        ctors > 0
        and not no_arg
        and not scanner.find(t.annotations, 'NoArgsConstructor')
        and not scanner.find(t.annotations, 'Data') -- @Data alone adds none, but often comes with one
      then
        push(
          d,
          t.row,
          t.col,
          #t.name,
          ERROR,
          'An entity needs a public or protected no-argument constructor',
          'jpa.no-arg-constructor'
        )
      end

      -- Relations toString would walk: lazy loads, and endless recursion both ways.
      local walked = vim.iter(t.fields):any(function(f)
        return scanner.find_any(f.annotations, { 'ManyToOne', 'OneToMany', 'OneToOne', 'ManyToMany' }) ~= nil
          and not scanner.find(f.annotations, 'Exclude')
      end)

      for _, name in ipairs { 'Data', 'EqualsAndHashCode', 'ToString' } do
        local a = scanner.find(t.annotations, name)
        local message

        if not a or (name == 'EqualsAndHashCode' and scanner.arg_text(a, 'onlyExplicitlyIncluded')) then
          message = nil
        elseif name == 'ToString' then
          message = walked
            and 'Lombok @ToString on an entity walks its relations, which loads lazy ones and can recurse forever. '
              .. 'Mark them @ToString.Exclude.'
        else
          message = (
            'Lombok @%s on an entity: hashCode uses every field, so it changes once the generated id is set and the '
            .. 'entity gets lost in sets%s. Use @Getter/@Setter and an id-based equals.'
          ):format(name, walked and ', and it walks lazy relations' or '')
        end

        if message then
          push(d, a.row, a.col, #name + 1, WARN, message, 'jpa.lombok')
        end
      end

      local where = scanner.find(t.annotations, 'Where')

      if where then
        push(
          d,
          where.row,
          where.col,
          6,
          WARN,
          '@Where is deprecated since Hibernate 6.3. Use @SQLRestriction.',
          'hibernate.where'
        )
      end

      -- Table check against the migrations.
      if has_schema and not schema.tables[ent.table:lower()] then
        local tbl_ann = scanner.find(t.annotations, 'Table')
        local row, col, len = t.row, t.col, #t.name

        if tbl_ann then
          row, col, len = tbl_ann.row, tbl_ann.col, #'@Table'
        end

        push(
          d,
          row,
          col,
          len,
          WARN,
          ("Table '%s' is not in the migrations. Generate a migration with :Java flyway generate."):format(ent.table),
          'jpa.missing-table'
        )
      end
    end

    if ent or (model.mapped_superclasses and model.mapped_superclasses[t.name]) or model.embeddables[t.name] then
      local holder = ent or model.embeddables[t.name] or model.mapped_superclasses[t.name]
      local tbl = has_schema and holder and holder.table and schema.tables[holder.table:lower()]

      for _, f in ipairs(t.fields) do
        local attr = holder and holder.by_name[f.name]

        if attr and attr.owner == t.name then
          for _, rel in ipairs { 'ManyToOne', 'OneToMany', 'OneToOne', 'ManyToMany' } do
            local a = scanner.find(f.annotations, rel)

            if a then
              local target = jpql.entity(model, attr.target)

              if not target and attr.target and model.types[attr.target] then
                push(
                  d,
                  f.row,
                  f.col,
                  #f.name,
                  ERROR,
                  ("'%s' is not an entity, so it cannot be the target of @%s"):format(attr.target, rel),
                  'jpa.target'
                )
              end

              local mapped = scanner.arg_string(a, 'mappedBy')

              if mapped and target then
                local back = target.by_name[mapped]

                if not back then
                  push(
                    d,
                    a.row,
                    a.col,
                    #rel + 1,
                    ERROR,
                    ('mappedBy = "%s": %s has no such field'):format(mapped, target.class),
                    'jpa.mapped-by'
                  )
                elseif back.target ~= t.name and back.target ~= (holder and holder.class) then
                  push(
                    d,
                    a.row,
                    a.col,
                    #rel + 1,
                    ERROR,
                    ('mappedBy = "%s": %s.%s points to %s, not %s'):format(
                      mapped,
                      target.class,
                      mapped,
                      back.target,
                      t.name
                    ),
                    'jpa.mapped-by'
                  )
                end
              end

              local fetch = scanner.arg_text(a, 'fetch') or ''

              if (rel == 'OneToMany' or rel == 'ManyToMany') and fetch:find('EAGER') then
                push(
                  d,
                  a.row,
                  a.col,
                  #rel + 1,
                  WARN,
                  'EAGER on a to-many relation loads the whole collection on every load. Prefer LAZY with a fetch '
                    .. 'join or @EntityGraph.',
                  'hibernate.eager'
                )
              end

              if (rel == 'ManyToOne' or rel == 'OneToOne') and not fetch:find('LAZY') and not mapped then
                push(
                  d,
                  a.row,
                  a.col,
                  #rel + 1,
                  INFO,
                  ('@%s is EAGER by default. Consider fetch = FetchType.LAZY.'):format(rel),
                  'hibernate.lazy'
                )
              end

              local cascade = scanner.arg_text(a, 'cascade') or ''

              if (rel == 'ManyToOne' or rel == 'ManyToMany') and (cascade:find('ALL') or cascade:find('REMOVE')) then
                push(
                  d,
                  a.row,
                  a.col,
                  #rel + 1,
                  WARN,
                  ('cascade %s on @%s deletes the shared %s when this row is removed.'):format(
                    cascade:find('ALL') and 'ALL' or 'REMOVE',
                    rel,
                    attr.target
                  ),
                  'hibernate.cascade'
                )
              end

              if
                rel == 'OneToMany'
                and not mapped
                and not scanner.find(f.annotations, 'JoinColumn')
                and not scanner.find(f.annotations, 'JoinTable')
              then
                push(
                  d,
                  a.row,
                  a.col,
                  #rel + 1,
                  HINT,
                  '@OneToMany without mappedBy or @JoinColumn uses a join table. Add mappedBy to the @ManyToOne side.',
                  'jpa.one-to-many'
                )
              end
            end
          end

          local gen = scanner.find(f.annotations, 'GeneratedValue')

          if gen and opts.dialect == 'postgresql' then
            local strategy = scanner.arg_text(gen, 'strategy')

            if not strategy or strategy:find('AUTO') then
              push(
                d,
                gen.row,
                gen.col,
                #'@GeneratedValue',
                INFO,
                'GenerationType.AUTO uses a sequence with allocation size 50 on PostgreSQL. Say IDENTITY or SEQUENCE '
                  .. 'explicitly.',
                'hibernate.auto'
              )
            end
          end

          local enumerated = scanner.find(f.annotations, 'Enumerated')

          if enumerated and not (scanner.arg_text(enumerated, 'value') or ''):find('STRING') then
            local v = enumerated.args.value

            if not (v and type(v.value) == 'string' and v.value:find('STRING')) then
              push(
                d,
                enumerated.row,
                enumerated.col,
                #'@Enumerated',
                WARN,
                'ORDINAL enums break when constants are reordered. Use EnumType.STRING.',
                'jpa.ordinal'
              )
            end
          end

          -- A column named like a reserved word breaks every query on that database.
          if attr.column and attr.kind ~= 'transient' and opts.dialects then
            local rejected = reserved.rejected_by(attr.column, opts.dialects)

            if #rejected > 0 then
              push(
                d,
                f.row,
                f.col,
                #f.name,
                ERROR,
                ("Column '%s' is a reserved word in %s, so queries on it fail. Rename the column or quote it."):format(
                  attr.column,
                  table.concat(rejected, ' and ')
                ),
                'jpa.reserved-column'
              )
            end
          end

          -- Columns against the migrations.
          if tbl and attr.column and attr.kind ~= 'transient' and not (attr.relation and attr.mapped_by) then
            if
              not tbl.by_name[attr.column:lower()]
              and attr.relation ~= 'ManyToMany'
              and attr.relation ~= 'OneToMany'
            then
              push(
                d,
                f.row,
                f.col,
                #f.name,
                WARN,
                ("Column '%s' is not in table '%s' of the migrations"):format(attr.column, tbl.name),
                'jpa.missing-column'
              )
            end
          end
        end
      end
    end
  end

  return d
end

return M
