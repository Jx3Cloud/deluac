//! A terminal goto can skip the declaration of a later captured value.
//! The earlier captures still need a fresh binding on each iteration.

use super::readable::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
function Filter(save, check)
  for i, v in ipairs({1, 2, 3}) do
    if check(v) then goto step end
    local n = v + 10
    save(function() return n end)
    ::step::
  end
end

function Collect(save, check)
  for i = 1, 3 do
    local v = i
    local m = v
    save(function() return m end)
    if check(1, v) or check(2, v) or check(3, v) then goto step end
    local x = v + 1
    local y = check(4, m)
    save(function() return x, y end)
    x = x + 10
    ::step::
  end
end

function Nested(save, check)
  for i, v in ipairs({1, 2, 3}) do
    local m = check(0, v)
    save(function() return m end)
    if check(1, v) then
      save(function() return m end)
      goto step
    end
    local x = v + 1
    do
      local y = check(2, m)
      save(function() return x, y end)
      x = x + 10
    end
    ::step::
  end
end

function Seek(skip, equal, use)
  for i = 1, 3 do
    if skip(i) then goto step end
    for j = 1, 3 do
      if equal(i, j) then
        use(i, j)
        goto step
      end
    end
    ::step::
  end
end

function SkipTwice(first, second, use)
  local i = 0
  while i < 4 do
    i = i + 1
    if first(i) then goto step end
    local j = i * 10
    if second(j) then goto step end
    use(j)
    ::step::
  end
end

function Classify(save, emit, map)
  for i = 1, 4 do
    local current = i
    save(function() return current end)
    if i == 1 then
      emit(i)
      goto step
    end
    if i == 2 then
      emit(i + 1)
      goto step
    end
    if i == 3 then
      emit(i + 2)
      goto step
    end
    emit(0)
    local later = map(i)
    save(function() return later end)
    ::step::
  end
end

function Choose(save, emit, map)
  for i = 1, 4 do
    local current = i
    save(function() return current end)
    if i == 1 then
      emit(i)
      goto step
    elseif i == 2 then
      emit(i + 1)
      goto step
    end
    emit(0)
    local later = map(i)
    save(function() return later end)
    ::step::
  end
end

function Order(save, emit, map)
  for i = 1, 4 do
    local current = i
    save(function() return current end)
    if i == 1 then
      emit(i)
      goto step
    elseif i == 2 then
      emit(i + 1)
      goto step
    end
    if map(i) then goto step end
    emit(9)
    local later = i + 10
    save(function() return later end)
    ::step::
  end
end

function Conditional(save, emit, enabled)
  for i = 1, 4 do
    if i == 1 then
      if enabled then emit(i) end
      goto step
    end
    if i == 2 then
      if enabled then emit(i + 10) end
      goto step
    end
    if i == 3 then
      if enabled then emit(i + 20) end
      goto step
    end
    local final = i + 100
    save(function() return final end)
    final = final + 1
    ::step::
  end
end
"#,
  exercise: r#"
local saved = {}
local function save(f) saved[#saved + 1] = f end
Filter(save, function(v) return v == 2 end)
assert(#saved == 2 and saved[1]() == 11 and saved[2]() == 13)
saved = {}
Collect(save, function(k, v)
  if k == 4 then return v * 10 end
  return v == 2 and k == 3
end)
for _, f in ipairs(saved) do print(f()) end
saved = {}
Nested(save, function(k, v)
  if k == 1 then return v == 2 end
  return v + k
end)
for _, f in ipairs(saved) do print(f()) end
local trace = ""
Seek(function(i) return i == 2 end, function(i, j) return i == j end, function(i, j)
  trace = trace .. i .. j
end)
assert(trace == "1133")
SkipTwice(function(i) return i == 1 end, function(j)
  assert(j ~= 10)
  return j == 30
end, function(j)
  trace = trace .. j
end)
assert(trace == "11332040")
saved = {}
local sequence = ""
local function emit(n) sequence = sequence .. n end
local function map(n) emit(n + 1) return n * 10 end
Classify(save, emit, map)
assert(sequence == "13505" and #saved == 5 and saved[5]() == 40)
for i = 1, 4 do assert(saved[i]() == i) end
saved, sequence = {}, ""
Choose(save, emit, map)
assert(sequence == "130405" and #saved == 6)
assert(saved[4]() == 30 and saved[5]() == 4 and saved[6]() == 40)
saved, sequence = {}, ""
Order(save, emit, function(i) emit(i) return i == 3 end)
assert(sequence == "13349" and #saved == 5 and saved[5]() == 14)
saved, sequence = {}, ""
Conditional(save, emit, false)
assert(sequence == "" and #saved == 1 and saved[1]() == 105)
Conditional(save, emit, true)
assert(sequence == "11223" and #saved == 2 and saved[2]() == 105)
"#,
  inspect: |source, stripped| {
    if !stripped {
      assert!(source.contains("if not check(v) then"), "{source}");
      assert!(source.contains("local n = v + 10"), "{source}");
      assert_eq!(source.matches("local x = v + 1").count(), 2, "{source}");
      assert!(source.contains("local y = check(4, m)"), "{source}");
    }
    for (name, count) in [
      ("Classify", 2),
      ("Choose", 1),
      ("Order", 2),
      ("Conditional", 2),
    ] {
      let body = function(source, name);
      assert_eq!(body.matches("elseif ").count(), count, "{body}");
    }
    assert!(source.contains("break"), "{source}");
    assert!(!source.contains("Cell[1]"), "{source}");
    assert!(
      !source.contains("goto ") && !source.contains("::"),
      "{source}"
    );
  },
};
