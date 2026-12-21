#![cfg(feature = "lua51")]
//! Declaration hints apply to bindings in a particular lifted tree.
use anyhow::Result;
use deluac_core::Chunk;
use deluac_decompiler::{
  inspection::Normalized,
  source::{Header, NamingMode, OptimizationLevel, SourceOptions},
};
use deluac_vm::Lua;

const API: &str = r#"
  ---@class Reader
  Reader = {}
  ---@type Reader
  primary = nil
  ---@type Archive
  backup = nil
  ---@return string line, integer offset
  function Reader:GetEntry() end
  ---@return integer index, string title
  function Archive:GetEntry() end
  ---@return Reader reader
  function files.open(path) end
  function Reader:seek(start, count) end
  function Reader:range(first, last) end
"#;

fn render(program: &str, api: &str) -> Result<String> {
  let lua = Lua::new();
  let mut chunk = Chunk::decode(&lua.load(program).into_function()?.dump(false))?;
  chunk.strip_debug();
  let options = SourceOptions {
    optimization: OptimizationLevel::Readable,
    ..Default::default()
  };
  let input = Normalized::new(&chunk, 0, &options)?;
  let tree = input.lift();
  let mut text = Vec::new();
  tree.render_with_header(&mut text, &api.parse()?)?;
  let output = String::from_utf8(text)?;
  lua.load(&output).into_function()?;
  Ok(output)
}

#[test]
fn a_method_needs_a_receiver_or_an_explicit_wildcard() -> Result<()> {
  let program = r#"
    function fetch(obj)
      local a,b = primary:GetEntry()
      local c,d = backup:GetEntry()
      local e,f = obj:GetEntry()
      return a,b,c,d,e,f
    end
  "#;
  let extra = "---@return string text, boolean ok\nfunction _:GetEntry() end";
  let typed = render(program, API)?;
  let both = render(program, &format!("{API}\n{extra}"))?;
  for text in [&typed, &both] {
    assert!(
      text.contains("local line, offset = primary:GetEntry()"),
      "{text}"
    );
    assert!(
      text.contains("local index, title = backup:GetEntry()"),
      "{text}"
    );
  }
  assert!(
    typed.contains("local entry, entry_2 = arg1:GetEntry()"),
    "{typed}"
  );
  assert!(both.contains("local text, ok = arg1:GetEntry()"), "{both}");
  Ok(())
}

#[test]
fn signatures_cross_captured_aliases_and_forwarding_functions() -> Result<()> {
  let text = render(
    r#"
    local open = files.open
    local function read(p)
      local r = open(p)
      local copy = r
      return copy:GetEntry()
    end
    local function move(a, b) primary:seek(b, a) end
    function loadFrom(q)
      local c,d = pair()
      move(c,d)
      local x,y = read(q)
      return x,y,c,d
    end
  "#,
    API,
  )?;
  for expected in [
    "function loadFrom(path)",
    "local reader = open(path)",
    "local reader_2 = reader",
    "local count, start = pair()",
    "local line, offset =",
  ] {
    assert!(text.contains(expected), "missing {expected} in {text}");
  }
  Ok(())
}

#[test]
fn dotted_functions_on_typed_values_take_no_implicit_receiver() -> Result<()> {
  let api = format!(
    "{API}\n---@return string line, integer offset\nfunction Reader.scan(prefix) end\n\
     ---@return integer byteCount\nfunction Reader.size() end"
  );
  let text = render(
    r#"
    function fetch(p, q)
      local r = files.open(p)
      local a,b = r.scan(q)
      local c = r.size()
      return a,b,c
    end
    function delayed(p)
      local scan = files.open(p).scan
      return function(q)
        local a,b = scan(q)
        return a,b
      end
    end
  "#,
    &api,
  )?;
  for expected in [
    "function fetch(path, prefix)",
    "local line, offset = reader.scan(prefix)",
    "local byteCount = reader.size()",
    "local line, offset = scan(prefix)",
  ] {
    assert!(text.contains(expected), "missing {expected} in {text}");
  }
  Ok(())
}

#[test]
fn dotted_functions_respect_explicit_paths_types_and_member_writes() -> Result<()> {
  let api = format!(
    "{API}\n---@return string line\nfunction Reader.scan(prefix) end\n\
     ---@return string section\nfunction primary.scan(index) end"
  );
  let text = render(
    r#"
    function known(x)
      local a = primary.scan(x)
      log(a)
      return a,x
    end
    function other(obj, x)
      local a = obj.scan(x)
      local b = backup.scan(x)
      local c = primary:scan(x)
      return a,b,c
    end
    function changed(p, x)
      local r = files.open(p)
      local alias = r
      alias.scan = replacement
      local a = r.scan(x)
      return a,x
    end
  "#,
    &api,
  )?;
  assert!(
    text.contains("local section = primary.scan(index)"),
    "{text}"
  );
  assert!(!text.contains("prefix") && !text.contains("line"), "{text}");
  Ok(())
}

