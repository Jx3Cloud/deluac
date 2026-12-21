//! Render structured IR in lexical scopes. A prototype with unstructured
//! edges shares upvalue cells with its surrounding lexical functions.
mod assignment;
mod block;
mod conditional;
mod continuation;
mod declarations;
mod fallback;
mod guard;
mod layout;
mod lifetime;
mod loops;
mod names;
mod operand;
mod sites;
mod strings;
mod table;
mod terminal;
mod value;

use crate::bytecode::Op;
use crate::dialect::BreakMode;
use crate::func::{Constant, Layout};
use crate::ir::{global_name, logical_terms, Capture, Condition, Expr, Node, Stmt, UnaryOp};
use crate::pass::{Analyze, Plan};
use crate::registers::{range, slot, Registers};
use crate::source::{
  lua_literal, prototype, FunctionComments, NamingMode, OptimizationLevel, RenderOptions,
};
use crate::{Error, Result};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::io::Write;
use std::rc::Rc;

use sites::{LayoutChoice, RenderChoices};
pub(crate) use sites::{RenderSelection, RenderSite};
use value::{boolean_conversion, BooleanConversion};

struct Render<'a> {
  layout: Layout,
  options: RenderOptions<'a>,
  signatures: Option<names::SignatureNames>,
  out: String,
  last_indent: Option<usize>,
  helpers: bool,
  env: bool,
  setlist: bool,
  legacy_args: bool,
  choices: Option<RenderChoices<'a>>,
}

// Unlike an ordinary terminal label, a label before 'until' stays
// inside the block. Flattening the last group of declarations would
// make a jump from earlier in that block enter the locals' scope.
fn repeat_needs_block(body: &[Stmt]) -> bool {
  if matches!(
    body,
    [Stmt::Locals(_, _, crate::ir::LocalScopeEnd::Label(_))]
  ) {
    return true;
  }
  let Some((Stmt::Label(target), mut prefix)) = body.split_last() else {
    return false;
  };
  while let Some((Stmt::Locals(_, nested, _), before)) = prefix.split_last() {
    if Stmt::any_in(
      before,
      |stmt| matches!(stmt, Stmt::Goto { label, .. } if label == target),
    ) {
      return true;
    }
    prefix = nested;
  }
  false
}

// Suffix declarations can end at the same lexical close. When
// consecutive closes end different scopes, a nested block is needed
// even if the last declaration before it is not itself captured.
fn separate_close_boundary(
  n: &Node<'_>,
  body: &[Stmt],
  slots: Registers,
  nested_closes: Registers,
  shared: bool,
) -> bool {
  let Some(Stmt::Locals(inner_slots, nested, _)) = body.last() else {
    return false;
  };
  let captured = n.captured & slots != Registers::EMPTY;
  // A backward transfer can leave two unreachable lexical closes.
  // Lua 5.2 and 5.3 may patch both levels to the outer one. The
  // close on the transfer itself still identifies the inner slot.
  if let Some(Stmt::Goto { site, label, .. }) = nested.last() {
    let close = |pc: usize| match crate::bytecode::fields(*n.f.code.get(pc)?) {
      (Op::Close, base, ..) => Some(base),
      _ => None,
    };
    if captured
      && *label < site.pc
      && site.pc > 0
      && close(site.pc - 1).is_some_and(|r| inner_slots.contains(r))
    {
      if let (Some(first), Some(second)) = (close(site.pc + 1), close(site.pc + 2)) {
        return first > second && inner_slots.contains(first)
          || first == second && n.f.compiler.closes == crate::dialect::CloseMode::Jump;
      }
    }
  }
  let inner = !shared && *inner_slots & nested_closes != Registers::EMPTY;
  if captured && inner {
    return true;
  }
  // Lua 5.2 and 5.3 can patch two closing jumps to the same level.
  let patched = n.f.compiler.closes == crate::dialect::CloseMode::Jump
    && captured
    && slots & nested_closes != Registers::EMPTY;
  if !inner && !patched {
    return false;
  }
  // Use the final store's actual location. Another block can reuse
  // the same slots, so a function-wide set of levels is insufficient.
  let mut last = nested.last();
  while let Some(Stmt::Locals(_, inner, _)) = last {
    last = inner.last();
  }
  let Some(Stmt::Set(to, _)) = last else {
    return false;
  };
  let Some(range) = to.range() else {
    return false;
  };
  let Some([a, b]) = n.f.code.get(range.end..range.end + 2) else {
    return false;
  };
  let (Op::Close, first, ..) = crate::bytecode::fields(*a) else {
    return false;
  };
  let (Op::Close, second, ..) = crate::bytecode::fields(*b) else {
    return false;
  };
  patched && first == second && slots.contains(first)
    || inner
      && first > second
      && inner_slots.contains(first)
      && slots & !Registers::below(second) != Registers::EMPTY
}

struct Materialization<'a> {
  slot: usize,
  initializer: &'a Expr,
  result: Expr,
  local: bool,
}

struct RegisterFrame {
  locals: Registers,
  cells: Registers,
  register_count: usize,
}

#[derive(Clone)]
struct Scope {
  implicit_arg: bool,
  regs: Vec<String>,
  unread_names: Rc<[Option<String>]>,
  declarations: Option<Rc<names::DeclarationNames>>,
  cells: HashMap<usize, String>,
  up: Vec<Binding>,
  aliases: Option<Rc<names::Aliases>>,
  locals: Registers,
  planned_initializers: Vec<*const Stmt>,
  nested_closes: Registers,
  signed_zero_literal: bool,
}
#[derive(Clone)]
enum Binding {
  Value(String),
  Cell(String),
}
impl Binding {
  fn name(&self) -> &str {
    match self {
      Self::Value(name) | Self::Cell(name) => name,
    }
  }
  fn read(&self) -> String {
    match self {
      Self::Value(value) => value.clone(),
      Self::Cell(cell) => format!("{cell}[1]"),
    }
  }
}
impl Scope {
  fn name_unread_locals(&mut self, n: &Node, slots: Registers, reads: Registers) {
    let unread = slots & !(reads | n.cells);
    if unread == Registers::EMPTY {
      return;
    }
    for (slot, (name, unread_name)) in self
      .regs
      .iter_mut()
      .zip(self.unread_names.iter())
      .enumerate()
    {
      if let Some(unread_name) = unread_name.as_ref().filter(|_| unread.contains(slot)) {
        name.clone_from(unread_name);
      }
    }
  }

  // A single unread binding occupies only this arm. A discard
  // cannot shadow an enclosing _ in a later statement here.
  fn discarded_literal(&self, arm: &[Stmt], n: &Node) -> Option<&'static str> {
    let [Stmt::Locals(
      slots,
      body,
      crate::ir::LocalScopeEnd::Inferred | crate::ir::LocalScopeEnd::BeforeReuse,
    )] = arm
    else {
      return None;
    };
    let [Stmt::Set(to, values)] = body.as_slice() else {
      return None;
    };
    let [Expr::Reg(dst)] = to.as_slice() else {
      return None;
    };
    self.unread_names.get(*dst)?.as_ref()?;
    if *slots != slot(*dst) || n.cells.contains(*dst) || self.locals.contains(*dst) {
      return None;
    }
    match values.as_slice() {
      [Expr::Bool(true)] => Some("local _ = true"),
      [Expr::Bool(false)] => Some("local _ = false"),
      [Expr::Nil] => Some("local _ = nil"),
      _ => None,
    }
  }

  fn register_frame(&self) -> RegisterFrame {
    RegisterFrame {
      locals: self.locals,
      cells: self.cell_registers(),
      register_count: self.regs.len(),
    }
  }

  fn cell_registers(&self) -> Registers {
    self
      .cells
      .keys()
      .fold(Registers::EMPTY, |cells, &register| cells | slot(register))
  }

  fn initializes_here(&self, stmt: &Stmt) -> bool {
    self
      .planned_initializers
      .contains(&std::ptr::from_ref(stmt))
  }

  fn register(&self, r: usize) -> Result<Binding> {
    if let Some(cell) = self.cells.get(&r) {
      Ok(Binding::Cell(cell.clone()))
    } else {
      Ok(Binding::Value(
        self.regs.get(r).ok_or(Error::InvalidRegister(r))?.clone(),
      ))
    }
  }

  fn loop_names(&self, n: &Node) -> HashSet<String> {
    let mut taken = reserved_names(n);
    taken.extend(self.regs.iter().chain(self.cells.values()).cloned());
    taken.extend(self.up.iter().map(|u| u.name().to_owned()));
    taken
  }

  fn iterator_bindings(
    &self,
    n: &Node,
    stmt: &Stmt,
    naming: NamingMode,
  ) -> Result<(String, Scope)> {
    let Stmt::Each(r, count, iter, body, captures) = stmt else {
      unreachable!()
    };
    let slots = *r..r + count;
    let mut inner = self.clone();
    let bindings = range(slots.start, slots.end);
    inner.name_loop_bindings(bindings, captures.body_start);
    let mut names = inner
      .regs
      .get(slots.clone())
      .ok_or(Error::InvalidIterator(slots.clone()))?
      .to_vec();
    inner.locals |= bindings;
    if naming == NamingMode::Heuristic && n.f.locals.is_empty() {
      let mut taken = self.loop_names(n);
      let discard = !taken.contains("_");
      let used = names::iterator_uses(body);
      let roles = names::iterator_roles(n, self.aliases.as_deref(), iter, slots.len());
      for (i, (slot, name)) in slots.zip(&mut names).enumerate() {
        if n.environments.contains(&Capture::Local(slot)) {
          continue;
        }
        if discard && !used.contains(slot) && !self.cells.contains_key(&slot) {
          // Only the loop header discards this value. A nested local can
          // reuse the same register and still needs its own binding.
          *name = "_".into();
          inner.locals &= !crate::registers::slot(slot);
        } else if let Some(role) = self.loop_role(stmt, slot).or_else(|| roles.get(i).copied()) {
          *name = allocate(role.to_owned(), &mut taken);
          inner.regs[slot] = name.clone();
        }
      }
    }
    Ok((names.join(", "), inner))
  }
}

type BranchArm<'a> = (&'a Condition, &'a [Stmt]);

// A discarded value is safe to express as a local only if this
// doesn't add a write on a path that skipped its producer.
fn discarded_value<'a>(test: &'a Condition, node: &Node) -> Option<&'a Expr> {
  if !node.readable_syntax() || test.explicit_skip().is_some() || node.f.signature.stack >= 200 {
    return None;
  }
  if test.retains_frame() && test.can_use_arm_frame() {
    return None;
  }
  if !test.observed_result() && !test.retains_write() {
    return Some(test);
  }
  match &test.expr {
    // A comparison tests its operands directly. Capturing the Boolean
    // in a temporary overwrites an operand before the next lookup.
    Expr::Binary("==" | "~=" | "<" | "<=" | ">" | ">=", ..) => test.compared_value(),
    Expr::Binary("and" | "or", first, last, _) => (matches!(**last, Expr::Bool(false))
      && matches!(**first, Expr::Field(..) | Expr::Method(..) | Expr::Call(..)))
    .then_some(&test.expr),
    _ => Some(test),
  }
}

fn arm_expressions<'a>(arms: Vec<BranchArm<'a>>) -> impl Iterator<Item = (&'a Expr, &'a [Stmt])> {
  arms.into_iter().map(|(test, body)| (&test.expr, body))
}

fn branch_arms(stmt: &Stmt) -> (Vec<BranchArm<'_>>, &[Stmt]) {
  let mut arms = Vec::new();
  let mut tail = std::slice::from_ref(stmt);
  loop {
    match tail {
      [Stmt::If(test, branch, rest)] => {
        arms.push((test, branch.as_slice()));
        tail = rest;
      }
      [Stmt::ElseIf(chain, rest)] => {
        arms.extend(chain.iter().map(|(test, branch)| (test, branch.as_slice())));
        tail = rest;
      }
      _ => return (arms, tail),
    }
  }
}

fn arithmetic_opcode(op: &str) -> Option<Op> {
  crate::bytecode::Arithmetic::opcode(op)
}

fn comparison_opcode(op: &str) -> Option<(Op, bool)> {
  Some(match op {
    "==" | "~=" => (Op::Eq, false),
    "<" => (Op::Lt, false),
    ">" => (Op::Lt, true),
    "<=" => (Op::Le, false),
    ">=" => (Op::Le, true),
    _ => return None,
  })
}

fn register_or_constant(value: &Expr) -> Option<usize> {
  Some(value.as_rk()?.encoded())
}

fn first_call_slot(body: &[Stmt]) -> Option<usize> {
  for stmt in body {
    match stmt {
      Stmt::Call { base, .. } => return Some(*base),
      Stmt::Set(_, values) => {
        if let [Expr::Call(_, _, base) | Expr::Method(_, _, _, base)] = values.as_slice() {
          return Some(*base);
        }
      }
      Stmt::Return { site, values } => {
        return match values.as_slice() {
          [Expr::Spread(call) | Expr::SingleResult(call)]
            if matches!(call.as_ref(), Expr::Call(..) | Expr::Method(..)) =>
          {
            site.as_ref().map(|s| s.base)
          }
          _ => None,
        };
      }
      Stmt::Empty => {}
      _ => break,
    }
  }
  None
}

