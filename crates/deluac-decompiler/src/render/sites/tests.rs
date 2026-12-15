use super::LayoutChoice;
use crate::func::Chunk;
use crate::ir::{invert_guard, Expr, Node, Stmt};
use crate::registers::slot;
use crate::render::{guard::terminal_break_arm, lifetime::while_assignment};
use crate::render::{write_node, RenderSelection};
use crate::source::{LiteralEncoding, OptimizationLevel};
use anyhow::Result;
use deluac_vm::mlua::Lua;

fn compile(body: &str) -> Result<Chunk> {
  let source = format!("return function(t, emit, k, p, ...) {body} end");
  let bytes = Lua::new().load(source).into_function()?.dump(true);
  let mut chunk = Chunk::decode(&bytes)?;
  let function = &mut chunk.main.children[0];
  function.locals.clear();
  function.lines.clear();
  function.upvalues.clear();
  Ok(chunk)
}

fn choices(body: &str) -> Result<Vec<LayoutChoice>> {
  let chunk = compile(body)?;
  let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
  let node = Node::lift(&main, OptimizationLevel::Roundtrip);
  node_choices(&chunk, &node)
}

fn node_choices(chunk: &Chunk, node: &Node) -> Result<Vec<LayoutChoice>> {
  let mut source = Vec::new();
  let sites = write_node(
    chunk.layout,
    node,
    &mut source,
    LiteralEncoding::new(&chunk.main, Default::default()),
    Some(RenderSelection {
      sites: &[],
      iteration_scopes: false,
    }),
  )?;
  Ok(sites.into_iter().map(|site| site.layout).collect())
}

fn independent_choices(first: &str, second: &str, layout: LayoutChoice) -> Result<()> {
  let count = |body: &str| -> Result<usize> {
    Ok(
      choices(body)?
        .into_iter()
        .filter(|site| *site == layout)
        .count(),
    )
  };
  let expected = count(first)? + count(second)?;
  for body in [
    format!("{first}; emit(t); {second}"),
    format!("{second}; emit(t); {first}"),
  ] {
    assert_eq!(count(&body)?, expected, "{body}");
  }
  Ok(())
}

#[test]
fn break_choices_are_local_to_their_own_loop() -> Result<()> {
  independent_choices(
    "while k>0 do k=k-1; if t.skip then k=k+1 elseif p and t.a then emit(k) else break end end",
    "while k>0 do k=k-1; if t.skip then k=k+1 else if not (p and t.a) then break end; emit(k) end end",
    LayoutChoice::TerminalBreakElse,
  )
}

#[test]
fn guard_choices_are_local_to_their_own_operands() -> Result<()> {
  independent_choices(
    "do local a = emit(); local b = a or p; emit(b) end",
    "if emit() or p then emit(t) end",
    LayoutChoice::GuardFallback(0, 0),
  )
}

// Exercise the layout planner on folded equivalents of the original IR.
// The usual simplification pass can already retain the declaration.
#[test]
fn guard_fallback_follows_the_owning_tests_edges() -> Result<()> {
  let chunk = compile("local r=emit(); if r or p then emit(t) end")?;
  let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
  let mut node = Node::lift(&main, OptimizationLevel::Roundtrip);
  let statements = node.children[0].body.as_mut().unwrap();
  let setup = statements.remove(0);
  let Stmt::Set(_, values) = &setup else {
    anyhow::bail!("expected an initializer");
  };
  let Stmt::If(test, ..) = &mut statements[0] else {
    anyhow::bail!("expected a guard");
  };
  let Expr::Binary("or", left, ..) = &mut test.expr else {
    anyhow::bail!("expected a disjunction");
  };
  **left = values[0].clone();
  statements[0].absorb_write(&setup);
  let choices = node_choices(&chunk, &node)?;
  assert!(
    choices.contains(&LayoutChoice::GuardFallback(0, 0)),
    "{choices:?}"
  );
  Ok(())
}

#[test]
fn only_the_call_assigned_to_the_loop_local_supports_reuse() -> Result<()> {
  let chunk =
    compile("local x=emit(k); if x==p then k=k+1 end; while k>0 do x=emit(k); emit(x); k=k-1 end")?;
  let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
  let mut node = Node::lift(&main.children[0], OptimizationLevel::Roundtrip);
  let Some([_, _, stmt]) = node.body.as_deref_mut() else {
    anyhow::bail!("expected an initializer, a guard, and a loop");
  };
  let Stmt::While(_, _, body, _) = stmt else {
    anyhow::bail!("expected a loop");
  };
  *body = vec![Stmt::locals(slot(5), std::mem::take(body))];
  let code = &node.f.code;
  assert!(while_assignment(stmt, 5, code).is_some());
  let Stmt::While(_, _, body, _) = stmt else {
    unreachable!()
  };
  let Stmt::Locals(_, inner, _) = &mut body[0] else {
    unreachable!()
  };
  let Stmt::Set(targets, _) = &mut inner[0] else {
    unreachable!()
  };
  // Regrouping a write invalidates its evidence. A matching pair of
  // opcodes elsewhere in the function must not make it eligible again.
  targets.regroup();
  assert!(while_assignment(stmt, 5, code).is_none());
  Ok(())
}

#[test]
fn a_guard_that_exits_over_a_break_arm_retains_its_layout() -> Result<()> {
  let chunk = compile("while p do if k then emit(t) else break end end")?;
  let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
  let mut node = Node::lift(&main.children[0], OptimizationLevel::Roundtrip);
  let Some([Stmt::While(_, _, body, _)]) = node.body.as_deref_mut() else {
    anyhow::bail!("expected one loop");
  };
  let Stmt::If(test, yes, exit) = body.remove(0) else {
    anyhow::bail!("expected a conditional break");
  };
  let test = test.map_expr(invert_guard);
  body.push(Stmt::If(test, exit, vec![]));
  body.extend(yes);
  assert!(terminal_break_arm(body).is_some());
  Ok(())
}
