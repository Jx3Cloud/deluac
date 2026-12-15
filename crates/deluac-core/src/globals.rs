//! Static reads and writes of the loaded chunk's global environment.
//! Names are Lua byte strings, without the serialization terminator.
use crate::bytecode::Op;
use crate::{Argument, Chunk, Error, Function, Instruction, Opcode, Result};
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlobalAccessKind {
  Read,
  Write,
}

/// One access in the input bytecode, including accesses inside nested closures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalAccess<'a> {
  /// Zero-based child indices. The root has an empty path.
  pub prototype: Vec<usize>,
  pub pc: usize,
  pub kind: GlobalAccessKind,
  /// Absent for a computed or non-string key.
  pub name: Option<&'a [u8]>,
}

/// Distinct names and counts of accesses without a statically known string key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Globals<'a> {
  pub reads: BTreeSet<&'a [u8]>,
  pub writes: BTreeSet<&'a [u8]>,
  pub dynamic_reads: usize,
  pub dynamic_writes: usize,
}

impl Chunk {
  /// Summarize [Self::global_accesses] without retaining individual locations.
  pub fn globals(&self) -> Result<Globals<'_>> {
    use GlobalAccessKind::*;
    let mut result = Globals::default();
    self.scan_globals(|_, _, kind, name| match (kind, name) {
      (Read, Some(key)) => {
        result.reads.insert(key);
      }
      (Write, Some(key)) => {
        result.writes.insert(key);
      }
      (Read, None) => result.dynamic_reads += 1,
      (Write, None) => result.dynamic_writes += 1,
    })?;
    Ok(result)
  }

  /// Inspect every prototype, including unreachable instructions. Follow the
  /// loader's environment slot through actual closure bindings, not debug names.
  /// Resolve constant keys and copies of the environment within straight-line
  /// code. This assumes the conventional global `_G` still refers to that table.
  /// Calls, metatables and runtime changes to the environment are not evaluated.
  pub fn global_accesses(&self) -> Result<Vec<GlobalAccess<'_>>> {
    let mut accesses = Vec::new();
    self.scan_globals(|path, pc, kind, name| {
      accesses.push(GlobalAccess {
        prototype: path.to_vec(),
        pc,
        kind,
        name,
      });
    })?;
    Ok(accesses)
  }

  fn scan_globals<'a>(
    &'a self,
    mut visit: impl FnMut(&[usize], usize, GlobalAccessKind, Option<&'a [u8]>),
  ) -> Result<()> {
    self.visit_prototypes(|path, function, environment| {
      let code = function.instructions()?;
      let mut starts = vec![false; function.code.len()];
      for op in &code {
        for arg in op.arguments {
          if let Argument::Offset(offset) = arg {
            if let Some(target) = (op.pc + 1)
              .checked_add_signed(offset)
              .and_then(|pc| starts.get_mut(pc))
            {
              *target = true;
            }
          }
        }
        if op.effect() == Effect::Skip && op.pc + 2 < starts.len() {
          starts[op.pc + 2] = true;
        }
      }
      let mut state = State {
        function,
        environment,
        registers: HashMap::new(),
      };
      for op in code {
        if starts[op.pc] {
          state.registers.clear();
        }
        if let Some((kind, name)) = state.step(op)? {
          visit(path, op.pc, kind, name);
        }
      }
      Ok(())
    })
  }
}

// Only track facts needed for named table accesses. Large constant pools
// cause 5.2/5.3 to load the key into a register. In 5.4/5.5 the compiler
// can also move _ENV into a register before GETTABLE or SETTABLE.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Value {
  Environment,
  Constant(usize),
}

type Access<'a> = (GlobalAccessKind, Option<&'a [u8]>);

struct State<'a> {
  function: &'a Function,
  environment: Option<usize>,
  registers: HashMap<usize, Value>,
}

impl<'a> State<'a> {
  fn value(&self, arg: Argument) -> Option<Value> {
    match arg {
      Argument::Constant(i) => Some(Value::Constant(i)),
      Argument::Upvalue(i) if Some(i) == self.environment => Some(Value::Environment),
      Argument::Register(r) => self.registers.get(&r).copied(),
      _ => None,
    }
  }

