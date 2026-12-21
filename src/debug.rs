//! Stage diagnostics are opt-in. Retain graphs and format statement snapshots
//! only for this path, leaving ordinary decompilation and solving streaming.
use crate::{
  args::{Args, Color, DebugArgs, Detail, Format, Settings, Stage},
  input, prototypes,
};
use anyhow::Result;
use deluac_core::{
  bytecode::{fields, InstructionGraph, NormalizedCode},
  listing, Chunk, Prototype,
};
use deluac_decompiler::inspection::Normalized;
use serde_json::{json, Value};
use std::{
  fmt::{Debug, Write as _},
  io::{self, IsTerminal, Write},
  process::ExitCode,
  time::{Duration, Instant},
};

struct Report {
  dumps: Vec<(String, Vec<u8>)>,
  timings: Vec<(Stage, Duration)>,
}

impl Report {
  fn add(&mut self, label: impl Into<String>, text: impl Into<Vec<u8>>) {
    self.dumps.push((label.into(), text.into()));
  }

  fn record(&mut self, stage: Stage, start: Instant) {
    self.timings.push((stage, start.elapsed()));
  }

  fn write(self, args: &Args, out: &mut impl Write) -> Result<ExitCode> {
    let debug = &args.debug;
    if args.format == Format::Json {
      let mut dumps = Vec::new();
      for (label, bytes) in self.dumps {
        dumps.push(json!({"label":label, "text":std::str::from_utf8(&bytes)?}));
      }
      let mut report = json!({"stopAfter":debug.stop_after.name(), "dumps":dumps});
      if debug.timing {
        let mut timings = json!({});
        for (stage, duration) in self.timings {
          timings[stage.name()] = Value::from(duration.as_secs_f64() * 1000.0);
        }
        report["timingMs"] = timings;
      }
      writeln!(out, "{report}")?;
    } else {
      let color = match debug.color.unwrap_or(Color::Auto) {
        Color::Auto => {
          args.output.as_deref().is_none_or(input::stdin) && io::stdout().is_terminal()
        }
        Color::Always => true,
        Color::Never => false,
      };
      let heading = |label: &str| {
        if color {
          format!("\x1b[1;36m===== {label} =====\x1b[0m")
        } else {
          format!("===== {label} =====")
        }
      };
      for (label, bytes) in self.dumps {
        writeln!(out, "{}", heading(&label))?;
        out.write_all(&bytes)?;
        if !bytes.ends_with(b"\n") {
          writeln!(out)?;
        }
      }
      if debug.stop_after != Stage::Generate {
        writeln!(out, "pipeline stopped after {}", debug.stop_after.name())?;
      }
      if debug.timing {
        writeln!(out, "{}", heading("Timing"))?;
        let total: Duration = self.timings.iter().map(|(_, time)| time).sum();
        writeln!(out, "pipeline total={total:.2?}")?;
        for (stage, time) in self.timings {
          writeln!(out, "{} total={time:.2?}", stage.name())?;
        }
      }
    }
    Ok(ExitCode::SUCCESS)
  }
}

struct Focus<'a> {
  protos: Vec<Prototype<'a>>,
  depth: usize,
  detail: Detail,
}

impl<'a> Focus<'a> {
  fn new(chunk: &'a Chunk, id: usize, debug: &DebugArgs) -> Result<Self> {
    let root = prototypes::select(chunk, id)?;
    let depth = root.depth.saturating_add(debug.proto_depth.unwrap_or(0));
    let protos = chunk
      .prototypes()
      .skip(id)
      .take_while(|p| p.id == id || p.depth > root.depth)
      .collect();
    Ok(Self {
      protos,
      depth,
      detail: debug.detail.unwrap_or(Detail::Normal),
    })
  }

  fn expanded(&self, id: usize) -> bool {
    self.protos[id - self.protos[0].id].depth <= self.depth
  }

  fn shown(&self) -> impl Iterator<Item = Prototype<'a>> + '_ {
    self
      .protos
      .iter()
      .copied()
      .filter(|p| p.depth <= self.depth.saturating_add(1))
  }

  fn parser(&self, chunk: &Chunk) -> Result<Vec<u8>> {
    let mut text = Vec::new();
    writeln!(
      text,
      "dialect=lua{} protos={}",
      chunk.version(),
      self.protos.len()
    )?;
    if self.detail == Detail::Verbose {
      writeln!(text, "layout={:?}", chunk.layout)?;
    }
    for proto in self.shown() {
      let f = proto.function;
      if !self.expanded(proto.id) || self.detail == Detail::Summary {
        writeln!(text, "{}", prototypes::stats(proto.id, f))?;
      } else {
        listing::list_function(f, &format!("proto#{}", proto.id), chunk.layout, &mut text)?;
        if self.detail == Detail::Verbose {
          writeln!(text, "locals={:?} upvalues={:?}", f.locals, f.upvalues)?;
        }
      }
    }
    Ok(text)
  }

