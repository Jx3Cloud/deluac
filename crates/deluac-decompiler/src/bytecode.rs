//! Normalize each input dialect before lifting its register instructions.
#[cfg(any(feature = "lua54", feature = "lua55"))]
mod lower_modern;
#[cfg(any(feature = "lua52", feature = "lua53"))]
mod normalize;
mod prototype;
#[cfg(any(
  feature = "lua52",
  feature = "lua53",
  feature = "lua54",
  feature = "lua55"
))]
mod relocate;
#[cfg(any(feature = "lua54", feature = "lua55"))]
mod temporaries;
pub(crate) use deluac_core::bytecode::*;
pub(crate) use prototype::NormalizedPrototype;

#[cfg(all(test, feature = "lua51"))]
mod tests;