  fn name(&self, key: Argument) -> Result<Option<&'a [u8]>> {
    let Some(Value::Constant(i)) = self.value(key) else {
      return Ok(None);
    };
    let constant = self
      .function
      .constants
      .get(i)
      .ok_or(Error::InvalidGlobalKey(i))?;
    Ok(
      constant
        .as_string()
        .and_then(|bytes| bytes.strip_suffix(&[0])),
    )
  }

  fn step(&mut self, op: Instruction<'_>) -> Result<Option<Access<'a>>> {
    use Effect::*;
    use GlobalAccessKind::{Read, Write};
    let [a, b, c, _] = op.arguments;
    let effect = op.effect();
    let access = match effect {
      GetGlobal | SetGlobal => {
        let name = self.name(b)?;
        if name.is_none() {
          return Err(Error::InvalidGlobalName { pc: op.pc });
        }
        Some((if effect == GetGlobal { Read } else { Write }, name))
      }
      GetTable | Method if self.value(b) == Some(Value::Environment) => Some((Read, self.name(c)?)),
      SetTable if self.value(a) == Some(Value::Environment) => Some((Write, self.name(b)?)),
      _ => None,
    };
    match (effect, a) {
      (SetGlobal | SetTable | Preserve, _) => {}
      (Boundary | Skip, _) => self.registers.clear(),
      (WriteRange, Argument::Register(first)) => self.registers.retain(|&r, _| r < first),
      (_, Argument::Register(dst)) => {
        let value = match effect {
          Copy => self.value(op.extra.unwrap_or(b)),
          GetGlobal | GetTable if matches!(access, Some((Read, Some(b"_G")))) => {
            Some(Value::Environment)
          }
          _ => None,
        };
        self.registers.remove(&dst);
        if effect == Method {
          self.registers.remove(&(dst + 1));
        }
        if let Some(value) = value {
          self.registers.insert(dst, value);
        }
      }
      _ => {}
    }
    Ok(access)
  }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Effect {
  GetGlobal,
  SetGlobal,
  GetTable,
  SetTable,
  Method,
  Copy,
  WriteOne,
  WriteRange,
  Preserve,
  Boundary,
  Skip,
}

impl Instruction<'_> {
  fn effect(self) -> Effect {
    use Effect::*;
    match self.opcode {
      Opcode::Classic(op) => match op {
        Op::GetGlobal => GetGlobal,
        Op::SetGlobal => SetGlobal,
        Op::GetTabUp | Op::GetTable => GetTable,
        Op::SetTabUp | Op::SetTable => SetTable,
        Op::Method => Method,
        Op::GetUpval | Op::Move | Op::LoadK | Op::LoadKx => Copy,
        Op::LoadNil | Op::LoadNilCount | Op::Call | Op::Vararg => WriteRange,
        Op::SetUpval | Op::SetList | Op::Close => Preserve,
        Op::LoadBool if self.arguments[2] != Argument::Immediate(0) => Skip,
        Op::Test | Op::TestSet | Op::Eq | Op::Lt | Op::Le | Op::TForLoop => Skip,
        Op::Jmp
        | Op::JmpClose
        | Op::Return
        | Op::TailCall
        | Op::ForPrep
        | Op::ForLoop
        | Op::TForJump
        | Op::TForCall => Boundary,
        _ => WriteOne,
      },
      #[cfg(any(feature = "lua54", feature = "lua55"))]
      Opcode::Modern(op) => {
        use crate::bytecode::modern::Opcode as M;
        match op {
          M::GetTabUp | M::GetTable | M::GetField | M::GetI => GetTable,
          M::SetTabUp | M::SetTable | M::SetField | M::SetI => SetTable,
          M::Method => Method,
          M::GetUpval | M::Move | M::LoadK | M::LoadKx => Copy,
          M::LoadNil | M::Call | M::Vararg => WriteRange,
          M::SetUpval | M::SetList | M::Close | M::Tbc | M::ErrNNil => Preserve,
          M::Test
          | M::TestSet
          | M::FalseSkip
          | M::Eq
          | M::Lt
          | M::Le
          | M::EqK
          | M::EqI
          | M::LtI
          | M::LeI
          | M::GtI
          | M::GeI => Skip,
          M::Jmp
          | M::Return
          | M::Return0
          | M::Return1
          | M::TailCall
          | M::ForPrep
          | M::ForLoop
          | M::TForPrep
          | M::TForCall
          | M::TForLoop => Boundary,
          _ => WriteOne,
        }
      }
    }
  }
}
