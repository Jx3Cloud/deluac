//! Variable-size scalars and compressed line numbers in Lua 5.4 and 5.5.
use super::{
  layout::{Counts, LineLayout},
  Function, Reader, Writer,
};
use anyhow::{ensure, Context, Result};

const ABSOLUTE: i8 = i8::MIN;
// The stock VM estimates a lower bound on the anchor index from the
// instruction position using this interval (MAXIWTHABS).
const ANCHOR_INTERVAL: usize = 128;

impl Reader<'_> {
  pub(super) fn varint(&mut self) -> Result<u64> {
    let stop = if self.version.format().counts == Counts::FinalBit {
      0x80
    } else {
      0
    };
    let mut n = 0u64;
    loop {
      let byte = self.byte()?;
      ensure!(
        n <= (u64::MAX >> 7),
        "overflowing Lua variable-length integer"
      );
      n = (n << 7) | u64::from(byte & 0x7f);
      if byte & 0x80 == stop {
        return Ok(n);
      }
      ensure!(n != 0, "noncanonical Lua variable-length integer");
    }
  }

  // Offsets are measured from the start of the entire chunk, including
  // the header and all earlier prototypes.
  pub(super) fn align(&mut self, width: u8) -> Result<()> {
    if self.version.format().aligned_arrays {
      let offset = self.length - self.data.len();
      let pad = offset.next_multiple_of(width as usize) - offset;
      ensure!(
        self.take(pad)?.iter().all(|&b| b == 0),
        "invalid Lua alignment padding"
      );
    }
    Ok(())
  }

  pub(super) fn lines(
    &mut self,
    mut line: u64,
    instructions: usize,
  ) -> Result<(Vec<u64>, Vec<usize>)> {
    if self.version.format().lines == LineLayout::Full {
      return Ok((self.list(Self::int)?, Vec::new()));
    }
    let size = usize::try_from(self.int()?)?;
    ensure!(
      size == 0 || size == instructions,
      "inconsistent Lua line info length"
    );
    let deltas = self.take(size)?;
    let count = usize::try_from(self.int()?)?;
    ensure!(count <= size, "invalid absolute line count");
    let fixed = self.version.format().lines == LineLayout::DeltasWithFixedAnchors;
    let width = self.layout.int;
    if count != 0 {
      self.align(width)?;
    }
    let mut absolute = || {
      if fixed {
        self.unsigned(width)
      } else {
        self.int()
      }
    };
    let mut lines = Vec::with_capacity(size);
    let mut anchors = Vec::with_capacity(count);
    for (pc, &byte) in deltas.iter().enumerate() {
      let delta = byte as i8;
      line = if delta == ABSOLUTE {
        ensure!(
          anchors.len() < count && absolute()? == pc as u64,
          "invalid absolute line position"
        );
        anchors.push(pc);
        absolute()?
      } else {
        line
          .checked_add_signed(i64::from(delta))
          .context("invalid line delta")?
      };
      ensure!(line >> (width * 8 - 1) == 0, "invalid source line");
      lines.push(line);
    }
    ensure!(anchors.len() == count, "missing absolute line markers");
    Ok((lines, anchors))
  }
}

impl Writer {
  pub(super) fn varint(&mut self, n: u64) {
    let stop = if self.version.format().counts == Counts::FinalBit {
      0x80
    } else {
      0
    };
    let high = (63 - n.leading_zeros().min(63)) / 7;
    for i in (0..=high).rev() {
      let byte = ((n >> (7 * i)) & 0x7f) as u8;
      self
        .data
        .push(byte | if i == 0 { stop } else { stop ^ 0x80 });
    }
  }

  pub(super) fn align(&mut self, width: u8) {
    if self.version.format().aligned_arrays {
      self
        .data
        .resize(self.data.len().next_multiple_of(width as usize), 0);
    }
  }

  pub(super) fn lines(&mut self, f: &Function) -> Result<()> {
    self.int(f.lines.len() as u64)?;
    if self.version.format().lines == LineLayout::Full {
      for &line in &f.lines {
        self.int(line)?;
      }
      return Ok(());
    }
    ensure!(
      f.lines.is_empty() || f.lines.len() == f.code.len(),
      "inconsistent Lua line info length"
    );
    // A compiler can force an anchor even for a small delta when it
    // replaces the previous instruction. Keep those boundaries intact.
    let mut anchors = Vec::new();
    let mut forced = f.line_anchors.iter().copied().peekable();
    let mut last_anchor = 0;
    let mut previous = f.first_line;
    for (pc, &line) in f.lines.iter().enumerate() {
      ensure!(
        line >> (8 * self.layout.int - 1) == 0,
        "invalid source line"
      );
      let delta = i128::from(line) - i128::from(previous);
      let absolute = forced.next_if_eq(&pc).is_some()
        || delta.abs() >= 128
        || pc - last_anchor >= ANCHOR_INTERVAL;
      self.data.push(if absolute {
        last_anchor = pc;
        anchors.push((pc as u64, line));
        ABSOLUTE as u8
      } else {
        delta as i8 as u8
      });
      previous = line;
    }
    ensure!(forced.next().is_none(), "invalid absolute line position");
    self.int(anchors.len() as u64)?;
    if !anchors.is_empty() {
      self.align(self.layout.int);
    }
    for (pc, line) in anchors {
      for value in [pc, line] {
        if self.version.format().lines == LineLayout::DeltasWithFixedAnchors {
          self.unsigned(self.layout.int, value)?;
        } else {
          self.int(value)?;
        }
      }
    }
    Ok(())
  }
}
