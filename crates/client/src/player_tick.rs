//! One fixed step in the windowed client. Input mapping and reactions to
//! authoritative outcomes are local. Movement and item rules are shared.
use super::*;
use native_engine::simulation::TurnInput;

impl App {
    pub(super) fn step_player(
        &mut self,
        world_tick: u64,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.script_view()?;
        let respawned = self.inputs.take_respawn() && self.respawn_local();
        if self.args.switch_smoke {
            self.switches
                .tick(&mut self.dashboard, self.player_ticks, self.frames)?;
        } else if self.args.catalog_smoke {
            self.dashboard.catalog_probe(self.player_ticks)?;
        } else if self.player_ticks == 0
            && let Some(digit) = self.args.smoke_hotkey
        {
            self.dashboard
                .switch_slot(usize::from((digit + 9) % 10))
                .ok_or("Missing scripted hotbar item")?;
        }
        let was_inventory = self.dashboard.inventory_open();
        let actions = self.dashboard.turn_actions(&self.life, respawned);
        let item_input = self.dashboard.commit_item_input(
            world_tick,
            actions.active(),
            &self.player,
            native_engine::ground::DropWorld {
                boxes: &self.world.obstacles,
                terrain: self.terrain.as_ref(),
                triangles: self.triangle_scene.as_ref(),
            },
        );
        if item_input {
            self.interaction.cancel();
            if was_inventory && !self.dashboard.open() {
                self.after_dashboard_close(true, false);
            }
        }
        let move_ticks = self.args.smoke_move_ticks.unwrap_or(90);
        let scripted_moving = if self.args.stance_smoke.is_some() {
            StanceProbe::moving(self.player_ticks, move_ticks)
        } else {
            self.player_ticks < move_ticks
        };
        let (controls, desired) = if self.args.player_smoke {
            let desired = self
                .args
                .scripted_stance(self.player_ticks, move_ticks)
                .unwrap_or_else(|| {
                    self.stance_controls.sample(
                        self.player.stance(),
                        false,
                        self.player.is_climbing(),
                        native_engine::simulation::clock::deadline(self.player_ticks + 1),
                    )
                });
            let mut input = TurnInput::from_axes(
                self.yaw.radians(),
                self.pitch,
                [
                    0.,
                    locomotion_probe::axis(
                        self.player_ticks,
                        scripted_moving,
                        self.args.smoke_shuttle_ticks,
                    ),
                ],
                !self.args.smoke_walk,
                self.args.stance_smoke.is_none()
                    && self.args.smoke_shuttle_ticks.is_none()
                    && self.player_ticks == 30,
            );
            // The sandbox traversal probe follows a fixed world-space route.
            if scripted_moving && self.imported_scene.is_none() {
                input.movement.wish_direction = [0., -1.];
            }
            (input, desired)
        } else {
            KeyboardSample {
                keys: &self.keys,
                controls: self.vision.controls,
                yaw: self.yaw.radians(),
                pitch: self.pitch,
                blocked: self.menu.is_open() || self.dashboard.open(),
            }
            .sample(
                &mut self.jump_pending,
                &mut self.stance_controls,
                &self.player,
                self.player_ticks + 1,
            )
        };
        let previous = self.player.position;
        let grounded = self.player.grounded;
        let was_climbing = self.player.is_climbing();
        // Keep the source cache snapshot and material pose before movement.
        // Querying geometry updates diagnostics, never this source cache.
        let source_was_grounded = self.source_ground.cached_grounded();
        let pre_sound_ground = self.check_sound_ground(previous, grounded);
        let held_lean = crate::camera::lean::for_tick(
            self.held_lean(self.player_ticks).map(Into::into),
            self.interaction_aim.shoulder().is_some(),
            self.last_shoulder_press,
            self.player_ticks + 1,
        );
        let attached = self.activate_focus(controls, actions, held_lean);
        if attached {
            self.audio_listener = (Vec3::from_array(self.player.position)
                + Vec3::Y * self.player.eye_height())
            .to_array();
        }
        let input_tick = native_engine::simulation::PlayerTick {
            lean: held_lean,
            tick: world_tick,
            input: controls.movement,
            ladder: controls.ladder,
            desired,
            direction: controls.direction,
            world: &mut self.world,
            simulator: &self.simulator,
            scene: native_engine::simulation::Scene {
                terrain: self.terrain.as_ref(),
                triangles: self.triangle_scene.as_ref(),
                ladders: &self.ladders,
                ..Default::default()
            },
            attached,
        }
        .for_respawn(respawned);
        let result = self.dashboard.advance_player(
            input_tick,
            &mut self.player,
            &mut self.life,
            &mut self.gestures,
            controls.yaw,
            &mut self.vision,
        )?;
        // A sandbox without an inventory has only its local player. For
        // profiled sessions all post-step observations use the same seat as
        // the host writer, before any presentation caches are updated.
        let completed =
            self.dashboard
                .completed(&self.world, &self.player, &self.life, &self.gestures)?;
        let player = completed.map_or(&self.player, |state| state.player());
        // Visual playback starts with this window even for an older world.
        let tick = self.player_ticks + 1;
        let input = result.input;
        let pose_request = result.requested;
        let outcome = result.movement;
        match player.last_stance_change() {
            StanceChange::Applied => self.stance_changes += 1,
            StanceChange::BlockedByGeometry if desired == PlayerStance::Stand => {
                self.blocked_stand_attempts += 1;
            }
            _ => {}
        }
        // Scripted traversal reports distinguish merely reaching a platform
        // from stopping at its edge first. A stall is <10% of commanded forward
        // progress, excluding intentional rest and vertical ladder movement.
        if self.args.player_smoke {
            let wish_length = input.wish_direction[0].hypot(input.wish_direction[1]);
            let stalled = if wish_length > 0.1 && !was_climbing && !player.is_climbing() {
                let progress = ((player.position[0] - previous[0]) * input.wish_direction[0]
                    + (player.position[2] - previous[2]) * input.wish_direction[1])
                    / wish_length;
                let commanded = wish_length.min(1.)
                    * player.stance().speed(input.sprint)
                    * native_engine::FIXED_DT;
                progress < commanded * 0.1
            } else {
                false
            };
            self.horizontal_stall_ticks += u64::from(stalled);
            self.horizontal_stall_run = if stalled {
                self.horizontal_stall_run + 1
            } else {
                0
            };
            self.maximum_horizontal_stall_ticks = self
                .maximum_horizontal_stall_ticks
                .max(self.horizontal_stall_run);
        }
        let distance = ((player.position[0] - previous[0]).powi(2)
            + (player.position[2] - previous[2]).powi(2))
        .sqrt();
        self.horizontal_distance += distance;
        if self.args.player_smoke {
            self.travel.record(
                tick,
                input,
                controls.ladder.view_forward,
                distance,
                outcome.jumped,
            );
        }
        self.maximum_foot_height = self.maximum_foot_height.max(player.position[1]);
        let climbing = player.is_climbing();
        self.dashboard.present_bodies()?;
        let jumped = outcome.jumped;
        self.jumps_started += u64::from(jumped);
        let motion = outcome.motion;
        let fracture = outcome.fractured;
        let inventory = result.hands;
        let changes = result.gestures;
        // Presentation drains the two gesture phases around the committed
        // hand change. Neither presentation path feeds back into the rules.
        if fracture && let Some(audio) = self.playback.as_mut() {
            audio.fracture(self.player.eye_height());
        }
        if let Some(preview) = &mut self.preview {
            preview.present_gesture(changes.before, false, self.player_ticks)?;
        }
        if let Some(events) = inventory {
            self.dashboard
                .present_inventory(tick, events, self.preview.as_mut())?;
        }
        self.dashboard.update_vitals(self.life.vitals());
        if !self.life.alive() {
            self.inputs
                .closed_on_death(self.dashboard.take_restore(), self.menu.close());
            self.interaction.cancel();
            self.jump_pending = false;
            platform_input::clear_pressed(&mut self.keys, &mut self.fps_counter);
            self.stance_controls.cancel_keys();
        }
        self.climb_ticks += u64::from(climbing);
        self.ladder_attachments += u64::from(!was_climbing && climbing);
        self.ladder_exits += u64::from(was_climbing && !climbing);
        if was_climbing || climbing {
            self.climb_up_distance += (self.player.position[1] - previous[1]).max(0.);
        }
        self.crouch_ticks += u64::from(self.player.stance() == PlayerStance::Crouch);
        self.prone_ticks += u64::from(self.player.stance() == PlayerStance::Prone);
        let source_outcome = if self.contacts.is_some() {
            if climbing {
                let sample = self
                    .contacts
                    .as_mut()
                    .and_then(|contacts| contacts.ladder(previous).ok());
                if let Some(sample) = sample {
                    self.source_ground.record_single_check(sample)
                }
                sample.map(
                    |current| native_engine::motion_audio::phase::GroundPhaseOutcome {
                        current,
                        landing: None,
                    },
                )
            } else if let Some(pre) = pre_sound_ground {
                let post = if !source_was_grounded {
                    self.check_sound_ground(self.player.position, self.player.grounded)
                } else {
                    None
                };
                match self
                    .source_ground
                    .begin(pre)
                    .finish(NormalBranch::MoveAndLanding, post)
                {
                    Ok(outcome) => Some(outcome),
                    Err(_) => {
                        self.motion_sound_errors = self.motion_sound_errors.saturating_add(1);
                        None
                    }
                }
            } else {
                None
            }
        } else {
            None
        };
        let sound_grounded = if self.contacts.is_some() {
            source_outcome.is_some_and(|outcome| outcome.current.grounded())
        } else {
            self.player.grounded
        };
        let landing_impact = if was_climbing || climbing {
            None
        } else if self.contacts.is_some() {
            source_outcome
                .and_then(|outcome| outcome.landing)
                .and(self.player.move_vertical_velocity())
        } else {
            self.player.landing_impact()
        };
        // Source material is retained from PRE or POST according to the old
        // source cache, while the event is emitted from the current player pose.
        if pose_request == Some(motion.stance) && !self.player.is_climbing() {
            self.stance_controls.adopt(motion.stance);
        }
        // A newly equipped item owns the visual layer already. Do not send
        // a stale gesture stop after the equipment action has started.
        if let Some(preview) = &mut self.preview {
            preview.present_gesture(changes.after, true, tick)?;
            preview.resolve_pose(
                &motion,
                self.player_ticks + 1,
                input.wish_direction,
                self.yaw.radians(),
            )?;
        }
        let sound_sample = MotionSoundSample::local(
            motion,
            (self.player_ticks + 1) as f64 * f64::from(native_engine::FIXED_DT),
            sound_grounded,
            landing_impact,
        );
        let surface = if let Some(contacts) = &self.contacts {
            source_outcome
                .and_then(|outcome| outcome.current.material())
                .and_then(|token| contacts.material_name(token))
        } else if climbing {
            Some("Tile")
        } else {
            self.args.audio_surface.as_deref()
        };
        // Most recent actual presentation camera, including height smoothing
        // and ceiling constraints. No additional collision query per audio tick.
        let listener = self.audio_listener;
        let playback = &mut self.playback;
        let timing = self
            .motion_sound
            .advance_with_timing(sound_sample, |request| {
                playback
                    .as_mut()
                    .is_some_and(|audio| audio.handle(request, surface, listener))
            });
        if timing.is_err() {
            self.motion_sound_errors = self.motion_sound_errors.saturating_add(1);
        }
        if let Some(preview) = &mut self.preview {
            if self.args.character_step_sync {
                if let Ok(timing) = timing {
                    preview.record_step_motion(&sound_sample, timing);
                }
            } else {
                preview.record_motion(&motion, previous);
            }
        }
        // Nearby is a view of already committed bodies.
        self.dashboard.project_nearby(
            &self.player,
            native_engine::ground::DropWorld {
                boxes: &self.world.obstacles,
                terrain: self.terrain.as_ref(),
                triangles: self.triangle_scene.as_ref(),
            },
        )?;
        self.player_ticks += 1;
        self.tick_focus(held_lean.filter(|_| !motion.blocks_lean()));
        self.camera_motion.record_tick(motion.position);
        Ok(())
    }
}

