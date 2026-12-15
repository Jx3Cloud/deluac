// The tag is independent of both the number width and the string prefix.
use super::{Constant, Reader, Writer};
use anyhow::{bail, ensure, Context, Result};

const NIL: u8 = 0;
const BOOLEAN: u8 = 1;
const FALSE: u8 = 1;
const TRUE: u8 = 17;
const STRING: u8 = 4;
const LONG_STRING: u8 = 20;

impl Reader<'_> {
  pub(super) fn constant(&mut self) -> Result<Constant> {
    let format = self.version.format().constants;
    Ok(match self.byte()? {
      NIL => Constant::Nil,
      FALSE if format.boolean_tags => Constant::Bool(false),
      TRUE if format.boolean_tags => Constant::Bool(true),
      BOOLEAN => Constant::Bool(self.byte()? != 0),
      tag if tag == format.number_tag => Constant::Number(self.unsigned(self.layout.number)?),
      tag if Some(tag) == format.integer_tag => {
        let width = self
          .layout
          .integer
          .context("integer constant requires Lua 5.3 or later")?;
        let shift = 64 - 8 * width;
        let value = if format.zigzag {
          let bits = self.varint()?;
          ensure!(
            width == 8 || bits <= u64::from(u32::MAX),
            "integer constant exceeds target width"
          );
          ((bits >> 1) as i64) ^ -((bits & 1) as i64)
        } else {
          ((self.unsigned(width)? << shift) as i64) >> shift
        };
        Constant::Integer(value)
      }
      tag @ (STRING | LONG_STRING) if tag == STRING || format.long_strings => {
        let s = self.string()?;
        ensure!(!s.is_empty(), "null string constant");
        if tag == STRING {
          Constant::String(s)
        } else {
          Constant::LongString(s)
        }
      }
      t => bail!("unknown constant type {t}"),
    })
  }
}

impl Writer {
  pub(super) fn constant(&mut self, constant: &Constant) -> Result<()> {
    let format = self.version.format().constants;
    match constant {
      Constant::Nil => self.data.push(NIL),
      Constant::Bool(b) if format.boolean_tags => self.data.push(if *b { TRUE } else { FALSE }),
      Constant::Bool(b) => self.data.extend_from_slice(&[BOOLEAN, *b as u8]),
      Constant::Number(bits) => {
        self.data.push(format.number_tag);
        self.unsigned(self.layout.number, *bits)?;
      }
      Constant::Integer(value) => {
        let width = self
          .layout
          .integer
          .context("integer constant requires Lua 5.3 or later")?;
        self.data.push(
          format
            .integer_tag
            .context("integer constant requires Lua 5.3 or later")?,
        );
        let bits = if width == 4 {
          u64::from(i32::try_from(*value).context("integer constant exceeds target width")? as u32)
        } else {
          *value as u64
        };
        if format.zigzag {
          self.varint(((*value as u64) << 1) ^ ((*value >> 63) as u64));
        } else {
          self.unsigned(width, bits)?;
        }
      }
      Constant::String(s) | Constant::LongString(s) => {
        ensure!(!s.is_empty(), "null string constant");
        let long = matches!(constant, Constant::LongString(_));
        ensure!(
          !long || format.long_strings,
          "long string tag requires Lua 5.3 or later"
        );
        self.data.push(if long { LONG_STRING } else { STRING });
        self.string(s)?;
      }
    }
    Ok(())
  }
}
