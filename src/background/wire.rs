//! Messages between the client and the host: one byte for the kind, the length, then the data.

use std::io::{Error, ErrorKind, Read, Result, Write};

/// More than the largest message, so that a wrong length is noticed.
const MAX: u32 = 1 << 20;

#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    /// Columns and rows. The first message of a client.
    Size(u16, u16),
    /// Stop Mandor. Sent instead of a size.
    Stop,
    /// Keys, mouse, and pasted text, as the terminal sent them.
    Input(Vec<u8>),
    /// What the terminal must show.
    Output(Vec<u8>),
    Detached,
    /// Opened in another terminal.
    Moved,
    /// Mandor ended, with its exit code and last words.
    Ended(u8, Vec<u8>),
}

impl Frame {
    pub fn write(&self, out: &mut impl Write) -> Result<()> {
        let (kind, data) = match self {
            Self::Size(cols, rows) => (b'S', [cols.to_be_bytes(), rows.to_be_bytes()].concat()),
            Self::Input(data) => (b'I', data.clone()),
            Self::Output(data) => (b'O', data.clone()),
            Self::Stop => (b'Q', Vec::new()),
            Self::Detached => (b'D', Vec::new()),
            Self::Moved => (b'M', Vec::new()),
            Self::Ended(code, text) => (b'E', [&[*code], text.as_slice()].concat()),
        };
        let mut all = vec![kind];
        all.extend((data.len() as u32).to_be_bytes());
        all.extend(data);
        out.write_all(&all)
    }

    pub fn read(from: &mut impl Read) -> Result<Self> {
        let mut head = [0; 5];
        from.read_exact(&mut head)?;
        let len = u32::from_be_bytes([head[1], head[2], head[3], head[4]]);
        if len > MAX {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut data = vec![0; len as usize];
        from.read_exact(&mut data)?;
        Ok(match (head[0], data.as_slice()) {
            (b'S', [a, b, c, d]) => {
                Self::Size(u16::from_be_bytes([*a, *b]), u16::from_be_bytes([*c, *d]))
            }
            (b'I', _) => Self::Input(data),
            (b'O', _) => Self::Output(data),
            (b'Q', _) => Self::Stop,
            (b'D', _) => Self::Detached,
            (b'M', _) => Self::Moved,
            (b'E', [code, text @ ..]) => Self::Ended(*code, text.to_vec()),
            _ => return Err(Error::from(ErrorKind::InvalidData)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_survive_the_trip() {
        let frames = [
            Frame::Size(300, 80),
            Frame::Input(b"\x1b[A".to_vec()),
            Frame::Output(vec![7; 9000]),
            Frame::Stop,
            Frame::Detached,
            Frame::Moved,
            Frame::Ended(1, b"why".to_vec()),
        ];
        let mut bytes = Vec::new();
        for frame in &frames {
            frame.write(&mut bytes).unwrap();
        }
        let mut from = bytes.as_slice();
        for frame in &frames {
            assert_eq!(Frame::read(&mut from).unwrap(), *frame);
        }
        assert!(Frame::read(&mut from).is_err());
        assert!(Frame::read(&mut b"O\xff\xff\xff\xff".as_slice()).is_err());
        assert!(Frame::read(&mut b"?\0\0\0\0".as_slice()).is_err());
    }
}
