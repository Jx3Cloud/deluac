//! Observe the same normalization, instruction graph and lifting steps used by
//! source rendering. Statements are exposed only as diagnostic text. Their
//! debug representation may change between releases.
use crate::{
  bytecode::{InstructionGraph, NormalizedCode, NormalizedPrototype},
  ir::{LayoutRecovery, Node, Stmt},
  render,
  source::{Header, RenderOptions, SourceOptions},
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

/// Recovery decisions and statement counts for a lifted prototype tree.
/// IDs use the original [Chunk::prototypes] numbering. Counts describe
/// the structured statements before formatting and declaration placement.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct StructureStats {
  /// Includes the selected prototype and all its descendants.
  pub prototypes: usize,
  /// Readable mode kept the layout to preserve lexical scope or a reference's lifetime.
  pub layout_required: Vec<usize>,
  /// Readable mode retried these prototypes with layout preservation.
  /// A retry may still result in a block interpreter.
  pub layout_retries: Vec<usize>,
  /// Prototypes without structured statements.
  pub block_prototypes: Vec<usize>,
  /// Single and multiple assignments, including initializers.
  pub assignments: usize,
  /// Assignments with more than one destination.
  pub parallel_assignments: usize,
  /// Conditional arms, excluding tests evaluated only for their effects.
  pub branches: usize,
  /// Tests with no remaining arm or jump.
  pub discarded_tests: usize,
}

impl Structured<'_> {
  fn visit_nodes(&self, mut visit: impl FnMut(&Node<'_>)) {
    let mut pending = vec![&self.root];
    while let Some(node) = pending.pop() {
      pending.extend(node.children.iter().rev());
      visit(node);
    }
  }

  /// Inspect top-level statements by function. A missing statement list
  /// means the renderer uses executable basic blocks for that function.
  pub fn visit(&self, mut visit: impl FnMut(usize, Option<(usize, &dyn Debug)>)) {
    self.visit_nodes(|node| {
      visit(
        node.f.id,
        node
          .body
          .as_ref()
          .map(|body| (body.len(), body as &dyn Debug)),
      );
    });
  }

  /// Summarize this lift without rendering or reconstructing it again.
  pub fn statistics(&self) -> StructureStats {
    let mut stats = StructureStats::default();
    self.visit_nodes(|node| {
      stats.prototypes += 1;
      match node.layout_recovery {
        Some(LayoutRecovery::Retry) => stats.layout_retries.push(node.f.id),
        Some(LayoutRecovery::Required) => stats.layout_required.push(node.f.id),
        None => {}
      }
      let Some(body) = &node.body else {
        stats.block_prototypes.push(node.f.id);
        return;
      };
      Stmt::visit(body, |stmt| match stmt {
        Stmt::Set(targets, _) => {
          stats.assignments += 1;
          stats.parallel_assignments += usize::from(targets.len() > 1);
        }
        Stmt::If(test, yes, no)
          if yes.is_empty() && no.is_empty() && test.explicit_skip().is_none() =>
        {
          stats.discarded_tests += 1;
        }
        Stmt::If(..) => stats.branches += 1,
        Stmt::ElseIf(arms, _) => stats.branches += arms.len(),
        _ => {}
      });
    });
    stats
  }

  /// Write the complete script or the selected anonymous function expression.
  pub fn render(&self, out: &mut impl Write) -> Result<()> {
    self.render_with_header(out, &Header::default())
  }

  /// Apply declarations only when allocating heuristic names for readable Lua.
  /// The same structured tree can be rendered with different headers.
  pub fn render_with_header(&self, out: &mut impl Write, header: &Header) -> Result<()> {
    let input = self.input;
    let options = input.options;
    let mut style = RenderOptions::resolve(&input.chunk.main, options.encoding, options.generate)?;
    style.header = (!header.is_empty()).then_some(header);
    let layout = input.chunk.layout;
    match input.focus {
      Some(proto) => render::write_function(layout, &self.root, out, style, proto),
      None => render::write_node(layout, &self.root, out, style, None).map(|_| ()),
    }
  }
}
