use super::{
  fields, Arity, BlockError, Capture, Exit, InstructionGraph, NormalizedPrototype, Op, Operation,
  Values,
};
use crate::func::{Chunk, LuaVersion};
use crate::TestResult;
use deluac_vm::mlua::Lua;

fn compile(source: &[u8]) -> TestResult<Chunk> {
  let lua = Lua::new();
  let bytes = lua.load(source).into_function()?.dump(true);
  Ok(Chunk::decode(&bytes)?)
}

fn check_graph(function: &NormalizedPrototype<'_>) {
  let graph = InstructionGraph::for_code(&function.code);
  let boundaries = graph.block_boundaries();
  let mut first_uncovered_word = 0;
  for (pc, instruction) in graph.iter() {
    assert_eq!(pc, first_uncovered_word);
    assert!((pc + 1..=function.code.len()).contains(&instruction.end));
    assert!((pc + 1..instruction.end).all(|data| graph.at(data).is_none()));
    for (next, _) in instruction.flow.successors.into_iter().flatten() {
      assert!(graph.at(next).is_some(), "edge {pc} -> {next}");
      if next != instruction.end {
        assert!(boundaries.contains(&next), "branch into a block at {next}");
      }
    }
    first_uncovered_word = instruction.end;
  }
  assert_eq!(first_uncovered_word, function.code.len());
  assert!(graph.stays_in_prefix(function.code.len()));
  let boundaries: Vec<_> = boundaries.into_iter().collect();
  for bounds in boundaries.windows(2) {
    let block = graph
      .lift_block(bounds[0]..bounds[1])
      .collect::<Result<Vec<_>, _>>()
      .unwrap();
    assert_eq!(block.first().unwrap().pc, bounds[0]);
    assert_eq!(block.last().unwrap().end, bounds[1]);
    assert!(block[..block.len() - 1]
      .iter()
      .all(|i| i.exit == Exit::Next));
  }
  for child in &function.children {
    check_graph(child);
  }
}

#[test]
fn builds_instruction_graphs_for_the_runtime_and_roundtrip_fixtures() -> TestResult {
  check_graph(&NormalizedPrototype::from_chunk(&compile(
    include_bytes!("../source_runtime.lua"),
  )?)?);

  // The crate ships the runtime. A checkout also has the fixture suite.
  let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
  if !tests.join("corpus/fixtures").try_exists()? {
    return Ok(());
  }
  let mut checked = 0;
  for entry in std::fs::read_dir(tests.join("corpus/fixtures"))? {
    let entry = entry?;
    if entry.path().extension().is_some_and(|ext| ext == "lua") {
      let chunk = compile(&std::fs::read(entry.path())?)?;
      check_graph(&NormalizedPrototype::from_chunk(&chunk)?);
      checked += 1;
    }
  }
  assert!(checked > 0);
  Ok(())
}

#[test]
fn payload_words_belong_to_their_instruction() -> TestResult {
  let chunk = compile(b"local value = 1; return function() return value end")?;
  let main = NormalizedPrototype::from_chunk(&chunk)?;
  let graph = InstructionGraph::for_code(&main.code);
  let closure = chunk
    .main
    .code
    .iter()
    .position(|word| word & 63 == 36)
    .unwrap();
  let Operation::Closure { bindings, .. } = graph.lift(closure).unwrap().operation else {
    panic!("expected CLOSURE with an upvalue binding");
  };
  let bindings = bindings.iter().collect::<Result<Vec<_>, _>>().unwrap();
  let [Capture::Local(captured)] = bindings.as_slice() else {
    panic!("expected a single local binding");
  };
  assert!(graph.at(closure + 1).is_none());
  assert_eq!(graph.at(closure).unwrap().end, closure + 2);
  assert!(graph.captures_in(closure..closure + 1).contains(*captured));
  let (_, destination, ..) = fields(main.code[closure]);
  assert_eq!(
    graph.linear_writes(closure..closure + 2),
    Some(crate::registers::slot(destination))
  );
  assert_eq!(graph.linear_writes(closure..closure + 1), None);
  assert_eq!(graph.linear_writes(closure + 1..closure + 2), None);

  let mut chunk = compile(b"return {1, 2}")?;
  let list = chunk
    .main
    .code
    .iter()
    .position(|word| word & 63 == 34)
    .unwrap();
  chunk.main.code[list] &= !(511 << 14);
  // A large list block number can have the same low bits as CLOSURE.
  chunk.main.code.insert(list + 1, 36);
  let main = NormalizedPrototype::from_chunk(&chunk)?;
  let graph = InstructionGraph::for_code(&main.code);
  assert_eq!(graph.at(list).unwrap().end, list + 2);
  assert!(graph.at(list + 1).is_none());
  assert!(graph.lift(list + 1).is_err());
  let Operation::List(batch) = graph.lift(list).unwrap().operation else {
    panic!("expected SETLIST with a payload block number");
  };
  assert_eq!(batch.offset, 1750);
  assert!(!batch.reads_fixed_operand(batch.table));
  assert!(batch.reads_fixed_operand(batch.table + 1));
  assert!(batch.reads_fixed_operand(batch.table + 2));
  assert!(!batch.reads_fixed_operand(batch.table + 3));
  check_graph(&main);
  Ok(())
}

