//! Jumps out of a nested loop can target the next while test
//! or a label at the end of a repeat body.

use super::readable::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
function SkipNumber(skip, emit)
  local i = 0
  while i < 3 do
    i = i + 1
    emit(i)
    for j = 1, 3 do
      if skip and j == i then
        emit(j + 10)
        goto step
      elseif j == 2 then
        emit(i + 20)
        break
      end
      emit(j + 30)
    end
    emit(-i)
    ::step::
  end
end

function SkipPair(skip, emit)
  local i = 0
  while i < 3 do
    i = i + 1
    for _, j in ipairs({1, 2, 3}) do
      if skip and j == i then
        emit(j)
        goto step
      end
      if j == 2 then
        emit(i)
        break
      end
      emit(-j)
    end
    emit(-i)
    ::step::
  end
end

function Advance(skip, emit)
  local i = 0
  repeat
    i = i + 1
    do
      local j = 0
      while j < 3 do
        j = j + 1
        if skip and j == i then
          emit(j)
          goto step
        elseif j == 2 then
          emit(i)
          break
        end
        emit(-j)
      end
      if not skip then goto step end
      emit(9)
      ::step::
    end
  until i == 3
end

function SaveFollowing(save, skip, emit)
  local i = 0
  while i < 3 do
    i = i + 1
    emit(i)
    for j = 1, 3 do
      local item = j
      save(function() return item end)
      if skip and j == i then
        emit(j + 10)
        goto step
      elseif j == 2 then
        emit(i + 20)
        break
      end
      emit(j + 30)
    end
    local later = i * 2
    save(function() return later end)
    later = later + 1
    ::step::
  end
end

function SaveIndex(save, probe, skip, emit)
  for i = 1, 3 do
    local index = probe(0, i)
    save(function() return index, i end)
    index = index + 10
    for _, j in ipairs({1, 2, 3}) do
      local item = j
      save(function() return item end)
      if skip and j == i then
        emit(j + 10)
        break
      elseif j == 2 then
        emit(i + 20)
        goto step
      end
      emit(j + 30)
    end
    ::step::
  end
end

function FindFirst(skip, stop, emit, ...)
  local i = 0
  while i < 3 do
    i = i + 1
    emit(i)
    for j = 1, 3 do
      emit(j)
      if skip and j == i then
        emit(j + 10)
        goto step
      elseif j == 2 then
        emit(i + 20)
        break
      end
      emit(j + 30)
    end
    if stop then return i, ... end
    ::step::
  end
  return 9
end

function SaveLater(save, emit, skip)
  local i = 0
  repeat
    i = i + 1
    do
      emit(i)
      for j = 1, 3 do
        emit(j)
        if skip and j == i then
          emit(j + 10)
          goto step
        elseif j == 2 then
          emit(i + 20)
          break
        end
        emit(j + 30)
      end
      local later = i * 2
      save(function() return later end)
      later = later + 1
      ::step::
    end
  until i == 3
end

function SaveBefore(save, emit, skip)
  local i = 0
  repeat
    i = i + 1
    do
      local item = i
      save(function() return item end)
      for _, j in ipairs({1, 2, 3}) do
        emit(j)
        if skip and j == i then
          emit(j + 10)
          goto step
        elseif j == 2 then
          emit(i + 20)
          break
        end
        emit(j + 30)
      end
      if not skip then goto step end
      emit(9)
      ::step::
    end
  until i == 3
end

function Visit(emit, skip)
  for i = 1, 3 do
    emit(i)
    for _, j in ipairs({1, 2, 3}) do
      emit(j)
      if skip and j == i then
        emit(j + 10)
        break
      elseif j == 2 then
        emit(i + 20)
        goto step
      end
      emit(j + 30)
    end
    ::step::
  end
end

function VisitSaved(save, emit, skip)
  for i = 1, 3 do
    local item = i
    save(function() return item end)
    for _, j in ipairs({1, 2, 3}) do
      emit(j)
      if skip and j == i then
        emit(j + 10)
        break
      elseif j == 2 then
        emit(i + 20)
        goto step
      end
      emit(j + 30)
    end
    ::step::
  end
end

function VisitArms(save, test, emit)
  for i = 1, 4 do
    local x = i
    save(function() return x end)
    if i == 1 then
      if not test(i) then goto step end
      emit(i)
      goto step
    end
    if i == 2 then
      if not test(i) then goto step end
      emit(i)
      goto done
    end
    emit(-i)
    ::step::
  end
  ::done::
  return true
end

function LeaveWhile(save, test, emit)
  local i = 0
  while i < 4 do
    i = i + 1
    local x = i
    save(function() return x end)
    if i == 1 then
      emit(1)
      goto step
    end
    if i == 2 then
      if test(i) then emit(i) end
      goto done
    end
    emit(-i)
    ::step::
  end
  ::done::
  return true
end

function InnerSkip(save, test, emit)
  local i = 0
  while i < 4 do
    i = i + 1
    local x = i
    save(function() return x end)
    if i == 1 then
      emit(1)
      goto step
    end
    if i == 2 then
      for j = 1, 2 do
        if test(j) then goto step end
        emit(j)
      end
      goto step
    end
    emit(-i)
    ::step::
  end
end

function AdvanceSaved(save, test, emit)
  local i = 0
  repeat
    i = i + 1
    do
      local j = 0
      while j < 2 do
        j = j + 1
        local x = j
        save(function() return x, j end)
        x = x + 10
        if test(j) then
          emit(i)
          goto step
        elseif j == 2 then
          emit(j)
          goto step
        end
        emit(-i)
      end
      ::step::
    end
  until i == 2
