//! The operator pairs an ID with a loopback socket. Public numbers
//! distinguish lifetimes, not users. Nothing here authorizes Internet peers.
use crate::protocol::DATAGRAM;
use native_engine::simulation::{Command, PlayerId};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{io, num::NonZeroU64};

pub const VERSION: u16 = 5;

pub(super) fn fresh_number() -> io::Result<NonZeroU64> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes)
        .map_err(|_| io::Error::other("could not initialize local connection"))?;
    NonZeroU64::new(u64::from_le_bytes(bytes))
        .ok_or_else(|| io::Error::other("empty connection number"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contract {
    pub version: u16,
    pub tick_hz: u32,
    pub camera: u8,
    pub buttons: u8,
    pub state: u8,
    pub rules: [u8; 32],
    pub regions: Option<[u8; 32]>,
}
impl Contract {
    pub fn from_bytes(rules: &[u8], regions: Option<&[u8]>) -> Self {
        Self::new(
            Sha256::digest(rules).into(),
            regions.map(|b| Sha256::digest(b).into()),
        )
    }
    pub(super) fn new(rules: [u8; 32], regions: Option<[u8; 32]>) -> Self {
        Self {
            version: VERSION,
            tick_hz: native_engine::FIXED_HZ,
            camera: 2,
            buttons: 2,
            state: 9,
            rules,
            regions,
        }
    }
    pub(super) fn mismatch(self, other: Self) -> Option<Refusal> {
        if self.version != other.version
            || self.tick_hz != other.tick_hz
            || self.camera != other.camera
            || self.buttons != other.buttons
            || self.state != other.state
        {
            Some(Refusal::Format)
        } else if self.rules != other.rules {
            Some(Refusal::Rules)
        } else if self.regions != other.regions {
            Some(Refusal::Regions)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub player: PlayerId,
    pub attempt: NonZeroU64,
    pub boot: NonZeroU64,
    pub generation: NonZeroU64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "request", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Join {
        player: PlayerId,
        attempt: NonZeroU64,
        contract: Contract,
    },
    Confirm {
        link: Link,
    },
    /// One clock reading after the client's polling loop stalls. No
    /// command or timeout update, even on the first arrival.
    Probe {
        link: Link,
        sample: u64,
    },
    Play {
        link: Link,
        tick: u64,
        /// Only for Enter. No respawn yet on this link is also a
        /// specific lifetime, distinct from every later respawn.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        respawned_at: Option<NonZeroU64>,
        command: Command,
    },
    Leave {
        link: Link,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    Player,
    Format,
    Rules,
    Regions,
    Busy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Receipt {
    Accepted,
    Duplicate,
    Conflict,
    Late,
    Early,
    Invalid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reply {
    Offer {
        link: Link,
        contract: Contract,
    },
    Refused {
        player: PlayerId,
        attempt: NonZeroU64,
        reason: Refusal,
    },
    Joined {
        link: Link,
        tick: u64,
        window: u8,
        profile_motion: bool,
    },
    Received {
        link: Link,
        tick: u64,
        host_tick: u64,
        result: Receipt,
    },
    Current {
        link: Link,
        tick: u64,
    },
    Time {
        link: Link,
        sample: u64,
        tick: u64,
    },
    Closed {
        link: Link,
    },
}

/// Never feed the decoder a truncated datagram. The socket adapter reads
/// the entire payload so an oversized message with a valid prefix is rejected.
fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    (bytes.len() <= DATAGRAM)
        .then(|| serde_json::from_slice(bytes).ok())
        .flatten()
}
fn encode(value: &impl Serialize, out: &mut [u8; DATAGRAM]) -> io::Result<usize> {
    let mut cursor = io::Cursor::new(&mut out[..]);
    serde_json::to_writer(&mut cursor, value)?;
    Ok(cursor.position() as usize)
}
impl Request {
    pub fn encode(&self, out: &mut [u8; DATAGRAM]) -> io::Result<usize> {
        encode(self, out)
    }
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        decode(bytes)
    }
}
impl Reply {
    pub fn encode(&self, out: &mut [u8; DATAGRAM]) -> io::Result<usize> {
        encode(self, out)
    }
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        decode(bytes)
    }
}
