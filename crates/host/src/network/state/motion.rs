//! A falling object usually changes only its rigid pose. For a dense
//! delta the immutable, acknowledged ground set already has every other
//! field. Keep the full image and infrequent changes in the original JSON.
//! The complete byte stream still uses one stamp, one assembly and one
//! installation. A row is never a separate gameplay or audio event.
use super::{CHUNK, Ground, Image, ItemId, invalid};
use native_engine::inventory::MAX_LOCAL_ITEMS;
use std::io;

// 'M', u16 count, followed by ordered little-endian 32-byte rows and
// the ordinary JSON image containing all other changes.
const ROW: usize = 32;
const _: () = assert!(MAX_LOCAL_ITEMS <= u16::MAX as usize);

impl Image {
    pub(super) fn encode(mut self, previous: &Ground) -> io::Result<Vec<u8>> {
        if self.base.is_none() || self.changed.len() < CHUNK / ROW {
            return Ok(serde_json::to_vec(&self)?);
        }
        let mut bytes = vec![b'M', 0, 0];
        self.changed.retain(|entry| {
            let pose = &entry.pose;
            let Some(mut prior) = previous.get(&pose.id).copied() else {
                return true;
            };
            prior.pose.base = pose.base;
            prior.pose.rotation = pose.rotation;
            if prior != *entry || prior.anchor.map(f32::to_bits) != entry.anchor.map(f32::to_bits) {
                return true;
            }
            bytes.extend_from_slice(&pose.id.to_le_bytes());
            for value in pose.base.into_iter().chain(pose.rotation) {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            false
        });
        let count = (bytes.len() - 3) / ROW;
        if count == 0 {
            return Ok(serde_json::to_vec(&self)?);
        }
        let count = u16::try_from(count).map_err(|_| invalid("too many pose updates"))?;
        bytes[1..3].copy_from_slice(&count.to_le_bytes());
        serde_json::to_writer(&mut bytes, &self)?;
        Ok(bytes)
    }

    pub(super) fn decode(bytes: &[u8], previous: &Ground) -> io::Result<Self> {
        let Some((&[b'M', lo, hi], rest)) = bytes.split_first_chunk::<3>() else {
            return Ok(serde_json::from_slice(bytes)?);
        };
        let count = usize::from(u16::from_le_bytes([lo, hi]));
        if count == 0 || count > previous.len() || count > MAX_LOCAL_ITEMS {
            return Err(invalid("invalid number of pose updates"));
        }
        let (rows, tail) = rest
            .split_at_checked(count * ROW)
            .ok_or_else(|| invalid("truncated pose updates"))?;
        let mut image: Image = serde_json::from_slice(tail)?;
        let other = &mut image.changed;
        if image.base.is_none()
            || other.len() > MAX_LOCAL_ITEMS - count
            || other.windows(2).any(|p| p[0].pose.id >= p[1].pose.id)
        {
            return Err(invalid("invalid mixed state update"));
        }
        let mixed = !other.is_empty();
        other.reserve(count);
        let mut last = 0;
        for row in rows.as_chunks::<ROW>().0 {
            let words = row.as_chunks::<4>().0;
            let id = ItemId::from_le_bytes(words[0]);
            if id <= last {
                return Err(invalid("unordered pose updates"));
            }
            let mut item = *previous
                .get(&id)
                .ok_or_else(|| invalid("unknown pose update"))?;
            item.pose.base = std::array::from_fn(|i| f32::from_le_bytes(words[1 + i]));
            item.pose.rotation = std::array::from_fn(|i| f32::from_le_bytes(words[4 + i]));
            other.push(item);
            last = id;
        }
        // Both runs were checked individually. The ordinary install path
        // rejects duplicate IDs between them and overlap with removals.
        if mixed {
            other.sort_by_key(|item| item.pose.id);
        }
        Ok(image)
    }
}