#[test]
fn replacing_a_function_on_one_result_preserves_the_others() -> Result<()> {
  let api = r#"
    ---@return Reader left, Reader right
    function pair() end
    ---@return string line
    function Reader.scan(prefix) end
  "#;
  let text = render(
    r#"
    function read(a,b)
      local x,y = pair()
      x.scan = replacement
      local first = x.scan(a)
      local second = y.scan(b)
      return first,second
    end
  "#,
    api,
  )?;
  assert!(text.contains("function read(arg1, prefix)"), "{text}");
  assert!(text.contains("local line = right.scan(prefix)"), "{text}");
  Ok(())
}

#[test]
fn methods_keep_the_receiver_distinct_from_named_inputs() -> Result<()> {
  let api =
    format!("{API}\n---@return string description\nfunction Reader:describe(prefix, ignored) end");
  let text = render(
    r#"
    function Reader:describe(x,y)
      local a,b = self:GetEntry()
      local z = format(x, a, b)
      log(z)
      return z
    end
    function jump(p,q)
      local move = primary.seek
      move(primary,p,q)
      local a,b = Reader.GetEntry(primary)
      return a,b
    end
  "#,
    &api,
  )?;
  for expected in [
    "Reader:describe(prefix, _ignored)",
    "local line, offset = self:GetEntry()",
    "local description = format(prefix, line, offset)",
    "function jump(start, count)",
    "local line, offset = Reader.GetEntry(primary)",
  ] {
    assert!(text.contains(expected), "missing {expected} in {text}");
  }
  Ok(())
}

#[test]
fn a_declared_parameter_can_select_a_method_and_name_a_caller() -> Result<()> {
  let api = format!("{API}\n---@param file Reader\nfunction readFrom(file, verbose) end");
  let text = render(
    r#"
    function readFrom(q, v)
      local x,y = q:GetEntry()
      return x,y,v
    end
    function outer(x, y) return readFrom(x, y) end
  "#,
    &api,
  )?;
  for expected in [
    "readFrom(file, verbose)",
    "local line, offset = file:GetEntry()",
    "outer(file, verbose)",
  ] {
    assert!(text.contains(expected), "{text}");
  }
  Ok(())
}

#[test]
fn only_open_results_expand_and_their_positions_are_preserved() -> Result<()> {
  let text = render(
    r#"
    function many()
      local a,b,c = primary:GetEntry(), backup:GetEntry()
      local d,e = (primary:GetEntry())
      local f,g = assert(backup:GetEntry())
      return a,b,c,d,e,f,g
    end
  "#,
    API,
  )?;
  assert!(text.contains("local line = primary:GetEntry()"), "{text}");
  assert!(
    text.contains("local index, title = backup:GetEntry()"),
    "{text}"
  );
  assert!(text.contains("local line_2 = primary:GetEntry()"), "{text}");
  assert!(!text.contains("offset"), "{text}");
  assert!(
    text.contains("local index_2, title_2 = assert(backup:GetEntry())"),
    "{text}"
  );
  Ok(())
}

#[test]
fn disagreement_and_reassignment_do_not_become_false_evidence() -> Result<()> {
  let text = render(
    r#"
    function mixed(a,b)
      primary:seek(a,b)
      primary:range(a,b)
      primary:seek(a,b)
    end
    function reassigned(flag)
      local r = files.open("first")
      if flag then r = backup end
      local a,b = r:GetEntry()
      return a,b
    end
    function mutable()
      local r = primary
      return function()
        local a,b = r:GetEntry()
        return a,b
      end, function() r = backup end
    end
    function shadow(obj, key)
      local r = obj.open(key)
      local a,b = r:GetEntry()
      return a,b
    end
  "#,
    API,
  )?;
  assert!(text.contains("function mixed(arg1, arg2)"), "{text}");
  assert_eq!(text.matches("local entry, entry_2 = ").count(), 3, "{text}");
  assert!(!text.contains("reader") && !text.contains("path"), "{text}");
  Ok(())
}

#[test]
fn replacing_a_global_or_namespace_invalidates_its_members() -> Result<()> {
  let program = r#"
    function replace(a, b)
      primary = a
      files = b
    end
    function read(q)
      local a,b = primary:GetEntry()
      local r = files.open(q)
      local c,d = r:GetEntry()
      return a,b,c,d
    end
  "#;
  let text = render(program, API)?;
  assert!(!text.contains("line") && !text.contains("offset"), "{text}");
  assert!(!text.contains("reader") && !text.contains("path"), "{text}");
  let shared = format!("{API}\n---@return string text, boolean ok\nfunction _:GetEntry() end");
  let text = render(program, &shared)?;
  assert!(
    text.contains("local text, ok = primary:GetEntry()"),
    "{text}"
  );
  assert!(!text.contains("line") && !text.contains("offset"), "{text}");
  Ok(())
}

