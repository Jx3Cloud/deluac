//! Observe the same normalization, instruction graph and lifting steps used by
//! source rendering. Statements are exposed only as diagnostic text. Their
//! debug representation may change between releases.
use crate::{
  bytecode::{InstructionGraph, NormalizedCode, NormalizedPrototype},
  ir::Node,
  render,
  source::{RenderOptions, SourceOptions},
  Error, Result,
};
use deluac_core::{Chunk, Prototype};
use std::{fmt::Debug, io::Write};

/// Normalized register code for one prototype and all of its descendants.
pub struct Normalized<'a> {
  chunk: &'a Chunk,
  focus: Option<Prototype<'a>>,
  root: NormalizedPrototype<'a>,
  options: SourceOptions,
}

impl<'a> Normalized<'a> {
  /// Select by [Chunk::prototypes] ID, preserving inherited environment bindings.
  pub fn new(chunk: &'a Chunk, id: usize, options: &SourceOptions) -> Result<Self> {
    let focus = if id == 0 {
      None
    } else {
      Some(
        chunk
          .prototypes()
          .nth(id)
          .ok_or(Error::MissingPrototype(id))?,
      )
    };
    let root = match focus {
      None => NormalizedPrototype::from_chunk(chunk)?,
      Some(proto) => NormalizedPrototype::with_environment(
        proto.function,
        proto.environment,
        chunk.layout.number,
        id,
      )?,
    };
    Ok(Self {
      chunk,
      focus,
      root,
      options: *options,
    })
  }

  /// Visit normalized functions in preorder, with their original IDs.
  pub fn codes(&self) -> impl Iterator<Item = (usize, &NormalizedCode<'_>)> {
    let mut pending = vec![&self.root];
    std::iter::from_fn(move || {
      let f = pending.pop()?;
      pending.extend(f.children.iter().rev());
      Some((f.id, &f.code))
    })
  }

  /// Retain each analysis until it is consumed by [Analysis::lift].
  pub fn analyze(&self) -> Analysis<'_> {
    Analysis {
      input: self,
      graphs: self
        .codes()
        .map(|(_, code)| InstructionGraph::for_code(code))
        .collect(),
    }
  }

  /// Recover the statements used for rendering, building one instruction
  /// graph at a time. Use [Self::analyze] to inspect intermediate passes.
  pub fn lift(&self) -> Structured<'_> {
    Structured {
      input: self,
      root: Node::lift_observed(
        &self.root,
        self.options.optimization,
        &self.options.generate.readability,
        None,
        None,
      ),
    }
  }
}

/// Instruction-level control flow and register effects.
pub struct Analysis<'a> {
  input: &'a Normalized<'a>,
  graphs: Vec<InstructionGraph<'a>>,
}

impl<'a> Analysis<'a> {
  pub fn graphs(&self) -> impl Iterator<Item = (usize, &InstructionGraph<'a>)> {
    (self.input.root.id..).zip(&self.graphs)
  }

  /// Structure the analyzed code and observe the passes executed on each body.
  pub fn lift(self, mut observe: impl FnMut(Snapshot<'_>)) -> Structured<'a> {
    let input = self.input;
    let mut trace = Trace {
      graphs: self.graphs.into_iter(),
      observe: &mut observe,
    };
    let root = Node::lift_observed(
      &input.root,
      input.options.optimization,
      &input.options.generate.readability,
      None,
      Some(&mut trace),
    );
    Structured { input, root }
  }
}

/// A diagnostic view of a statement list. Snapshots borrow the live body
/// only for the duration of the observer callback.
pub struct Snapshot<'a> {
  pub id: usize,
  pub pass: &'static str,
  pub before: bool,
  pub count: usize,
  pub statements: &'a dyn Debug,
}

pub(crate) struct Trace<'a, 'b> {
  pub graphs: std::vec::IntoIter<InstructionGraph<'a>>,
  pub observe: &'b mut dyn FnMut(Snapshot<'_>),
}

/// A lifted function with its children, ready for source generation.
pub struct Structured<'a> {
  input: &'a Normalized<'a>,
  root: Node<'a>,
}

impl Structured<'_> {
  /// Inspect top-level statements by function. A missing statement list
  /// means the renderer uses executable basic blocks for that function.
  pub fn visit(&self, mut visit: impl FnMut(usize, Option<(usize, &dyn Debug)>)) {
    let mut pending = vec![&self.root];
    while let Some(node) = pending.pop() {
      pending.extend(node.children.iter().rev());
      visit(
        node.f.id,
        node
          .body
          .as_ref()
          .map(|body| (body.len(), body as &dyn Debug)),
      );
    }
  }

  /// Write the complete script or the selected anonymous function expression.
  pub fn render(&self, out: &mut impl Write) -> Result<()> {
    let input = self.input;
    let options = input.options;
    let style = RenderOptions::resolve(&input.chunk.main, options.encoding, options.generate)?;
    let layout = input.chunk.layout;
    match input.focus {
      Some(proto) => render::write_function(layout, &self.root, out, style, proto),
      None => render::write_node(layout, &self.root, out, style, None).map(|_| ()),
    }
  }
}
