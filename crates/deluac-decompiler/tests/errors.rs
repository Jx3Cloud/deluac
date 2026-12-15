use deluac_decompiler::source::{OutputEncoding, StringEncoding};
use deluac_decompiler::Error;

#[test]
fn encoding_errors_distinguish_unknown_labels_from_unsupported_output() {
  assert!(matches!(
    "no-such-codec".parse::<StringEncoding>(),
    Err(Error::UnknownEncoding(label)) if label == "no-such-codec"
  ));
  assert!(matches!(
    "utf-16le".parse::<OutputEncoding>(),
    Err(Error::IncompatibleEncoding("UTF-16LE"))
  ));
}

#[cfg(feature = "lua51")]
#[test]
fn the_solver_preserves_compiler_errors_and_rejects_other_dialects() {
  use deluac_core::LuaVersion;
  use deluac_decompiler::{source::solve_roundtrip, SolveError};
  use deluac_vm::{mlua, Compiler};
  use std::error::Error as _;

  let compiler = Compiler::default();
  let original = compiler.compile(b"return 1", "input").unwrap();
  let error = solve_roundtrip(&original, |_| compiler.compile(b"return (", "candidate"))
    .err()
    .unwrap();
  assert!(matches!(
    error,
    SolveError::Compiler(deluac_vm::Error::Lua(mlua::Error::SyntaxError { .. }))
  ));
  assert!(error.source().unwrap().is::<deluac_vm::Error>());

  let result = solve_roundtrip(&original, |source| {
    let mut compiled = compiler.compile(source, "candidate")?;
    compiled.main.version = LuaVersion::Lua52;
    Ok::<_, deluac_vm::Error>(compiled)
  });
  assert!(matches!(
    result,
    Err(SolveError::Decompile(Error::VersionMismatch {
      expected: LuaVersion::Lua51,
      actual: LuaVersion::Lua52,
    }))
  ));
}

#[cfg(feature = "lua51")]
#[test]
fn reconstruction_distinguishes_bad_bytecode_from_a_failed_write() {
  use deluac_decompiler::{reconstruct, render_source, OptimizationLevel};
  use std::io::ErrorKind;

  let mut chunk = deluac_vm::Compiler::default()
    .compile(b"return 1", "input")
    .unwrap();
  assert!(matches!(
    reconstruct(&chunk, &mut &mut [][..]),
    Err(Error::Io(error)) if error.kind() == ErrorKind::WriteZero
  ));
  chunk.main.code[0] = 63;
  assert!(matches!(
    render_source(&chunk, &mut Vec::new(), OptimizationLevel::Roundtrip),
    Err(Error::Bytecode(deluac_core::Error::UnknownOpcode {
      pc: 0,
      opcode: 63,
      ..
    }))
  ));
}