#[test]
fn rejects_a_missing_closure_prototype_during_source_fallback() -> TestResult {
  let mut chunk = compile(b"return function() end")?;
  let closure = chunk
    .main
    .code
    .iter_mut()
    .find(|word| **word & 63 == 36)
    .unwrap();
  *closure |= 1 << 14;
  let error = crate::source::reconstruct(&chunk, &mut Vec::new()).unwrap_err();
  assert!(matches!(
    error,
    crate::Error::Block {
      source: BlockError::InvalidClosure,
      ..
    }
  ));
  Ok(())
}

#[test]
fn records_conditional_writes_and_open_call_windows() -> TestResult {
  let chunk = compile(
    b"return function(value) return value or 1 end, function(read, emit) return emit(read()) end",
  )?;
  let main = NormalizedPrototype::from_chunk(&chunk)?;
  let choice = &main.children[0];
  let graph = InstructionGraph::for_code(&choice.code);
  let test = choice
    .code
    .iter()
    .position(|word| word.op == Op::TestSet)
    .unwrap();
  let (_, result, ..) = fields(choice.code[test]);
  let [Some((taken, writes)), Some((skipped, skipped_writes))] =
    graph.at(test).unwrap().flow.successors
  else {
    panic!("expected two TESTSET edges")
  };
  assert_eq!((taken, skipped), (test + 1, test + 2));
  assert!(writes.contains(result));
  assert!(!skipped_writes.contains(result));
  assert_eq!(graph.linear_writes(test..test + 1), None);
  assert_eq!(graph.possible_writes(test..test + 1), Some(writes));

  let calls = &main.children[1];
  let graph = InstructionGraph::for_code(&calls.code);
  let tail = calls
    .code
    .iter()
    .position(|word| word.op == Op::TailCall)
    .unwrap();
  assert_eq!(graph.open_result(tail - 1), Some(3));
  assert_eq!(graph.open_input(tail), Some(2));
  let call = graph.lift(tail - 1).unwrap();
  assert!(matches!(
    call.operation,
    Operation::Call {
      callee: 3,
      arguments: Values {
        count: Arity::Fixed(0),
        ..
      },
      results: Arity::Open
    }
  ));
  let lifted_tail = graph.lift(tail).unwrap();
  assert!(matches!(
    lifted_tail.operation,
    Operation::TailCall {
      callee: 2,
      arguments: Values {
        first: 3,
        count: Arity::Open
      }
    }
  ));
  assert_eq!(lifted_tail.exit, Exit::TailCall { resume: tail + 1 });
  assert!(!graph.stays_in_prefix(tail + 1));
  assert!(graph.stays_in_prefix(tail + 2));
  Ok(())
}

#[test]
fn close_accepts_an_empty_suffix_but_cannot_start_past_the_frame() -> TestResult {
  let chunk = compile(b"return")?;
  let mut main = NormalizedPrototype::from_chunk(&chunk)?;
  let stack = usize::from(main.signature.stack);
  for (op, base, valid) in [
    (Op::Close, stack, true),
    (Op::Close, stack + 1, false),
    (Op::Tbc, stack, false),
  ] {
    main.code.words[0] = super::Word::abc(op, base, 0, 0);
    let graph = InstructionGraph::for_code(&main.code);
    assert_eq!(
      graph
        .lift(0)
        .unwrap()
        .has_structured_operands(main.signature, main.constants.len()),
      valid
    );
  }
  Ok(())
}

