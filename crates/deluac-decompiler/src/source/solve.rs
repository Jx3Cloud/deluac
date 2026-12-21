use super::{EncodingOptions, OptimizationLevel, RenderOptions};
use crate::bytecode::NormalizedPrototype;
use crate::func::{Chunk, Function, Layout};
use crate::ir::{AssignmentWindowRecovery, LiftAlternatives, LiftOptions, Node};
use crate::render::{write_node, RenderSelection, RenderSite};
use crate::{Error, Result, SolveError};
use std::collections::{BTreeMap, HashSet};

const COMPILATION_BUDGET: usize = 32;
const RENDER_BUDGET: usize = 4 * COMPILATION_BUDGET;
const COMPOSED_RENDER_TRIALS: usize = 2;
const ITERATION_SCOPE_RENDER_BUDGET: usize = 32;

pub struct SolvedSource {
  pub source: Vec<u8>,
  pub compiled: Chunk,
  pub attempts: usize,
  pub solved: bool,
}

fn differing_functions(original: &Function, compiled: &Function) -> HashSet<String> {
  fn visit(
    original: &Function,
    compiled: &Function,
    path: &str,
    differences: &mut HashSet<String>,
  ) {
    if !original.same_prototype_code(compiled) {
      differences.insert(path.to_owned());
    }
    for (index, (a, b)) in original.children.iter().zip(&compiled.children).enumerate() {
      visit(a, b, &format!("{path}.{index}"), differences);
    }
  }
  let mut differences = HashSet::new();
  visit(original, compiled, "0", &mut differences);
  differences
}

// A child can execute the original instructions against different
// upvalues when its parent's register allocation or CLOSEs change.
// Replace a whole subtree at a time. Independent siblings can still
// improve below a parent that already matches and stays unchanged.
fn verified_changes(original: &Function, previous: &Function, candidate: &Function) -> bool {
  fn same_tree(a: &Function, b: &Function) -> bool {
    a.same_prototype_code(b)
      && a
        .children
        .iter()
        .zip(&b.children)
        .all(|(a, b)| same_tree(a, b))
  }
  if !original.same_prototype_code(candidate) {
    return same_tree(previous, candidate);
  }
  if !previous.same_prototype_code(candidate) {
    return same_tree(original, candidate);
  }
  original
    .children
    .iter()
    .zip(&previous.children)
    .zip(&candidate.children)
    .all(|((original, previous), candidate)| verified_changes(original, previous, candidate))
}

fn has_capture_scope(node: &Node<'_>, path: &str, differences: &HashSet<String>) -> bool {
  (differences.contains(path) && node.has_explicit_close)
    || node
      .children
      .iter()
      .enumerate()
      .any(|(index, child)| has_capture_scope(child, &format!("{path}.{index}"), differences))
}

/// Enumerate assignments in order of increasing changes to the default layout.
fn layouts(sites: usize) -> impl Iterator<Item = Vec<usize>> {
  (1..=sites).flat_map(move |count| {
    std::iter::successors(Some((0..count).collect::<Vec<_>>()), move |layout| {
      let last = (0..count).rfind(|&index| layout[index] < sites - count + index)?;
      let mut next = layout.clone();
      let start = next[last] + 1;
      for (position, slot) in next[last..].iter_mut().enumerate() {
        *slot = start + position;
      }
      Some(next)
    })
  })
}

/// Search the renderer's layout choices against an executable roundtrip.
/// A failure of the initial compilation returns [SolveError::Compiler].
/// Rejected candidates count against the search budget and are skipped.
pub fn solve_roundtrip<E>(
  original: &Chunk,
  compile: impl FnMut(&[u8]) -> std::result::Result<Chunk, E>,
) -> std::result::Result<SolvedSource, SolveError<E>> {
  solve_roundtrip_with_encoding(original, EncodingOptions::default(), compile)
}

/// Search and verify source layouts in the selected file encoding.
pub fn solve_roundtrip_with_encoding<E>(
  original: &Chunk,
  encoding: EncodingOptions,
  compile: impl FnMut(&[u8]) -> std::result::Result<Chunk, E>,
) -> std::result::Result<SolvedSource, SolveError<E>> {
  solve_roundtrip_with_options(
    original,
    encoding,
    &super::GenerateOptions::default(),
    compile,
  )
}