end

function FinalBinding(save, skip)
  for i = 1, 3 do
    local x = i
    save(function() return x end)
    if i == 1 then
      local y = i
      save(function() return y end)
      y = y + 1
      goto step
    end
    if i == 2 and not skip then
      local y = i
      save(function() return y end)
      y = y + 2
      goto done
    end
    local y = i
    save(function() return y end)
    y = y + 3
    ::step::
  end
  ::done::
end

function FinalTest(save, emit, stop, skip)
  save(function() return stop end)
  local i = 0
  repeat
    i = i + 1
    do
      emit(i)
      if stop then
        emit(-i)
        if skip then goto step end
        goto done
      end
      emit(100 + i)
      ::step::
    end
  until i == 3
  ::done::
end

function TwoExits(save, skip)
  for _, i in ipairs({1, 2, 3}) do
    local x = i
    save(function() return x end)
    if i == 1 then
      local y = i + 3
      save(function() return y end)
      y = y + 1
      if skip then goto step end
      goto done
    end
    x = x + 3
    ::step::
  end
  ::done::
end
"#,
  exercise: r#"
local saved = {}
local function save(f) saved[#saved + 1] = f end
local function probe(_, value) return value end
local function check(values)
  assert(#saved == #values)
  for i, f in ipairs(saved) do
    local n, index = f()
    assert(n == values[i])
    if n > 10 then assert(index == n - 10) end
  end
  saved = {}
end
for _, skip in ipairs({false, true}) do
  local function test(i) return skip or i > 2 end
  FinalBinding(save, skip)
  check(skip and {1, 2, 2, 5, 3, 6} or {1, 2, 2, 4})
  for _, stop in ipairs({false, true}) do
    FinalTest(save, print, stop, skip)
    assert(#saved == 1 and saved[1]() == stop)
    saved = {}
  end
  TwoExits(save, skip)
  check(skip and {1, 5, 5, 6} or {1, 5})
  assert(VisitArms(save, test, print))
  check(skip and {1, 2} or {1, 2, 3, 4})
  assert(LeaveWhile(save, test, print))
  check({1, 2})
  InnerSkip(save, test, print)
  check({1, 2, 3, 4})
  AdvanceSaved(save, test, print)
  local last = skip and 1 or 2
  assert(#saved == last * 2)
  for index, f in ipairs(saved) do
    local x, j = f()
    assert(x == 11 + (index - 1) % last and j == last)
  end
  saved = {}
  SkipNumber(skip, print)
  SkipPair(skip, print)
  Advance(skip, print)
end
SaveFollowing(save, false, print)
check({1, 2, 3, 1, 2, 5, 1, 2, 7})
SaveFollowing(save, true, print)
check({1, 1, 2, 1, 2, 7})
SaveIndex(save, probe, false, print)
check({11, 1, 2, 12, 1, 2, 13, 1, 2})
SaveIndex(save, probe, true, print)
check({11, 1, 12, 1, 2, 13, 1, 2})
assert(FindFirst(false, true, print) == 1)
local n, extra = FindFirst(true, true, print, "ok")
assert(n == 3 and extra == "ok")
assert(FindFirst(true, false, print) == 9)
SaveLater(save, print, false)
check({3, 5, 7})
SaveLater(save, print, true)
check({7})
for _, skip in ipairs({false, true}) do
  SaveBefore(save, print, skip)
  check({1, 2, 3})
  Visit(print, skip)
  VisitSaved(save, print, skip)
  check({1, 2, 3})
end
"#,
  inspect: |source, _| {
    for name in ["SkipNumber", "SkipPair", "SaveFollowing", "FindFirst"] {
      let body = function(source, name);
      assert!(body.contains("while ") && body.contains("for "), "{body}");
      assert_eq!(body.matches("goto ").count(), 1, "{body}");
      assert_eq!(body.matches("::").count(), 2, "{body}");
    }
    let advance = function(source, "Advance");
    for part in ["repeat", "while ", "elseif ", "break", "until "] {
      assert!(advance.contains(part), "{advance}");
    }
    let final_binding = function(source, "FinalBinding");
    assert!(final_binding.contains("for "), "{final_binding}");
    let final_test = function(source, "FinalTest");
    assert!(final_test.contains("repeat"), "{final_test}");
    let pair = function(source, "TwoExits");
    assert!(
      pair.contains("for ") && pair.contains("function()"),
      "{pair}"
    );
    let visit = function(source, "VisitArms");
    assert!(visit.contains("for ") && visit.contains("break"), "{visit}");
    for name in ["LeaveWhile", "InnerSkip", "AdvanceSaved"] {
      let body = function(source, name);
      assert!(
        body.contains("while ") && body.contains("function()"),
        "{body}"
      );
    }
    for name in ["SaveBefore", "SaveLater", "AdvanceSaved"] {
      let body = function(source, name);
      assert!(body.contains("repeat") && body.contains("until "), "{body}");
    }
    for name in ["SaveIndex", "Visit", "VisitSaved"] {
      let body = function(source, name);
      assert_eq!(body.matches("for ").count(), 2, "{body}");
      assert!(!body.contains("goto ") && !body.contains("::"), "{body}");
    }
    assert!(!source.contains("Cell[1]"), "{source}");
  },
};
