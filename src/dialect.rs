//! Decisions made after reading a chunk. A binary version narrows the set
//! of possible compilers. Only the instructions can establish which of
//! their alternative code sequences occurred in a particular function.
use crate::func::LuaVersion;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EntryNils {
  Implicit,
  Explicit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClosureTarget {
  Direct,
  FreshSlot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CloseMode {
  Instruction,
  Jump,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BreakMode {
  SeparateJump,
  DirectBranch,
}

/// A conditional goto and a conditional break need not use the same
/// lowering. Lua 5.4 folds only the break into the test's jump.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GotoMode {
  Unsupported,
  DirectBranch,
  SeparateJump,
  ReservedClose,
}

impl GotoMode {
  /// A goto that crosses no captured locals can be an ordinary jump.
  pub fn can_omit_close(self) -> bool {
    matches!(self, Self::DirectBranch | Self::SeparateJump)
  }
}

/// How the compiler chooses a constant operand when the RK window fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RkPolicy {
  /// Check available space before looking up a number, even a repeated one.
  CheckCapacity,
  /// Reuse a number with a low index even when the pool has grown.
  ReuseNumbers,
  /// Also accept LOADK for nil and booleans that no longer fit in RK.
  InternLiterals,
  /// Intern nil and booleans but keep their single-purpose load opcodes.
  KeepLiteralLoads,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct CompilerProfile {
  pub entry_nils: EntryNils,
  pub closure_target: ClosureTarget,
  pub closes: CloseMode,
  /// Lowering expands or reorders the closing jumps of repeat tests.
  pub normalized_repeat_close: bool,
  pub breaks: BreakMode,
  pub gotos: GotoMode,
  pub rk: RkPolicy,
  /// Ordered comparisons can use a constant-pool operand directly.
  pub ordered_rk: bool,
  pub may_jump_on_true_literal: bool,
  pub merges_signed_zero: bool,
  pub loops: LoopLayout,
  pub tables: TableLayout,
  pub final_local_count: bool,
  pub computed_upvalue_keys: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TableLayout {
  Blocks,
  Offsets,
  Adaptive,
}

impl TableLayout {
  pub fn uses_offsets(self) -> bool {
    self != Self::Blocks
  }

  // Lua 5.5 bases a constructor's batch size on the registers left
  // after allocating its table. Nested tables have independent limits.
  pub fn batch_size(self, table: usize) -> usize {
    if self == Self::Adaptive {
      match 255usize.saturating_sub(table + 1) {
        free @ 160.. => free / 5,
        80.. => 10,
        _ => 1,
      }
    } else {
      crate::bytecode::FIELDS_PER_SETLIST
    }
  }
}

/// The inputs to a generic loop and its first visible variable can
/// overlap. Lua 5.5 swaps the initial control and the closing variable.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LoopLayout {
  pub numeric_index: usize,
  pub generic_index: usize,
  pub generic_inputs: usize,
}

impl LoopLayout {
  pub fn iterator_control(self) -> usize {
    if self.generic_index < self.generic_inputs {
      3
    } else {
      2
    }
  }
}

impl CompilerProfile {
  pub const fn for_version(version: LuaVersion) -> Self {
    const LUA52: CompilerProfile = CompilerProfile {
      entry_nils: EntryNils::Explicit,
      closure_target: ClosureTarget::FreshSlot,
      closes: CloseMode::Jump,
      normalized_repeat_close: true,
      breaks: BreakMode::DirectBranch,
      gotos: GotoMode::DirectBranch,
      rk: RkPolicy::ReuseNumbers,
      ordered_rk: true,
      may_jump_on_true_literal: false,
      merges_signed_zero: false,
      loops: LoopLayout {
        numeric_index: 3,
        generic_index: 3,
        generic_inputs: 3,
      },
      tables: TableLayout::Blocks,
      final_local_count: false,
      computed_upvalue_keys: false,
    };
    match version {
      LuaVersion::Lua51 => Self {
        entry_nils: EntryNils::Implicit,
        closure_target: ClosureTarget::Direct,
        closes: CloseMode::Instruction,
        normalized_repeat_close: false,
        breaks: BreakMode::SeparateJump,
        gotos: GotoMode::Unsupported,
        rk: RkPolicy::CheckCapacity,
        ordered_rk: true,
        // The older 5.1 compiler can jump over the rest of a disjunction.
        may_jump_on_true_literal: true,
        merges_signed_zero: true,
        loops: LUA52.loops,
        tables: TableLayout::Blocks,
        final_local_count: false,
        computed_upvalue_keys: false,
      },
      LuaVersion::Lua52 => LUA52,
      LuaVersion::Lua53 => Self {
        // Starting with 5.3.3 nil and boolean literals can be interned
        // after the first 256 constants. Earlier forms remain valid.
        rk: RkPolicy::InternLiterals,
        ..LUA52
      },
      LuaVersion::Lua54 | LuaVersion::Lua55 => Self {
        closes: CloseMode::Instruction,
        normalized_repeat_close: matches!(version, LuaVersion::Lua55),
        rk: RkPolicy::KeepLiteralLoads,
        breaks: if matches!(version, LuaVersion::Lua55) {
          BreakMode::SeparateJump
        } else {
          BreakMode::DirectBranch
        },
        gotos: if matches!(version, LuaVersion::Lua55) {
          GotoMode::ReservedClose
        } else {
          GotoMode::SeparateJump
        },
        ordered_rk: false,
        tables: if matches!(version, LuaVersion::Lua54) {
          TableLayout::Offsets
        } else {
          TableLayout::Adaptive
        },
        final_local_count: true,
        computed_upvalue_keys: true,
        loops: match version {
          LuaVersion::Lua54 => LoopLayout {
            numeric_index: 3,
            generic_index: 4,
            generic_inputs: 4,
          },
          _ => LoopLayout {
            numeric_index: 2,
            generic_index: 3,
            generic_inputs: 4,
          },
        },
        ..LUA52
      },
    }
  }
}

/// How a loaded main function acquires its environment. Children inherit
/// it only through an actual capture of the enclosing environment slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Environment {
  Function,
  SoleUpvalue,
  FirstUpvalue,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SourceDialect {
  environment: Environment,
  pub goto_keyword: bool,
  pub implicit_arg: bool,
  pub integer_loops: bool,
  pub closing_variables: bool,
}

impl SourceDialect {
  pub const fn for_version(version: LuaVersion) -> Self {
    match version {
      LuaVersion::Lua51 => Self {
        environment: Environment::Function,
        goto_keyword: false,
        implicit_arg: true,
        integer_loops: false,
        closing_variables: false,
      },
      LuaVersion::Lua52 => Self {
        environment: Environment::SoleUpvalue,
        goto_keyword: true,
        implicit_arg: false,
        integer_loops: false,
        closing_variables: false,
      },
      LuaVersion::Lua53 | LuaVersion::Lua54 | LuaVersion::Lua55 => Self {
        environment: Environment::FirstUpvalue,
        goto_keyword: true,
        implicit_arg: false,
        integer_loops: true,
        closing_variables: matches!(version, LuaVersion::Lua54 | LuaVersion::Lua55),
      },
    }
  }

  pub fn uses_environment_upvalue(self) -> bool {
    self.environment != Environment::Function
  }

  pub fn main_environment(self, upvalues: u8) -> Option<usize> {
    match self.environment {
      Environment::SoleUpvalue if upvalues == 1 => Some(0),
      Environment::FirstUpvalue if upvalues > 0 => Some(0),
      _ => None,
    }
  }

  pub fn is_identifier(self, name: &str) -> bool {
    valid_identifier(name) && !(self.goto_keyword && name == "goto")
  }

  pub fn field_identifier(self, bytes: &[u8]) -> Option<&str> {
    let name = constant_text(bytes)?;
    self.is_identifier(name).then_some(name)
  }

  /// A bare name or local declaration must preserve the lexical environment.
  /// The literal key "_ENV" remains a valid field on a table.
  pub fn can_bind(self, name: &str) -> bool {
    self.is_identifier(name) && !(self.uses_environment_upvalue() && name == "_ENV")
  }

  pub fn global_identifier(self, bytes: &[u8]) -> Option<&str> {
    let name = constant_text(bytes)?;
    self.can_bind(name).then_some(name)
  }
}

/// Decoded string constants carry their terminating zero, including in 5.3.
pub(crate) fn constant_text(bytes: &[u8]) -> Option<&str> {
  std::str::from_utf8(bytes.strip_suffix(&[0])?).ok()
}

/// Export discovery records possible names, even when emitting a field
/// access would require brackets in the current dialect.
pub(crate) fn identifier_candidate(bytes: &[u8]) -> Option<&str> {
  let name = constant_text(bytes)?;
  valid_identifier(name).then_some(name)
}

/// Shared rewrites can introduce method syntax only with a name that is
/// valid in every supported dialect. Explicit SELF uses the actual dialect.
pub(crate) fn portable_identifier(bytes: &[u8]) -> Option<&str> {
  identifier_candidate(bytes).filter(|name| *name != "goto")
}

fn valid_identifier(name: &str) -> bool {
  !(name.is_empty()
    || name.as_bytes()[0].is_ascii_digit()
    || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    || [
      "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "if", "in",
      "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
    ]
    .contains(&name))
}

#[cfg(test)]
mod tests {
  use super::*;
  use LuaVersion::*;

  #[test]
  fn environment_initialization_is_distinct_from_keyword_syntax() {
    for (version, single, multiple) in [
      (Lua51, None, None),
      (Lua52, Some(0), None),
      (Lua53, Some(0), Some(0)),
    ] {
      let language = SourceDialect::for_version(version);
      assert_eq!(language.main_environment(0), None);
      assert_eq!(language.main_environment(1), single);
      assert_eq!(language.main_environment(2), multiple);
      assert_eq!(language.field_identifier(b"_ENV\0"), Some("_ENV"));
      assert_eq!(language.can_bind("_ENV"), version == Lua51);
      assert_eq!(
        language.global_identifier(b"goto\0").is_some(),
        version == Lua51
      );
      assert_eq!(
        language.field_identifier(b"goto\0").is_some(),
        version == Lua51
      );
      assert_eq!(language.field_identifier(b"local\0"), None);
      assert_eq!(language.field_identifier(b"key\0part\0"), None);
    }
    assert!(portable_identifier(b"goto\0").is_none());
    assert_eq!(portable_identifier(b"_ENV\0"), Some("_ENV"));
  }

  #[test]
  fn conditional_gotos_and_breaks_use_different_jump_forms() {
    for (version, gotos, breaks) in [
      (Lua51, GotoMode::Unsupported, BreakMode::SeparateJump),
      (Lua52, GotoMode::DirectBranch, BreakMode::DirectBranch),
      (Lua53, GotoMode::DirectBranch, BreakMode::DirectBranch),
      (Lua54, GotoMode::SeparateJump, BreakMode::DirectBranch),
      (Lua55, GotoMode::ReservedClose, BreakMode::SeparateJump),
    ] {
      let profile = CompilerProfile::for_version(version);
      assert_eq!(profile.gotos, gotos);
      assert_eq!(profile.breaks, breaks);
    }
  }

  #[test]
  fn allocation_and_operand_rules_vary_independently() {
    let a = CompilerProfile::for_version(Lua51);
    let b = CompilerProfile::for_version(Lua52);
    let c = CompilerProfile::for_version(Lua53);
    assert_eq!(a.entry_nils, EntryNils::Implicit);
    assert_eq!(a.closure_target, ClosureTarget::Direct);
    assert_eq!(a.rk, RkPolicy::CheckCapacity);
    assert!(a.may_jump_on_true_literal);
    assert!(a.merges_signed_zero);
    for profile in [b, c] {
      assert_eq!(profile.closure_target, ClosureTarget::FreshSlot);
      assert_eq!(profile.entry_nils, EntryNils::Explicit);
      assert_eq!(profile.closes, CloseMode::Jump);
      assert_eq!(profile.breaks, BreakMode::DirectBranch);
      assert!(!profile.merges_signed_zero);
    }
    assert_eq!(b.rk, RkPolicy::ReuseNumbers);
    assert_eq!(c.rk, RkPolicy::InternLiterals);
    assert!(!SourceDialect::for_version(Lua52).integer_loops);
    assert!(SourceDialect::for_version(Lua53).integer_loops);
  }
}
