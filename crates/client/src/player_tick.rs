//! One fixed step in the windowed client. Input mapping and reactions to
//! authoritative outcomes are local. Movement and item rules are shared.
use super::*;
use native_engine::simulation::Movement;
impl App {
    pub(super) fn step_player(&mut self) -> Result<(), Box<dyn std::error::Error>> {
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
        self.dashboard.commit_recipe(self.life.alive());
        let move_ticks = self.args.smoke_move_ticks.unwrap_or(90);
        let scripted_moving = if self.args.stance_smoke.is_some() {
            StanceProbe::moving(self.player_ticks, move_ticks)
        } else {
            self.player_ticks < move_ticks
        };
        let desired = if let Some(stance) = self.args.scripted_stance(self.player_ticks, move_ticks)
        {
            stance
        } else {
            self.stance_controls.sample(
                self.player.stance(),
                self.jump_pending || self.keys.contains(&KeyCode::Space),
                self.player.is_climbing(),
                native_engine::simulation::clock::deadline(self.player_ticks + 1),
            )
        };
        // The engine resolves automatic ladder entry before ground stance
        // requests, matching SDK stance.simulate's order before movement.
        let actions = native_engine::simulation::ActionStart::begin(
            &mut self.gestures,
            &mut self.player,
            self.life.alive(),
            self.dashboard.hands_busy(),
            desired,
        );
        let pose_request = actions.requested;
        let input = if (self.menu.is_open() || self.dashboard.open()) && !self.args.player_smoke {
            PlayerInput::default()
        } else if self.args.player_smoke {
            PlayerInput {
                wish_direction: if scripted_moving {
                    if self.imported_scene.is_some() {
                        [self.yaw.sin(), -self.yaw.cos()]
                    } else {
                        [0., -1.]
                    }
                } else {
                    [0.; 2]
                },
                sprint: !self.args.smoke_walk,
                jump: self.args.stance_smoke.is_none() && self.player_ticks == 30,
            }
        } else {
            let forward =
                Vec3::new(self.yaw.sin(), 0., -self.yaw.cos()) * self.vision.controls.forward;
            let right = Vec3::new(self.yaw.cos(), 0., self.yaw.sin()) * self.vision.controls.right;
            let mut wish = Vec3::ZERO;
            for (key, direction) in [
                (KeyCode::KeyW, forward),
                (KeyCode::KeyS, -forward),
                (KeyCode::KeyD, right),
                (KeyCode::KeyA, -right),
            ] {
                if self.keys.contains(&key) {
                    wish += direction;
                }
            }
            PlayerInput {
                wish_direction: [wish.x, wish.z],
                sprint: self.keys.contains(&KeyCode::ShiftLeft),
                jump: std::mem::take(&mut self.jump_pending) || self.keys.contains(&KeyCode::Space),
            }
        };
        // Tutorial enables legacy oxygen height with default water elevation 0.
        // Imported static geometry currently supplies no water or weather volumes.
        let environment =
            native_engine::life::Environment::from_height(self.player.position[1], 0.);
        let movement = Movement::begin(&mut self.life, &self.player, input, environment);
        let input = movement.input;
        let previous = self.player.position;
        let grounded = self.player.grounded;
        let was_climbing = self.player.is_climbing();
        // Keep the source cache snapshot and material pose before movement.
        // Querying geometry updates diagnostics, never this source cache.
        let source_was_grounded = self.source_ground.cached_grounded();
        let pre_sound_ground = self.check_sound_ground(previous, grounded);
        let ladder_input = LadderInput {
            view_forward: [self.yaw.sin(), -self.yaw.cos()],
            forward: if (self.menu.is_open() || self.dashboard.open()) && !self.args.player_smoke {
                0.
            } else if self.args.player_smoke {
                if scripted_moving { 1. } else { 0. }
            } else {
                (u8::from(self.keys.contains(&KeyCode::KeyW)) as f32
                    - u8::from(self.keys.contains(&KeyCode::KeyS)) as f32)
                    * self.vision.controls.forward
            },
        };
        let busy = self.dashboard.using_item();
        if self.life.alive() && !busy && self.activate_focus(ladder_input.forward) {
            // The approach has already committed this tick's ladder movement.
            self.audio_listener = (Vec3::from_array(self.player.position)
                + Vec3::Y * self.player.eye_height())
            .to_array();
        } else {
            movement.advance(
                &mut self.player,
                native_engine::ground::DropWorld {
                    boxes: &self.world.obstacles,
                    terrain: self.terrain.as_ref(),
                    triangles: self.triangle_scene.as_ref(),
                },
                ladder_input,
                if busy { &[] } else { &self.ladders },
            );
        }
        match self.player.last_stance_change() {
            StanceChange::Applied => self.stance_changes += 1,
            StanceChange::BlockedByGeometry if desired == PlayerStance::Stand => {
                self.blocked_stand_attempts += 1;
            }
            _ => {}
        }
        if self.terrain.is_none() {
            Movement::constrain_floor(&mut self.player);
        }
        // Scripted traversal reports distinguish merely reaching a platform
        // from stopping at its edge first. A stall is <10% of commanded forward
        // progress, excluding intentional rest and vertical ladder movement.
        if self.args.player_smoke {
            let wish_length = input.wish_direction[0].hypot(input.wish_direction[1]);
            let stalled = if wish_length > 0.1 && !was_climbing && !self.player.is_climbing() {
                let progress = ((self.player.position[0] - previous[0]) * input.wish_direction[0]
                    + (self.player.position[2] - previous[2]) * input.wish_direction[1])
                    / wish_length;
                let commanded = wish_length.min(1.)
                    * self.player.stance().speed(input.sprint)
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
        self.horizontal_distance += ((self.player.position[0] - previous[0]).powi(2)
            + (self.player.position[2] - previous[2]).powi(2))
        .sqrt();
        self.maximum_foot_height = self.maximum_foot_height.max(self.player.position[1]);
        let climbing = self.player.is_climbing();
        let outcome = movement.finish(&mut self.life, &self.player);
        let jumped = outcome.jumped;
        self.jumps_started += u64::from(jumped);
        let motion = outcome.motion;
        let fracture = outcome.fractured;
        let aim = dashboard::Aim {
            origin: Vec3::from_array(self.player.position) + Vec3::Y * self.player.eye_height(),
            direction: self.look().forward(),
            world: native_engine::ground::DropWorld {
                boxes: &self.world.obstacles,
                terrain: self.terrain.as_ref(),
                triangles: self.triangle_scene.as_ref(),
            },
        };
        // This frame's input was sampled before Life. Observe expiry and
        // a possible new dose separately, even on the same equipment frame.
        let expired_swap = self.vision.update(self.life.vision());
        let tick = self.player_ticks + 1;
        let (inventory, changes) = if let Some(hands) = self.dashboard.hands() {
            let frame = actions.commit(
                tick,
                hands,
                &mut self.gestures,
                &motion,
                &mut self.life,
                Some(aim),
            );
            (Some(frame.hands), frame.gestures)
        } else {
            (
                None,
                actions.finish(&mut self.gestures, &motion, &self.life, false),
            )
        };
        let dose_swap = self.vision.update(self.life.vision());
        if expired_swap != dose_swap {
            self.dashboard.swap_held_buttons(&self.life);
        }
        // Presentation drains the two gesture phases around the committed
        // hand change. Neither presentation path feeds back into the rules.
        if fracture && let Some(audio) = self.playback.as_mut() {
            audio.fracture(self.player.eye_height());
        }
        if let Some(preview) = &mut self.preview {
            preview.present_gesture(
                changes.before.change,
                false,
                changes.before.busy,
                self.player_ticks,
            )?;
        }
        if let Some(events) = inventory {
            self.dashboard
                .present_inventory(tick, events, self.preview.as_mut())?;
        }
        self.dashboard.update_vitals(self.life.vitals());
        if !self.life.alive() {
            self.menu.close();
            self.interaction.cancel();
            self.jump_pending = false;
            self.keys.clear();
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
            preview.present_gesture(changes.after.change, true, changes.after.busy, tick)?;
            preview.resolve_pose(
                &motion,
                self.player_ticks + 1,
                input.wish_direction,
                self.yaw,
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
        self.dashboard.advance_drops(
            Some(&self.simulator),
            native_engine::ground::DropWorld {
                boxes: &self.world.obstacles,
                terrain: self.terrain.as_ref(),
                triangles: self.triangle_scene.as_ref(),
            },
            Vec3::from_array(self.player.position),
        );
        // Publish drops and Nearby on the tick that changed inventory.
        // A redraw can follow zero or several fixed steps.
        self.sync_drops()?;
        self.player_ticks += 1;
        self.tick_focus(climbing || (motion.sprinting && motion.requested_moving));
        self.camera_motion.record_tick(motion.position);
        Ok(())
    }
}
