//! A jump can close an inner local, an outer local or both.
//! Exercise both the jump and the ordinary end of the iteration.

use super::readable::{function, Case};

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

function RepeatAtEnd(save, probe, emit, skip, a, b, c)
  local i = 0
  while i < 3 do
    i = i + 1
    local x = probe(1, i)
    save(function() return x end)
    local j = 0
    repeat
      j = j + 1
      local y = probe(2, j)
      save(function() return y end)
      if probe(2, skip) then
        emit(j)
        goto step
      end
    until probe(3, j) == 2
    ::step::
  end
  emit(9)
  return a, b, c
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

function Dispatch(emit, enabled)
  for i = 1, 3 do
    if i == 1 then
      if enabled then emit(i) end
      goto step
    elseif i == 2 then
      emit(i + 10)
      goto step
    end
    emit(i + 20)
    ::step::
  end
end

function SkipToSave(save)
  local i = 0
  while i < 4 do
    i = i + 1
    if i == 1 then
      do
        local key = i
        save(function() return key, i end)
      end
      goto step
    elseif i == 2 then
      do
        local key = -i
        save(function() return key, i end)
      end
      goto step
    end
    local later = i + 10
    save(function() return later end)
    later = later + 1
    ::step::
  end
  return 8
end

function StopOrSkip(save, emit)
  local i = 0
  while i < 4 do
    i = i + 1
    local x = i
    save(function() return x end)
    if i == 1 then
      emit(i)
      goto step
    end
    if i == 3 then break end
    emit(i + 10)
    ::step::
  end
end

function StopInside(emit)
  for i = 1, 3 do
    for j = 1, 3 do
      if j == i then
        emit(i)
        break
      elseif j == 2 then
        emit(-i)
        break
      end
    end
  end
end

function InnerBreak(save, emit, early)
  local i = 0
  while i < 3 do
    i = i + 1
    emit(i)
    local j = 0
    while j < 3 do
      j = j + 1
      local value = j
      save(function() return value end)
      if early and j == i then
        emit(j + 10)
        break
      end
      if j == 2 then
        emit(i + 20)
        break
      end
      emit(j + 30)
    end
  end
end

function NextTest(save, emit, skip)
  local i = 0
  repeat
    i = i + 1
    do
      local j = 0
      while j < 3 do
        j = j + 1
        local value = j
        save(function() return value end)
        if skip and j == i then
          emit(j)
          goto step
        elseif j == 2 then
          emit(i)
          break
        end
        emit(-j)
      end
      emit(i)
      ::step::
    end
  until i == 3
  return 9
end

function LeaveBoth(save, emit, skip)
  local i = 0
  while i < 3 do
    i = i + 1
    local outer = i
    save(function() return outer end)
    local j = 0
    while j < 3 do
      j = j + 1
      local value = j
      save(function() return value end)
      if skip and j == i then
        emit(j)
        goto step
      elseif j == 2 then
        emit(i)
        break
      end
      emit(-j)
    end
    if not skip then return i end
    ::step::
  end
  return 9
end

function EarlyExit(save, emit, skip)
  for i = 1, 3 do
    local outer = i
    save(function() return outer end)
    for _, j in ipairs({1, 2, 3}) do
      local x = j
      save(function() return x, j end)
      x = x + 10
      if skip and j == i then
        emit(j)
        break
      elseif j == 2 then
        emit(i)
        goto step
      end
      emit(-j)
    end
    ::step::
  end
  return 9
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
RepeatAtEnd(save, probe, print, false)
check({1,1,2,2,1,2,3,1,2})
RepeatAtEnd(save, probe, print, true)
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
Dispatch(print, false)
Dispatch(print, true)
assert(SkipToSave(save) == 8)
check({1, -2, 14, 15})
StopOrSkip(save, print)
check({1, 2, 3})
StopInside(print)
InnerBreak(save, print, false)
check({1, 2, 1, 2, 1, 2})
InnerBreak(save, print, true)
check({1, 1, 2, 1, 2})
assert(NextTest(save, print, false) == 9)
check({1, 2, 1, 2, 1, 2})
assert(NextTest(save, print, true) == 9)
check({1, 1, 2, 1, 2})
assert(LeaveBoth(save, print, false) == 1)
check({1, 1, 2})
assert(LeaveBoth(save, print, true) == 9)
check({1, 1, 2, 1, 2, 3, 1, 2})
assert(EarlyExit(save, print, false) == 9)
check({1, 11, 12, 2, 11, 12, 3, 11, 12})
assert(EarlyExit(save, print, true) == 9)
check({1, 11, 2, 11, 12, 3, 11, 12})
"#,
  inspect: |source, _| {
    assert!(
      source.contains("repeat") && source.contains("until "),
      "{source}"
    );
    assert!(!source.contains("Cell[1]"), "{source}");
    let repeat = function(source, "RepeatAtEnd");
    assert!(
      repeat.contains("repeat") && repeat.contains("until "),
      "{repeat}"
    );
    let inner = function(source, "InnerBreak");
    assert_eq!(inner.matches("while ").count(), 2, "{inner}");
    for name in [
      "Dispatch",
      "InnerBreak",
      "StopInside",
      "EarlyExit",
      "SaveSteps",
      "SkipToSave",
    ] {
      let body = function(source, name);
      assert!(!body.contains("goto ") && !body.contains("::"), "{body}");
    }
  },
};
