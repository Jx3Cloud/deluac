use super::{expose_cell_updates, slot, LocalScopeEnd, Registers, Stmt};
use crate::ir::CloseKind;

fn close(pc: usize) -> Stmt {
  Stmt::Close {
    slots: slot(4),
    pc,
    base: 4,
    live_after: Registers::EMPTY,
    kind: CloseKind::Scope(slot(4)),
  }
}

#[test]
fn an_iteration_jump_executes_the_cell_update_after_leaving_inner_locals() {
  let mut label = Some(10);
  let mut body = vec![Stmt::Locals(
    slot(4),
    vec![close(9), close(10)],
    LocalScopeEnd::Inferred,
  )];
  expose_cell_updates(&mut body, &mut label, slot(4));
  assert_eq!(label, None);
  let [Stmt::Locals(_, prefix, LocalScopeEnd::Explicit), Stmt::Label(10), Stmt::Close { pc: 10, .. }] =
    &body[..]
  else {
    panic!("{body:?}")
  };
  assert!(matches!(&prefix[..], [Stmt::Locals(_, nested, _)]
    if matches!(&nested[..], [Stmt::Close { pc: 9, .. }])));
}

#[test]
fn a_native_close_or_an_earlier_close_leaves_the_label_terminal() {
  for (pc, cells) in [(9, slot(4)), (10, slot(5)), (10, Registers::EMPTY)] {
    let mut label = Some(10);
    let mut body = vec![close(pc)];
    expose_cell_updates(&mut body, &mut label, cells);
    assert_eq!(label, Some(10));
    assert!(matches!(&body[..], [Stmt::Close { .. }]));
  }
}