#[cfg(feature = "lua54")]
#[test]
fn an_escaping_loop_capture_only_pins_the_owning_function() -> TestResult {
  use super::relocate::patch_jump;
  use super::Word;
  use crate::dialect::{CompilerProfile, SourceDialect};
  use crate::ir::{LayoutRecovery, Node};
  use crate::registers::Registers;
  use crate::source::OptimizationLevel::{Readable, Roundtrip};

  // Use the bundled compiler to supply the normalized loop and closure.
  // Insert the 5.4 shape `goto step; end; [local value = i] ::step::`
  // at the end of the arm. The label's CLOSE is at the next free slot.
  let chunk = compile(b"local f = {} for i=1,3 do if i<3 then local n=i f[i]=function() return n end end end return f")?;
  for extra_local in [false, true] {
    let mut main = NormalizedPrototype::from_chunk(&chunk)?;
    main.compiler = CompilerProfile::for_version(LuaVersion::Lua54);
    main.code.version = LuaVersion::Lua54;
    main.language = SourceDialect::for_version(LuaVersion::Lua54);
    let code = &mut main.code.words;
    let prep = code.iter().position(|w| w.op == Op::ForPrep).unwrap();
    let jump = code.iter().position(|w| w.op == Op::Close).unwrap();
    let base = fields(code[jump]).1;
    code.insert(jump, Word::abc(Op::Jmp, 0, 0, 0));
    let tail = jump + 2;
    if extra_local {
      code.insert(tail, Word::abc(Op::Move, base, base - 1, 0));
    }
    let label = tail + usize::from(extra_local);
    code.insert(
      label,
      Word::abc(Op::Close, base + usize::from(extra_local), 0, 0),
    );
    let step = label + 1;
    patch_jump(code, prep, step)?;
    patch_jump(code, prep + 2, tail)?;
    patch_jump(code, jump, label)?;
    patch_jump(code, step, prep + 1)?;

    let node = Node::lift(&main, Readable);
    // With no intervening local the ordinary lift can use a cell,
    // then a retry recovers its lexical scope. A jump that leaves
    // the capture open needs the original layout on the first pass.
    assert!(matches!(
      (extra_local, node.layout_recovery),
      (false, Some(LayoutRecovery::Retry)) | (true, Some(LayoutRecovery::Required))
    ));
    assert_eq!(node.optimization, Roundtrip);
    assert_eq!(node.cells, Registers::EMPTY);
    assert_eq!(node.children[0].optimization, Readable);
    assert!(node.children[0].layout_recovery.is_none());
    assert!(node.body.is_some());
  }
  Ok(())
}

#[test]
fn generic_iterator_writes_results_on_both_edges() -> TestResult {
  let chunk = compile(b"for key, value in Iterator() do Save(key, value) end")?;
  let main = NormalizedPrototype::from_chunk(&chunk)?;
  let graph = InstructionGraph::for_code(&main.code);
  let (pc, base) = graph
    .iter()
    .find_map(|(pc, instruction)| match instruction.operation {
      Operation::IteratorStep { base, results: 2 } => Some((pc, base)),
      _ => None,
    })
    .expect("expected the generic iterator latch");
  let graph_entry = graph.at(pc).unwrap();
  let Exit::Branch { taken, skipped } = graph_entry.exit else {
    panic!("expected both iterator successors");
  };
  use crate::registers::{range, slot};
  let results = range(base + 3, base + 5);
  assert_eq!(graph_entry.flow.reads, range(base, base + 3));
  assert_eq!(
    graph_entry.flow.successors,
    [
      Some((taken, results | slot(base + 2))),
      Some((skipped, results)),
    ]
  );
  Ok(())
}