/// Search at round-trip optimization, using the same style for every compiler trial.
pub fn solve_roundtrip_with_options<E>(
  original: &Chunk,
  encoding: EncodingOptions,
  generate: &super::GenerateOptions,
  mut compile: impl FnMut(&[u8]) -> std::result::Result<Chunk, E>,
) -> std::result::Result<SolvedSource, SolveError<E>> {
  let encoding = RenderOptions::resolve(&original.main, encoding, *generate)?;
  let main = NormalizedPrototype::from_chunk(original)?;
  let root = Node::lift_observed(
    &main,
    OptimizationLevel::Roundtrip,
    &generate.readability,
    None,
    None,
  );
  let initial = render(original.layout, &root, &[], encoding)?;
  let compiled = compile(&initial.source).map_err(SolveError::Compiler)?;
  if original.version() != compiled.version() {
    return Err(
      Error::VersionMismatch {
        expected: original.version(),
        actual: compiled.version(),
      }
      .into(),
    );
  }
  let result = SolvedSource {
    source: initial.source,
    compiled,
    attempts: 0,
    solved: false,
  };
  if !original.layout.same_number_model(result.compiled.layout) {
    return Ok(result);
  }
  let mut search = Search::new(original, root, encoding, compile, result);
  if search.differences.is_empty() {
    return Ok(search.result);
  }
  search.run(initial.sites)?;
  search.try_assignment_windows(AssignmentWindowRecovery::StagedResults)?;
  search.try_assignment_windows(AssignmentWindowRecovery::Disabled)?;
  search.try_lexical_goto_closes()?;
  Ok(search.result)
}

struct Rendered {
  source: Vec<u8>,
  sites: Vec<RenderSite>,
}

fn render(
  layout: Layout,
  root: &Node<'_>,
  selected: &[RenderSite],
  encoding: RenderOptions,
) -> Result<Rendered> {
  render_selection(layout, root, selected, encoding, false)
}

fn render_selection(
  layout: Layout,
  root: &Node<'_>,
  selected: &[RenderSite],
  encoding: RenderOptions,
  iteration_scopes: bool,
) -> Result<Rendered> {
  let mut source = Vec::new();
  let sites = write_node(
    layout,
    root,
    &mut source,
    encoding,
    Some(RenderSelection {
      sites: selected,
      iteration_scopes,
    }),
  )?;
  Ok(Rendered { source, sites })
}

struct Search<'a, Compile> {
  original: &'a Chunk,
  encoding: RenderOptions<'a>,
  compile: Compile,
  // Only verified changes can replace the source and its compiled chunk.
  // A more speculative partial match can still guide the next trial.
  result: SolvedSource,
  partial: Option<Vec<u8>>,
  differences: HashSet<String>,
  root: Node<'a>,
  lift_options: LiftAlternatives,
  selected: Vec<RenderSite>,
  lifted_sources: HashSet<Vec<u8>>,
}

impl<'a, E, Compile: FnMut(&[u8]) -> std::result::Result<Chunk, E>> Search<'a, Compile> {
  fn new(
    original: &'a Chunk,
    root: Node<'a>,
    encoding: RenderOptions<'a>,
    compile: Compile,
    result: SolvedSource,
  ) -> Self {
    Self {
      original,
      root,
      encoding,
      compile,
      differences: differing_functions(&original.main, &result.compiled.main),
      result,
      partial: None,
      lift_options: LiftAlternatives::new(),
      selected: Vec::new(),
      lifted_sources: HashSet::new(),
    }
  }

  fn current_source(&self) -> &[u8] {
    self.partial.as_deref().unwrap_or(&self.result.source)
  }

  fn run(&mut self, mut sites: Vec<RenderSite>) -> Result<()> {
    // Try terminal assignments before searching renderer layouts. Keep the
    // prototype tree only when its exact matches improve.
    let terminal = self.alternative_lift(|options| options.terminal_assignments = true);
    if let Some(replacement) = self.try_full_lift(terminal, None)? {
      sites = replacement;
    }
    if self.differences.is_empty() {
      return Ok(());
    }
    let unselected_source = self.current_source().to_vec();
    self.search_renderer(sites)?;
    if self.root.f.language.goto_keyword && self.can_compile() && !self.differences.is_empty() {
      let alternate = self.alternative_lift(|options| options.prefer_labels = true);
      self.try_full_lift(alternate, Some(&unselected_source))?;
    }
    self.try_scope_and_lifetime_lifts(&unselected_source)?;
    self.search_composed_lifts()?;
    self.search_iteration_scopes()
  }