  fn transformer(
    &self,
    codes: impl Iterator<Item = (usize, &'a NormalizedCode<'a>)>,
  ) -> Result<String> {
    let mut text = String::new();
    for (id, code) in codes {
      if self.protos[id - self.protos[0].id].depth > self.depth.saturating_add(1) {
        continue;
      }
      writeln!(text, "proto#{id} words={}", code.len())?;
      if self.expanded(id) && self.detail != Detail::Summary {
        for (pc, &word) in code.iter().enumerate() {
          let (op, a, b, c, _) = fields(word);
          write!(text, "  {pc:04} {:12} {a} {b} {c}", op.mnemonic())?;
          if self.detail == Detail::Verbose {
            write!(text, " origin={:?}", word.origin)?;
          }
          text.push('\n');
        }
      }
    }
    Ok(text)
  }

  fn analysis(
    &self,
    graphs: impl Iterator<Item = (usize, &'a InstructionGraph<'a>)>,
  ) -> Result<String> {
    let mut text = String::new();
    for (id, graph) in graphs {
      if self.protos[id - self.protos[0].id].depth > self.depth.saturating_add(1) {
        continue;
      }
      let boundaries = graph.block_boundaries();
      let edges = graph
        .iter()
        .map(|(_, i)| i.flow.successors.iter().flatten().count())
        .sum::<usize>();
      writeln!(
        text,
        "proto#{id} blocks={} edges={edges}",
        boundaries.len() - 1
      )?;
      if self.expanded(id) && self.detail != Detail::Summary {
        for (pc, ins) in graph.iter() {
          if boundaries.contains(&pc) {
            writeln!(text, "  block @{pc}")?;
          }
          let successors = ins
            .flow
            .successors
            .iter()
            .flatten()
            .map(|s| s.0)
            .collect::<Vec<_>>();
          write!(text, "    {pc:04} -> {successors:?}")?;
          if self.detail == Detail::Verbose {
            write!(
              text,
              " reads={:?} writes={:?}",
              ins.flow.reads.iter().collect::<Vec<_>>(),
              ins.possible_writes().iter().collect::<Vec<_>>()
            )?;
          }
          text.push('\n');
        }
      }
    }
    Ok(text)
  }

  fn statements(&self, id: usize, count: usize, body: &dyn Debug) -> String {
    let mut text = format!("proto#{id} statements={count}\n");
    if self.expanded(id) {
      match self.detail {
        Detail::Summary => {}
        Detail::Normal => text.push_str(&format!("{body:?}\n")),
        Detail::Verbose => text.push_str(&format!("{body:#?}\n")),
      }
    }
    text
  }
}

pub fn run(
  args: &Args,
  settings: &Settings,
  chunk: &Chunk,
  start: Instant,
  out: &mut impl Write,
) -> Result<ExitCode> {
  let debug = &args.debug;
  let mut report = Report {
    dumps: Vec::new(),
    timings: Vec::new(),
  };
  report.record(Stage::Parser, start);
  let id = args.proto.unwrap_or(0);
  let focus = Focus::new(chunk, id, debug)?;
  let normalize = debug.dump_pass.iter().any(|p| p == "normalize");
  if debug.shows(Stage::Parser) {
    report.add("Dump Parser", focus.parser(chunk)?);
  }
  if debug.stop_after == Stage::Parser {
    return report.write(args, out);
  }
  if normalize {
    report.add("normalize before", focus.parser(chunk)?);
  }
  let start = Instant::now();
  let normalized = Normalized::new(chunk, id, &settings.source)?;
  report.record(Stage::Transformer, start);
  if normalize {
    report.add("normalize after", focus.transformer(normalized.codes())?);
  }
  if debug.shows(Stage::Transformer) {
    report.add("Dump Transformer", focus.transformer(normalized.codes())?);
  }
  if debug.stop_after == Stage::Transformer {
    return report.write(args, out);
  }

  let start = Instant::now();
  let analysis = normalized.analyze();
  report.record(Stage::Analysis, start);
  if debug.shows(Stage::Analysis) {
    report.add("Dump Analysis", focus.analysis(analysis.graphs())?);
  }
  if debug.stop_after == Stage::Analysis {
    return report.write(args, out);
  }

  let start = Instant::now();
  let mut seen = Vec::new();
  let structured = analysis.lift(|snapshot| {
    let pass = snapshot.pass;
    if focus.expanded(snapshot.id) && debug.dump_pass.iter().any(|p| p == pass) {
      if !seen.contains(&pass) {
        seen.push(pass);
      }
      let when = if snapshot.before { "before" } else { "after" };
      report.add(
        format!("{pass} {when}"),
        focus.statements(snapshot.id, snapshot.count, snapshot.statements),
      );
    }
  });
  report.record(Stage::Ast, start);
  for pass in &debug.dump_pass {
    if pass != "normalize" && !seen.contains(&pass.as_str()) {
      report.add(pass, "pass did not run for the selected functions");
    }
  }
  if debug.shows(Stage::Ast) {
    let mut text = String::new();
    structured.visit(|id, body| {
      if focus.protos[id - focus.protos[0].id].depth <= focus.depth.saturating_add(1) {
        match body {
          Some((count, stmts)) => text.push_str(&focus.statements(id, count, stmts)),
          None => text.push_str(&format!("proto#{id} executable basic blocks\n")),
        }
      }
    });
    report.add("Dump AST", text);
  }
  if debug.stop_after == Stage::Generate {
    let start = Instant::now();
    let mut bytes = Vec::new();
    structured.render_with_header(&mut bytes, &settings.header)?;
    report.record(Stage::Generate, start);
    if debug.shows(Stage::Generate) {
      report.add("Dump Generate", bytes);
    }
  }
  report.write(args, out)
}