pub(crate) struct KeyboardSample<'a> {
    pub keys: &'a HashSet<KeyCode>,
    pub controls: vision::Controls,
    pub yaw: f32,
    pub pitch: f32,
    pub blocked: bool,
}

impl KeyboardSample<'_> {
    pub fn sample(
        self,
        jump_pending: &mut bool,
        stance: &mut StanceControls,
        player: &Player,
        tick: u64,
    ) -> (TurnInput, PlayerStance) {
        let input = keyboard(
            self.keys,
            self.controls,
            jump_pending,
            self.yaw,
            self.pitch,
            self.blocked,
        );
        let desired = stance.sample(
            player.stance(),
            input.movement.jump,
            player.is_climbing(),
            native_engine::simulation::clock::deadline(tick),
        );
        (input, desired)
    }
}

/// Physical keys and local vision effects are the window's only axis mapping.
pub(crate) fn keyboard(
    keys: &HashSet<KeyCode>,
    controls: vision::Controls,
    jump_pending: &mut bool,
    yaw: f32,
    pitch: f32,
    blocked: bool,
) -> TurnInput {
    let edge = std::mem::take(jump_pending);
    if blocked {
        return TurnInput::looking(yaw, pitch);
    }
    let axis = |positive, negative| {
        f32::from(i8::from(keys.contains(&positive)) - i8::from(keys.contains(&negative)))
    };
    TurnInput::from_axes(
        yaw,
        pitch,
        [
            axis(KeyCode::KeyD, KeyCode::KeyA) * controls.right,
            axis(KeyCode::KeyW, KeyCode::KeyS) * controls.forward,
        ],
        keys.contains(&KeyCode::ShiftLeft),
        edge || keys.contains(&KeyCode::Space),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn window_view_keeps_sub_wire_angles_even_with_blocked_movement() {
        let c = vision::VisionInput::new(Some(7)).controls;
        let (yaw, pitch) = (30.004_f32.to_radians(), -13.003_f32.to_radians());
        let keys = HashSet::from([KeyCode::KeyD]);
        for blocked in [false, true] {
            let input = keyboard(&keys, c, &mut false, yaw, pitch, blocked);
            let expected = Vec3::new(
                yaw.sin() * pitch.cos(),
                pitch.sin(),
                -yaw.cos() * pitch.cos(),
            );
            assert!(input.direction.abs_diff_eq(expected, 1e-6));
            assert_eq!(input.yaw, yaw);
            assert_eq!(input.movement.wish_direction == [0.; 2], blocked);
        }
    }

    #[test]
    fn opposing_keys_cancel_exactly_before_rotating_the_remaining_axis() {
        let c = vision::VisionInput::new(Some(7)).controls;
        for angle in [30_f32, 15., 60., 37., 11., 121.] {
            let from = |keys| {
                keyboard(&keys, c, &mut false, angle.to_radians(), 0., false)
                    .movement
                    .wish_direction
            };
            let single = from(HashSet::from([KeyCode::KeyW]));
            let combined = from(HashSet::from([KeyCode::KeyW, KeyCode::KeyA, KeyCode::KeyD]));
            assert_eq!(combined, single, "yaw {angle}");
        }
    }
}
