//! Use library names only when the stripped function has a stable alias.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Retained()
    local swap = string.gsub
    local fmt = string.format
    return function(a,b)
      local s,n=swap(a,b,"")
      local t=fmt("%s%d",s,n)
      return t,s,n
    end
  end
  function Siblings()
    local swap = string.gsub
    local function make()
      return function(f) swap=f end
    end
    return function(a,b)
      local s,n=swap(a,b,"")
      return s,n
    end, make()
  end
  function Several()
    local lib = string
    return function()
      return function(s,a)
        local x,n=lib.gsub(s,a,"")
        return x,n
      end
    end
  end
  function Different(v)
    local fn = string.gsub
    local function use(s)
      local r,n=fn(s,"c","b")
      return r,n
    end
    if v then fn=v end
    return use
  end
  function Wrapped()
    local module = require
    return function()
      local a=assert(module("api.service"))
      return a,a
    end
  end
  function Chain(s)
    local lib = string
    local replace = lib.gsub
    local another = replace
    local a,b = another(s,"a","x")
    local c,d = replace(s,"c","y")
    return a,b,c,d,lib
  end
  function Mixed(s, lib2)
    local lib = string
    local function set(nextLib) lib = nextLib end
    local fn = lib.gsub
    set(lib2)
    local x,n = fn(s,"x","!")
    local y,t = lib.gsub(s,"y",".")
    return x,n,y,t
  end
  function LocalShadow(fake, x)
    local lib = fake
    local f=lib.gsub
    local y,n=f(x,"b","a")
    return y,n
  end
  function Calls(s)
    local f = string.gsub
    local a,b = assert((f(s,"x","y")),"none")
    local c,d = assert(f(s,"x","y"))
    local e,g = f(s,"x","y")
    return a,b,c,d,e,g
  end
  function Multiple(a)
    local fn = string.gsub
    local k,n = fn(a,"x","y")
    local p,q = fn(a,"z","!")
    return k,n,p,q
  end
  function Runtime(request)
    local pkg = require(request)
    return pkg,pkg
  end
"#,
  exercise: r#"
  local summary, word, count = Retained()("xxab","x")
  assert(summary == "ab2" and word == "ab" and count == 2)
  local g, change = Siblings()
  local x, n = g("axa","a")
  assert(x == "x" and n == 2)
  local function other(a, b) return b, a end
  change(other)
  x, n = g("abc","a")
  assert(x == "a" and n == "abc")
  x, n = Several()()("baa","a")
  assert(x == "b" and n == 2)
  x, n = Different(other)("abc")
  assert(x == "c" and n == "abc")
  local a,b,c,d,e,f = Calls("xx")
  assert(a == "yy" and b == "none" and c == a and d == 2 and e == a and f == 2)
  a,b,c,d = Multiple("zx")
  assert(a == "zy" and b == 1 and c == "!x" and d == 1)
  local first,n,second,m,lib = Chain("abc")
  assert(first == "xbc" and n == 1 and second == "aby" and m == 1 and lib == string)
  local fake = { gsub = other }
  first,n,second,m = Mixed("xy", fake)
  assert(first == "!y" and n == 1 and second == "y" and m == "xy")
  first,n = LocalShadow(fake, "xa")
  assert(first == "b" and n == "xa")
  require = function(name) return name, "extra" end
  a,b = Wrapped()()
  assert(a == "api.service" and b == a)
  a,b = Runtime("other")
  assert(a == "other" and b == a)
  return summary
"#,
  inspect: |source, stripped| {
    if !stripped {
      assert!(source.contains("local swap = string.gsub"), "{source}");
      return;
    }
    let body = |name| function(source, name);
    for name in ["Retained", "Several"] {
      let text = body(name);
      assert!(
        text.contains("result, replacements =") && text.contains("(text"),
        "{text}"
      );
    }
    for name in ["Multiple", "Chain"] {
      let text = body(name);
      assert!(
        text.contains("result_a, replacements_a =")
          && text.contains("result_b, replacements_b =")
          && text.contains("(text"),
        "{text}"
      );
    }
    for name in ["Siblings", "Different", "LocalShadow", "Mixed"] {
      let text = body(name);
      assert!(
        !text.contains("replacements") && !text.contains("pattern"),
        "{text}"
      );
    }
    let calls = body("Calls");
    assert!(
      calls.contains("result_b, replacements_b = assert("),
      "{calls}"
    );
    assert!(calls.contains("result_a, value4 = assert("), "{calls}");
    assert!(
      calls.contains("result_c, replacements_c = gsub("),
      "{calls}"
    );
    assert!(body("Several").contains("stringLib.gsub("), "{source}");
    assert!(
      body("Wrapped").contains("local service = assert("),
      "{source}"
    );
    assert!(
      body("Runtime").contains("local module = require(moduleName)"),
      "{source}"
    );
  },
};
