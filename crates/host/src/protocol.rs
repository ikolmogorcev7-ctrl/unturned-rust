//! The wire format carries control inputs, never authoritative item grants,
//! damage, tick rates, filesystem paths or transforms. Local loopback seats.
use native_engine::simulation::{Command, Snapshot};
use serde::{Deserialize, Serialize};

pub const VERSION: u16 = 2;
pub const DATAGRAM: usize = 1200;
pub const WINDOW: usize = 8;
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub version: u16,
    pub tick: u64,
    pub command: Command,
}

impl Input {
    // Diagnostic v1/v2 packets encode levels or pulses only. Physical
    // action edges belong to a separately negotiated input mode.
    fn valid(&self) -> bool {
        matches!(self.version, 1 | VERSION)
            && self.tick != 0
            && self.command.valid()
            && self.command.presses.is_none()
    }
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > DATAGRAM {
            return None;
        }
        let input: Self = serde_json::from_slice(bytes).ok()?;
        input.valid().then_some(input)
    }
}

#[derive(Serialize)]
pub struct State<'a> {
    pub version: u16,
    pub snapshot: &'a Snapshot,
}
impl<'a> State<'a> {
    pub fn encode(snapshot: &'a Snapshot, out: &mut [u8; DATAGRAM]) -> std::io::Result<usize> {
        let mut cursor = std::io::Cursor::new(&mut out[..]);
        serde_json::to_writer(
            &mut cursor,
            &Self {
                version: VERSION,
                snapshot,
            },
        )?;
        Ok(cursor.position() as usize)
    }
}