#[test]
fn a_partial_declaration_leaves_room_for_agreeing_return_paths() -> Result<()> {
  let program = r#"
    function nextRecord(r)
      if verbose then return r:GetEntry() end
      return primary:GetEntry()
    end
    function lookup()
      local a,b = nextRecord(primary)
      return a,b
    end
  "#;
  let api = format!(
    "{API}\n---@param input Reader\n---@return string content\nfunction nextRecord(input) end"
  );
  let text = render(program, &api)?;
  assert!(
    text.contains("local content, offset = nextRecord(primary)"),
    "{text}"
  );
  let mixed = render(&program.replace("return primary:", "return backup:"), &api)?;
  assert!(
    mixed.contains("local content, ") && !mixed.contains("offset"),
    "{mixed}"
  );
  Ok(())
}

#[test]
fn inferred_parameter_types_require_caller_agreement() -> Result<()> {
  let prefix = r#"
    local function fetch(obj)
      local x,y = obj:GetEntry()
      return x,y
    end
  "#;
  let text = render(&format!("{prefix}\nreturn fetch(primary)"), API)?;
  assert!(text.contains("local line, offset ="), "{text}");
  for other in ["backup", "unknown", "nil"] {
    let text = render(
      &format!("{prefix}\nfetch(primary)\nreturn fetch({other})"),
      API,
    )?;
    assert!(text.contains("local entry, entry_2 ="), "{text}");
  }
  Ok(())
}

#[test]
fn a_recursive_result_list_cannot_erase_unrelated_declarations() -> Result<()> {
  let text = render(
    r#"
    local function repeatEntry()
      return primary:GetEntry(), repeatEntry()
    end
    local a,b = primary:GetEntry()
    return a,b,repeatEntry
  "#,
    API,
  )?;
  assert!(text.contains("local line, offset ="), "{text}");
  Ok(())
}

#[test]
fn a_consumer_parameter_does_not_erase_distinct_names_from_the_producer() -> Result<()> {
  let text = render(
    r#"
    function publish(record, x)
      local a,b = record.title, record.author
      display(a)
      display(b)
      display(x)
      return a,b
    end
  "#,
    "function display(text) end",
  )?;
  for expected in ["display(title)", "display(author)", "display(text)"] {
    assert!(text.contains(expected), "missing {expected} in {text}");
  }
  Ok(())
}

#[test]
fn declared_names_precede_field_stores_but_must_keep_globals_visible() -> Result<()> {
  let text = render(
    r#"
    function scoped(flag, dst)
      if flag then
        local a,b = primary:GetEntry()
        dst.text, dst.pos = a,b
      else
        local a,b = backup:GetEntry()
        dst.text, dst.pos = a,b
      end
      return line, title
    end
  "#,
    API,
  )?;
  assert!(text.contains("local line_2, offset ="), "{text}");
  assert!(text.contains("local index, title_2 ="), "{text}");
  assert!(text.contains("return line, title"), "{text}");
  Ok(())
}

#[test]
fn debug_names_nonheuristic_modes_and_roundtrip_output_are_unchanged() -> Result<()> {
  let lua = Lua::new();
  let program = "local a,b = primary:GetEntry()\nreturn a,b";
  let mut chunk = Chunk::decode(&lua.load(program).into_function()?.dump(false))?;
  let header = API.parse::<Header>()?;
  for strip in [false, true] {
    if strip {
      chunk.strip_debug();
    }
    for optimization in [OptimizationLevel::Readable, OptimizationLevel::Roundtrip] {
      for naming in [
        NamingMode::Simple,
        NamingMode::DebugLike,
        NamingMode::Heuristic,
      ] {
        let mut options = SourceOptions {
          optimization,
          ..Default::default()
        };
        options.generate.naming_mode = naming;
        let input = Normalized::new(&chunk, 0, &options)?;
        let tree = input.lift();
        let mut before = Vec::new();
        let mut after = Vec::new();
        let mut again = Vec::new();
        tree.render(&mut before)?;
        tree.render_with_header(&mut after, &header)?;
        tree.render(&mut again)?;
        assert_eq!(before, again);
        if strip && optimization == OptimizationLevel::Readable && naming == NamingMode::Heuristic {
          assert!(String::from_utf8(after)?.contains("local line, offset = "));
        } else {
          assert_eq!(before, after);
        }
      }
    }
  }
  Ok(())
}