  fn lift(&self, choices: &LiftAlternatives) -> Node<'a> {
    Node::lift_observed(
      self.root.f,
      OptimizationLevel::Roundtrip,
      &self.encoding.generate.readability,
      Some((choices, "0")),
      None,
    )
  }

  fn alternative_lift(&self, update: impl Fn(&mut LiftOptions)) -> LiftAlternatives {
    let mut candidate = self.lift_options.clone();
    for prototype in &self.differences {
      update(candidate.entry(prototype.clone()).or_default());
    }
    candidate
  }

  fn can_compile(&self) -> bool {
    self.result.attempts < COMPILATION_BUDGET
  }

  // A goto can skip the CLOSE that marks a source scope. The actual
  // open upvalue may outlive this boundary. Only keep this interpretation
  // when the compiler reproduces every instruction and binding.
  fn try_lexical_goto_closes(&mut self) -> Result<()> {
    if self.can_compile()
      && self.root.f.language.closing_variables
      && !self.differences.is_empty()
      && has_capture_scope(&self.root, "0", &self.differences)
    {
      let options = self.alternative_lift(|settings| settings.lexical_goto_closes = true);
      let alternate = self.lift(&options);
      let Rendered { source, .. } = render(self.original.layout, &alternate, &[], self.encoding)?;
      self.try_source_if(source, HashSet::is_empty);
    }
    Ok(())
  }

  fn try_source(&mut self, source: Vec<u8>, required: Option<&str>) -> bool {
    self.try_source_if(source, |next| {
      required.is_none_or(|prototype| !next.contains(prototype))
    })
  }

  fn try_source_if(
    &mut self,
    source: Vec<u8>,
    accept: impl FnOnce(&HashSet<String>) -> bool,
  ) -> bool {
    if !self.can_compile() || source == self.current_source() {
      return false;
    }
    self.result.attempts += 1;
    let Ok(compiled) = (self.compile)(&source) else {
      return false;
    };
    if self.original.version() != compiled.version()
      || !self.original.layout.same_number_model(compiled.layout)
    {
      return false;
    }
    let next = differing_functions(&self.original.main, &compiled.main);
    if next.len() >= self.differences.len() || !next.is_subset(&self.differences) || !accept(&next)
    {
      return false;
    }
    if next.is_empty()
      || verified_changes(
        &self.original.main,
        &self.result.compiled.main,
        &compiled.main,
      )
    {
      self.partial = None;
      self.result.source = source;
      self.result.compiled = compiled;
      self.result.solved = next.is_empty();
    } else {
      self.partial = Some(source);
    }
    self.differences = next;
    true
  }

  fn try_full_lift(
    &mut self,
    choices: LiftAlternatives,
    original_layout_source: Option<&[u8]>,
  ) -> Result<Option<Vec<RenderSite>>> {
    let alternate = self.lift(&choices);
    let Rendered { source, sites } = render(self.original.layout, &alternate, &[], self.encoding)?;
    if original_layout_source.is_some_and(|baseline| source == baseline)
      || !self.lifted_sources.insert(source.clone())
      || !self.try_source(source, None)
    {
      return Ok(None);
    }
    self.root = alternate;
    self.lift_options = choices;
    self.selected.clear();
    Ok(Some(sites))
  }

  fn search_renderer(&mut self, sites: Vec<RenderSite>) -> Result<()> {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for choice in sites {
      if self.differences.contains(choice.prototype()) {
        groups
          .entry(choice.prototype().to_owned())
          .or_default()
          .push(choice);
      }
    }
    let mut renders_left = RENDER_BUDGET;
    for (prototype, sites) in groups {
      if !self.can_compile() || renders_left == 0 || self.differences.is_empty() {
        break;
      }
      if !self.differences.contains(&prototype) {
        continue;
      }
      // Different selections can produce the same source if a layout
      // hides an inner choice. The acceptance target fixes this cache.
      let mut seen = HashSet::new();
      for choices in layouts(sites.len()).take(renders_left) {
        if !self.can_compile() {
          break;
        }
        renders_left -= 1;
        let mut trial = self.selected.clone();
        trial.extend(choices.into_iter().map(|position| sites[position].clone()));
        let Rendered { source, .. } =
          render(self.original.layout, &self.root, &trial, self.encoding)?;
        if source != self.current_source()
          && seen.insert(source.clone())
          && self.try_source(source, Some(&prototype))
        {
          self.selected = trial;
          break;
        }
      }
    }
    Ok(())
  }

  fn search_iteration_scopes(&mut self) -> Result<()> {
    if self.differences.is_empty() || !self.can_compile() {
      return Ok(());
    }
    let layout = self.original.layout;
    let initial = render_selection(layout, &self.root, &self.selected, self.encoding, true)?;
    let mut groups = BTreeMap::<String, Vec<RenderSite>>::new();
    for site in initial.sites {
      if site.reuses_iteration_locals() && self.differences.contains(site.prototype()) {
        let group = groups.entry(site.prototype().to_owned()).or_default();
        if !group.contains(&site) {
          group.push(site);
        }
      }
    }

    let mut remaining = ITERATION_SCOPE_RENDER_BUDGET;
    for (prototype, loops) in groups {
      let mut seen = HashSet::new();
      'rebindings: for choices in layouts(loops.len()) {
        if remaining == 0 || !self.can_compile() {
          return Ok(());
        }
        let mut rebinding = self.selected.clone();
        rebinding.extend(choices.into_iter().map(|index| loops[index].clone()));
        remaining -= 1;
        // Scope exits depend on the locals still bound after reclassifying
        // the iterator slots. Discover them with those rebindings in effect.
        let Rendered { sites, .. } =
          render_selection(layout, &self.root, &rebinding, self.encoding, true)?;
        let exits: Vec<_> = sites
          .into_iter()
          .filter(|site| site.prototype() == prototype && site.shortens_iteration_scope())
          .collect();
        for choices in layouts(exits.len()) {
          if remaining == 0 || !self.can_compile() {
            return Ok(());
          }
          let mut trial = rebinding.clone();
          trial.extend(choices.into_iter().map(|index| exits[index].clone()));
          remaining -= 1;
          let Rendered { source, .. } =
            render_selection(layout, &self.root, &trial, self.encoding, true)?;
          if seen.insert(source.clone()) && self.try_source(source, Some(&prototype)) {
            self.selected = trial;
            break 'rebindings;
          }
        }
      }
    }
    Ok(())
  }

  fn try_scope_and_lifetime_lifts(&mut self, unselected_source: &[u8]) -> Result<()> {
    // Search a different lexical start after ordinary renderer choices.
    // A newly scoped capture must preserve the existing exact matches.
    if self.can_compile() && has_capture_scope(&self.root, "0", &self.differences) {
      let alternate = self.alternative_lift(|options| options.capture_scopes = true);
      self.try_full_lift(alternate, Some(unselected_source))?;
    }
    // A later allocation can reveal a local that remains in scope.
    if self.can_compile() && !self.differences.is_empty() {
      let alternate = self.alternative_lift(|options| options.register_lifetimes = true);
      self.try_full_lift(alternate, Some(unselected_source))?;
    }
    Ok(())
  }

  fn search_composed_lifts(&mut self) -> Result<()> {
    for (terminal, capture, lifetime) in [
      (true, false, true),
      (false, true, true),
      (true, true, false),
      (true, true, true),
    ] {
      if self.differences.is_empty() || !self.can_compile() {
        break;
      }
      if capture && !has_capture_scope(&self.root, "0", &self.differences) {
        continue;
      }
      let options = self.alternative_lift(|settings| {
        *settings = LiftOptions {
          terminal_assignments: terminal,
          capture_scopes: capture,
          register_lifetimes: lifetime,
          ..*settings
        };
      });
      let alternate = self.lift(&options);
      // A different lift can move a statement's ordinal within its prototype.
      // Keep only choices whose original lift settings the candidate preserves.
      let selected = self
        .selected
        .iter()
        .filter(|site| !self.differences.contains(site.prototype()))
        .cloned()
        .collect();
      if let Some(selected) = self.try_composed_layout(&alternate, selected)? {
        self.root = alternate;
        self.lift_options = options;
        self.selected = selected;
      }
    }
    Ok(())
  }

  fn try_assignment_windows(&mut self, recovery: AssignmentWindowRecovery) -> Result<()> {
    if self.differences.is_empty() || !self.can_compile() {
      return Ok(());
    }
    // Keep verified prototypes and try narrower assignment recovery
    // only where the default operand reconstruction still differs.
    let choices = self.alternative_lift(|options| options.assignment_windows = recovery);
    let alternate = self.lift(&choices);
    let selected = self
      .selected
      .iter()
      .filter(|site| !self.differences.contains(site.prototype()))
      .cloned()
      .collect();
    if let Some(selected) = self.try_composed_layout(&alternate, selected)? {
      self.root = alternate;
      self.lift_options = choices;
      self.selected = selected;
    }
    Ok(())
  }

  fn try_composed_layout(
    &mut self,
    alternate: &Node<'_>,
    selected: Vec<RenderSite>,
  ) -> Result<Option<Vec<RenderSite>>> {
    let Rendered { source, sites } =
      render(self.original.layout, alternate, &selected, self.encoding)?;
    if source == self.current_source() {
      return Ok(None);
    }
    if self.lifted_sources.insert(source.clone()) && self.try_source(source, None) {
      return Ok(Some(selected));
    }

    // An alternate lift can expose a layout choice absent from the
    // original tree. Try a bounded number of those choices on this lift.
    let sites: Vec<_> = sites
      .into_iter()
      .filter(|choice| self.differences.contains(choice.prototype()))
      .take(COMPOSED_RENDER_TRIALS)
      .collect();
    for choice in sites {
      if !self.can_compile() {
        break;
      }
      let mut trial = selected.clone();
      trial.push(choice.clone());
      let Rendered { source, .. } = render(self.original.layout, alternate, &trial, self.encoding)?;
      if source != self.current_source()
        && self.lifted_sources.insert(source.clone())
        && self.try_source(source, Some(choice.prototype()))
      {
        return Ok(Some(trial));
      }
    }
    Ok(None)
  }
}

