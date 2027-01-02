//! Installation needs verified track paths for per-item binding, but only
//! the streaming worker and the full reference bank need animation keys.
use super::{Action, Error, Result, load::allocate, sample::Clip};

#[derive(Clone, Copy)]
pub(super) enum Mode {
    Playback,
    Install,
}

pub(super) enum CheckedClip {
    Playback(Clip),
    Header {
        name: Action,
        duration_ticks: u16,
        paths: Vec<String>,
    },
}

impl CheckedClip {
    /// Called once per unique clip after checking *all* keys. Move the
    /// strings so unrelated instances can resolve the same paths differently.
    pub fn retain(clip: Clip, mode: Mode, payload: usize) -> Result<(Self, usize)> {
        if matches!(mode, Mode::Playback) {
            return Ok((Self::Playback(clip), 0));
        }
        let mut paths = allocate(clip.tracks.len())?;
        let mut kept = paths.capacity() * size_of::<String>();
        for track in clip.tracks.0 {
            kept += track.path.capacity();
            paths.push(track.path);
        }
        let removed = payload
            .checked_sub(kept)
            .ok_or(Error::Invalid("held path capacity"))?;
        Ok((
            Self::Header {
                name: clip.name,
                duration_ticks: clip.duration_ticks,
                paths,
            },
            removed,
        ))
    }

    pub fn identity(&self) -> (Action, u16, usize) {
        match self {
            Self::Playback(c) => (c.name, c.duration_ticks, c.tracks.len()),
            Self::Header {
                name,
                duration_ticks,
                paths,
            } => (*name, *duration_ticks, paths.len()),
        }
    }

    pub fn path(&self, index: usize) -> Option<&str> {
        match self {
            Self::Playback(c) => c.tracks.get(index).map(|t| t.path.as_str()),
            Self::Header { paths, .. } => paths.get(index).map(String::as_str),
        }
    }

    pub fn playable(&self) -> Result<&Clip> {
        match self {
            Self::Playback(c) => Ok(c),
            Self::Header { name, .. } => Err(Error::Unavailable(*name)),
        }
    }
}
