//! Runtime resources belong to the host. A checkpoint keeps the verified
//! manifest digest and gameplay state, never file paths or loaded caches.
use super::*;
use crate::regions::Stream;
use native_engine::{
    Obstacles, Simulator,
    simulation::{Command, MAX_PLAYERS, PreparedRoster},
};

struct Source {
    index: PathBuf,
    stream: Stream,
}
impl Source {
    fn open(path: Option<&Path>, base: &Obstacles) -> io::Result<Option<Self>> {
        path.map(|p| {
            Ok(Self {
                index: p.to_path_buf(),
                stream: Stream::open(p, base.clone())?,
            })
        })
        .transpose()
    }
}

pub struct Active {
    game: Roster,
    regions: Option<Source>,
}

impl Active {
    pub(super) fn start(ready: PreparedRoster<'_>, index: Option<&Path>) -> io::Result<Self> {
        let mut regions = Source::open(index, ready.obstacles())?;
        let initial = regions
            .as_mut()
            .map(|r| r.stream.prepare(ready.spawn(), [0.; 3]))
            .transpose()?;
        let game = ready
            .start(initial)
            .map_err(|why| invalid(&format!("invalid initial group state: {why:?}")))?;
        Ok(Self { game, regions })
    }

    pub(super) fn resume(
        session: Image,
        rules: &Scenario,
        index: Option<&Path>,
    ) -> io::Result<Self> {
        let mut regions = Source::open(index, &session.state.world().obstacles)?;
        if session.regions != regions.as_ref().map(|r| r.stream.digest()) {
            return Err(invalid("group region manifest mismatch"));
        }
        let window = if let Some(source) = &mut regions {
            let points = session
                .state
                .positions()
                .take(MAX_PLAYERS + 1)
                .map(|p| (p, [0.; 3]))
                .collect::<Vec<_>>();
            Some(source.stream.prepare_players(&points)?)
        } else {
            None
        };
        let game = session
            .state
            .restore_in(rules, window)
            .map_err(|why| invalid(&format!("invalid group state: {why:?}")))?;
        Ok(Self { game, regions })
    }

    pub(super) fn into_standalone(self) -> Roster {
        debug_assert!(self.regions.is_none());
        self.game
    }

    pub fn game(&self) -> &Roster {
        &self.game
    }

    pub(crate) fn region_digest(&self) -> Option<[u8; 32]> {
        self.regions.as_ref().map(|source| source.stream.digest())
    }

    pub(crate) fn end_input(&mut self, id: PlayerId) -> io::Result<()> {
        self.game
            .end_input(id)
            .map_err(|_| invalid("unknown or uncommitted group seat"))
    }

    pub fn step(&mut self, sim: &Simulator, tick: u64, commands: &[Command]) -> io::Result<()> {
        self.step_with_events(sim, tick, commands).map(drop)
    }

    pub(crate) fn step_with_events(
        &mut self,
        sim: &Simulator,
        tick: u64,
        commands: &[Command],
    ) -> io::Result<[Option<native_engine::simulation::Events>; MAX_PLAYERS]> {
        let window = if let Some(source) = &mut self.regions {
            let mut points = [([0.; 3], [0.; 3]); MAX_PLAYERS];
            if !(1..=MAX_PLAYERS).contains(&commands.len()) {
                return Err(invalid("invalid group command count"));
            }
            for (i, &cmd) in commands.iter().enumerate() {
                points[i] = self
                    .game
                    .region_request(i, cmd)
                    .ok_or_else(|| invalid("missing group seat"))?;
            }
            Some(
                source
                    .stream
                    .prepare_players(&points[..commands.len()])
                    .map_err(|error| crate::regions::at_tick(tick, error))?,
            )
        } else {
            None
        };
        self.game
            .step_with_events(sim, tick, commands, window)
            .map_err(|e| invalid(&format!("Tick {tick} rejected {e:?}")))
    }

    pub fn submit(&self, binding: &Binding, writer: &mut Writer, path: PathBuf) -> io::Result<()> {
        let regions = self
            .regions
            .as_ref()
            .map(|s| (s.index.clone(), s.stream.digest()));
        binding.publish(writer, path, &self.game, regions)
    }

    /// Accepted windows and all observed disk work for this live group.
    /// Use after finish() for the final count of unconsumed proposals.
    pub fn region_stats(&self) -> Option<(crate::regions::Stats, crate::regions::Work)> {
        self.regions
            .as_ref()
            .map(|s| (s.stream.stats(), s.stream.work()))
    }

    pub fn finish(&mut self) -> io::Result<()> {
        self.regions
            .as_mut()
            .map_or(Ok(()), |source| source.stream.finish())
    }
}
