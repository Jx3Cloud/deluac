//! Register and constructor layouts in the normalized instruction stream.
use crate::LuaVersion;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableLayout {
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
pub struct LoopLayout {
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

impl LuaVersion {
  pub const fn table_layout(self) -> TableLayout {
    match self {
      Self::Lua51 | Self::Lua52 | Self::Lua53 => TableLayout::Blocks,
      Self::Lua54 => TableLayout::Offsets,
      Self::Lua55 => TableLayout::Adaptive,
    }
  }

  pub const fn loop_layout(self) -> LoopLayout {
    match self {
      Self::Lua51 | Self::Lua52 | Self::Lua53 => LoopLayout {
        numeric_index: 3,
        generic_index: 3,
        generic_inputs: 3,
      },
      Self::Lua54 => LoopLayout {
        numeric_index: 3,
        generic_index: 4,
        generic_inputs: 4,
      },
      Self::Lua55 => LoopLayout {
        numeric_index: 2,
        generic_index: 3,
        generic_inputs: 4,
      },
    }
  }
}
