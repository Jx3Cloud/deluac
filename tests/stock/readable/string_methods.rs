//! Method syntax carries string library roles only for known string receivers.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Literal(p, a, b)
    local x,y = ("abcdef"):find(p, a, true)
    local t = ("abc"):rep(b)
    return x,y,t
  end
  function Padding(n)
    local a = string.rep("    ", n)
    local b = ("\t"):rep(n)
    local rep = string.rep
    local c = rep("\n", n)
    return a,b,c
  end
  function Separators(n, sep, ...)
    local a = string.rep(" ", n, sep)
    local b = ("\t"):rep(...)
    local c = string.rep(" \n", n)
    local d = (""):rep(n)
    return a,b,c,d
  end
  function ViaText(v, from, to)
    local s = tostring(v)
    local lower = s:lower()
    local part = lower:sub(from, to)
    local r,n = part:gsub("x", "!")
    return r,n
  end
  function ViaAlias(v, what)
    local convert = string.upper
    local s = convert(v)
    local copy = s
    return function()
      return function()
        local a,b = copy:find(what)
        return a,b
      end
    end
  end
  function One()
    local x,y = (("abc"):find("a"))
    return x,y
  end
  function ViaAssert(v)
    local x,y = assert(tostring(v):find("z"))
    return x,y
  end
  function Mutate(v)
    local s = tostring(v)
    return function()
      local x,y=s:find("z")
      return x,y
    end, function(t) s=t end
  end
  function Count(v)
    local s,n = tostring(v):gsub("z","")
    local x,y = n:find("z")
    return x,y,s
  end
  function Object(t)
    local a,b = t:find("a")
    local c = t:sub(2)
    return a,b,c
  end
"#,
  exercise: r#"
  local a,b,c=Literal("bc",1,2)
  assert(a==2 and b==3 and c=="abcabc")
  a,b,c=Padding(2)
  assert(a=="        " and b=="\t\t" and c=="\n\n")
  local x,y,z,w=Separators(2,"",2)
  assert(x=="  " and y=="\t\t" and z==" \n \n" and w=="")
  a,b=ViaText("XYX", 2,3)
  assert(a=="y!" and b==1)
  a,b=ViaAlias("abcd","CD")()()
  assert(a==3 and b==4)
  a,b=One()
  assert(a==1 and b==nil)
  a,b=ViaAssert("xz")
  assert(a==2 and b==2)
  local read,change=Mutate("zz")
  a,b=read()
  assert(a==1 and b==1)
  local obj={find=function() return "x","y" end, sub=function() return true end}
  change(obj)
  a,b=read()
  assert(a=="x" and b=="y")
  assert(not pcall(Count, "zz"))
  a,b,c=Object(obj)
  assert(a=="x" and b=="y" and c)
  return a .. b
"#,
  inspect: |source, stripped| {
    if !stripped {
      assert!(source.contains("function Literal(p, a, b)"), "{source}");
      return;
    }
    let body = |name| function(source, name);
    for line in [
      "function Literal(pattern, init, count)",
      "local start, finish = (\"abcdef\"):find(pattern, init, true)",
      "local repeated = (\"abc\"):rep(count)",
      "local spaces = string.rep(",
      "local tabs = (",
      "local newlines = ",
      "function ViaText(arg1, start, finish)",
      "local lowercase = text:lower()",
      "local substring = lowercase:sub(start, finish)",
      "local result, replacements = substring:gsub(",
    ] {
      assert!(source.contains(line), "missing {line}\n{source}");
    }
    for name in ["ViaAlias", "ViaAssert"] {
      assert!(
        body(name).contains("local start, finish ="),
        "{}",
        body(name)
      );
    }
    for role in ["spaces", "tabs", "newlines"] {
      assert!(!body("Separators").contains(role), "{}", body("Separators"));
    }
    assert!(body("One").contains("local start ="));
    for name in ["One", "Mutate", "Count", "Object"] {
      let part = body(name);
      assert!(
        !part.contains("finish") && !part.contains("substring"),
        "{part}"
      );
    }
  },
};