fn allocate(base: String, names: &mut HashSet<String>) -> String {
  choose_name(base, |name| names.insert(name.to_owned()))
}
fn choose_name(base: String, mut available: impl FnMut(&str) -> bool) -> String {
  if available(&base) {
    return base;
  }
  for n in 2.. {
    let s = format!("{base}_{n}");
    if available(&s) {
      return s;
    }
  }
  unreachable!()
}
fn id_for(parent: &str, i: usize) -> String {
  format!("{parent}.{i}")
}
impl<'selection> Render<'selection> {
  fn choose(&mut self, stmt: &Stmt, layout: LayoutChoice) -> Option<usize> {
    self.choices.as_mut()?.choose(stmt, layout)
  }

  fn layout_selector(
    &mut self,
  ) -> Option<impl FnMut(&Stmt, LayoutChoice) -> bool + use<'_, 'selection>> {
    self
      .choices
      .as_mut()
      .map(|choices| move |stmt: &Stmt, layout| choices.choose(stmt, layout).is_some())
  }

  fn scope(
    &self,
    node: &Node,
    up: Vec<Binding>,
    implicit_arg: bool,
    receiver: bool,
    parent: Option<(&names::Aliases, &[Capture])>,
  ) -> Scope {
    let style = &self.options.generate;
    let mut used = reserved_names(node);
    used.extend(up.iter().map(|u| u.name().to_owned()));
    let f = node.f;
    let names = names::DebugLocals::new(node);
    let mut inferred = node
      .body
      .as_deref()
      .filter(|_| style.naming_mode == NamingMode::Heuristic)
      .map(|body| {
        names::infer(
          node,
          body,
          &used,
          receiver,
          parent,
          self.signatures.as_ref(),
        )
      })
      .unwrap_or_default();
    let native_arg = node.native_arg_binding();
    // A numbered placeholder must not take a later result's spelling,
    // including a name used only inside a nested declaration.
    let mut planned = HashSet::new();
    if node.readable_syntax() && f.locals.is_empty() {
      planned.extend(
        inferred
          .defaults
          .values()
          .chain(inferred.locals.values())
          .map(String::as_str),
      );
    }
    let fallback = |base, used: &mut HashSet<String>| {
      choose_name(base, |name| {
        !planned.contains(name) && used.insert(name.to_owned())
      })
    };
    // Allocate the underscore as part of the name so it cannot hide a
    // global or an upvalue. Keep debug names and implicit receivers intact.
    let unread_parameters = match node.body.as_deref() {
      Some(body) if node.readable_syntax() && f.signature.parameters != 0 => {
        Registers::below(usize::from(f.signature.parameters))
          & !(node.cells | node.captured | names::AnalyzeLocalReads.analyze(body))
      }
      _ => Registers::EMPTY,
    };
    let mut generated_names = Registers::EMPTY;
    let regs: Vec<_> = (0..f.signature.stack as usize)
      .map(|r| {
        if node.environments.contains(&Capture::Local(r)) {
          return "_ENV".to_owned();
        }
        if native_arg && r == usize::from(f.signature.parameters) {
          return String::from("arg");
        }
        if let Some(base) = names
          .unique(r)
          .map(str::to_owned)
          .or_else(|| {
            let name = inferred.defaults.get(&r)?;
            if unread_parameters.contains(r) && name != "self" && !name.starts_with('_') {
              return Some(format!("_{name}"));
            }
            if node.readable_syntax() && r >= f.incoming_registers() && !name.starts_with('_') {
              generated_names |= slot(r);
            }
            Some(name.clone())
          })
          .filter(|name| f.language.can_bind(name))
        {
          return allocate(base, &mut used);
        }
        let parameter = r < usize::from(f.signature.parameters);
        let base = if style.naming_mode == NamingMode::DebugLike {
          let role = if parameter { "p" } else { "r" };
          if style.debug_like_include_function {
            format!("{role}{}_{r}", f.id)
          } else {
            format!("{role}{r}")
          }
        } else if parameter {
          let prefix = if unread_parameters.contains(r) {
            "_"
          } else {
            ""
          };
          format!("{prefix}arg{}", r + 1)
        } else {
          generated_names |= slot(r);
          format!("value{}", r + 1)
        };
        fallback(base, &mut used)
      })
      .collect();
    let cells = regs
      .iter()
      .enumerate()
      .filter(|(r, _)| node.cells.contains(*r))
      .map(|(r, name)| (r, fallback(format!("{name}Cell"), &mut used)))
      .collect();
    let unread_names = regs
      .iter()
      .enumerate()
      .map(|(r, name)| {
        generated_names
          .contains(r)
          .then(|| fallback(format!("_{name}"), &mut used))
      })
      .collect();
    // Only the inner level of consecutive closes needs a distinct
    // block. Other captured declarations may share the enclosing end.
    let nested_closes = f
      .code
      .windows(2)
      .filter(|pair| pair.iter().all(|word| word.op == Op::Close))
      .fold(Registers::EMPTY, |closed, pair| {
        closed | slot(crate::bytecode::fields(pair[0]).1)
      });
    Scope {
      implicit_arg,
      aliases: inferred.aliases.take(),
      declarations: names.declarations(node, used, inferred),
      regs,
      unread_names,
      cells,
      up,
      locals: Registers::below(
        usize::from(f.signature.parameters)
          + usize::from(f.signature.varargs.has_vararg_slot() || native_arg),
      ),
      planned_initializers: Vec::new(),
      nested_closes,
      // Lua 5.1 interns both signs of zero under one key. A
      // negative literal is safe when there is no positive zero in
      // the same constant table. Preserve both signs for chunks
      // produced by compilers that can store them separately.
      signed_zero_literal: !f.compiler.merges_signed_zero
        || !f.constants.contains(&Constant::Number(0)),
    }
  }
  fn indent(&self, level: usize) -> String {
    " ".repeat(self.options.generate.indent_width * level)
  }
  fn line(&mut self, indent: usize, s: &str) {
    self.last_indent = Some(indent);
    self.out.push_str(&self.indent(indent));
    self.out.push_str(s);
    self.out.push('\n')
  }
  fn global(&mut self, node: &Node, k: usize, scope: &Scope) -> Result<String> {
    if let Some(n) = global_name(node.f, k) {
      if !RESERVED.contains(&n) || n == "arg" && !scope.implicit_arg {
        return Ok(n.into());
      }
    }
    if node.f.language.uses_environment_upvalue() {
      return Ok(format!(
        "_ENV[{}]",
        lua_literal(
          node.f.constants.get(k).ok_or(Error::UnknownGlobal(k))?,
          self.layout,
          &self.options
        )
      ));
    }
    self.env = true;
    Ok(format!(
      "__lua_env(1)[{}]",
      lua_literal(
        node.f.constants.get(k).ok_or(Error::UnknownGlobal(k))?,
        self.layout,
        &self.options
      )
    ))
  }
  fn binding(&self, s: &Scope, c: &Capture) -> Result<Binding> {
    match c {
      Capture::Local(i) => s.register(*i),
      Capture::Up(i) => s.up.get(*i).cloned().ok_or(Error::InvalidCapture(*i)),
    }
  }
  fn function_comment(&self, n: &Node) -> String {
    let f = n.f;
    let style = &self.options.generate;
    let lines = style.use_definition_lines && (f.first_line != 0 || f.last_line != 0);
    let mut comment = match style.function_comments {
      FunctionComments::None => return String::new(),
      FunctionComments::Lines if !lines => return String::new(),
      FunctionComments::Lines => String::new(),
      FunctionComments::Full => format!(
        "proto#{} params={} locals={} upvalues={}",
        f.id,
        f.signature.parameters,
        f.locals.len(),
        f.signature.upvalues,
      ),
    };
    if lines {
      if !comment.is_empty() {
        comment.push(' ');
      }
      comment.push_str(&format!("lines={}-{}", f.first_line, f.last_line));
    }
    format!(" --[[{comment}]]")
  }

  fn block_closure(&mut self, child: &Node, child_id: &str, up: &[Binding]) -> String {
    self.env = true;
    let cells = up
      .iter()
      .enumerate()
      .map(|(i, u)| {
        if let Binding::Cell(cell) = u {
          return format!("[{i}] = {{{cell}, 1}}");
        }
        let u = u.name();
        // A setter would itself be an illegal assignment for a
        // read-only capture (including Lua 5.5 loop variables).
        if child.f.upvalue_kinds.get(i).is_some_and(|&kind| kind != 0) {
          return format!("[{i}] = {{{{ {u} }}, 1}}");
        }
        let get = format!("function() return {u} end");
        let set = format!("function(__captured) {u} = __captured end");
        format!("[{i}] = H.reference({get}, {set})")
      })
      .collect::<Vec<_>>()
      .join(", ");
    format!("H.closure(\"{child_id}\", {{{cells}}}, __lua_env(1))")
  }

  fn closure(
    &mut self,
    child: &Node,
    s: &Scope,
    child_id: &str,
    bindings: &[Capture],
    indent: usize,
    name: Option<(&str, bool)>,
  ) -> Result<String> {
    let up = bindings
      .iter()
      .map(|c| self.binding(s, c))
      .collect::<Result<Vec<_>>>()?;
    if child.body.is_none() {
      return Ok(self.block_closure(child, child_id, &up));
    }
    // Capture the current cell by value. A later CLOSE rebinds the
    // parent's cell while sibling closures keep sharing its old contents.
    let mut frozen = Vec::new();
    for capture in bindings {
      if let Capture::Local(r) = capture {
        if let Some(cell) = s.cells.get(r) {
          if !frozen.contains(&cell.as_str()) {
            frozen.push(cell.as_str());
          }
        }
      }
    }
    let receiver = name.is_some_and(|(name, _)| name.contains('.'))
      && (child.parameter_names.fields.first() == Some(&Some("__index"))
        || s
          .declarations
          .as_ref()
          .is_some_and(|names| names.receivers.contains(&child.f.id)));
    let scope = self.scope(
      child,
      up,
      s.implicit_arg || compatibility_arg(child),
      receiver,
      s.aliases.as_deref().map(|aliases| (aliases, bindings)),
    );
    let buffer = std::mem::take(&mut self.out);
    let outer_indent = self.last_indent.take();
    if !frozen.is_empty() {
      writeln!(self.out, "(function({})", frozen.join(", "))?;
      write!(self.out, "{}return ", self.indent(indent + 1))?;
    }
    let inner = indent + usize::from(!frozen.is_empty());
    let parameters = parameter_names(child, &scope);
    let (name, local) = name.map_or((None, false), |(name, local)| (Some(name), local));
    // Only a dotted declaration can take a receiver. Use the resolved
    // binding, so an upvalue or a global named self cannot be shadowed.
    let (declaration, arguments) =
      match (name.and_then(|n| n.rsplit_once('.')), parameters.as_slice()) {
        (Some((owner, method)), [first, rest @ ..])
          if child.readable_syntax()
            && first == "self"
            && (receiver || !child.f.locals.is_empty()) =>
        {
          (format!(" {owner}:{method}"), rest)
        }
        (_, args) => (name.map(|n| format!(" {n}")).unwrap_or_default(), args),
      };
    let header = self
      .layout_at(child, inner, if local { "local ".len() } else { 0 })
      .call(&format!("function{declaration}"), arguments);
    write!(self.out, "{header}{}", self.function_comment(child))?;
    let header_end = self.out.len();
    self.out.push('\n');
    self.body(child, &scope, child_id, inner + 1)?;
    // debug.getinfo can observe a call on its function's definition line.
    // The prototype keeps its line range even in stripped chunks.
    let body = self.out[header_end..].trim();
    if self.options.generate.use_definition_lines
      && !header.contains('\n')
      && child.f.first_line != 0
      && child.f.first_line == child.f.last_line
      && !body.contains(['\n', '\r'])
    {
      let body = body.to_owned();
      self.out.truncate(header_end);
      if !body.is_empty() {
        write!(self.out, " {body}")?;
      }
      self.out.push_str(" end");
    } else {
      write!(self.out, "{}end", self.indent(inner))?;
    }
    if !frozen.is_empty() {
      write!(
        self.out,
        "\n{}end)({})",
        self.indent(indent),
        frozen.join(", ")
      )?;
    }
    self.last_indent = outer_indent;
    Ok(std::mem::replace(&mut self.out, buffer))
  }
  fn expr(&mut self, e: &Expr, n: &Node, s: &Scope, id: &str, level: usize) -> Result<String> {
    self.expr_at(e, n, s, id, level, 0)
  }
  fn expr_at(
    &mut self,
    e: &Expr,
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
    offset: usize,
  ) -> Result<String> {
    // Spell out a conversion only at a value boundary. Lua 5.1.2 can
    // return nil from '(x and true or false) and y' when x is nil.
    // Tests and operands use operand_at directly to retain their precedence.
    if let Some(BooleanConversion::Inline(test)) = boolean_conversion(e, n) {
      let test = self.operand_at(test, n, s, id, (level, offset), (AND_PRECEDENCE, true))?;
      return Ok(
        self
          .layout_at(n, level, offset)
          .infix(&test, "and", "true or false"),
      );
    }
    self.operand_at(e, n, s, id, (level, offset), (0, false))
  }

