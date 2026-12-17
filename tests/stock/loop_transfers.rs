//! A jump can close an inner local, an outer local or both.
//! Exercise both the jump and the ordinary end of the iteration.

use super::readable::Case;

pub(super) const CASE: Case = Case {
  program: r#"
function Outer(save, probe, emit, active, skip)
  for i = 1, 3 do
    local x = probe(1, i)
    save(function() return x end)
    for j = 1, 2 do
      local y = probe(2, j)
      save(function() return y end)
      if probe(2, active) then
        if skip then goto step end
        emit(i)
      else
        emit(j)
        goto step
      end
    end
    emit(i)
    ::step::
  end
end

function Again(save, probe, emit, skip)
  local i = 0
  repeat
    i = i + 1
    do
      local x = probe(1, i)
      save(function() return x end)
      local j = 0
      while j < 2 do
        j = j + 1
        local y = probe(2, j)
        save(function() return y end)
        if probe(2, skip) then
          emit(j)
          goto step
        end
      end
      ::step::
    end
  until i == 3
  emit(9)
end
"#,
  exercise: r#"
local saved = {}
local function save(f) saved[#saved + 1] = f end
local function probe(_, value) return value end
local function check(values)
  assert(#saved == #values)
  for i, f in ipairs(saved) do assert(f() == values[i]) end
  saved = {}
end
Outer(save, probe, print, true, false)
check({1,1,2,2,1,2,3,1,2})
Outer(save, probe, print, false, false)
check({1,1,2,1,3,1})
Outer(save, probe, print, true, true)
check({1,1,2,1,3,1})
Again(save, probe, print, false)
check({1,1,2,2,1,2,3,1,2})
Again(save, probe, print, true)
check({1,1,2,1,3,1})
"#,
  inspect: |source, _| {
    assert!(
      source.contains("repeat") && source.contains("until "),
      "{source}"
    );
    assert!(!source.contains("Cell[1]"), "{source}");
  },
};