#[cfg(all(test, feature = "lua51"))]
mod tests {
  use super::*;
  use crate::TestResult;
  use deluac_vm::mlua::Lua;
  use std::cell::Cell;

  #[test]
  fn capture_search_uses_close_instructions_and_skips_extended_list_offsets() -> TestResult {
    let lua = Lua::new();
    let bytes = lua.load("return {1, 2}").into_function()?.dump(true);
    let mut chunk = Chunk::decode(&bytes)?;
    let list = chunk
      .main
      .code
      .iter()
      .position(|word| word & 63 == 34)
      .unwrap();
    chunk.main.code[list] &= !(511 << 14);
    // SETLIST takes this word as an offset. Its low bits also encode CLOSE.
    chunk.main.code.insert(list + 1, 35);
    let main = NormalizedPrototype::from_chunk(&chunk)?;
    let root = Node::lift(&main, OptimizationLevel::Roundtrip);
    assert!(!has_capture_scope(
      &root,
      "0",
      &HashSet::from(["0".to_owned()])
    ));

    let bytes = lua
      .load(
        r#"
      function Make()
        local result
        do
          local value = 1
          result = function() return value end
        end
        return result
      end
    "#,
      )
      .into_function()?
      .dump(true);
    let chunk = Chunk::decode(&bytes)?;
    let main = NormalizedPrototype::from_chunk(&chunk)?;
    let root = Node::lift(&main, OptimizationLevel::Roundtrip);
    assert!(has_capture_scope(
      &root,
      "0",
      &HashSet::from(["0.0".to_owned()])
    ));
    Ok(())
  }

