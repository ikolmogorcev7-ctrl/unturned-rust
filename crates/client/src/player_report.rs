//! Read-only diagnostics, separate from player simulation and input.
use super::{App, MotionSoundStats, audio};

#[derive(serde::Serialize)]
pub(super) struct PlayerReport {
    vitals: native_engine::life::Vitals,
    audio: Option<audio::PlaybackReport>,
    audio_contacts: Option<audio::contacts::ContactReport>,
    audio_surface_override: Option<String>,
    motion_sound: MotionSoundStats,
    motion_sound_errors: u64,
    position: [f32; 3],
    velocity: [f32; 3],
    grounded: bool,
    camera_position: [f32; 3],
    horizontal_distance: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    scripted_travel: Option<super::locomotion_probe::Travel>,
    maximum_foot_height: f32,
    jumps_started: u64,
    ticks: u64,
    scripted: bool,
    climbing: bool,
    climbing_ladder: Option<String>,
    climb_ticks: u64,
    ladder_attachments: u64,
    ladder_exits: u64,
    climb_up_distance: f32,
    stance: &'static str,
    collider_height: f32,
    stance_changes: u64,
    blocked_stand_attempts: u64,
    crouch_ticks: u64,
    prone_ticks: u64,
    minimum_camera_height: f32,
    camera_ceiling_clamps: u64,
    camera_clearance_violations: Option<u64>,
    horizontal_stall_ticks: Option<u64>,
    maximum_horizontal_stall_ticks: Option<u64>,
}

impl App {
    pub(super) fn player_report(&self) -> PlayerReport {
        PlayerReport {
            vitals: self.life.vitals(),
            audio: self.playback.as_ref().map(audio::Playback::report),
            audio_contacts: self
                .contacts
                .as_ref()
                .map(audio::contacts::ContactWorld::report),
            audio_surface_override: self.args.audio_surface.clone(),
            motion_sound: self.motion_sound.stats(),
            motion_sound_errors: self.motion_sound_errors,
            position: self.player.position,
            velocity: self.player.velocity,
            grounded: self.player.grounded,
            camera_position: self.eye().to_array(),
            horizontal_distance: self.horizontal_distance,
            scripted_travel: self.args.player_smoke.then_some(self.travel),
            maximum_foot_height: self.maximum_foot_height,
            jumps_started: self.jumps_started,
            ticks: self.player_ticks,
            scripted: self.args.player_smoke,
            climbing: self.player.is_climbing(),
            climbing_ladder: self
                .player
                .climbing_ladder_index()
                .and_then(|index| self.imported_scene.as_ref()?.ladders.get(index))
                .map(|l| l.id.clone()),
            climb_ticks: self.climb_ticks,
            ladder_attachments: self.ladder_attachments,
            ladder_exits: self.ladder_exits,
            climb_up_distance: self.climb_up_distance,
            stance: self.player.stance().as_str(),
            collider_height: self.player.height(),
            stance_changes: self.stance_changes,
            blocked_stand_attempts: self.blocked_stand_attempts,
            crouch_ticks: self.crouch_ticks,
            prone_ticks: self.prone_ticks,
            minimum_camera_height: self.minimum_camera_height,
            camera_ceiling_clamps: self.camera_ceiling_clamps,
            camera_clearance_violations: self
                .args
                .stance_smoke
                .map(|_| self.camera_clearance_violations),
            horizontal_stall_ticks: self
                .args
                .player_smoke
                .then_some(self.horizontal_stall_ticks),
            maximum_horizontal_stall_ticks: self
                .args
                .player_smoke
                .then_some(self.maximum_horizontal_stall_ticks),
        }
    }
}
