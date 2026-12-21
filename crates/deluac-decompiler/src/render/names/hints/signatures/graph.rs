//! Keep just the value links needed by signatures. A slot is identified by its
//! prototype and lexical owner, including when it is read from a nested closure.
use super::super::{global_name, key, range, Binding, Capture, Expr, Node, Registers, Stmt};
use std::collections::HashMap;
use Expr::*;

#[derive(Clone, Copy, Default)]
pub(super) enum Value<'a> {
  #[default]
  Unknown,
  Table,
  Local(usize),
  Global(&'a str),
  Member(usize),
  Function(usize),
  Result(usize, usize),
}

#[derive(Default)]
pub(super) struct List<'a> {
  pub values: Vec<Value<'a>>,
  pub open: bool,
}

impl<'a> List<'a> {
  pub fn at(&self, index: usize) -> Value<'a> {
    if let Some(value) = self.values.get(index) {
      return *value;
    }
    if let Some(Value::Result(call, _)) = self.values.last().filter(|_| self.open) {
      return Value::Result(*call, index + 1 - self.values.len());
    }
    Value::Unknown
  }
}

pub(super) struct CallSite<'a> {
  pub target: Value<'a>,
  pub method: Option<&'a str>,
  pub args: List<'a>,
}

#[derive(Default)]
pub(super) struct Function<'a> {
  pub params: Vec<usize>,
  pub exits: Vec<List<'a>>,
}

#[derive(Clone, Copy, Default)]
pub(super) enum Definition<'a> {
  #[default]
  Unset,
  Input,
  Single(Value<'a>),
  Unstable,
}

#[derive(Default)]
pub(super) struct Graph<'a> {
  pub slots: HashMap<(usize, Binding), usize>,
  pub definitions: Vec<Definition<'a>>,
  pub fields: Vec<(Value<'a>, &'a str)>,
  pub calls: Vec<CallSite<'a>>,
  pub functions: HashMap<usize, Function<'a>>,
  pub stores: Vec<(Value<'a>, Value<'a>)>,
}

struct Frame<'a, 'g> {
  graph: &'g mut Graph<'a>,
  node: &'a Node<'a>,
  scopes: Vec<(Registers, *const Stmt)>,
  upvalues: Vec<Value<'a>>,
}

impl<'a> Graph<'a> {
  pub fn visit(&mut self, node: &'a Node<'a>, upvalues: Vec<Value<'a>>) {
    let Some(body) = node.body.as_deref() else {
      return;
    };
    if self.functions.contains_key(&node.f.id) {
      return;
    }
    let mut frame = Frame {
      graph: self,
      node,
      scopes: Vec::new(),
      upvalues,
    };
    let params = (0..usize::from(node.f.signature.parameters))
      .map(|r| {
        let id = frame.slot(r);
        if node.parameter_names.unchanged.contains(r) {
          frame.define(id, Definition::Input);
        } else {
          frame.define(id, Definition::Unstable);
        }
        id
      })
      .collect();
    frame.graph.functions.insert(
      node.f.id,
      Function {
        params,
        exits: Vec::new(),
      },
    );
    frame.block(body);
  }
}