#[test]
fn structured_and_fallback_sources_execute_the_same_block_operations() -> TestResult {
  use crate::ir::Node;
  use crate::source::OptimizationLevel;

  let sample = br#"
    local function values(seed, ...)
      return seed, ...
    end
    local function from_scope(seed)
      local result
      do
        local snapshot = seed
        result = function() return snapshot end
      end
      return result
    end
    local first, second = from_scope(4), from_scope(9)
    local list = {first(), values(20, 30)}
    local function counter(total)
      return function(delta)
        total = total + delta
        return total
      end
    end
    local add = counter(0)
    local sum, count = 0, 0
    for i = 1, 3 do sum = sum + i end
    for i, value in ipairs(list) do count = add(value + i) end
    local object = {factor = 2}
    function object:calculate(value)
      self.result = -(value * self.factor) + sum
      return self.result
    end
    BlockOperationResult = object:calculate(count)
    if second() == 9 and #list == 3 then
      return string.format("%d/%d/%d", list[1], list[2], list[3]) .. "/" .. BlockOperationResult
    end
    return "wrong"
  "#;
  let chunk = compile(sample)?;
  let main = NormalizedPrototype::from_chunk(&chunk)?;
  let mut root = Node::lift(&main, OptimizationLevel::Roundtrip);
  assert!(root.body.is_some());
  let encoding = crate::source::RenderOptions::new(&chunk.main, Default::default());
  let mut structured = Vec::new();
  crate::render::write_node(chunk.layout, &root, &mut structured, encoding, None)?;

  fn use_blocks(node: &mut Node<'_>) {
    node.body = None;
    node.children.iter_mut().for_each(use_blocks);
  }
  use_blocks(&mut root);
  let mut fallback = Vec::new();
  crate::render::write_node(chunk.layout, &root, &mut fallback, encoding, None)?;

  for source in [sample.as_slice(), &structured, &fallback] {
    let lua = Lua::new();
    let result: String = lua.load(source).eval()?;
    assert_eq!(
      result,
      "4/20/30/-114",
      "{}",
      String::from_utf8_lossy(source)
    );
  }
  Ok(())
}

#[cfg(feature = "lua53")]
#[test]
fn normalization_keeps_the_original_pc_space_and_capture_descriptors() -> TestResult {
  use crate::func::{Constant, Function, Layout, UpvalueBinding};
  // Lua 5.3: local n = ...; local function f() return print(n) end; return f
  let mut main = Function {
    version: LuaVersion::Lua53,
    source: vec![],
    first_line: 0,
    last_line: 0,
    signature: [1, 0, 1, 2],
    code: vec![
      45 | 2 << 23,
      44 | 1 << 6,
      38 | 1 << 6 | 2 << 23,
      38 | 1 << 23,
    ],
    constants: vec![],
    children: vec![],
    line_anchors: vec![],
    upvalue_kinds: vec![],
    lines: vec![1; 4],
    locals: vec![(b"n\0".to_vec(), 1, 4), (b"f\0".to_vec(), 2, 4)],
    upvalues: vec![b"_ENV\0".to_vec()],
    bindings: Some(vec![UpvalueBinding::Stack(0)]),
  };
  main.children.push(Function {
    version: LuaVersion::Lua53,
    source: vec![],
    first_line: 1,
    last_line: 1,
    signature: [2, 0, 0, 2],
    code: vec![
      6 | 256 << 14,
      5 | 1 << 6 | 1 << 23,
      37 | 2 << 23,
      38,
      38 | 1 << 23,
    ],
    constants: vec![Constant::String(b"print\0".to_vec())],
    children: vec![],
    line_anchors: vec![],
    upvalue_kinds: vec![],
    lines: vec![1; 5],
    locals: vec![],
    upvalues: vec![b"_ENV\0".to_vec(), b"n\0".to_vec()],
    bindings: Some(vec![UpvalueBinding::Outer(0), UpvalueBinding::Stack(0)]),
  });
  let layout = Layout {
    little_endian: true,
    int: 4,
    size_t: 8,
    instruction: 4,
    number: 8,
    integral: false,
    integer: Some(8),
  };
  let chunk = Chunk { main, layout };
  let bytes = chunk.encode(layout)?;
  let main = NormalizedPrototype::from_chunk(&chunk)?;
  assert_eq!(main.locals, [(b"n\0".as_slice(), 1, 6), (b"f\0", 4, 6)]);
  let graph = InstructionGraph::for_code(&main.code);
  let step = graph.lift(1).unwrap();
  assert_eq!(step.end, 4);
  let Operation::Closure { bindings, .. } = step.operation else {
    panic!("expected a closure");
  };
  assert_eq!(
    bindings.iter().collect::<Result<Vec<_>, _>>().unwrap(),
    [Capture::Up(0), Capture::Local(0)]
  );
  let child = &main.children[0];
  assert_eq!(child.environment, Some(0));
  assert!(std::ptr::eq(
    child.constants.as_ref(),
    chunk.main.children[0].constants.as_slice()
  ));
  assert!(matches!(
    InstructionGraph::for_code(&child.code)
      .lift(0)
      .unwrap()
      .operation,
    Operation::Load {
      value: super::RegisterValue::Global(0),
      ..
    }
  ));
  assert_eq!(chunk.encode(layout)?, bytes);
  Ok(())
}

