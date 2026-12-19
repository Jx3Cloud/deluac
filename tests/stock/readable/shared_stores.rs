//! A shared assignment can represent releases in several branches.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Record(rows, record, opts)
    local ok = opts.initial
    for _, row in ipairs(rows) do
      if not row.ignore then
        if row.a and row.b then
          record(row)
          ok = true
        elseif row.c and row.d then
          record(row)
          ok = true
        elseif row.e and row.f then
          record(row)
          ok = true
        elseif row.other then
          opts.event = row
        end
      end
    end
    return ok, opts.last
  end
  function Pair(row, emit)
    local saved = row.obj
    if row.left then
      emit(row)
      saved = false
    elseif row.right then
      emit(row)
      saved = false
    end
    return row.last, saved
  end
  function Tall(row, emit, init)
    local saved = init()
    if row.left then
      emit(row)
      saved = false
    elseif row.right then
      emit(row)
      saved = false
    end
    return row.last, saved
  end
  function Literal(before, src)
    before()
    local x
    if nil then x = 1 else x = 2 end
    return src.last, x
  end
"#,
  exercise: r#"
  local calls = 0
  local function emit() calls = calls + 1 end
  local function init() return {} end
  local no = {other=true}
  local opts = {initial=false, last="end"}
  local ok, last = Record({
    {a=true, b=true, c=true, d=true},
    {ignore=true, c=true, d=true},
    {c=true, d=true}, {e=true, f=true}, no
  }, emit, opts)
  assert(ok and last == "end" and calls == 3 and opts.event == no)
  for _, f in ipairs({Pair, Tall}) do
    local row = {obj={}, last=42}
    local tag, saved = f(row, emit, init)
    assert(tag == 42 and type(saved) == "table")
    row.right = true
    tag, saved = f(row, emit, init)
    assert(saved == false)
    row.left = true
    tag, saved = f(row, emit, init)
    assert(saved == false)
  end
  local tag, saved = Literal(emit, {last=42})
  assert(tag == 42 and saved == 2 and calls == 8)
  return calls
"#,
  inspect,
};

fn inspect(source: &str, _: bool) {
  for (name, write) in [
    ("Record", " = true"),
    ("Pair", " = false"),
    ("Tall", " = false"),
  ] {
    let body = function(source, name);
    assert_eq!(body.matches(write).count(), 1, "{body}");
    assert!(!body.contains("goto "), "{body}");
  }
  let literal = function(source, "Literal");
  assert!(!literal.contains("if nil then"), "{literal}");
}
