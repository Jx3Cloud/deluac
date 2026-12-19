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

function SaveSteps(save, stop, ...)
  local i = 0
  while i < 3 do
    i = i + 1
    local value = i
    save(function() return value end)
    if i == 1 then
      local item = i + 1
      save(function() return item end)
      item = item + 1
      goto step
    elseif i == 2 then
      local item = i + 2
      save(function() return item end)
      item = item + 1
      goto step
    end
    if stop then return 7, i, ... end
    ::step::
  end
  return 8
end

function SkipWork(skip, equal, use)
  for i = 1, 3 do
    if skip(i) then goto step end
    for j = 1, 3 do
      if equal(i, j) then
        use(i, j)
        goto step
      end
    end
    use(i)
    ::step::
  end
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
assert(SaveSteps(save, false) == 8)
check({1,3,2,5,3})
local result, index, extra = SaveSteps(save, true, "done")
assert(result == 7 and index == 3 and extra == "done")
check({1,3,2,5,3})
local trace = ""
SkipWork(function(i) return i == 2 end, function(i, j) return i == 1 and j == 2 end, function(i, j)
  trace = trace .. i .. (j or "-")
end)
assert(trace == "123-")
"#,
  inspect: |source, _| {
    assert!(
      source.contains("repeat") && source.contains("until "),
      "{source}"
    );
    assert!(!source.contains("Cell[1]"), "{source}");
  },
};
