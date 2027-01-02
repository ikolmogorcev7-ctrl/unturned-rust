//! One immutable group of datagrams is retained until its complete
//! payload is acknowledged. Every part refers to one link and one image.
use super::{Stamp, invalid};
use crate::{network::Link, protocol::DATAGRAM};
use serde::{Deserialize, Serialize};
use std::io::{self, Write};

pub(super) const CHUNK: usize = 768;
// Two-byte index even for 16,384 moving bodies and a full private kit.
// Enforce both a per-part limit and a whole-image limit before allocating.
pub(super) const MAX_BYTES: usize = 512 * native_engine::inventory::MAX_LOCAL_ITEMS + 256 * 1024;
const _: () = assert!(MAX_BYTES.div_ceil(CHUNK) <= u16::MAX as usize);

/// A pull acknowledges only an installed stamp. The requested part
/// number is never interpreted as an acknowledgement.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pull {
    pub link: Link,
    /// Strictly increasing for fresh requests from this mirror, even
    /// when retrying the same missing part. A copied packet keeps its ID.
    pub request: std::num::NonZeroU64,
    pub installed: Option<Stamp>,
    pub part: u16,
}
impl Pull {
    pub fn encode(self, out: &mut [u8; DATAGRAM]) -> io::Result<usize> {
        let mut writer = io::Cursor::new(&mut out[..]);
        writer.write_all(b"?")?;
        serde_json::to_writer(&mut writer, &self)?;
        Ok(writer.position() as usize)
    }
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > DATAGRAM {
            return None;
        }
        serde_json::from_slice(bytes.strip_prefix(b"?")?).ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Header {
    pub link: Link,
    pub stamp: Stamp,
    /// Time of this reply, never part of the frozen image identity.
    pub host_tick: u64,
    pub size: u32,
    pub part: u16,
}
impl Header {
    pub fn count(self) -> u16 {
        (self.size as usize).div_ceil(CHUNK) as u16
    }
    fn range(self) -> io::Result<std::ops::Range<usize>> {
        let size = self.size as usize;
        let start = usize::from(self.part) * CHUNK;
        if size > MAX_BYTES || start >= size || self.stamp.sequence == 0 {
            return Err(invalid("invalid state part"));
        }
        Ok(start..(start + CHUNK).min(size))
    }
    pub fn write(self, data: &[u8], out: &mut [u8; DATAGRAM]) -> io::Result<usize> {
        if data.len() != self.size as usize {
            return Err(invalid("wrong state length"));
        }
        let mut writer = io::Cursor::new(&mut out[..]);
        writer.write_all(b"+")?;
        serde_json::to_writer(&mut writer, &self)?;
        writer.write_all(b"\n")?;
        writer.write_all(&data[self.range()?])?;
        Ok(writer.position() as usize)
    }
    pub fn parse(bytes: &[u8]) -> io::Result<(Self, &[u8])> {
        if bytes.len() > DATAGRAM {
            return Err(invalid("oversize state part"));
        }
        let frame = bytes
            .strip_prefix(b"+")
            .ok_or_else(|| invalid("missing state part tag"))?;
        let i = frame
            .iter()
            .position(|&b| b == b'\n')
            .ok_or_else(|| invalid("incomplete state part"))?;
        let header: Self = serde_json::from_slice(&frame[..i])?;
        let payload = &frame[i + 1..];
        if payload.len() != header.range()?.len() {
            return Err(invalid("wrong state part length"));
        }
        Ok((header, payload))
    }
}

/// A single bounded assembly. Parts may arrive in any order, including
/// the last one first. Duplicates cannot advance completion.
pub(super) struct Assembly {
    header: Header,
    bytes: Vec<u8>,
    filled: Vec<bool>,
    remaining: u16,
    first: u16,
}
impl Assembly {
    pub fn new(header: Header) -> io::Result<Self> {
        header.range()?;
        Ok(Self {
            header,
            bytes: vec![0; header.size as usize],
            filled: vec![false; usize::from(header.count())],
            remaining: header.count(),
            first: 0,
        })
    }
    pub fn missing(&self) -> impl Iterator<Item = u16> + '_ {
        (self.first..self.header.count()).filter(|&n| !self.filled[usize::from(n)])
    }
    pub fn append(&mut self, header: Header, part: &[u8]) -> io::Result<bool> {
        if (Header {
            part: header.part,
            host_tick: header.host_tick,
            ..self.header
        }) != header
        {
            return Err(invalid("state parts disagree"));
        }
        let dest = &mut self.bytes[header.range()?];
        if dest.len() != part.len() {
            return Err(invalid("state part does not fit"));
        }
        let filled = &mut self.filled[usize::from(header.part)];
        if *filled {
            if dest != part {
                return Err(invalid("state part changed during delivery"));
            }
            return Ok(false);
        }
        dest.copy_from_slice(part);
        *filled = true;
        self.remaining -= 1;
        while self.first < header.count() && self.filled[usize::from(self.first)] {
            self.first += 1;
        }
        Ok(self.remaining == 0)
    }
    pub fn finish(self) -> io::Result<Vec<u8>> {
        if self.remaining != 0
            || self.header.stamp != Stamp::of(self.header.stamp.sequence, &self.bytes)
        {
            return Err(invalid("incomplete or inconsistent state image"));
        }
        Ok(self.bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn even_the_largest_header_fits_and_the_last_chunk_has_an_exact_end() {
        let n = u64::MAX.try_into().unwrap();
        let link = Link {
            player: n,
            attempt: n,
            boot: n,
            generation: n,
        };
        let stamp = Stamp {
            sequence: u64::MAX,
            digest: [255; 32],
        };
        let data = vec![b'X'; MAX_BYTES];
        let first = Header {
            link,
            stamp,
            host_tick: u64::MAX,
            size: MAX_BYTES as u32,
            part: 0,
        };
        let mut bytes = [0; DATAGRAM];
        for part in [0, first.count() - 2, first.count() - 1] {
            let h = Header { part, ..first };
            let len = h.write(&data, &mut bytes).unwrap();
            assert!(len < DATAGRAM);
            let (decoded, payload) = Header::parse(&bytes[..len]).unwrap();
            assert_eq!(decoded, h);
            assert_eq!(payload, &data[h.range().unwrap()]);
            assert!(Header::parse(&bytes[..len - 1]).is_err());
            assert!(Header::parse(&bytes[..len + 1]).is_err());
        }
        for bad in [
            Header { size: 0, ..first },
            Header {
                size: MAX_BYTES as u32 + 1,
                ..first
            },
            Header {
                part: first.count(),
                ..first
            },
        ] {
            assert!(Assembly::new(bad).is_err());
        }
    }
}