  #[test]
  fn a_layout_site_selects_the_same_statement_in_an_independent_lift() -> TestResult {
    let lua = Lua::new();
    // Both prototypes have the same choice of where to bind the
    // receiver. Selecting one site must leave the other untouched.
    let bytes = lua
      .load(
        r#"
    function Select(receiver, key)
      local target = receiver:get()
      target.value = key
      while true do
        local ok
        key, ok = fetch(key)
        if ok then return key end
      end
    end
    function Other(receiver, key)
      local target = receiver:get()
      target.value = key
      while true do
        local ok
        key, ok = fetch(key)
        if ok then return key end
      end
    end
    "#,
      )
      .into_function()?
      .dump(true);
    let chunk = Chunk::decode(&bytes)?;
    let main = NormalizedPrototype::from_chunk(&chunk)?;
    let first = Node::lift(&main, OptimizationLevel::Roundtrip);
    let second = Node::lift(&main, OptimizationLevel::Roundtrip);
    let encoding = RenderOptions::new(&chunk.main, EncodingOptions::default());
    let defaults = render(chunk.layout, &first, &[], encoding)?;
    assert_eq!(
      defaults.sites,
      render(chunk.layout, &second, &[], encoding)?.sites
    );
    let (_, other) = std::str::from_utf8(&defaults.source)?
      .split_once("function Other")
      .expect("fixture should render the second prototype as a global function");
    let mut exercised = false;
    for site in defaults
      .sites
      .iter()
      .filter(|site| site.prototype() == "0.0")
    {
      let selected = std::slice::from_ref(site);
      let first_source = render(chunk.layout, &first, selected, encoding)?.source;
      if first_source != defaults.source {
        assert_eq!(
          first_source,
          render(chunk.layout, &second, selected, encoding)?.source
        );
        assert!(first_source.ends_with(other.as_bytes()));
        exercised = true;
      }
    }
    assert!(
      exercised,
      "the fixture should expose an alternative in its first prototype"
    );
    Ok(())
  }