  fn operand_at(
    &mut self,
    e: &Expr,
    n: &Node,
    s: &Scope,
    id: &str,
    (level, offset): (usize, usize),
    (prec, group): (u8, bool),
  ) -> Result<String> {
    use Expr::*;
    // A folded string has literal precedence even though the original
    // expression was a binary operator.
    if n.optimization == OptimizationLevel::Readable && matches!(e, Binary("..", ..)) {
      if let Some(text) = self.joined_string(e, n, level, offset) {
        return Ok(text);
      }
    }
    let step = self.options.generate.indent_width;
    let mut sub = |v: &Expr, position| self.expr_at(v, n, s, id, level, position);
    let text = match e {
      Reg(r) | RetainedLocal(r) => s.register(*r)?.read(),
      RetainedInitializer(value) => sub(value, offset)?,
      Up(i) | TableUpvalue(i) => s.up.get(*i).ok_or(Error::InvalidUpvalue(*i))?.read(),
      K(k) => {
        let value = n.f.constants.get(*k).ok_or(Error::InvalidConstant(*k))?;
        if s.signed_zero_literal && value::is_negative_zero(self.layout, value) {
          "(-0.0)".into()
        } else {
          lua_literal(value, self.layout, &self.options)
        }
      }
      Global(k) => self.global(n, *k, s)?,
      Bool(v) => v.to_string(),
      Nil | PaddedNil => "nil".into(),
      Varargs => "...".into(),
      LegacyArgs => {
        self.legacy_args = true;
        "{ n = __lua_select('#', ...), ... }".into()
      }
      Spread(v) => sub(v, offset)?,
      SingleResult(v) => format!("({})", sub(v, offset + 1)?),
      Unary(op, v) => {
        let width = match op {
          UnaryOp::Not | UnaryOp::MaterializedNot => "not ".len(),
          _ => 1,
        };
        let rhs = self.operand_at(
          v,
          n,
          s,
          id,
          (level, offset + width),
          (UNARY_PRECEDENCE, false),
        )?;
        match op {
          UnaryOp::Minus if rhs.starts_with('-') => format!("- {rhs}"),
          UnaryOp::Minus => format!("-{rhs}"),
          UnaryOp::BitNot => format!("~{rhs}"),
          UnaryOp::Not | UnaryOp::MaterializedNot => format!("not {rhs}"),
          UnaryOp::Length => format!("#{rhs}"),
        }
      }
      Binary(op, l, r, _) => {
        // For literal equality Lua 5.4+ puts the source's right
        // operand in a register and the left one in EQK or EQI.
        let literal = |v: &Expr| matches!(v, K(_) | Bool(_) | Nil);
        let (l, r) =
          if matches!(*op, "==" | "~=") && !n.f.compiler.dual_rk && literal(l) && literal(r) {
            (r, l)
          } else {
            (l, r)
          };
        let prec = precedence(e);
        let (lhs, rhs) = binary_operands(op, prec);
        let left = self.operand_at(l, n, s, id, (level, offset), lhs)?;
        let right = self.operand_at(r, n, s, id, (level, step + op.len() + 1), rhs)?;
        self.layout_at(n, level, offset).infix(&left, op, &right)
      }
      Field(t, k) => {
        let table = if matches!(t.as_ref(), Up(_)) && group_upvalue(n, k) {
          format!("({})", sub(t, offset + 1)?)
        } else {
          prefix(t, sub(t, offset)?)
        };
        if let Some(name) = self.field_name(n, k, level) {
          format!("{table}.{name}")
        } else {
          format!("{table}[{}]", self.expr_at(k, n, s, id, level, step)?)
        }
      }
      Call(f, args, _) => {
        let func = prefix(f, sub(f, offset)?);
        let args = self.values_at(args, n, s, id, (level, step), false)?;
        self.layout_at(n, level, offset).call(&func, &args)
      }
      Method(obj, name, args, _) => {
        let obj = prefix(obj, sub(obj, offset)?);
        let args = self.values_at(args, n, s, id, (level, step), false)?;
        self
          .layout_at(n, level, offset)
          .call(&format!("{obj}:{name}"), &args)
      }
      Table { fields, .. } => self.table(fields, n, s, id, level, offset)?,
      Closure {
        prototype: i,
        captures: up,
        ..
      } => self.closure(&n.children[*i], s, &id_for(id, *i), up, level, None)?,
    };
    if prec == 0 {
      Ok(text)
    } else {
      Ok(operand(e, text, prec, group))
    }
  }
  fn returns(
    &mut self,
    values: &[Expr],
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<String> {
    let offset = "return ".len();
    let parts = self.values_at(values, n, s, id, (level, offset), false)?;
    Ok(self.layout_at(n, level, offset).list("return", &parts))
  }

  fn assignment(
    &mut self,
    prefix: &str,
    values: &[Expr],
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<String> {
    let offset = prefix.chars().count() + 1;
    let parts = self.values_at(values, n, s, id, (level, offset), true)?;
    Ok(self.layout_at(n, level, offset).list(prefix, &parts))
  }

  fn values(
    &mut self,
    v: &[Expr],
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
    multiple: bool,
  ) -> Result<Vec<String>> {
    self.values_at(v, n, s, id, (level, 0), multiple)
  }

  fn values_at(
    &mut self,
    v: &[Expr],
    n: &Node,
    s: &Scope,
    id: &str,
    (level, offset): (usize, usize),
    multiple: bool,
  ) -> Result<Vec<String>> {
    v.iter()
      .enumerate()
      .map(|(i, e)| {
        let start = if v.len() == 1 {
          offset
        } else {
          self.options.generate.indent_width
        };
        let text = self.expr_at(e, n, s, id, level, start)?;
        Ok(
          if i + 1 == v.len()
            && !multiple
            && matches!(e, Expr::Call(..) | Expr::Method(..) | Expr::Varargs)
          {
            format!("({text})")
          } else {
            text
          },
        )
      })
      .collect()
  }
  fn declare_locals(&mut self, s: &Scope, slots: Registers, level: usize) {
    if slots == Registers::EMPTY {
      return;
    }
    let vars = s
      .regs
      .iter()
      .enumerate()
      .filter(|(i, _)| slots.contains(*i))
      .map(|(_, v)| v.as_str())
      .collect::<Vec<_>>();
    self.line(level, &format!("local {}", vars.join(", ")));
  }

  fn body(&mut self, n: &Node, s: &Scope, id: &str, level: usize) -> Result<()> {
    let body = n.body.as_ref().ok_or(Error::MissingBody)?;
    if n.has_checked_globals {
      // Subsequent undeclared globals are otherwise a syntax error.
      self.line(level, "global *");
    }
    let mut scope = s.clone();
    for (i, name) in s.regs.iter().enumerate() {
      if let Some(cell) = s.cells.get(&i) {
        let initial = if s.locals.contains(i) {
          name.as_str()
        } else {
          ""
        };
        self.line(level, &format!("local {cell} = {{{initial}}}"));
      }
    }
    let entry = if self.choices.is_some() || n.optimization == OptimizationLevel::Roundtrip {
      let (entry, exits) = lifetime::PlanPrototypeEntry {
        body,
        node: n,
        locals: s.locals,
        iteration_scopes: self.choices.as_ref().is_some_and(|c| c.iteration_scopes),
      }
      .plan(self.layout_selector());
      if let Some(plan) = exits {
        return self.write_scope_exits(plan, n, &scope, id, level);
      }
      entry
    } else {
      n.entry_locals
    };
    let reads = names::AnalyzeLocalReads::suffix_reads(body);
    scope.name_unread_locals(n, entry, reads.last().copied().unwrap_or_default());
    scope.name_declarations(entry, body);
    self.declare_locals(&scope, entry, level);
    scope.locals |= entry;
    let mut releases = lifetime::released_bindings(n, body);
    let mut declarations = lifetime::PendingDeclarations::default();
    let outer_level = level;
    let mut level = level;
    let final_frame = n.f.final_local_count().map(Registers::below);
    let mut statements = body.iter().zip(reads.into_iter().rev()).enumerate();
    while let Some((index, (stmt, read))) = statements.next() {
      if let Some((_, slots)) = releases.pop_if(|(at, _)| *at == index) {
        for r in (slots & scope.locals).iter() {
          scope.regs[r].clone_from(&s.regs[r]);
        }
        scope.locals &= !slots;
        continue;
      }
      if let Some((inner, rest)) = self.local_group(
        &body[index..],
        n,
        &scope,
        id,
        level,
        declarations::Site::Function { reads: read },
      )? {
        scope = inner;
        let consumed = body.len() - index - rest.len();
        for _ in 1..consumed {
          statements.next();
        }
        continue;
      }
      if let Some(consumed) = self.write_block_prefix(&body[index..], n, &mut scope, id, level)? {
        if consumed == 2 {
          statements.next();
        }
        continue;
      }
      let s = &scope;
      let declared = s.locals | n.cells;
      if self.choices.is_some() {
        if let Some(plan) = (terminal::PlanTerminal {
          tail: &body[index..],
          node: n,
          frame: &s.register_frame(),
        })
        .plan(|choice| self.choose(stmt, choice))
        {
          let consumes_tail = plan.consumes_tail();
          self.write_terminal_plan(plan, n, s, id, level, index + 1 < body.len())?;
          if consumes_tail {
            break;
          }
          continue;
        }
      }
      let needed = stmt.free_registers() & !declared;
      let plan = if self.choices.is_some()
        || n.optimization == OptimizationLevel::Roundtrip
          && needed != Registers::EMPTY
          && lifetime::has_block_locals(stmt)
      {
        lifetime::PlanDeclarations {
          body,
          index,
          needed,
          register_count: scope.regs.len(),
        }
        .plan((&mut declarations, |choice| {
          self.choose(stmt, choice).is_some()
        }))
      } else {
        lifetime::DeclarationPlan::new(needed)
      };
      // The outer block no longer owns these slots at its implicit
      // return. Recreate the scope for the final staged assignments.
      if level == outer_level
        && n.optimization == OptimizationLevel::Roundtrip
        && plan.slots != Registers::EMPTY
        && final_frame == Some(declared)
        && (n.return_scope.is_some()
          || crate::simplify::captures(&body[index..]) & !declared == Registers::EMPTY)
      {
        self.line(level, "do");
        level += 1;
      }
      let inline = n.can_initialize(stmt, plan.slots);
      scope.name_unread_locals(n, plan.slots, read);
      scope.name_declarations(plan.slots, &body[index..]);
      if inline {
        scope.name_global_aliases(n, plan.slots, stmt);
      } else {
        let clear = self.mixed_clear(n, &scope, stmt, plan.slots, level)?;
        self.declare_locals(&scope, plan.slots, level);
        scope.locals |= plan.slots;
        if clear {
          continue;
        }
      }
      let mut statement_scope;
      let binding_scope = if plan.initializers.is_empty() {
        &scope
      } else {
        statement_scope = scope.clone();
        statement_scope
          .planned_initializers
          .extend(plan.initializers);
        &statement_scope
      };
      // A final inferred scope ends with the function. Flatten it only
      // after declaring any outer slots the block needs.
      if n.readable_syntax()
        && index + 1 == body.len()
        && matches!(
          stmt,
          Stmt::Locals(
            _,
            _,
            crate::ir::LocalScopeEnd::Inferred | crate::ir::LocalScopeEnd::Shared
          )
        )
      {
        self.block(std::slice::from_ref(stmt), n, binding_scope, id, level)?;
        break;
      }
      self.statement_in_block(
        stmt,
        n,
        binding_scope,
        id,
        level,
        inline,
        index + 1 < body.len(),
      )?;
      scope.locals |= plan.slots;
    }
    if level != outer_level {
      self.line(outer_level, "end");
    }
    Ok(())
  }
  fn write_terminal_plan(
    &mut self,
    plan: terminal::Plan<'_>,
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
    following: bool,
  ) -> Result<()> {
    match plan {
      terminal::Plan::ReturnFromSlot { slot, branch } => {
        self.write_value_branch(slot, &branch, n, s, id, level, false)?;
        let value = s.register(slot)?.read();
        if following {
          self.line(level, "do");
          self.line(level + 1, &format!("return {value}"));
          self.line(level, "end");
        } else {
          self.line(level, &format!("return {value}"));
        }
      }
      terminal::Plan::ReturnValue(value) => {
        let value = self.expr(&value, n, s, id, level)?;
        self.line(level, &format!("return {value}"));
      }
      terminal::Plan::SharedElse {
        condition,
        returned,
        otherwise,
      } => {
        let test = self.condition(&condition, n, s, id, level)?;
        self.line(level, &format!("if {test} then"));
        self.branch(returned, n, s, id, level + 1)?;
        self.line(level, "else");
        self.statement(otherwise, n, s, id, level + 1, false)?;
        self.line(level, "end");
      }
      terminal::Plan::Loop(plan) => self.write_returning_loop(plan, n, s, id, level)?,
    }
    Ok(())
  }

  fn write_returning_loop(
    &mut self,
    plan: terminal::ReturningLoop<'_>,
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<()> {
    self.line(level, "while true do");
    let mut scope = s.clone();
    for group in plan.groups {
      let (inner, remaining) =
        self.local_bindings(group.bindings, group.body, None, n, &scope, id, level + 1)?;
      scope = inner;
      let emitted = group.body.len() - remaining.len();
      for (statement, fresh) in remaining
        .iter()
        .zip(group.initializers.into_iter().skip(emitted))
      {
        self.statement_in_block(
          statement,
          n,
          &scope,
          id,
          level + 1,
          fresh != Registers::EMPTY,
          true,
        )?;
        scope.locals |= fresh;
      }
    }
    let test = self.condition(plan.test, n, &scope, id, level + 1)?;
    self.line(level + 1, &format!("if {test} then"));
    self.statement(plan.exit, n, &scope, id, level + 2, false)?;
    self.line(level + 1, "end");
    self.line(level, "end");
    Ok(())
  }

  fn local_bindings<'a>(
    &mut self,
    slots: Registers,
    body: &'a [Stmt],
    continuation_reads: Option<Registers>,
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<(Scope, &'a [Stmt])> {
    if let Some(continuation_reads) = continuation_reads {
      // Keep the caller's scope boundary and any reads in the until test.
      let site = declarations::Site::Scoped {
        slots,
        continuation_reads,
      };
      if let Some(group) = self.local_group(body, n, s, id, level, site)? {
        return Ok(group);
      }
    }
    let mut inner = s.clone();
    if let Some(reads) = continuation_reads {
      inner.name_unread_locals(n, slots, reads | names::AnalyzeLocalReads.analyze(body));
    }
    inner.name_declarations(slots, body);
    for r in (n.local_environments(body) & slots).iter() {
      inner.regs[r] = "_ENV".into();
    }
    inner.locals |= slots;
    let mut names = Vec::new();
    for (r, name) in inner.regs.iter().enumerate() {
      if slots.contains(r) {
        names.push(name.as_str());
        inner.cells.remove(&r);
      }
    }
    let initialized = lifetime::local_initializers(body, slots, n, |stmt, choice| {
      self.choose(stmt, choice).is_some()
    });
    if initialized > 0 {
      let (initializers, rest) = body.split_at(initialized);
      for stmt in initializers {
        self.statement(stmt, n, &inner, id, level, true)?;
      }
      return Ok((inner, rest));
    }
    let mut rest = body;
    if let Some((first, tail)) = body.split_first() {
      if self.mixed_clear(n, s, first, slots, level)? {
        rest = tail;
      }
    }
    if !names.is_empty() {
      self.line(level, &format!("local {}", names.join(", ")));
    }
    Ok((inner, rest))
  }
  fn iteration_body(
    &mut self,
    body: &[Stmt],
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
    label: Option<usize>,
  ) -> Result<()> {
    if let Some(label) = label {
      // The label can precede separate closes for a captured body local
      // and the loop variables. Keep the local inside the loop body up to
      // the label when no explicit cell update is needed.
      let mut body = body;
      while let Some((Stmt::Close { pc, slots, .. }, rest)) = body.split_last() {
        if *pc < label || *slots != Registers::EMPTY {
          break;
        }
        body = rest;
      }
      // A branch normally flattens trailing local scopes. Keep a
      // terminal return inside its own block when a label follows.
      let mut last = body.last();
      while let Some(Stmt::Locals(_, nested, _)) = last {
        last = nested.last();
      }
      // Keep a block that closes a captured binding before the label.
      // Flattening it would move the lexical CLOSE onto the goto path.
      if body.last().is_some_and(|s| s.closes_before_label(label))
        || matches!(last, Some(Stmt::Return { .. }))
      {
        self.block_statements(body, n, s, id, level, true)?;
      } else {
        self.branch(body, n, s, id, level)?;
      }
      self.line(level, &format!("::continue_{label}::"));
      Ok(())
    } else if n.readable_syntax() {
      self.branch(body, n, s, id, level)
    } else {
      self.block(body, n, s, id, level)
    }
  }

  fn block(&mut self, b: &[Stmt], n: &Node, s: &Scope, id: &str, level: usize) -> Result<()> {
    // A loop label can be nested in the last branch. Keep the
    // declarations and the label in the same block so that the label
    // still names the CLOSE, even when the loop latch follows it.
    if let Some((Stmt::Label(pc), prefix)) = b.split_last() {
      if matches!(prefix.last(), Some(Stmt::Locals(..)))
        && n
          .f
          .code
          .get(*pc)
          .is_some_and(|w| w.op == crate::bytecode::Op::Close)
      {
        return self.iteration_body(prefix, n, s, id, level, Some(*pc));
      }
    }
    if let [Stmt::Locals(_, body, crate::ir::LocalScopeEnd::Label(target))] = b {
      return self.iteration_body(body, n, s, id, level, Some(*target));
    }
    if let [statement @ Stmt::Locals(slots, body, end)] = b {
      if let Some((inner, rest)) =
        self.local_group(b, n, s, id, level, declarations::Site::Branch)?
      {
        return self.branch(rest, n, &inner, id, level);
      }
      // Moving declarations down to their first write can leave an
      // empty wrapper. Its suffix still shares the branch's closing edge.
      if *slots == Registers::EMPTY && n.optimization == OptimizationLevel::Roundtrip {
        return self.branch(body, n, s, id, level);
      }
      let mut body = body.as_slice();
      let deferred;
      let mut scope = s;
      if self.choices.is_some() || n.optimization == OptimizationLevel::Roundtrip {
        let plan = lifetime::PlanLocalBlock {
          statement,
          node: n,
          scope: s,
        }
        .plan(self.layout_selector());
        match plan {
          Some(lifetime::LocalBlock::Reordered {
            earlier,
            prefix,
            suffix,
          }) => {
            let (scope, prefix) = self.local_bindings(earlier, prefix, None, n, s, id, level)?;
            let scope = self.block_statements(prefix, n, &scope, id, level, true)?;
            let (scope, suffix) =
              self.local_bindings(*slots, suffix, Some(Registers::EMPTY), n, &scope, id, level)?;
            return self.branch(suffix, n, &scope, id, level);
          }
          Some(lifetime::LocalBlock::InitializedGuard { guard, rest }) => {
            let mut inner = s.clone();
            self.write_bound_guard(guard, n, &mut inner, id, level)?;
            return self.branch(rest, n, &inner, id, level);
          }
          Some(lifetime::LocalBlock::Shortened(exits)) => {
            return self.write_scope_exits(exits, n, s, id, level);
          }
          None => {}
        }
      }
      if n.optimization == OptimizationLevel::Roundtrip {
        if let Some(index) = lifetime::deferred_initializer(body, *slots) {
          deferred = self.block_statements(&body[..index], n, s, id, level, true)?;
          scope = &deferred;
          body = &body[index..];
        }
      }
      let (inner, rest) =
        self.local_bindings(*slots, body, Some(Registers::EMPTY), n, scope, id, level)?;
      if rest.len() != body.len() {
        // Suffix locals share the same end unless the original compiler
        // emitted distinct closes for nested captures.
        if separate_close_boundary(
          n,
          rest,
          *slots,
          s.nested_closes,
          *end == crate::ir::LocalScopeEnd::Shared,
        ) {
          self.block_statements(rest, n, &inner, id, level, false)?;
          return Ok(());
        }
        return self.branch(rest, n, &inner, id, level);
      }
      return self.block(rest, n, &inner, id, level);
    }
    self.block_statements(b, n, s, id, level, false)?;
    Ok(())
  }
  fn write_scope_exits(
    &mut self,
    plan: lifetime::ScopeExits<'_>,
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<()> {
    let lifetime::ScopeExits {
      steps,
      exits,
      mut enclosing,
    } = plan;
    let mut scope = s.clone();
    let mut start = 0;
    let mut depth = level;
    for exit in exits {
      if let Some(at) = enclosing.filter(|&i| i <= exit.start) {
        self.write_scope_steps(&steps[start..at], n, &mut scope, id, depth, true)?;
        self.line(depth, "do");
        depth += 1;
        start = at;
        enclosing = None;
      }
      self.write_scope_steps(&steps[start..exit.start], n, &mut scope, id, depth, true)?;
      self.line(depth, "do");
      let mut inner = scope.clone();
      start = exit.end;
      self.write_scope_steps(&steps[exit], n, &mut inner, id, depth + 1, false)?;
      self.line(depth, "end");
    }
    self.write_scope_steps(&steps[start..], n, &mut scope, id, depth, false)?;
    if depth > level {
      self.line(level, "end");
    }
    Ok(())
  }

  fn write_scope_steps(
    &mut self,
    steps: &[lifetime::Step<'_>],
    n: &Node,
    s: &mut Scope,
    id: &str,
    level: usize,
    following: bool,
  ) -> Result<()> {
    let mut remaining = steps.iter().enumerate();
    while let Some((index, step)) = remaining.next() {
      let bindings = step.bindings;
      if n.readable_syntax() && self.choices.is_none() && !n.has_checked_globals {
        if let Some(body) = step.initializer_body(&steps[index + 1..]) {
          // The binding can be read after this run of steps.
          let site = declarations::Site::Scoped {
            slots: bindings,
            continuation_reads: Registers::ALL,
          };
          if let Some((inner, rest)) = self.local_group(body, n, s, id, level, site)? {
            *s = inner;
            for _ in 1..body.len() - rest.len() {
              remaining.next();
            }
            continue;
          }
        }
      }
      let plan = step.plan(n, &s.register_frame(), |stmt, choice| {
        self.choose(stmt, choice).is_some()
      });
      match plan {
        lifetime::ScopeStep::Guard(guard) => self.write_bound_guard(guard, n, s, id, level)?,
        lifetime::ScopeStep::Statement { statement, inline } => {
          if !inline {
            self.declare_locals(s, bindings, level);
            s.locals |= bindings;
          }
          if let Some(stmt) = statement {
            let mut nested;
            let scope = if step.initializers.is_empty() {
              &*s
            } else {
              nested = s.clone();
              nested.planned_initializers.extend(&step.initializers);
              &nested
            };
            self.statement_in_block(
              stmt,
              n,
              scope,
              id,
              level,
              inline,
              following || index + 1 < steps.len(),
            )?;
          }
          s.locals |= bindings;
        }
      }
    }
    Ok(())
  }

  fn block_statements(
    &mut self,
    body: &[Stmt],
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
    following: bool,
  ) -> Result<Scope> {
    let mut scope = s.clone();
    let mut statements = body.iter().enumerate();
    while let Some((index, stmt)) = statements.next() {
      if let Some(consumed) = self.write_block_prefix(&body[index..], n, &mut scope, id, level)? {
        if consumed == 2 {
          statements.next();
        }
        continue;
      }
      if self.choices.is_some() {
        if let Some(plan) = (terminal::PlanReturningLoop {
          tail: &body[index..],
          locals: Registers::EMPTY,
          captured: n.captured,
        })
        .plan(|choice| self.choose(stmt, choice).is_some())
        {
          self.write_returning_loop(plan, n, &scope, id, level)?;
          break;
        }
      }
      self.statement_in_block(
        stmt,
        n,
        &scope,
        id,
        level,
        false,
        following || index + 1 < body.len(),
      )?;
      if scope.initializes_here(stmt) {
        scope.locals |= stmt.local_initializer().unwrap_or_default();
      }
    }
    Ok(scope)
  }
  fn statement_in_block(
    &mut self,
    stmt: &Stmt,
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
    local: bool,
    following: bool,
  ) -> Result<()> {
    if following && matches!(stmt, Stmt::Return { .. } | Stmt::Break) {
      // Lua only accepts a return or break at the end of its block.
      self.line(level, "do");
      self.statement(stmt, n, s, id, level + 1, false)?;
      self.line(level, "end");
      Ok(())
    } else {
      self.statement(stmt, n, s, id, level, local)
    }
  }
  fn branch(&mut self, b: &[Stmt], n: &Node, s: &Scope, id: &str, level: usize) -> Result<()> {
    // A local introduced in the branch's suffix goes out of scope at the
    // end of the branch, so it needs no separate do block.
    let Some((scope @ Stmt::Locals(..), prefix)) = b.split_last() else {
      return self.block(b, n, s, id, level);
    };
    let outer = self.block_statements(prefix, n, s, id, level, true)?;
    if matches!(scope, Stmt::Locals(.., crate::ir::LocalScopeEnd::Explicit)) {
      return self.statement(scope, n, &outer, id, level, false);
    }
    self.block(std::slice::from_ref(scope), n, &outer, id, level)
  }

  fn branch_before_else(
    &mut self,
    b: &[Stmt],
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<()> {
    // Direct-branch compilers can fold an initial break into the test
    // and drop the jump over the else. A separate break arm still has
    // both transfers, so give the break its own block.
    if n.f.compiler.breaks == BreakMode::DirectBranch
      && n.optimization == OptimizationLevel::Roundtrip
      && matches!(
        b,
        [Stmt::Break]
          | [
            Stmt::Close {
              kind: crate::ir::CloseKind::Break(_),
              ..
            },
            Stmt::Break
          ]
      )
    {
      self.line(level, "do");
      self.branch(b, n, s, id, level + 1)?;
      self.line(level, "end");
      return Ok(());
    }
    if self.choices.is_some() {
      if let Some(plan) = assignment::before_else(b, s.cell_registers(), |stmt, choice| {
        self.choose(stmt, choice).is_some()
      }) {
        self.block_statements(plan.prefix, n, s, id, level, true)?;
        let name = s.register(plan.destination)?.read();
        match plan.assignment {
          assignment::TailAssignment::Guard { when_truthy, value } => {
            let not = if when_truthy { "" } else { "not " };
            self.line(level, &format!("if {not}{name} then"));
            let rhs = self.expr(value, n, s, id, level + 1)?;
            self.line(level + 1, &format!("{name} = {rhs}"));
            self.line(level, "end");
          }
          assignment::TailAssignment::Expression(value) => {
            let rhs = self.expr(&value, n, s, id, level)?;
            self.line(level, &format!("{name} = {rhs}"));
          }
        }
        return Ok(());
      }
    }
    self.branch(b, n, s, id, level)
  }

  fn repeat_body(
    &mut self,
    body: &[Stmt],
    cond: &Expr,
    test_base: usize,
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<String> {
    if let Some((Stmt::Locals(slots, inner, end), prefix)) = body.split_last() {
      if crate::ir::bindings_reach_repeat_test(*slots, end, test_base) {
        // The test allocates above these bindings, so their source
        // scope includes the until condition.
        let scope = self.block_statements(prefix, n, s, id, level, true)?;
        let (scope, rest) =
          self.local_bindings(*slots, inner, Some(cond.reads()), n, &scope, id, level)?;
        return self.repeat_body(rest, cond, test_base, n, &scope, id, level);
      }
    }
    let scope = self.block_statements(body, n, s, id, level, false)?;
    self.condition(cond, n, &scope, id, level - 1)
  }
  fn captured_repeat(
    &mut self,
    body: &[Stmt],
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<String> {
    let (last, prefix) = body.split_last().unwrap();
    let scope = self.block_statements(prefix, n, s, id, level, matches!(last, Stmt::Locals(..)))?;
    match last {
      Stmt::Locals(slots, body, ..) => {
        let (inner, rest) =
          self.local_bindings(*slots, body, Some(Registers::EMPTY), n, &scope, id, level)?;
        self.captured_repeat(rest, n, &inner, id, level)
      }
      Stmt::If(test, ..) => self.condition(test, n, &scope, id, level - 1),
      _ => unreachable!(),
    }
  }
  fn condition(&mut self, e: &Expr, n: &Node, s: &Scope, id: &str, d: usize) -> Result<String> {
    if n.optimization == OptimizationLevel::Roundtrip && n.f.compiler.final_nil_is_false {
      // Lua 5.1 turns a final nil into a jump or a false load. A
      // neutral operand keeps the original LOADNIL and TEST.
      let mut last = e;
      while let Expr::Binary("and" | "or", _, right, _) = last {
        last = right;
      }
      if matches!(last, Expr::Nil) {
        let guard = crate::ir::binary("and", e.clone(), Expr::Bool(true));
        return self.condition_with_jump(&guard, n, s, id, d, false);
      }
    }
    self.condition_with_jump(e, n, s, id, d, false)
  }
  fn condition_with_jump(
    &mut self,
    e: &Expr,
    n: &Node,
    s: &Scope,
    id: &str,
    d: usize,
    jump_on_truth: bool,
  ) -> Result<String> {
    if let Expr::Unary(UnaryOp::Not, value) = e {
      // Lua folds 'not <literal>' before allocating its tested operand.
      // A neutral alternative keeps the literal's load and jump sense.
      if n.optimization == OptimizationLevel::Roundtrip
        && !jump_on_truth
        && matches!(value.as_ref(), Expr::K(index) if n.f.constants.get(*index).is_some_and(Constant::is_truthy_literal))
      {
        let literal = self.expr(value, n, s, id, d)?;
        return Ok(format!("not ({literal} or false)"));
      }
    }
    if let Expr::Unary(UnaryOp::MaterializedNot, value) = e {
      // Lua's conditional emitter absorbs the last NOT into TEST. Give it
      // a second NOT, then invert the test's jump list with a neutral operand
      // so the expression still has the truth value of the original NOT.
      let value = self.operand_at(value, n, s, id, (d, 0), (UNARY_PRECEDENCE, false))?;
      let neutral = if jump_on_truth {
        "and true"
      } else {
        "or false"
      };
      return Ok(format!("not (not not {value} {neutral})"));
    }
    let Expr::Binary(op @ ("and" | "or"), _, _, _) = e else {
      return self.operand_at(e, n, s, id, (d, "if  then".len()), (0, false));
    };
    let mut operands = Vec::new();
    logical_terms(e, op, &mut operands);
    let last = operands.len() - 1;
    let parts = operands
      .into_iter()
      .enumerate()
      .map(|(index, term)| {
        let jump = if index == last {
          jump_on_truth
        } else {
          *op == "or"
        };
        // Separate an alternative made of several requirements from
        // its neighboring alternatives. Value selections stay compact.
        let conjunction =
          n.readable_syntax() && *op == "or" && matches!(term, Expr::Binary("and", ..));
        Ok(operand(
          term,
          self.condition_with_jump(term, n, s, id, d + 2, jump)?,
          if conjunction {
            AND_PRECEDENCE
          } else {
            precedence(e)
          },
          conjunction,
        ))
      })
      .collect::<Result<Vec<_>>>()?;
    let width = self.options.generate.indent_width * d
      + "if  then".len()
      + parts.iter().map(|part| part.chars().count()).sum::<usize>()
      + (parts.len() - 1) * (op.len() + 2);
    let separator = if width > self.options.generate.max_line_length.unwrap_or(100) {
      format!("\n{}{op} ", self.indent(d + 2))
    } else {
      format!(" {op} ")
    };
    Ok(parts.join(&separator))
  }
  fn write_value_branch(
    &mut self,
    target: usize,
    value: &assignment::ValueBranch,
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
    local: bool,
  ) -> Result<()> {
    if local {
      self.declare_locals(s, slot(target), level);
    }
    let name = s.register(target)?.read();
    let test = self.condition(&value.condition, n, s, id, level)?;
    self.line(level, &format!("if {test} then"));
    let yes = self.expr(&value.yes, n, s, id, level + 1)?;
    self.line(level + 1, &format!("{name} = {yes}"));
    self.line(level, "else");
    let no = self.expr(&value.no, n, s, id, level + 1)?;
    self.line(level + 1, &format!("{name} = {no}"));
    self.line(level, "end");
    Ok(())
  }

  fn write_discarded_guard(
    &mut self,
    test: &Condition,
    discard: Option<&str>,
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<()> {
    // A short circuit can release a value only when its prefix
    // succeeds. An unconditional local would write on both paths.
    let (guard, action) = match &test.expr {
      guard if discard.is_some() => (guard, discard),
      Expr::Binary("and", first, last, _)
        if test.retains_write() && !test.jump_literal() && n.f.signature.stack < 200 =>
      {
        match last.as_ref() {
          Expr::Bool(false) => (first.as_ref(), Some("local _ = false")),
          Expr::Varargs => (first.as_ref(), Some("local _ = ...")),
          Expr::Unary(UnaryOp::Not, value) if matches!(**value, Expr::Varargs) => {
            (first.as_ref(), Some("local _ = ..."))
          }
          // Inverting a test need not invert the preceding load.
          Expr::Unary(UnaryOp::Not, value) if matches!(**value, Expr::Bool(true)) => {
            (first.as_ref(), Some("local _ = true"))
          }
          _ => (&test.expr, None),
        }
      }
      expr => (expr, None),
    };
    let predicate = self.condition(guard, n, s, id, level)?;
    let line = if let Some(action) = action {
      format!("if {predicate} then {action} end")
    } else {
      format!("if {predicate} then end")
    };
    if !line.contains('\n')
      && level * self.options.generate.indent_width + line.chars().count()
        <= self.options.generate.max_line_length.unwrap_or(100)
    {
      self.line(level, &line);
    } else {
      self.line(level, &format!("if {predicate} then"));
      if let Some(action) = action {
        self.line(level + 1, action);
      }
      self.line(level, "end");
    }
    Ok(())
  }

  fn write_conditional(
    &mut self,
    stmt: &Stmt,
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<()> {
    use conditional::Plan;
    let (arms, tail) = branch_arms(stmt);
    if let [(test, body)] = arms.as_slice() {
      if tail.is_empty() && n.readable_syntax() && test.explicit_skip().is_none() {
        let action = s.discarded_literal(body, n);
        if action.is_some() || body.is_empty() && discarded_value(test, n).is_none() {
          return self.write_discarded_guard(test, action, n, s, id, level);
        }
      }
    }
    // This test can still call a metamethod or raise. A scoped discard
    // makes that evaluation explicit without shadowing a user's _ or
    // keeping its result alive. Leave room for Lua's 200-local limit.
    if let [prefix @ .., (test, [])] = arms.as_slice() {
      if let Some(test) = discarded_value(test, n).filter(|_| tail.is_empty()) {
        if prefix.is_empty() {
          let value = self.expr(test, n, s, id, level)?;
          self.line(level, &format!("do local _ = {value} end"));
        } else {
          // A trailing unused test is evaluated only after every
          // preceding guard failed. The else supplies its own scope.
          let earlier = prefix.iter().map(|(guard, arm)| (&guard.expr, *arm));
          self.write_if_arms(earlier, true, n, s, id, level)?;
          self.line(level, "else");
          let value = self.expr(test, n, s, id, level + 1)?;
          self.line(level + 1, &format!("local _ = {value}"));
          self.line(level, "end");
        }
        return Ok(());
      }
    }
    if arms
      .iter()
      .any(|(guard, _)| guard.explicit_skip().is_some())
    {
      return self.write_forward_skips(&arms, tail, n, s, id, level);
    }
    let plan = if self.choices.is_some() {
      conditional::PlanConditional {
        statement: stmt,
        node: n,
        locals: s.locals,
        register_count: s.regs.len(),
      }
      .plan(|choice| self.choose(stmt, choice).is_some())
    } else if n.optimization == OptimizationLevel::Roundtrip {
      conditional::shared_return_plan(stmt, || false)
    } else {
      None
    };
    match plan {
      Some(Plan::LocalGuard(guard)) => self.write_local_guard(guard, n, s, id, level),
      Some(Plan::SharedContinuation {
        shared,
        explicit_exit,
      }) => self.write_shared_continuation(shared, explicit_exit, n, s, id, level),
      Some(Plan::Arms { arms, otherwise }) => {
        let arms = arms.iter().map(|(test, body)| (test.as_ref(), *body));
        self.write_if(arms, otherwise, n, s, id, level)
      }
      Some(Plan::Value { target, value }) => {
        let value = self.expr(&value, n, s, id, level)?;
        let target = s.register(target)?.read();
        self.line(level, &format!("{target} = {value}"));
        Ok(())
      }
      None => self.write_if(arm_expressions(arms), tail, n, s, id, level),
    }
  }

  // A local after a forward goto is not in scope at its destination.
  // Give the skipped statements a block of their own so nested jumps
  // can refer to the same continuation without entering a local scope.
  fn write_forward_skips(
    &mut self,
    arms: &[BranchArm<'_>],
    tail: &[Stmt],
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<()> {
    let Some(index) = arms
      .iter()
      .position(|(guard, _)| guard.explicit_skip().is_some())
    else {
      if arms.is_empty() {
        return self.branch(tail, n, s, id, level);
      }
      return self.write_if(
        arms.iter().map(|(guard, body)| (&guard.expr, *body)),
        tail,
        n,
        s,
        id,
        level,
      );
    };
    if index > 0 {
      self.write_if_arms(
        arms[..index].iter().map(|(test, body)| (&test.expr, *body)),
        true,
        n,
        s,
        id,
        level,
      )?;
      self.line(level, "else");
      self.write_forward_skips(&arms[index..], tail, n, s, id, level + 1)?;
      self.line(level, "end");
      return Ok(());
    }
    let (guard, body) = arms[0];
    let label = guard.explicit_skip().unwrap();
    let test = self.condition(guard, n, s, id, level)?;
    self.line(level, &format!("if {test} then"));
    self.block_statements(body, n, s, id, level + 1, true)?;
    self.line(level + 1, &format!("goto resume_{label}"));
    self.line(level, "end");
    self.line(level, "do");
    self.write_forward_skips(&arms[1..], tail, n, s, id, level + 1)?;
    self.line(level, "end");
    self.line(level, &format!("::resume_{label}::"));
    Ok(())
  }

  fn write_local_guard(
    &mut self,
    plan: guard::LocalGuard<'_>,
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<()> {
    let nested_else = !plan.earlier_arms.is_empty();
    let level = if nested_else {
      self.write_if_arms(arm_expressions(plan.earlier_arms), true, n, s, id, level)?;
      self.line(level, "else");
      level + 1
    } else {
      level
    };
    let scoped_block = match plan.placement {
      guard::Placement::Inline => false,
      guard::Placement::Scope => {
        self.line(level, "do");
        true
      }
      guard::Placement::AfterTest(prefix) => {
        let prefix = self.condition(&prefix, n, s, id, level)?;
        self.line(level, &format!("if {prefix} then"));
        true
      }
    };
    let inner = level + usize::from(scoped_block);
    self.write_materialized_value(&plan.operand, n, s, id, inner)?;
    let mut scope = s.clone();
    scope.locals |= slot(plan.operand.slot);
    let test = guard::and_terms(plan.operand.result, &plan.later_terms);
    let arms = std::iter::once((&test, plan.arm)).chain(arm_expressions(plan.following_arms));
    self.write_if(arms, plan.otherwise, n, &scope, id, inner)?;
    if scoped_block {
      self.line(level, "end");
    }
    if nested_else {
      self.line(level - 1, "end");
    }
    Ok(())
  }

  fn write_bound_guard(
    &mut self,
    guard: block::Guard<'_>,
    n: &Node,
    s: &mut Scope,
    id: &str,
    level: usize,
  ) -> Result<()> {
    self.write_materialized_value(&guard.operand, n, s, id, level)?;
    s.locals |= slot(guard.operand.slot);
    self.write_if(
      std::iter::once((&guard.operand.result, guard.yes)),
      guard.no,
      n,
      s,
      id,
      level,
    )?;
    if let Some((condition, body)) = guard.following_loop {
      let condition = self.condition(condition, n, s, id, level)?;
      self.line(level, &format!("while {condition} do"));
      self.branch(body, n, s, id, level + 1)?;
      self.line(level, "end");
    }
    Ok(())
  }

  fn write_if_arms<'s>(
    &mut self,
    arms: impl Iterator<Item = (&'s Expr, &'s [Stmt])>,
    alternate: bool,
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<()> {
    let mut arms = arms.enumerate().peekable();
    while let Some((index, (test, branch))) = arms.next() {
      let keyword = if index == 0 { "if" } else { "elseif" };
      let condition = self.condition(test, n, s, id, level)?;
      self.line(level, &format!("{keyword} {condition} then"));
      // A sole unused result is scoped by the arm itself.
      if let [Stmt::If(ignored, yes, no)] = branch {
        if let Some(ignored) =
          discarded_value(ignored, n).filter(|_| yes.is_empty() && no.is_empty())
        {
          let value = self.expr(ignored, n, s, id, level + 1)?;
          self.line(level + 1, &format!("local _ = {value}"));
          continue;
        }
      }
      if arms.peek().is_some() || alternate {
        self.branch_before_else(branch, n, s, id, level + 1)?;
      } else {
        self.branch(branch, n, s, id, level + 1)?;
      }
    }
    Ok(())
  }

  fn write_if<'s>(
    &mut self,
    arms: impl Iterator<Item = (&'s Expr, &'s [Stmt])>,
    tail: &[Stmt],
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<()> {
    self.write_if_arms(arms, !tail.is_empty(), n, s, id, level)?;
    if !tail.is_empty() {
      self.line(level, "else");
      self.branch(tail, n, s, id, level + 1)?;
    }
    self.line(level, "end");
    Ok(())
  }

  fn write_exiting_branch(
    &mut self,
    branch: &[Stmt],
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
    exit: bool,
  ) -> Result<()> {
    self.branch(branch, n, s, id, level)?;
    if exit && !continuation::terminal_return(branch) {
      self.line(level, "break");
    }
    Ok(())
  }

  fn write_continuation_setup(
    &mut self,
    body: &[Stmt],
    guards: usize,
    local_tail: &[Stmt],
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<()> {
    let (last, prefix) = body.split_last().ok_or(Error::EmptyContinuation)?;
    let scope = self.block_statements(prefix, n, s, id, level, true)?;
    if let Stmt::Locals(slots, nested, _) = last {
      let reads = names::AnalyzeLocalReads.analyze(local_tail);
      let (inner, rest) = self.local_bindings(*slots, nested, Some(reads), n, &scope, id, level)?;
      return self.write_continuation_setup(rest, guards, local_tail, n, &inner, id, level);
    }
    for (test, branch) in branch_arms(last).0.into_iter().take(guards) {
      let condition = self.condition(test, n, &scope, id, level)?;
      self.line(level, &format!("if {condition} then"));
      self.write_exiting_branch(branch, n, &scope, id, level + 1, true)?;
      self.line(level, "end");
    }
    self.branch(local_tail, n, &scope, id, level)
  }

  fn write_shared_continuation(
    &mut self,
    shared: continuation::SharedContinuation<'_>,
    explicit_exit: bool,
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<()> {
    // Each successful arm skips the rest of the tests. Branch-local setup
    // can still fall through to the single copy of the shared continuation.
    self.line(level, "repeat");
    let inner = level + 1;
    let count = shared.arms.len();
    for (index, (test, branch)) in shared.arms.into_iter().enumerate() {
      let condition = self.condition(test, n, s, id, inner)?;
      self.line(inner, &format!("if {condition} then"));
      if index == shared.setup_arm {
        self.write_continuation_setup(
          branch,
          shared.local_guards,
          shared.local_tail,
          n,
          s,
          id,
          inner + 1,
        )?;
      } else {
        self.write_exiting_branch(
          branch,
          n,
          s,
          id,
          inner + 1,
          explicit_exit || index + 1 < count,
        )?;
      }
      self.line(inner, "end");
    }
    self.branch(shared.otherwise, n, s, id, inner)?;
    self.line(level, "until true");
    Ok(())
  }

  fn write_block_prefix(
    &mut self,
    body: &[Stmt],
    n: &Node,
    s: &mut Scope,
    id: &str,
    level: usize,
  ) -> Result<Option<usize>> {
    let Some(first) = body.first().filter(|_| self.choices.is_some()) else {
      return Ok(None);
    };
    let Some(plan) = block::prefix(body, n, &s.register_frame(), |choice| {
      self.choose(first, choice).is_some()
    }) else {
      return Ok(None);
    };
    let consumed = plan.consumed();
    match plan {
      block::Prefix::Guard(guard) => self.write_bound_guard(guard, n, s, id, level)?,
      block::Prefix::TableStore {
        base,
        receiver,
        key,
        value,
      } => {
        let receiver_name = s.register(base)?.read();
        let value_name = s.register(base + 1)?.read();
        let receiver = self.expr(receiver, n, s, id, level)?;
        let value = self.expr(value, n, s, id, level)?;
        let target = Expr::Field(Box::new(Expr::Reg(base)), Box::new(key.clone()));
        let target = self.expr(&target, n, s, id, level)?;
        self.line(level, &format!("local {receiver_name} = {receiver}"));
        self.line(level, &format!("local {value_name} = {value}"));
        self.line(level, &format!("{target} = {value_name}"));
        s.locals |= range(base, base + 2);
      }
      block::Prefix::Store {
        slot: saved,
        target,
        value,
      } => {
        let name = s.register(saved)?.read();
        let initial = self.expr(value, n, s, id, level)?;
        self.line(level, &format!("local {name} = {initial}"));
        s.locals |= slot(saved);
        let target = self.expr(target, n, s, id, level)?;
        self.line(level, &format!("{target} = {name}"));
      }
      block::Prefix::ScopedValue {
        target,
        operand,
        following,
      } => {
        self.line(level, "do");
        self.write_materialized_value(&operand, n, s, id, level + 1)?;
        let target = s.register(target)?.read();
        let result = self.expr(&operand.result, n, s, id, level + 1)?;
        self.line(level + 1, &format!("{target} = {result}"));
        let mut inner = s.clone();
        inner.locals |= slot(operand.slot);
        self.statement(following, n, &inner, id, level + 1, false)?;
        self.line(level, "end");
      }
    }
    Ok(Some(consumed))
  }

  fn write_materialized_value(
    &mut self,
    prepared: &Materialization<'_>,
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<()> {
    let name = s.register(prepared.slot)?.read();
    let value = self.expr(prepared.initializer, n, s, id, level)?;
    let local = if prepared.local { "local " } else { "" };
    self.line(level, &format!("{local}{name} = {value}"));
    Ok(())
  }

  fn write_return_plan(
    &mut self,
    plan: value::ReturnPlan<'_>,
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<()> {
    match plan {
      value::ReturnPlan::Materialized(operand) => {
        self.write_materialized_consumer(&operand, None, n, s, id, level)?;
      }
      value::ReturnPlan::Array { first, fields } => {
        let mut names = Vec::with_capacity(fields.len());
        for (offset, (_, item)) in fields.iter().enumerate() {
          let name = s.register(first + offset)?.read();
          let initializer = self.expr(item, n, s, id, level)?;
          self.line(level, &format!("local {name} = {initializer}"));
          names.push(name);
        }
        self.line(level, &format!("return {{ {} }}", names.join(", ")));
      }
      value::ReturnPlan::Local {
        target,
        value,
        declare,
      } => {
        let prefix = if declare { "local " } else { "" };
        let name = s.register(target)?.read();
        let value = self.expr(value, n, s, id, level)?;
        self.line(level, &format!("{prefix}{name} = {value}"));
        self.line(level, &format!("return {name}"));
      }
      value::ReturnPlan::Values(values) => {
        let text = self.returns(&values, n, s, id, level)?;
        self.line(level, &text);
      }
    }
    Ok(())
  }

  fn write_materialized_consumer(
    &mut self,
    prepared: &Materialization<'_>,
    target: Option<&Expr>,
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<()> {
    let block = prepared.local && target.is_some();
    let inner = level + usize::from(block);
    if block {
      self.line(level, "do");
    }
    self.write_materialized_value(prepared, n, s, id, inner)?;
    let value = self.expr(&prepared.result, n, s, id, inner)?;
    if let Some(target) = target {
      let target = self.expr(target, n, s, id, inner)?;
      self.line(inner, &format!("{target} = {value}"));
    } else {
      self.line(inner, &format!("return {value}"));
    }
    if block {
      self.line(level, "end");
    }
    Ok(())
  }

  fn write_assignment_plan(
    &mut self,
    plan: assignment::Plan<'_>,
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
    local: bool,
  ) -> Result<()> {
    use assignment::Plan;
    match plan {
      Plan::Writes(writes) => {
        for write in writes {
          self.write_planned_assignment(&write, n, s, id, level)?;
        }
      }
      Plan::ScopedTemporary {
        temporary,
        target,
        value,
      } => {
        let value = self.expr(value, n, s, id, level + 1)?;
        let name = &s.regs[temporary];
        let target = s.register(target)?.read();
        self.line(level, "do");
        self.line(level + 1, &format!("local {name} = {value}"));
        self.line(level + 1, &format!("{target} = {name}"));
        self.line(level, "end");
      }
      Plan::Guarded {
        initial,
        condition,
        body,
      } => {
        self.write_planned_assignment(&initial, n, s, id, level)?;
        let test = self.expr(&condition, n, s, id, level)?;
        self.line(level, &format!("if {test} then"));
        for write in body {
          self.write_planned_assignment(&write, n, s, id, level + 1)?;
        }
        self.line(level, "end");
      }
      Plan::Branch { target, value } => {
        self.write_value_branch(target, &value, n, s, id, level, local)?
      }
      Plan::Materialized { target, operand } => {
        self.write_materialized_consumer(&operand, Some(target), n, s, id, level)?;
      }
      Plan::Receiver {
        index,
        receiver,
        key,
        value,
      } => {
        let mut used = reserved_names(n);
        used.extend(s.regs.iter().chain(s.cells.values()).cloned());
        used.extend(s.up.iter().map(|binding| binding.name().to_owned()));
        let name = allocate(format!("receiver{}", index + 1), &mut used);
        let receiver = self.expr(receiver, n, s, id, level)?;
        self.line(level, &format!("local {name} = {receiver}"));
        let field = if let Some(field) = self.field_name(n, key, level) {
          format!(".{field}")
        } else {
          format!("[{}]", self.expr(key, n, s, id, level)?)
        };
        let value = self.expr(value, n, s, id, level)?;
        self.line(level, &format!("{name}{field} = {value}"));
      }
    }
    Ok(())
  }

  fn write_planned_assignment(
    &mut self,
    write: &assignment::Write<'_>,
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<()> {
    let declaration = if write.local { "local " } else { "" };
    let value = self.expr(&write.value, n, s, id, level)?;
    let target = self.expr(&write.target, n, s, id, level)?;
    self.line(level, &format!("{declaration}{target} = {value}"));
    Ok(())
  }

  fn statement(
    &mut self,
    stmt: &Stmt,
    n: &Node,
    s: &Scope,
    id: &str,
    d: usize,
    local: bool,
  ) -> Result<()> {
    use Expr::*;
    let text = match stmt {
      Stmt::Set(lhs, rhs) => {
        let local = local || s.initializes_here(stmt);
        if lhs.declares_globals {
          let names = lhs
            .iter()
            .map(|target| match target {
              Global(k) => global_name(n.f, *k),
              Field(_, key) => self::key(n, key),
              _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(Error::InvalidGlobalDeclaration)?
            .join(", ");
          let text = self.assignment(&format!("global {names} ="), rhs, n, s, id, d)?;
          self.line(d, &text);
          return Ok(());
        }
        if !lhs.attributes.is_empty() {
          let mut names = self.values(lhs, n, s, id, d, true)?;
          for (slot, attribute) in &lhs.attributes {
            let index = lhs
              .iter()
              .position(|target| target == &Reg(*slot))
              .ok_or(Error::MissingAttributedLocal(*slot))?;
            names[index].push_str(match attribute {
              crate::ir::LocalAttribute::Const => " <const>",
              crate::ir::LocalAttribute::Close => " <close>",
            });
          }
          let text = self.assignment(&format!("local {} =", names.join(", ")), rhs, n, s, id, d)?;
          self.line(d, &text);
          return Ok(());
        }
        // A marked arithmetic result has a known temporary, so the
        // assignment planner can emit its scope even without a search.
        let staged = n.optimization == OptimizationLevel::Roundtrip
          && !local
          && matches!(lhs.as_slice(), [Reg(_)])
          && matches!(rhs.as_slice(), [Binary(op, _, _, Some(_))] if arithmetic_opcode(op).is_some());
        if staged || self.choices.is_some() {
          if let Some(plan) = (assignment::PlanAssignment {
            statement: stmt,
            node: n,
            frame: &s.register_frame(),
            local,
          })
          .plan(|choice| self.choose(stmt, choice))
          {
            return self.write_assignment_plan(plan, n, s, id, d, local);
          }
        }
        // Lua 5.1 coalesces consecutive ascending local clears into LOADNIL.
        // A parallel assignment clears temporary slots before copying them.
        if !local
          && matches!(rhs.as_slice(), [Nil])
          && matches!(lhs.as_slice(), [Reg(first), _, ..] if lhs.iter().enumerate().all(
            |(offset, target)| matches!(target, Reg(r) if *r == *first + offset && !s.cells.contains_key(r))
          ))
        {
          for target in self.values(lhs, n, s, id, d, true)? {
            self.line(d, &format!("{target} = nil"));
          }
          return Ok(());
        }
        let lhs_text = self.values(lhs, n, s, id, d, true)?.join(", ");
        if local
          && n.readable_syntax()
          && matches!(rhs.as_slice(), [Nil | PaddedNil])
          && lhs
            .iter()
            .all(|t| matches!(t, Reg(r) if !s.cells.contains_key(r)))
        {
          self.line(d, &format!("local {lhs_text}"));
          return Ok(());
        }
        if let [Closure {
          prototype: i,
          captures: up,
          ..
        }] = &rhs[..]
        {
          // Lua's function declaration grammar accepts only a name or a
          // dotted name. Dynamic keys and cell accesses stay assignments.
          if n.children[*i].can_declare(up, |r| s.cells.contains_key(&r))
            && lhs_text
              .split('.')
              .all(|name| n.f.language.is_identifier(name))
          {
            let function = self.closure(
              &n.children[*i],
              s,
              &id_for(id, *i),
              up,
              d,
              Some((&lhs_text, local)),
            )?;
            // Separate sibling definitions, but keep the first one
            // next to its block header even when indentation is off.
            let first = n.readable_syntax() && self.last_indent.is_none_or(|level| level < d);
            if !first && !self.out.is_empty() && !self.out.ends_with("\n\n") {
              self.out.push('\n')
            }
            if local {
              self.line(d, &format!("local {function}"));
            } else {
              self.line(d, &function);
            }
            return Ok(());
          }
        }
        let alternatives = if self.choices.is_some() {
          value::false_fallback_values(rhs, |choice| self.choose(stmt, choice).is_some())
        } else {
          None
        };
        let values = alternatives.as_deref().unwrap_or(rhs);
        let prefix = format!("{}{lhs_text} =", if local { "local " } else { "" });
        self.assignment(&prefix, values, n, s, id, d)?
      }
      Stmt::Call { expression, .. } => self.expr(expression, n, s, id, d)?,
      Stmt::Break => "break".into(),
      Stmt::Label(label) => format!("::continue_{label}::"),
      Stmt::Goto { label, .. } => format!("goto continue_{label}"),
      Stmt::Empty => return Ok(()),
      Stmt::Locals(..) => {
        self.line(d, "do");
        self.block(std::slice::from_ref(stmt), n, s, id, d + 1)?;
        "end".into()
      }
      Stmt::Close { slots, .. } => {
        for (r, name) in s.regs.iter().enumerate() {
          if !slots.contains(r) {
            continue;
          }
          if let Some(cell) = s.cells.get(&r) {
            self.line(d, &format!("{cell} = {{{cell}[1]}}"));
          } else {
            self.line(d, &format!("local {name} = {name}"));
          }
        }
        return Ok(());
      }
      Stmt::Return { values, .. } => {
        let frame = s.register_frame();
        if n.optimization == OptimizationLevel::Roundtrip {
          if let Some(plan) = value::assigned_result(stmt, n, &frame) {
            return self.write_return_plan(plan, n, s, id, d);
          }
        }
        if self.choices.is_some() {
          if let Some(plan) = (value::PlanReturn {
            statement: stmt,
            node: n,
            frame: &frame,
          })
          .plan(|choice| self.choose(stmt, choice).is_some())
          {
            return self.write_return_plan(plan, n, s, id, d);
          }
        }
        // A guard observes only truth, so even an early jump carrying
        // an arbitrary value must reach one of the two boolean returns.
        if let [value] = values.as_slice() {
          if let Some(BooleanConversion::Guard(test)) = boolean_conversion(value, n) {
            let test = self.condition(test, n, s, id, d)?;
            self.line(d, &format!("if {test} then"));
            self.line(d + 1, "return true");
            self.line(d, "end");
            self.line(d, "return false");
            return Ok(());
          }
        }
        if values.is_empty() {
          "return".into()
        } else {
          self.returns(values, n, s, id, d)?
        }
      }
      Stmt::List(r, offset, v) => {
        self.setlist = true;
        let args = self.values(v, n, s, id, d, false)?.join(", ");
        format!(
          "__lua_setlist({}, {offset}, {args})",
          s.register(*r)?.read()
        )
      }
      Stmt::If(..) | Stmt::ElseIf(..) => {
        return self.write_conditional(stmt, n, s, id, d);
      }
      Stmt::For(r, bounds, body, captures) => {
        let mut inner = s.clone();
        inner.name_index(
          n,
          stmt,
          *r,
          captures.body_start,
          self.options.generate.naming_mode,
        );
        let prefix = format!("for {} =", inner.regs[*r]);
        let offset = prefix.chars().count() + 1;
        let mut vals = self.values_at(bounds, n, s, id, (d, offset), false)?;
        if vals.last().is_some_and(|x| x == "1") {
          vals.pop();
        }
        let header = self
          .layout_at(n, d, offset)
          .reserve(" do")
          .list(&prefix, &vals);
        self.line(d, &format!("{header} do"));
        inner.locals |= slot(*r);
        inner.cells.retain(|r, _| !captures.lexical.contains(*r));
        if let Some(cell) = inner.cells.get(r) {
          self.line(d + 1, &format!("{cell}[1] = {}", inner.regs[*r]));
        }
        self.iteration_body(body, n, &inner, id, d + 1, captures.label)?;
        "end".into()
      }
      Stmt::Each(r, count, iter, body, captures) => {
        let (vars, mut inner) = s.iterator_bindings(n, stmt, self.options.generate.naming_mode)?;
        let prefix = format!("for {vars} in");
        let offset = prefix.chars().count() + 1;
        let vals = self.values_at(iter, n, s, id, (d, offset + " do".len()), true)?;
        let header = self
          .layout_at(n, d, offset)
          .reserve(" do")
          .list(&prefix, &vals);
        self.line(d, &format!("{header} do"));
        inner.cells.retain(|r, _| !captures.lexical.contains(*r));
        for i in *r..r + count {
          if let Some(cell) = inner.cells.get(&i) {
            self.line(d + 1, &format!("{cell}[1] = {}", inner.regs[i]));
          }
        }
        self.iteration_body(body, n, &inner, id, d + 1, captures.label)?;
        "end".into()
      }
      Stmt::Repeat(b, cond, _, test_base) => {
        self.line(d, "repeat");
        let test = if let Some(base) = test_base {
          self.repeat_body(b, cond, *base, n, s, id, d + 1)?
        } else {
          if repeat_needs_block(b) {
            self.block_statements(b, n, s, id, d + 1, false)?;
          } else {
            self.block(b, n, s, id, d + 1)?;
          }
          self.condition(cond, n, s, id, d)?
        };
        format!("until {test}")
      }
      Stmt::While(setup, condition, body, scope) => {
        let shared_exit = n.optimization == OptimizationLevel::Roundtrip
          && setup.is_empty()
          && loops::shared_header_exit(n, condition, body);
        let choose = (shared_exit || self.choices.is_some())
          .then_some(|choice| shared_exit || self.choose(stmt, choice).is_some());
        let plan = loops::PlanWhile {
          setup,
          condition,
          body,
          scope: scope.as_ref(),
          declared: s.locals | n.cells,
        }
        .plan(choose);
        return self.write_while(plan, n, s, id, d);
      }
    };
    if text.starts_with('(') {
      self.line(d, &format!("do {text} end"))
    } else {
      self.line(d, &text)
    }
    Ok(())
  }
  fn write_while(
    &mut self,
    plan: loops::While<'_>,
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
  ) -> Result<()> {
    match plan {
      loops::While::CapturedRepeat(body) => {
        self.line(level, "repeat");
        let test = self.captured_repeat(body, n, s, id, level + 1)?;
        self.line(level, &format!("until {test}"));
      }
      loops::While::Header { condition, body } => {
        let test = self.condition(&condition, n, s, id, level)?;
        self.line(level, &format!("while {test} do"));
        // A backward goto must see the label and the locals it leaves
        // in the same block. A synthetic do would change the close level.
        if n.readable_syntax() || matches!(body.first(), Some(Stmt::Label(_))) {
          self.branch(body, n, s, id, level + 1)?;
        } else {
          self.block(body, n, s, id, level + 1)?;
        }
        self.line(level, "end");
      }
      loops::While::Setup { setup, test, body } => {
        self.line(level, "while true do");
        self.block(setup, n, s, id, level + 1)?;
        let test = match test {
          loops::ExitTest::ContinueWhen(condition) if n.readable_syntax() => {
            self.condition(&condition.clone().inverted_test(), n, s, id, level + 1)?
          }
          // Lua 5.2 and 5.3 branch directly to a break. Invert each
          // term so the last operand can feed that jump without NOT.
          loops::ExitTest::ContinueWhen(condition @ Expr::Binary("and" | "or", ..))
            if n.f.compiler.breaks == BreakMode::DirectBranch =>
          {
            self.condition(
              &crate::ir::invert_guard(condition.clone()),
              n,
              s,
              id,
              level + 1,
            )?
          }
          loops::ExitTest::ContinueWhen(Expr::Unary(UnaryOp::Not, stop)) => {
            self.condition(stop, n, s, id, level + 1)?
          }
          loops::ExitTest::ContinueWhen(condition) => {
            let condition = self.condition(condition, n, s, id, level + 1)?;
            format!("not ({condition})")
          }
          loops::ExitTest::BreakWhen(condition) => {
            self.condition(&condition, n, s, id, level + 1)?
          }
        };
        self.line(level + 1, &format!("if {test} then break end"));
        self.iteration_body(body, n, s, id, level + 1, None)?;
        self.line(level, "end");
      }
    }
    Ok(())
  }

  fn factories(&mut self, n: &Node, id: &str, parent_uses_blocks: bool) -> Result<()> {
    if n.body.is_none() {
      self.helpers = true;
      let mut bytes = Vec::new();
      prototype(
        n.f,
        id,
        "basic blocks",
        self.layout,
        self.options,
        &mut bytes,
      )?;
      self.out.push_str(std::str::from_utf8(&bytes)?);
    } else if parent_uses_blocks {
      let up = (0..n.f.signature.upvalues)
        .map(|i| Binding::Value(format!("__lua_up[{i}][1][__lua_up[{i}][2]]")))
        .collect();
      let scope = self.scope(n, up, compatibility_arg(n), false, None);
      self.line(0, &format!("functions[\"{id}\"] = function(__lua_up)"));
      self.line(
        1,
        &format!(
          "return function({}){}",
          params(n, &scope),
          self.function_comment(n)
        ),
      );
      self.body(n, &scope, id, 2)?;
      self.line(1, "end");
      self.line(0, "end");
    }
    for (i, child) in n.children.iter().enumerate() {
      self.factories(child, &id_for(id, i), n.body.is_none())?
    }
    Ok(())
  }
}
// Lua 5.1 may introduce an implicit `arg` in a variadic function. Its
// lexical children inherit the same shadow of the global, unlike a script.
fn compatibility_arg(n: &Node) -> bool {
  n.f.language.implicit_arg && n.f.signature.varargs.is_variadic()
}

const RESERVED: &[&str] = &[
  "H",
  "functions",
  "__lua_env",
  "__lua_setlist",
  "__lua_select",
  "__lua_up",
  "__captured",
  "__lua_main",
  "arg",
];
fn reserved_names(n: &Node) -> HashSet<String> {
  RESERVED
    .iter()
    .chain(&n.globals)
    .map(|s| (*s).to_owned())
    .collect()
}
fn params(n: &Node, s: &Scope) -> String {
  parameter_names(n, s).join(", ")
}
fn parameter_names(n: &Node, s: &Scope) -> Vec<String> {
  let mut params = s.regs[..n.f.signature.parameters as usize].to_vec();
  if n.f.needs_vararg_name() {
    params.push(format!("...{}", s.regs[params.len()]));
  } else if n.f.signature.varargs.is_variadic() {
    params.push("...".into())
  }
  params
}
fn key<'a>(n: &'a Node, k: &Expr) -> Option<&'a str> {
  let Expr::K(i) = k else { return None };
  let s = n.f.constants.get(*i)?.as_string()?;
  n.f.language.field_identifier(s)
}
// Lua 5.3 inserts bitwise operators between comparisons and concatenation.
// The relative order of the earlier dialects' operators stays the same.
const AND_PRECEDENCE: u8 = 2;
const UNARY_PRECEDENCE: u8 = 11;

fn precedence(e: &Expr) -> u8 {
  match e {
    Expr::Binary(op, _, _, _) => match *op {
      "or" => 1,
      "and" => AND_PRECEDENCE,
      "==" | "~=" | "<" | "<=" | ">" | ">=" => 3,
      "|" => 4,
      "~" => 5,
      "&" => 6,
      "<<" | ">>" => 7,
      ".." => 8,
      "+" | "-" => 9,
      "*" | "/" | "//" | "%" => 10,
      "^" => 12,
      _ => unreachable!(),
    },
    Expr::Unary(..) => UNARY_PRECEDENCE,
    _ => 13,
  }
}
fn binary_operands(op: &str, prec: u8) -> ((u8, bool), (u8, bool)) {
  let right_assoc = matches!(op, ".." | "^");
  (
    (prec, right_assoc || prec == 3),
    (
      if op == "^" { UNARY_PRECEDENCE } else { prec },
      !right_assoc && !matches!(op, "and" | "or"),
    ),
  )
}

fn groups_operand(child: u8, level: u8, group_equal: bool) -> bool {
  child < level || (group_equal && child == level)
}

fn operand(e: &Expr, text: String, level: u8, group_equal: bool) -> String {
  // The VM stores negative numbers as constants. In source the minus is
  // a unary operator, so e.g. a negative base must be grouped before '^'.
  let child = if matches!(e, Expr::K(_)) && text.starts_with('-') {
    UNARY_PRECEDENCE
  } else {
    precedence(e)
  };
  if groups_operand(child, level, group_equal) {
    format!("({text})")
  } else {
    text
  }
}

pub(super) const MAX_EXPRESSION_HEIGHT: usize = 256;

pub(super) fn fits_expression(value: &Expr) -> bool {
  // Lua's subexpr parses a left-associative chain in a loop. Charge only
  // for recursive operands and parentheses, while separately bounding
  // the recursive walks over the IR itself. A flat concatenation is
  // right-associative. Allow the chain more levels while leaving room
  // for its enclosing statements under Lua 5.1's 200-level limit.
  fn fits(value: &Expr, nesting: usize, height: usize, concat_levels: usize) -> bool {
    if nesting > 32 || nesting + concat_levels > 96 || height == MAX_EXPRESSION_HEIGHT {
      return false;
    }
    let child = |value: &Expr, extra| fits(value, nesting + extra, height + 1, concat_levels);
    let grouped = |value: &Expr, (level, same)| {
      // A negative numeric constant can render as a unary expression.
      let prec = if matches!(value, Expr::K(_)) {
        UNARY_PRECEDENCE
      } else {
        precedence(value)
      };
      usize::from(groups_operand(prec, level, same))
    };
    match value {
      Expr::Binary(op, left, right, _) => {
        let (l, r) = binary_operands(op, precedence(value));
        child(left, grouped(left, l))
          && if *op == ".." {
            fits(
              right,
              nesting + grouped(right, r),
              height + 1,
              concat_levels + 1,
            )
          } else {
            child(right, 1 + grouped(right, r))
          }
      }
      Expr::Unary(_, value) => child(value, 1 + grouped(value, (UNARY_PRECEDENCE, false))),
      Expr::Field(receiver, key) => {
        child(receiver, usize::from(!is_prefix(receiver))) && child(key, 1)
      }
      Expr::Call(receiver, args, _) | Expr::Method(receiver, _, args, _) => {
        child(receiver, usize::from(!is_prefix(receiver)))
          && args.iter().enumerate().all(|(i, arg)| {
            let grouped = i + 1 == args.len()
              && matches!(arg, Expr::Call(..) | Expr::Method(..) | Expr::Varargs);
            child(arg, 1 + usize::from(grouped))
          })
      }
      Expr::Table { fields, .. } => fields.iter().all(|(key, value)| {
        let grouped =
          key.is_none() && matches!(value, Expr::Call(..) | Expr::Method(..) | Expr::Varargs);
        key.as_ref().is_none_or(|key| child(key, 1)) && child(value, 1 + usize::from(grouped))
      }),
      Expr::SingleResult(value) => child(value, 1),
      Expr::Spread(value) | Expr::RetainedInitializer(value) => child(value, 0),
      _ => true,
    }
  }
  fits(value, 1, 0, 0)
}
// Parentheses capture the current table before evaluating a computed
// key or a right-hand side that can replace the upvalue. Lua 5.4 and
// later already load it before the RHS for non-string constant keys
// and keys in registers. A computed key can still run first.
fn group_upvalue(n: &Node, key: &Expr) -> bool {
  use Expr::*;
  if !n.f.language.uses_environment_upvalue() {
    return false;
  }
  if !n.readable_syntax() || !n.f.compiler.computed_upvalue_keys {
    return true;
  }
  match key {
    Reg(r) | RetainedLocal(r) => n.cells.contains(*r),
    Bool(_) | Nil | Up(_) => false,
    K(i) => !n.f.constants.get(*i).is_some_and(Constant::is_number),
    _ => true,
  }
}

fn is_prefix(e: &Expr) -> bool {
  matches!(
    e,
    Expr::Global(_)
      | Expr::Reg(_)
      | Expr::RetainedLocal(_)
      | Expr::Up(_)
      | Expr::TableUpvalue(_)
      | Expr::Call(..)
      | Expr::Method(..)
      | Expr::Field(..)
  )
}
fn prefix(e: &Expr, s: String) -> String {
  if is_prefix(e) {
    s
  } else {
    format!("({s})")
  }
}
impl<'a> Render<'a> {
  fn new(layout: Layout, options: RenderOptions<'a>, root: &Node) -> Self {
    let signatures = options
      .header
      .filter(|_| root.readable_syntax() && options.generate.naming_mode == NamingMode::Heuristic)
      .map(|header| names::SignatureNames::collect(root, header));
    Self {
      layout,
      options,
      signatures,
      out: String::new(),
      last_indent: None,
      helpers: false,
      env: false,
      setlist: false,
      legacy_args: false,
      choices: None,
    }
  }
}

pub(super) fn write_function(
  layout: Layout,
  root: &Node,
  out: &mut impl Write,
  options: RenderOptions,
  proto: deluac_core::Prototype<'_>,
) -> Result<()> {
  let mut renderer = Render::new(layout, options, root);
  let id = proto.id.to_string();
  renderer.factories(root, &id, false)?;
  let factories = std::mem::take(&mut renderer.out);
  let mut taken = reserved_names(root);
  let up = (0..usize::from(root.f.signature.upvalues))
    .map(|i| {
      if Some(i) == proto.environment {
        return Binding::Value("_ENV".into());
      }
      let name = proto
        .function
        .upvalues
        .get(i)
        .and_then(|raw| root.f.language.field_identifier(raw))
        .filter(|name| root.f.language.can_bind(name))
        .map(str::to_owned)
        .unwrap_or_else(|| format!("upvalue{}", i + 1));
      Binding::Value(allocate(name, &mut taken))
    })
    .collect();
  if root.body.is_some() {
    let scope = renderer.scope(root, up, compatibility_arg(root), false, None);
    renderer.line(
      0,
      &format!(
        "function({}){}",
        params(root, &scope),
        renderer.function_comment(root)
      ),
    );
    renderer.body(root, &scope, &id, 1)?;
    renderer.line(0, "end");
  } else {
    renderer.out = renderer.block_closure(root, &id, &up);
    renderer.out.push('\n');
  }
  // A focused prototype is an expression. Bind any required runtime helpers
  // inside a factory, keeping the original upvalues free in its outer scope.
  let wrapper = renderer.helpers || renderer.env || renderer.setlist || renderer.legacy_args;
  if wrapper {
    writeln!(out, "(function()")?;
    write_runtime(&mut renderer, root, &factories, false, out)?;
    write!(out, "return ")?;
  }
  options.output.write(out, &renderer.out)?;
  if wrapper {
    writeln!(out, "end)()")?;
  }
  Ok(())
}

pub(super) fn write_node(
  layout: Layout,
  root: &Node,
  out: &mut impl Write,
  encoding: RenderOptions,
  selected: Option<RenderSelection<'_>>,
) -> Result<Vec<RenderSite>> {
  let mut r = Render::new(layout, encoding, root);
  r.choices = selected.map(|selected| RenderChoices::new(root, selected));
  r.factories(root, "0", false)?;
  let factories = std::mem::take(&mut r.out);
  let environment = root.f.environment;
  if root.body.is_some() {
    let mut taken = reserved_names(root);
    let up = (0..root.f.signature.upvalues)
      .map(|i| {
        if Some(usize::from(i)) == environment {
          "_ENV".to_owned()
        } else {
          allocate(format!("upvalue{}", i + 1), &mut taken)
        }
      })
      .collect::<Vec<_>>();
    let wrapper = r.helpers || root.f.signature.parameters > 0 || root.native_arg_binding();
    let scope = r.scope(
      root,
      up.iter().cloned().map(Binding::Value).collect(),
      wrapper && compatibility_arg(root),
      false,
      None,
    );
    let unbound = &up[usize::from(environment.is_some())..];
    if !unbound.is_empty() {
      r.line(0, &format!("local {}", unbound.join(", ")))
    }
    if wrapper {
      r.line(
        0,
        &format!("local function __lua_main({})", params(root, &scope)),
      );
      r.body(root, &scope, "0", 1)?;
      r.line(0, "end");
      if !r.helpers {
        r.line(0, "return __lua_main(...)")
      }
    } else {
      r.body(root, &scope, "0", 0)?;
    }
  } else {
    r.env = true;
    let cells = (0..root.f.signature.upvalues)
      .map(|i| {
        if Some(usize::from(i)) == environment {
          "[0] = H.reference(function() return _ENV end, function(v) _ENV = v end)".to_owned()
        } else {
          format!("[{i}] = {{{{}}, 1}}")
        }
      })
      .collect::<Vec<_>>()
      .join(", ");
    r.line(
      0,
      &format!("return H.closure(\"0\", {{{cells}}}, __lua_env(1))(...)"),
    );
  }
  write_runtime(&mut r, root, &factories, root.body.is_some(), out)?;
  encoding.output.write(out, &r.out)?;
  Ok(r.choices.map_or_else(Vec::new, RenderChoices::into_sites))
}

fn write_runtime(
  r: &mut Render<'_>,
  root: &Node,
  factories: &str,
  wrap_main: bool,
  out: &mut impl Write,
) -> Result<()> {
  let uses_env = root.f.language.uses_environment_upvalue();
  let encoding = r.options.output;
  if r.legacy_args {
    writeln!(out, "local __lua_select = select")?;
  }
  if r.env || r.helpers {
    if uses_env {
      writeln!(out, "local function __lua_env() return _ENV end")?;
    } else {
      writeln!(out, "local __lua_env = getfenv")?;
    }
  }
  if r.setlist {
    out.write_all(
      br##"local __lua_setlist
do
  local rawset, select = rawset, select
  function __lua_setlist(t, offset, ...)
    for i = select("#", ...), 1, -1 do rawset(t, offset + i, (select(i, ...))) end
  end
end
"##,
    )?;
  }
  if r.helpers {
    writeln!(out, "local functions, H = {{}}, {{}}")?;
    if wrap_main {
      encoding.write(out, &r.out)?;
      r.out.clear();
      r.line(0, "return __lua_main(...)");
    }
    encoding.write(out, factories)?;
    // Isolate helper locals from script globals such as 'type' and 'unpack'.
    writeln!(out, "do")?;
    if uses_env {
      writeln!(
        out,
        "local unpack, select, rawset = table.unpack, select, rawset"
      )?;
      writeln!(
        out,
        "local setfenv, getfenv = function(f) return f end, __lua_env"
      )?;
    } else {
      writeln!(
        out,
        "local unpack, select, rawset, setfenv, getfenv = unpack, select, rawset, setfenv, getfenv"
      )?;
    }
    out.write_all(include_bytes!("source_runtime.lua"))?;
    if root.f.language.closing_variables {
      out.write_all(include_bytes!("source/closing.lua"))?;
    } else if root.f.language.integer_loops {
      out.write_all(include_bytes!("source/numeric_for.lua"))?;
    }
    writeln!(out, "end\n")?;
  }
  Ok(())
}
