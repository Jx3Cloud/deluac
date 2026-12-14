---@mod java-tools.tools.concurrency.declarations what a file declares
---
---@brief [[
---Questions about the declarations of a file, added to the file object of
---|java-tools.tools.concurrency.analysis|: the type a name was declared with, every
---identifier, and the methods with their types and bodies.
---@brief ]]

local scanner = require('java-tools.java.scanner')

local NONE = {}

---@param File table the file class to add the methods to
return function(File)
  ---Names declared with a type, like `executor -> ExecutorService`, from fields, locals
  ---and parameters. A name declared twice with different types is left out.
  ---@return table<string, string>
  function File:types()
    if self.declared then
      return self.declared
    end

    local out, clash = {}, {}
    local toks = self.toks

    for i, t in ipairs(toks) do
      local after = i + 1

      if t.t == 'ident' and t.v:match('^%u') and not self:is(i - 1, '.') then
        if self:is(after, '<') then
          after = (self:generic_end(after) or after) + 1
        end

        local name, nxt = self:name(after), toks[after + 1]

        if
          name
          and name:match('^%l')
          and nxt
          and nxt.t == 'op'
          and (nxt.v == ';' or nxt.v == '=' or nxt.v == ',' or nxt.v == ')' or nxt.v == ':')
        then
          if out[name] and out[name] ~= t.v then
            clash[name] = true
          end

          out[name] = t.v
        end
      end
    end

    for name in pairs(clash) do
      out[name] = nil
    end

    self.declared = out

    return out
  end

  ---Where the type `name` was last declared with before token `at` is written: the token of
  ---the type name and the `<` of its type arguments, when it has some. Declarations whose
  ---type name `accept` refuses are passed over.
  ---@param name string
  ---@param at integer
  ---@param accept fun(type: string): boolean
  ---@return integer|nil type, integer|nil open
  function File:declaration(name, at, accept)
    for k = at - 1, 2, -1 do
      local nxt = self.toks[k + 1]

      if
        self:name(k) == name
        and nxt
        and nxt.t == 'op'
        and (nxt.v == ';' or nxt.v == '=' or nxt.v == ',' or nxt.v == ')' or nxt.v == ':')
      then
        local before, open = k - 1, nil

        if self:is(before, '>') then
          local depth = 0

          while before >= 1 do
            depth = depth + (self:is(before, '>') and 1 or self:is(before, '<') and -1 or 0)

            if depth == 0 then
              break
            end

            before = before - 1
          end

          open = before
          before = before - 1
        end

        local ty = self:name(before)

        if ty and accept(ty) then
          return before, open
        end
      end
    end
  end

  ---The type `name` was last declared with before token `at`, so a name that other
  ---methods declare with other types still resolves.
  ---@param name string
  ---@param at integer
  ---@return string|nil
  function File:type_before(name, at)
    local ty = self:declaration(name, at, function(text)
      return text:match('^%u') ~= nil
    end)

    return ty and self:name(ty) or nil
  end

  ---Token indexes of every identifier, by name, in file order.
  ---@return table<string, integer[]>
  function File:idents_index()
    if not self.idents then
      self.idents = {}

      for i, t in ipairs(self.toks) do
        if t.t == 'ident' then
          local list = self.idents[t.v]

          if list then
            list[#list + 1] = i
          else
            self.idents[t.v] = { i }
          end
        end
      end
    end

    return self.idents
  end

  ---Every identifier of the file, as a set.
  ---@return table<string, integer[]>
  function File:names()
    return self:idents_index()
  end

  ---Token indexes where the identifier `name` appears, so a rule looks at those and
  ---not at every token of the file.
  ---@param name string
  ---@return integer[]
  function File:positions(name)
    return self:idents_index()[name] or NONE
  end

  ---The parsed declarations of the file.
  ---@return java-tools.java.File
  function File:parsed()
    self.scanned = self.scanned or self.shared.scan or scanner.scan(self.text)
    return self.scanned
  end

  ---Every method of the file with the type it is in.
  ---@return { method: java-tools.java.Method, type: java-tools.java.Type }[]
  function File:methods()
    if not self.method_list then
      self.method_list = {}

      for _, ty in ipairs(self:parsed().all_types) do
        for _, m in ipairs(ty.methods) do
          self.method_list[#self.method_list + 1] = { method = m, type = ty }
        end
      end
    end

    return self.method_list
  end

  ---The method whose body holds token `i`.
  ---@param i integer
  ---@return java-tools.java.Method|nil, java-tools.java.Type|nil
  function File:method_of(i)
    local pos = self.toks[i].s

    for _, entry in ipairs(self:methods()) do
      local m = entry.method

      if m.body_s and pos >= m.body_s and pos <= m.body_e then
        return m, entry.type
      end
    end
  end
end