impl<'a> Frame<'a, '_> {
  fn slot(&mut self, r: usize) -> usize {
    let binding = Binding::in_scope(&self.scopes, r);
    *self
      .graph
      .slots
      .entry((self.node.f.id, binding))
      .or_insert_with(|| {
        let id = self.graph.definitions.len();
        let unstable = (self.node.written_captures | self.node.cells).contains(r)
          || self.node.environments.contains(&Capture::Local(r));
        self.graph.definitions.push(if unstable {
          Definition::Unstable
        } else {
          Definition::Unset
        });
        id
      })
  }

  fn define(&mut self, id: usize, value: Definition<'a>) {
    let previous = &mut self.graph.definitions[id];
    *previous = if matches!(previous, Definition::Unset) {
      value
    } else {
      Definition::Unstable
    };
  }

  fn upvalue(&self, i: usize) -> Value<'a> {
    self.upvalues.get(i).copied().unwrap_or_default()
  }

  fn list(&mut self, values: &'a [Expr]) -> List<'a> {
    List {
      values: values.iter().map(|expr| self.value(expr)).collect(),
      open: matches!(values.last(), Some(Spread(_))),
    }
  }

  fn value(&mut self, expr: &'a Expr) -> Value<'a> {
    match expr {
      Reg(r) | RetainedLocal(r) => return Value::Local(self.slot(*r)),
      Up(i) | TableUpvalue(i) => return self.upvalue(*i),
      Global(k) => {
        return global_name(self.node.f, *k)
          .map(Value::Global)
          .unwrap_or_default()
      }
      Field(owner, field) => {
        let owner = self.value(owner);
        if let Some(name) = key(self.node, field) {
          let id = self.graph.fields.len();
          self.graph.fields.push((owner, name));
          return Value::Member(id);
        }
        self.value(field);
      }
      Closure {
        prototype,
        captures,
        ..
      } => {
        if let Some(child) = self.node.children.get(*prototype) {
          let upvalues = captures
            .iter()
            .map(|cap| match cap {
              Capture::Local(r) => Value::Local(self.slot(*r)),
              Capture::Up(i) => self.upvalue(*i),
            })
            .collect();
          self.graph.visit(child, upvalues);
          return Value::Function(child.f.id);
        }
      }
      Call(target, args, _) | Method(target, _, args, _) => {
        let target = self.value(target);
        let args = self.list(args);
        let method = if let Method(_, name, ..) = expr {
          Some(name.as_str())
        } else {
          None
        };
        let id = self.graph.calls.len();
        self.graph.calls.push(CallSite {
          target,
          method,
          args,
        });
        return Value::Result(id, 0);
      }
      SingleResult(inner) | Spread(inner) | RetainedInitializer(inner) => return self.value(inner),
      Unary(_, input) => {
        self.value(input);
      }
      Binary(_, a, b, _) => {
        self.value(a);
        self.value(b);
      }
      Table { fields, .. } => {
        for (k, v) in fields {
          if let Some(k) = k {
            self.value(k);
          }
          self.value(v);
        }
        return Value::Table;
      }
      _ => {}
    }
    Value::Unknown
  }

  fn block(&mut self, body: &'a [Stmt]) {
    for stmt in body {
      match stmt {
        Stmt::Set(to, values) => {
          let mut inputs = self.list(values);
          // A fixed-result CALL expands in an assignment even without Spread.
          inputs.open = values
            .last()
            .is_some_and(super::super::AssignedValue::expands);
          for (i, lhs) in to.iter().enumerate() {
            let value = inputs.at(i);
            match self.value(lhs) {
              Value::Local(id) => self.define(id, Definition::Single(value)),
              target @ (Value::Global(_) | Value::Member(_)) => {
                self.graph.stores.push((target, value))
              }
              _ => {}
            }
          }
        }
        Stmt::Locals(slots, inner, _) => {
          if let Some(first) = inner.first() {
            self.scopes.push((*slots, first));
            self.block(inner);
            self.scopes.pop();
          }
        }
        Stmt::For(r, bounds, inner, _) | Stmt::Each(r, _, bounds, inner, _) => {
          self.list(bounds);
          let count = if let Stmt::Each(_, n, ..) = stmt {
            *n
          } else {
            1
          };
          let slots = range(*r, *r + count);
          self.scopes.push((slots, stmt));
          for r in slots.iter() {
            let id = self.slot(r);
            self.define(id, Definition::Unstable);
          }
          self.block(inner);
          self.scopes.pop();
        }
        Stmt::Call { expression, .. } => {
          self.value(expression);
        }
        Stmt::List(_, _, values) => {
          self.list(values);
        }
        Stmt::Return { values, .. } => {
          let list = self.list(values);
          self
            .graph
            .functions
            .get_mut(&self.node.f.id)
            .unwrap()
            .exits
            .push(list);
        }
        Stmt::If(c, a, b) | Stmt::While(a, c, b, _) => {
          self.value(c);
          self.block(a);
          self.block(b);
        }
        Stmt::ElseIf(arms, tail) => {
          for (c, arm) in arms {
            self.value(c);
            self.block(arm);
          }
          self.block(tail);
        }
        Stmt::Repeat(inner, c, ..) => {
          self.block(inner);
          self.value(c);
        }
        _ => {}
      }
    }
  }
}