  #[test]
  fn a_child_match_under_a_differing_parent_only_guides_the_search() -> TestResult {
    let lua = Lua::new();
    let compile = |source: &[u8]| -> deluac_vm::Result<Chunk> {
      Ok(Chunk::decode(
        &lua.load(source).into_function()?.dump(true),
      )?)
    };
    let goal = b"local n=2 return function() return n end";
    let baseline = b"local n=3 return function() return n-1 end";
    let child_only = b"local n=3 return function() return n end";
    let original = compile(goal)?;
    let main = NormalizedPrototype::from_chunk(&original)?;
    let mut search = Search::new(
      &original,
      Node::lift(&main, OptimizationLevel::Roundtrip),
      RenderOptions::new(&original.main, EncodingOptions::default()),
      compile,
      SolvedSource {
        source: baseline.to_vec(),
        compiled: compile(baseline)?,
        attempts: 0,
        solved: false,
      },
    );
    assert_eq!(search.differences.len(), 2);
    let parent_only = compile(b"local n=2 return function() return n-1 end")?;
    assert!(!verified_changes(
      &original.main,
      &search.result.compiled.main,
      &parent_only.main
    ));

    // Restoring the exact child alone would change the result from 2 to 3.
    let value = |source: &[u8]| {
      lua
        .load(source)
        .eval::<deluac_vm::mlua::Function>()?
        .call::<_, i32>(())
    };
    assert!(search.try_source(child_only.to_vec(), Some("0.0")));
    assert_eq!(search.differences, HashSet::from(["0".to_owned()]));
    assert_eq!(value(search.current_source())?, 3);
    assert_eq!(value(&search.result.source)?, 2);
    assert_eq!(search.result.source, baseline);
    assert_eq!(
      differing_functions(&original.main, &search.result.compiled.main).len(),
      2
    );
    assert!(!search.result.solved);

    assert!(search.try_source(goal.to_vec(), Some("0")));
    assert_eq!(search.result.source, goal);
    assert!(differing_functions(&original.main, &search.result.compiled.main).is_empty());
    assert!(search.result.solved);
    assert_eq!(search.result.attempts, 2);
    Ok(())
  }

  #[test]
  fn rejected_candidates_count_toward_the_shared_compilation_budget() -> TestResult {
    let lua = Lua::new();
    let original = Chunk::decode(&lua.load("return 0").into_function()?.dump(true))?;
    let compiled = Chunk::decode(&lua.load("return 1").into_function()?.dump(true))?;
    let calls = Cell::new(0);
    let main = NormalizedPrototype::from_chunk(&original)?;
    let mut search = Search::new(
      &original,
      Node::lift(&main, OptimizationLevel::Roundtrip),
      RenderOptions::new(&original.main, EncodingOptions::default()),
      |_: &[u8]| {
        calls.set(calls.get() + 1);
        Err("candidate did not compile")
      },
      SolvedSource {
        source: b"return 1".to_vec(),
        compiled,
        attempts: COMPILATION_BUDGET - 1,
        solved: false,
      },
    );

    assert!(!search.try_source(b"return 2".to_vec(), Some("0")));
    assert!(!search.try_source(b"return 3".to_vec(), None));
    assert_eq!(calls.get(), 1);
    assert_eq!(search.result.attempts, COMPILATION_BUDGET);
    assert_eq!(search.result.source, b"return 1");
    Ok(())
  }
}
