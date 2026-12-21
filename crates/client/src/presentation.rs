//! Presentation of a committed simulation state and frame measurements.
use super::*;

impl App {
    pub(super) fn frame(&mut self) -> Result<(), Box<dyn Error>> {
        let profile =
            self.args.frames.is_some() || self.args.report.is_some() || self.args.gpu_timing;
        let now = Instant::now();
        let delta = (now - self.last_frame).min(Duration::from_millis(250));
        self.last_frame = now;
        let dt = delta.as_secs_f32();
        let prepare = Samples::start(profile);
        let camera_dt = if self.args.player_smoke && !self.args.realtime_player_smoke {
            1. / 60.
        } else {
            dt
        };
        self.camera_height
            .update(self.player.eye_height(), camera_dt);
        let alpha = self.presentation_alpha();
        let feet = self.camera_motion.sample(alpha);
        let (eye, clamped) = self.camera_sample(feet);
        self.audio_listener = eye.to_array();
        self.camera_ceiling_clamps += u64::from(clamped);
        let eye_height = eye.y - feet.y;
        self.minimum_camera_height = self.minimum_camera_height.min(eye_height);
        if clamped {
            self.camera_height.limit(eye_height);
        }
        if self.args.stance_smoke.is_some() {
            self.camera_clearance_violations += u64::from(camera_overlaps_solids(
                eye,
                &self.world.obstacles,
                self.triangle_scene.as_ref(),
            ));
        }
        let look = self.presentation_look();
        self.update_title(now, false);
        let window = self.window.as_ref().ok_or("Frame without a live window")?;
        let size = window.inner_size();
        if self.args.character_png.is_some() {
            Preview::check_window(window)?;
        } else if size.width == 0 || size.height == 0 || window.is_minimized() == Some(true) {
            self.fps_counter.reset_measurement();
            return Ok(());
        }
        let r = self
            .renderer
            .as_mut()
            .ok_or("Frame without an initialized renderer")?;
        let forced =
            !self.forced_recreation_done && self.args.recreate_at_frame == Some(self.frames);
        if self.resized || forced {
            let previous_builds = r.swapchain_builds();
            r.recreate(window)?;
            r.drain_gpu_times(&mut self.gpu_frame_times_ms);
            // The window can shrink to zero between size checks. In that case
            // recreate returns Ok without a build. Retry at the same frame.
            if r.swapchain_builds() == previous_builds {
                return Ok(());
            }
            self.forced_recreation_done |= forced;
            if let Some(p) = &self.preview {
                self.menu.prepare(
                    r,
                    p.gesture_ids(),
                    self.args.player_view.is_some() && !self.ladders.is_empty(),
                )?;
            }
            self.dashboard
                .resize(r.dimensions(), self.args.ui_scale.unwrap_or(1.));
            self.gpu = Some(GpuInfo::from_renderer(r, window));
            self.resized = false;
        }
        self.dashboard.drain_sounds(
            self.playback.as_mut(),
            self.audio_listener,
            self.player.position,
        );
        self.sync_menu_context();
        self.drive_menu_probe()?;
        self.geometry.receive();
        if let Some(preview) = &mut self.preview {
            if self.frames == 0
                && let Some(side) = self.args.lean_smoke
            {
                preview.select_shoulder(side);
            }
            preview.update_camera(
                camera::third::Frame {
                    feet,
                    eye,
                    yaw: look.yaw,
                    pitch: look.pitch,
                    stance: self.player.stance(),
                    dt: camera_dt,
                    obstacles: &self.world.obstacles,
                    triangles: self.triangle_scene.as_ref(),
                    terrain: self.terrain.as_ref(),
                },
                self.args.view_smoke.then_some(self.frames),
                if self.menu.is_open() || self.dashboard.open() {
                    None
                } else if self.args.player_smoke {
                    self.args
                        .lean_smoke
                        .filter(|_| self.args.lean_release_at.is_none_or(|t| self.frames < t))
                } else {
                    self.args.lean_keys.held(&self.keys)
                },
            )?;
        }
        let hint = self.focus_hint(self.preview.as_ref().and_then(Preview::current_view));
        let selected = self.interaction.selected_item();
        self.geometry.highlight.update(
            selected
                .map(|i| i.id as usize)
                .or(self.geometry.outlined_object),
            self.args.outline_quality,
            camera_dt,
        );
        let r = self
            .renderer
            .as_mut()
            .ok_or("Frame without an initialized renderer")?;
        if self.args.effects_smoke {
            health_feedback::Frame::probe(self.frames).submit(r)?;
        } else {
            self.health_feedback
                .update(&self.life, camera_dt)
                .submit(r)?;
        }
        let focus = selected.map(|i| (i.id, self.dashboard.highlight(i.kind)));
        let rack;
        let drops = if self.args.catalog_smoke {
            rack = r.catalog_probe(self.frames, eye, look.forward())?;
            &rack[..]
        } else {
            self.dashboard.local_ground_instances(self.player.position)
        };
        r.set_ground(
            drops,
            self.player.position,
            if self.args.effects_smoke && self.frames % 80 >= 20 {
                drops.first().map(|d| (d.id, [0., 1., 0.]))
            } else {
                focus
            },
            (self.player_ticks as f64 + f64::from(alpha as f32)) / 60.,
        )?;
        let capture =
            self.args.capture.as_deref().filter(|_| {
                !self.captured && self.frames == self.args.capture_at_frame.unwrap_or(0)
            });
        let draw;
        r.measure_waits(profile);
        let outcome = if let Some(preview) = &mut self.preview {
            if self.args.switch_smoke {
                self.switches.applied(&self.dashboard, self.frames);
            }
            preview.sample_pose(self.player_ticks, alpha as f32)?;
            if self.args.switch_smoke {
                self.switches.sampled(preview, self.frames);
            }
            r.prefetch_pages(self.dashboard.page_hints());
            preview.page_assets(r);
            self.dashboard.inspect(
                preview,
                self.player_ticks,
                self.life.alive().then(|| self.player.stance()),
                camera_dt,
            )?;
            if !self
                .dashboard
                .draw(r, &mut self.menu, preview.face_index(), hint)?
            {
                self.menu
                    .draw(r, preview.gesture_ids(), hint, |list, theme| {
                        self.dashboard.draw_hotbar(list, theme);
                    });
            }
            self.cpu.prepare.stop(prepare);
            draw = Samples::start(profile);
            let result = preview.draw(r, &self.geometry, feet, look.yaw, self.frames)?;
            if result.presented && self.args.switch_smoke {
                self.switches.submitted(preview, r, self.frames);
            }
            result
        } else {
            self.cpu.prepare.stop(prepare);
            draw = Samples::start(profile);
            r.draw(&self.geometry, eye, eye + look.forward(), capture)?
        };
        self.cpu.submit.stop(draw);
        if let Some(waits) = r.take_waits() {
            self.cpu.fence.add(waits.fence);
            self.cpu.acquire.add(waits.acquire);
            self.cpu.present.add(waits.present);
        }
        // Even a skipped acquire can retire earlier successful presentations.
        r.drain_gpu_times(&mut self.gpu_frame_times_ms);
        if let Some(gpu) = &mut self.gpu {
            gpu.record_frame(r, &self.geometry, self.forced_recreation_done);
        }
        if outcome.presented {
            self.frames += 1;
            self.captured |= capture.is_some();
            let now = Instant::now();
            self.fps_counter.presented(now);
            if let Some(previous) = self.previous_present.replace(now)
                && (self.args.frames.is_some()
                    || self.args.report.is_some()
                    || self.args.gpu_timing)
            {
                self.frame_times_ms.presented(self.frames, now - previous);
            }
        }
        self.resized = outcome.needs_recreate;
        Ok(())
    }
}