/// Shared storage only. The diagnostic and negotiated protocols validate
/// their own formats before inserting a command for an absolute tick.
#[derive(Default)]
pub(crate) struct Schedule<T = Command>([Option<(u64, T)>; WINDOW]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Admission {
    Stored,
    Repeat,
    Occupied,
    Late,
    Early,
}

impl<T: Copy + PartialEq> Schedule<T> {
    pub(crate) fn push(&mut self, now: u64, tick: u64, command: T) -> Admission {
        if tick <= now {
            return Admission::Late;
        }
        if tick - now > WINDOW as u64 {
            return Admission::Early;
        }
        let slot = &mut self.0[tick as usize % WINDOW];
        if let Some((old, first)) = slot
            && *old > now
        {
            return if *old == tick && *first == command {
                Admission::Repeat
            } else {
                Admission::Occupied
            };
        }
        *slot = Some((tick, command));
        Admission::Stored
    }
    pub(crate) fn at(&self, tick: u64) -> Option<T> {
        self.0[tick as usize % WINDOW]
            .filter(|(t, _)| *t == tick)
            .map(|(_, cmd)| cmd)
    }
    pub(crate) fn take(&mut self, tick: u64) -> Option<T> {
        let cmd = self.at(tick)?;
        self.0[tick as usize % WINDOW] = None;
        Some(cmd)
    }
}

#[derive(Default)]
pub struct Inbox(Schedule, pub Reception);
#[derive(Default, Serialize, Debug)]
pub struct Reception {
    pub accepted: u64,
    pub last_accepted: Option<u64>,
    pub missing: u64,
    pub consecutive: u64,
    pub longest: u64,
    pub late: u64,
    pub rejected: u64,
    pub duplicate: u64,
    pub gaps: u64,
}
impl Inbox {
    /// First accepted command wins. A sender cannot overwrite a pending tick.
    pub fn push(&mut self, now: u64, input: Input) -> bool {
        if input.tick > now && !input.valid() {
            self.1.rejected += 1;
            return false;
        }
        match self.0.push(now, input.tick, input.command) {
            Admission::Stored => {
                self.1.accepted += 1;
                self.1.last_accepted = Some(input.tick);
                return true;
            }
            Admission::Late => self.1.late += 1,
            Admission::Early => self.1.rejected += 1,
            Admission::Occupied | Admission::Repeat => self.1.duplicate += 1,
        }
        false
    }
    pub fn take(&mut self, tick: u64) -> Command {
        self.receive(tick).unwrap_or_default()
    }
    /// Absence is distinct from an explicitly sent neutral input.
    pub fn receive(&mut self, tick: u64) -> Option<Command> {
        if let Some(command) = self.0.take(tick) {
            self.1.consecutive = 0;
            return Some(command);
        }
        if self.1.consecutive == 0 {
            self.1.gaps += 1;
        }
        self.1.missing += 1;
        self.1.consecutive += 1;
        self.1.longest = self.1.longest.max(self.1.consecutive);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wire_is_bounded_and_cannot_overwrite_authority() {
        for bytes in [
            br#"{"version":1,"tick":1,"command":{"food":100}}"#.as_slice(),
            br#"{"version":1,"tick":1,"command":{"slot":10}}"#,
            br#"{"version":1,"tick":1,"command":{"gesture":{"select":256}}}"#,
            br#"{"version":1,"tick":1,"command":{"gesture":{"select":0,"stance":"crouch"}}}"#,
            br#"{"version":1,"tick":1,"command":{"yaw":-32768}}"#,
            br#"{"version":3,"tick":1,"command":{}}"#,
            br#"{"version":1,"tick":18446744073709551616,"command":{}}"#,
            br#"{"version":1,"tick":5,"tick":5,"command":{}}"#,
            &[0; DATAGRAM + 1],
        ] {
            assert!(Input::decode(bytes).is_none())
        }
        let p = Input::decode(br#"{"version":1,"tick":5,"command":{"jump":true}}"#).unwrap();
        let mut q = Inbox::default();
        assert!(q.push(4, p));
        assert!(!q.push(
            4,
            Input {
                command: Command::default(),
                ..p
            }
        ));
        assert!(!q.push(4, Input { tick: 13, ..p }));
        assert!(q.take(5).jump);
        assert!(!q.push(5, p));
        assert!(!q.take(5).jump);
        assert!(!q.push(u64::MAX, p));
    }
    #[test]
    fn diagnostic_packets_cannot_silently_opt_in_to_new_button_semantics() {
        for version in [1, VERSION] {
            let input = Input {
                version,
                tick: 1,
                command: Command {
                    presses: Some(native_engine::simulation::Presses {
                        primary: true,
                        hand: Some(1),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            };
            assert!(input.command.valid());
            assert!(Input::decode(&serde_json::to_vec(&input).unwrap()).is_none());
            let mut queue = Inbox::default();
            assert!(!queue.push(0, input));
            assert_eq!(queue.1.rejected, 1);
            let old = Input {
                version,
                tick: 1,
                command: Command {
                    primary: true,
                    ..Default::default()
                },
            };
            let bytes = serde_json::to_vec(&old).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains("presses"));
            assert!(queue.push(0, Input::decode(&bytes).unwrap()));
            assert_eq!(queue.take(1), old.command);
            assert_eq!(queue.take(2), Command::default());
        }
    }

    #[test]
    fn only_a_single_non_privileged_inventory_intent_can_be_sent() {
        let wire = |edit: &str| {
            let frame = format!(
                r#"{{"version":1,"tick":1,"command":{{"inventory":{{"revision":0,"action":{edit}}}}}}}"#
            );
            Input::decode(frame.as_bytes())
        };
        let request = wire(r#"{"move":[1,{"page":2,"cell":[1,0]}]}"#).unwrap();
        let data = serde_json::to_vec(&request).unwrap();
        assert_eq!(Input::decode(&data).unwrap().command, request.command);
        for bad in [
            r#"{"give":13}"#,
            r#"{"pickup":1}"#,
            r#"{"move":[1,{"page":2,"cell":[1,0],"turn":4}]}"#,
            r#"{"swap":{"moving":1,"other":1,"turn":1}}"#,
            r#"{"move":[1,{"page":2,"cell":[1,0],"quality":99}]}"#,
            r#"{"remove":2,"wear":1}"#,
        ] {
            assert!(wire(bad).is_none(), "{bad}");
        }
    }
}

#[test]
fn silence_recovery_and_neutral_are_distinct() {
    let mut q = Inbox::default();
    let neutral = Input {
        tick: 2,
        version: VERSION,
        command: Command::default(),
    };
    assert!(q.push(0, neutral));
    assert!(!q.push(0, neutral));
    assert!(q.receive(1).is_none());
    assert_eq!(q.receive(2), Some(Command::default()));
    assert!(!q.push(2, neutral));
    assert!(q.receive(3).is_none());
    assert_eq!(
        (
            q.1.accepted,
            q.1.late,
            q.1.duplicate,
            q.1.missing,
            q.1.gaps,
            q.1.consecutive
        ),
        (1, 1, 1, 2, 2, 1)
    );
}