#[test]
fn vararg_declaration_and_implicit_argument_slots_are_independent() -> TestResult {
  let mut chunk = compile(b"return ...")?;
  for (version, flag, reserved, initialized) in [
    (LuaVersion::Lua51, 2, 0, 0),
    (LuaVersion::Lua51, 3, 1, 0),
    (LuaVersion::Lua51, 7, 1, 1),
    (LuaVersion::Lua52, 1, 0, 0),
    (LuaVersion::Lua53, 1, 0, 0),
    (LuaVersion::Lua53, 2, 0, 0),
  ] {
    if !crate::supports(version) {
      continue;
    }
    let f = &mut chunk.main;
    f.version = version;
    f.code.clear();
    f.bindings = version.has_bindings().then(Vec::new);
    f.signature = [0, 1, flag, 2];
    let proto = NormalizedPrototype::from_function(f, 8)?;
    assert!(proto.signature.varargs.is_variadic());
    assert_eq!(proto.argument_slots(), 1 + reserved);
    assert_eq!(proto.incoming_registers(), 1 + initialized);
    assert_eq!(f.signature[2], flag);
  }
  Ok(())
}

#[test]
fn data_words_are_decoded_in_their_producers_context() -> TestResult {
  use super::{decode_words, Argument};
  let mut f = compile(b"return")?.main;
  f.code = vec![34, u32::MAX, 30];
  let words = decode_words(&f)?;
  assert_eq!(words[1].op, Op::Block);
  assert_eq!(words[1].extra(), Some(u32::MAX as usize));
  for (version, setlist, extra) in [(LuaVersion::Lua52, 36, 39), (LuaVersion::Lua53, 43, 46)] {
    if !crate::supports(version) {
      continue;
    }
    f.version = version;
    f.signature = [0, 0, 0, 2];
    f.bindings = Some(vec![]);
    let payload = extra | (262_145 << 6);
    f.code = vec![2, payload, setlist, payload];
    let main = NormalizedPrototype::from_function(&f, 8)?;
    assert_eq!(main.code[1].op.mnemonic(), "EXTRAARG");
    assert_eq!(main.code[3].op.mnemonic(), "EXTRAARG");
    let references: Vec<_> = main
      .code
      .arguments()
      .filter_map(|(pc, arg)| match arg {
        Argument::Constant(k) => Some((pc, k)),
        _ => None,
      })
      .collect();
    assert_eq!(references, [(0, 262_145)]);
    let graph = InstructionGraph::for_code(&main.code);
    assert_eq!(graph.iter().map(|(pc, _)| pc).collect::<Vec<_>>(), [0, 2]);
    for bad in [vec![2], vec![setlist, 1], vec![extra], vec![63]] {
      f.code = bad;
      assert!(decode_words(&f).is_err());
    }
  }
  Ok(())
}

#[test]
fn lua51_accepts_goto_and_environment_as_ordinary_names() -> TestResult {
  use crate::source::{render_source, OptimizationLevel};
  let original = compile(b"goto = 1; _ENV = 2; return goto, _ENV")?;
  let mut text = Vec::new();
  render_source(&original, &mut text, OptimizationLevel::Roundtrip)?;
  let result = compile(&text)?;
  assert!(
    original.main.same_prototype_code(&result.main),
    "{}",
    String::from_utf8_lossy(&text)
  );
  Ok(())
}

#[test]
fn mixed_prototype_versions_fail_before_lifting() -> TestResult {
  let mut chunk = compile(b"return function() return 42 end")?;
  chunk.main.children[0].version = LuaVersion::Lua53;
  assert!(chunk.encode(chunk.layout).is_err());
  assert!(NormalizedPrototype::from_chunk(&chunk).is_err());
  Ok(())
}
