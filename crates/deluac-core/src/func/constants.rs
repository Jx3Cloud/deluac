// The tag is independent of both the number width and the string prefix.
use super::{Constant, Reader, Writer};
use crate::{Error, Result};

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
          .ok_or(Error::UnsupportedIntegerConstant)?;
        let shift = 64 - 8 * width;
        let value = if format.zigzag {
          let bits = self.varint()?;
          if width != 8 && bits > u64::from(u32::MAX) {
            return Err(Error::IntegerConstantOverflow);
          }
          ((bits >> 1) as i64) ^ -((bits & 1) as i64)
        } else {
          ((self.unsigned(width)? << shift) as i64) >> shift
        };
        Constant::Integer(value)
      }
      tag @ (STRING | LONG_STRING) if tag == STRING || format.long_strings => {
        let s = self.string()?;
        if s.is_empty() {
          return Err(Error::NullStringConstant);
        }
        if tag == STRING {
          Constant::String(s)
        } else {
          Constant::LongString(s)
        }
      }
      tag => return Err(Error::UnknownConstantType(tag)),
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
          .ok_or(Error::UnsupportedIntegerConstant)?;
        self.data.push(
          format
            .integer_tag
            .ok_or(Error::UnsupportedIntegerConstant)?,
        );
        let bits = if width == 4 {
          u64::from(i32::try_from(*value).map_err(|_| Error::IntegerConstantOverflow)? as u32)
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
        if s.is_empty() {
          return Err(Error::NullStringConstant);
        }
        let long = matches!(constant, Constant::LongString(_));
        if long && !format.long_strings {
          return Err(Error::UnsupportedLongString);
        }
        self.data.push(if long { LONG_STRING } else { STRING });
        self.string(s)?;
      }
    }
    Ok(())
  }
}
