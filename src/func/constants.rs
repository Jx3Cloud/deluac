// The tag is independent of both the number width and the string prefix.
use super::{Constant, Reader, Writer};
use anyhow::{bail, ensure, Context, Result};

const NIL: u8 = 0;
const BOOLEAN: u8 = 1;
const NUMBER: u8 = 3;
const STRING: u8 = 4;
const INTEGER: u8 = 19;
const LONG_STRING: u8 = 20;

impl Reader<'_> {
  pub(super) fn constant(&mut self) -> Result<Constant> {
    Ok(match self.byte()? {
      NIL => Constant::Nil,
      BOOLEAN => Constant::Bool(self.byte()? != 0),
      NUMBER => Constant::Number(self.unsigned(self.layout.number)?),
      INTEGER => {
        let width = self
          .layout
          .integer
          .context("integer constant requires Lua 5.3")?;
        let shift = 64 - 8 * width;
        Constant::Integer(((self.unsigned(width)? << shift) as i64) >> shift)
      }
      tag @ (STRING | LONG_STRING) if tag == STRING || self.version.format().long_string_tag => {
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
    match constant {
      Constant::Nil => self.data.push(NIL),
      Constant::Bool(b) => self.data.extend_from_slice(&[BOOLEAN, *b as u8]),
      Constant::Number(bits) => {
        self.data.push(NUMBER);
        self.unsigned(self.layout.number, *bits)?;
      }
      Constant::Integer(value) => {
        let width = self
          .layout
          .integer
          .context("integer constant requires Lua 5.3")?;
        self.data.push(INTEGER);
        let bits = if width == 4 {
          u64::from(i32::try_from(*value).context("integer constant exceeds target width")? as u32)
        } else {
          *value as u64
        };
        self.unsigned(width, bits)?;
      }
      Constant::String(s) | Constant::LongString(s) => {
        ensure!(!s.is_empty(), "null string constant");
        let long = matches!(constant, Constant::LongString(_));
        ensure!(
          !long || self.version.format().long_string_tag,
          "long string tag requires Lua 5.3"
        );
        self.data.push(if long { LONG_STRING } else { STRING });
        self.string(s)?;
      }
    }
    Ok(())
  }
}
