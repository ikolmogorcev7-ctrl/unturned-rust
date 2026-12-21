//! Frame acquisition, recording, submission and presentation.
use super::*;

impl Renderer {
    pub(super) fn draw_inner(
        &mut self,
        geometry: Option<&SceneGeometry>,
        eye: Vec3,
        target: Vec3,
        capture: Option<&Path>,
        culling_enabled: bool,
        character_input: Option<CharacterInput<'_, '_>>,
    ) -> Result<DrawOutcome> {
        if let Some(input) = character_input {
            validate_character_profile(
                input.profile(),
                self.material.is_some(),
                geometry.is_some(),
            )?;
        }
        self.update_budget(false);
        let character_frame = character_input.and_then(CharacterInput::frame);
        submission::FrameGuard::check(&self.submission_failed)?;
        let checked_vp = if let Some(input) = character_input {
            let vp = input.camera(eye, target, self.dimensions())?;
            if let Some(frame) = character_frame {
                self.character
                    .as_ref()
                    .ok_or("No character installed")?
                    .validate_frame(frame, &vp)?;
            }
            Some(vp)
        } else {
            None
        };
        if self.material.is_some() && geometry.is_some() {
            return Err("Use draw_material for a MaterialScene renderer".into());
        }
        self.ctx.retire_upload(false)?;
        let static_vertices = geometry.map_or(&[][..], SceneGeometry::upload_vertices);
        let body_instances = geometry.map_or(&[][..], SceneGeometry::body_instances);
        let static_bytes = mem::size_of_val(static_vertices);
        let dynamic_bytes = mem::size_of_val(body_instances);
        let bytes = static_bytes
            .checked_add(dynamic_bytes)
            .ok_or("Vertex buffer size overflow")?;
        let floor_vertices = geometry.map_or(0, SceneGeometry::floor_vertices);
        if bytes as u64 > VERTEX_BUFFER_BYTES || static_vertices.len() < floor_vertices {
            return Err("Scene exceeds native vertex buffer capacity".into());
        }
        let upload_static =
            geometry.is_some_and(|g| self.uploaded_static_revision != Some(g.static_revision()));
        if capture.is_some() && !self.capture_enabled {
            return Err("Renderer was not initialized for frame capture".into());
        }
        // Naga's SPIR-V backend flips clip Y; glam uses Vulkan's 0..1 depth convention.
        let view_projection = checked_vp.unwrap_or_else(|| {
            Mat4::perspective_rh(
                65_f32.to_radians(),
                self.extent.width as f32 / self.extent.height as f32,
                0.05,
                300.,
            ) * Mat4::look_at_rh(eye, target, Vec3::Y)
        });
        if !body_instances.is_empty() && self.bodies_pipeline == vk::Pipeline::null() {
            if self.material.is_some() || static_vertices.len() < crate::scene::BODY_VERTICES {
                return Err("Missing body prototype".into());
            }
            self.create_scene_pipeline(Program::Bodies, None)?;
        }
        let ground_color = if let (Some(_), Some(gpu)) = (geometry, &mut self.ground) {
            let color = gpu.prepare(view_projection);
            if self.ground_pipeline == vk::Pipeline::null() {
                self.create_ground_pipeline(None)?;
            }
            color
        } else {
            None
        };
        self.sync_pages()?;
        let selected = geometry.and_then(|g| {
            if let Some(color) = ground_color {
                Some((None, &g.highlight, color))
            } else {
                g.outline_range()
                    .map(|range| (Some(range), &g.highlight, [0., 1., 0.]))
            }
        });
        if let Some((_, style, _)) = &selected
            && self.halo.is_none()
            && self.outline_retry.ready(self.last_submit)
        {
            let request = style.quality.filter();
            let low = crate::highlight::Quality::Low.filter();
            let ledger = &self.ctx.ledger;
            let result = Halo::new(self, request);
            let mut pressure = result.is_err();
            let mut halo = ledger.optional(result)?;
            if halo.is_none() && request.factor < low.factor {
                let result = Halo::new(self, low);
                pressure |= result.is_err();
                halo = ledger.optional(result)?;
            }
            if let Some(halo) = halo {
                self.create_scene_pipeline(Program::Outline, Some(halo.mask.pass))?;
                self.halo = Some(halo);
                self.outline_retry.recovered("Outline");
            } else {
                self.outline_retry
                    .failed(self.last_submit, pressure, "Outline");
            }
        }
        if ground_color.is_some()
            && self.ground_mask == vk::Pipeline::null()
            && let Some(halo) = &self.halo
        {
            self.create_ground_pipeline(Some(halo.mask.pass))?;
        }
        let guard = submission::FrameGuard::new(&self.submission_failed)?;
        // An independent draw can only overlap another independent draw.
        // On changes to static data, after readback, or on a switch to a
        // single mutable stream, wait for both slots before writing anything.
        let independent = self.other.is_some()
            && !upload_static
            && geometry.is_some()
            // The streams updated by the host use disjoint slots. The GPU-only
            // targets for blur, outlines and grayscale stay on one graphics
            // queue. create_pass orders prior fragment reads and depth/color
            // writes before reuse, including across command buffers.
            && self.character.as_ref().is_none_or(|gpu| gpu.can_overlap())
            && slots::offset(VERTEX_BUFFER_BYTES as usize, static_bytes, dynamic_bytes, 0)
                .is_some();
        let overlap = independent && self.previous_independent;
        self.previous_independent = false;
        let retire_other = slots::select(&mut self.frame, self.other.as_mut(), overlap);
        let instance_start = if independent {
            slots::offset(
                VERTEX_BUFFER_BYTES as usize,
                static_bytes,
                dynamic_bytes,
                self.frame.index,
            )
            .ok_or("Invalid vertex slot")?
        } else {
            static_bytes
        };
        // SAFETY: the selected slot owns its pool, commands, timestamps and
        // acquire semaphore. Overlapping draws only write disjoint coherent
        // ranges. The shared depth image is ordered by the external subpass
        // dependency covering early and late fragment tests on this queue.
        // Presentation semaphores are per swapchain image and reused only after reacquiring that image.
        unsafe {
            let d = &self.ctx.device;
            let start = self.track_waits.then(std::time::Instant::now);
            if let Some(other) = &retire_other {
                d.wait_for_fences(&[other.fence], true, u64::MAX)?;
            }
            d.wait_for_fences(&[self.frame.fence], true, u64::MAX)?;
            let fence = start.map(|t| t.elapsed());
            // In overlap mode the immediately preceding submission may
            // still be reading the other slot. All older work is complete.
            let completed = self.last_submit.saturating_sub(u64::from(overlap));
            if let Some(s) = self.pages.as_mut() {
                s.completed(completed);
            }
            self.retired_particles
                .complete(completed, |bank| bank.release_completed())?;
            if !overlap {
                self.particles_used = false;
                if let Some(gpu) = &mut self.character {
                    gpu.note_completion();
                }
            }
            if let Some(timing) = retire_other.and_then(|s| s.timing.as_mut()) {
                // The inactive slot also passed its fence above. During overlap
                // it may still be running, so leave that query untouched.
                timing.collect_completed()?;
            }
            if let Some(timing) = &mut self.frame.timing {
                timing.collect_completed()?;
            }
            if geometry.is_some()
                && let Some(ground) = &mut self.ground
            {
                ground.upload(self.frame.index)?;
            }
            // A frame using mutable streams waited for all prior reads. No batch persists
            // across a skipped frame or an out-of-date swapchain.
            let first = character_frame.is_some_and(|f| f.viewmodel_count().is_some());
            let held = character_frame.map_or(&[][..], |f| f.particles);
            let portrait = character_frame.map_or(&[][..], |f| f.portrait);
            let portrait_end = self.portrait_end(portrait.len())?;
            let (third, hands) = if first {
                (&[][..], held)
            } else {
                (held, &[][..])
            };
            let extent = self.dimensions();
            let world = if let (Some(_), Some(gpu)) = (geometry, &mut self.ground) {
                gpu.project(
                    view_projection,
                    eye,
                    extent,
                    third,
                    character_frame.map_or(0., |f| f.particle_depth),
                )?
            } else {
                third
            };
            let ground_count = world.len() - third.len();
            let particles = if !world.is_empty() || !hands.is_empty() || !portrait.is_empty() {
                let gpu = self
                    .particles
                    .as_ref()
                    .ok_or("Missing particle resources")?;
                Some(gpu.stage(self.frame.index, world, hands, portrait)?)
            } else {
                None
            };
            let start = self.track_waits.then(std::time::Instant::now);
            let (index, suboptimal) = match self.ctx.swap_api.acquire_next_image(
                self.swapchain,
                u64::MAX,
                self.frame.acquire,
                vk::Fence::null(),
            ) {
                Ok(v) => v,
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                    guard.completed();
                    return Ok(DrawOutcome {
                        presented: false,
                        needs_recreate: true,
                    });
                }
                Err(e) => return Err(e.into()),
            };
            let acquire = start.map(|t| t.elapsed());
            if let Some(frame) = character_frame {
                self.character
                    .as_mut()
                    .ok_or("No character installed")?
                    .upload_positions(
                        self.frame.index,
                        frame,
                        &checked_vp.ok_or("Missing checked character VP")?,
                    )?;
            }
            // Static-only imports keep their vertex storage across frames
            // and swapchain rebuilds. Map only if this command writes data.
            if dynamic_bytes != 0 || (upload_static && static_bytes != 0) {
                let mapped = d.map_memory(
                    self.memory,
                    0,
                    (instance_start + dynamic_bytes) as u64,
                    vk::MemoryMapFlags::empty(),
                )?;
                self.upload_stats.scene_maps += 1;
                if upload_static && static_bytes != 0 {
                    ptr::copy_nonoverlapping(
                        static_vertices.as_ptr().cast::<u8>(),
                        mapped.cast::<u8>(),
                        static_bytes,
                    );
                    self.upload_stats.bytes += static_bytes as u64;
                    self.upload_stats.static_uploads += 1;
                }
                if dynamic_bytes != 0 {
                    ptr::copy_nonoverlapping(
                        body_instances.as_ptr().cast::<u8>(),
                        mapped.cast::<u8>().add(instance_start),
                        dynamic_bytes,
                    );
                    self.upload_stats.bytes += dynamic_bytes as u64;
                    self.upload_stats.dynamic_uploads += 1;
                }
                d.unmap_memory(self.memory);
            } else if bytes != 0 {
                self.upload_stats.skipped_maps += 1;
            }
            if upload_static {
                self.uploaded_static_revision = geometry.map(SceneGeometry::static_revision);
            }
            d.reset_command_pool(self.frame.pool, vk::CommandPoolResetFlags::empty())?;
            d.begin_command_buffer(self.frame.command, &vk::CommandBufferBeginInfo::default())?;
            if character_frame.is_some() {
                self.character
                    .as_ref()
                    .ok_or("No character installed")?
                    .host_dependency(self.frame.command);
            }
            if let Some(p) = &particles {
                p.host_dependency(d, self.frame.command);
            }
            if let Some(timing) = &self.frame.timing {
                timing.begin(self.frame.command);
            }
            let begin = |pass, framebuffer, extent: vk::Extent2D, color: [f32; 4]| {
                let clear = [
                    vk::ClearValue {
                        color: vk::ClearColorValue { float32: color },
                    },
                    vk::ClearValue {
                        depth_stencil: vk::ClearDepthStencilValue {
                            depth: 1.,
                            stencil: 0,
                        },
                    },
                ];
                let area = vk::Rect2D {
                    offset: vk::Offset2D::default(),
                    extent,
                };
                d.cmd_begin_render_pass(
                    self.frame.command,
                    &vk::RenderPassBeginInfo::default()
                        .render_pass(pass)
                        .framebuffer(framebuffer)
                        .render_area(area)
                        .clear_values(&clear),
                    vk::SubpassContents::INLINE,
                );
                d.cmd_set_viewport(
                    self.frame.command,
                    0,
                    &[vk::Viewport {
                        x: 0.,
                        y: 0.,
                        width: extent.width as f32,
                        height: extent.height as f32,
                        min_depth: 0.,
                        max_depth: 1.,
                    }],
                );
                d.cmd_set_scissor(self.frame.command, 0, &[area]);
            };
            let sky = [0.36, 0.60, 0.79, 1.];
            let present = || {
                begin(
                    self.render_pass,
                    self.framebuffers[index as usize],
                    self.extent,
                    sky,
                )
            };
            // Closed menus produce no packets. Culling and projection always
            // use the actual display aspect, including odd sizes.
            let background = self
                .background
                .as_ref()
                .filter(|_| self.overlay_blur && !self.overlay_items.is_empty());
            let gray = self.health.active();
            let scene_target = background.or(gray);
            let (pass, framebuffer, extent) = scene_target.map_or(
                (
                    self.render_pass,
                    self.framebuffers[index as usize],
                    self.extent,
                ),
                |bg| (bg.pass, bg.framebuffer, bg.extent),
            );
            let effect = selected.zip(self.halo.as_ref());
            let passes = [
                background.is_some(),
                gray.is_some(),
                self.health.tint.is_some(),
                effect.is_some(),
            ];
            begin(
                effect.as_ref().map_or(pass, |(_, h)| h.pause),
                framebuffer,
                extent,
                sky,
            );
            d.cmd_bind_pipeline(
                self.frame.command,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipeline,
            );
            if self.material.is_none() {
                d.cmd_bind_descriptor_sets(
                    self.frame.command,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.pipeline_layout,
                    0,
                    &[self.textures.as_ref().ok_or("Missing scene textures")?.set],
                    &[],
                );
            }
            if self.material.is_none() {
                d.cmd_bind_vertex_buffers(self.frame.command, 0, &[self.buffer], &[0]);
            }
            let matrix = view_projection.to_cols_array();
            if let Some(material) = &self.material {
                material.record(self.frame.command, self.pipeline_layout, &matrix);
            } else if let Some(geometry) = geometry {
                let push = std::slice::from_raw_parts(matrix.as_ptr().cast::<u8>(), 64);
                d.cmd_push_constants(
                    self.frame.command,
                    self.pipeline_layout,
                    vk::ShaderStageFlags::VERTEX,
                    0,
                    push,
                );
                // Preserve the original primitive order: floor, dynamic bodies, then
                // obstacles. This also preserves depth ties between touching faces.
                if floor_vertices != 0 {
                    d.cmd_draw(self.frame.command, floor_vertices as u32, 1, 0, 0);
                }
                if !body_instances.is_empty() {
                    // Set both base addresses explicitly. The prototype follows
                    // the last obstacle. Neither input needs a first-vertex bias.
                    d.cmd_bind_pipeline(
                        self.frame.command,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.bodies_pipeline,
                    );
                    d.cmd_bind_vertex_buffers(
                        self.frame.command,
                        0,
                        &[self.buffer, self.buffer],
                        &[
                            mem::size_of_val(geometry.static_vertices()) as u64,
                            instance_start as u64,
                        ],
                    );
                    d.cmd_draw(
                        self.frame.command,
                        crate::scene::BODY_VERTICES as u32,
                        body_instances.len() as u32,
                        0,
                        0,
                    );
                    d.cmd_bind_vertex_buffers(self.frame.command, 0, &[self.buffer], &[0]);
                    d.cmd_bind_pipeline(
                        self.frame.command,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.pipeline,
                    );
                }
                let emit = |range: std::ops::Range<u32>| {
                    d.cmd_draw(
                        self.frame.command,
                        range.end - range.start,
                        1,
                        range.start,
                        0,
                    )
                };
                self.culling_stats = match &mut self.visibility {
                    Some(v) => {
                        v.for_each_object_draw(geometry, view_projection, culling_enabled, emit)
                    }
                    None => culling::for_each_object_draw(
                        geometry,
                        view_projection,
                        culling_enabled,
                        emit,
                    ),
                };
                if let Some(ground) = &self.ground {
                    ground.record(self, false);
                }
                if let Some(((range, style, color), halo)) = effect {
                    // Preserve scene colour and depth. Only visible fragments
                    // contribute to the mask. Hands and HUD are drawn later.
                    d.cmd_end_render_pass(self.frame.command);
                    begin(halo.mask.pass, halo.mask.framebuffer, extent, [0.; 4]);
                    if let Some(range) = range {
                        d.cmd_bind_pipeline(
                            self.frame.command,
                            vk::PipelineBindPoint::GRAPHICS,
                            self.outline,
                        );
                        if self.ground.is_some() {
                            // The item draw uses its own atlas and two input streams.
                            d.cmd_bind_descriptor_sets(
                                self.frame.command,
                                vk::PipelineBindPoint::GRAPHICS,
                                self.pipeline_layout,
                                0,
                                &[self.textures.as_ref().ok_or("Missing scene textures")?.set],
                                &[],
                            );
                            d.cmd_bind_vertex_buffers(self.frame.command, 0, &[self.buffer], &[0]);
                        }
                        d.cmd_draw(
                            self.frame.command,
                            range.end - range.start,
                            1,
                            range.start,
                            0,
                        );
                    } else if let Some(ground) = &self.ground {
                        ground.record(self, true);
                    }
                    d.cmd_end_render_pass(self.frame.command);
                    let blurred = halo.blur(self.frame.command, extent, begin);
                    begin(
                        halo.resume(scene_target.is_some()),
                        framebuffer,
                        extent,
                        sky,
                    );
                    halo.composite(self.frame.command, extent, blurred, style.alpha, color);
                }
            }
            // Only the base camera has menu depth of field. Body and world
            // particles belong to that camera, even in a first-person frame.
            let draw_model = |frame| {
                self.character
                    .as_ref()
                    .ok_or("No character installed")?
                    .record(self.frame.command, view_projection, frame)
            };
            if let Some(body) = character_frame.filter(|_| !first) {
                draw_model(body)?;
                if let Some(s) = &self.pages {
                    s.held(self)
                }
            }
            if let Some(p) = &particles {
                p.record(self.frame.command, false)?;
            }
            if let Some(bg) = background {
                d.cmd_end_render_pass(self.frame.command);
                bg.make_readable(self.frame.command);
                // Both destinations clear full-size depth before drawing hands.
                if let Some(target) = gray {
                    begin(target.pass, target.framebuffer, target.extent, sky);
                } else {
                    present();
                }
                bg.draw(self.frame.command);
            }
            if let Some(hands) = character_frame.filter(|_| first) {
                if background.is_none() {
                    // Without a pass boundary, discard world depth explicitly.
                    let clear = vk::ClearAttachment::default()
                        .aspect_mask(vk::ImageAspectFlags::DEPTH)
                        .clear_value(vk::ClearValue {
                            depth_stencil: vk::ClearDepthStencilValue {
                                depth: 1.,
                                stencil: 0,
                            },
                        });
                    let rect = vk::ClearRect::default()
                        .rect(vk::Rect2D::default().extent(self.extent))
                        .layer_count(1);
                    d.cmd_clear_attachments(self.frame.command, &[clear], &[rect]);
                }
                draw_model(hands)?;
                if let Some(s) = &self.pages {
                    s.held(self)
                }
                if let Some(p) = &particles {
                    p.record(self.frame.command, true)?;
                }
            }
            if let Some(target) = gray {
                d.cmd_end_render_pass(self.frame.command);
                target.make_readable(self.frame.command);
                present();
                let mut params = [0.; 8];
                params[0] = self.health.blend;
                target.sample(self.frame.command, &[target.set], Some(params));
            }
            if let Some(overlay) = &self.overlay {
                if let Some(tint) = &self.health.tint {
                    overlay.record_slot(
                        self.frame.index,
                        self.frame.command,
                        std::slice::from_ref(tint),
                        (self.extent, None),
                        None,
                        None,
                    )?;
                }
                // Blur renders the scene at a reduced extent. The overlay always
                // targets the final framebuffer, including its depth attachment.
                overlay.record_slot(
                    self.frame.index,
                    self.frame.command,
                    &self.overlay_items,
                    (self.extent, self.pages.as_deref()),
                    portrait_end.zip(particles.as_ref()),
                    self.overlay_plan.as_ref(),
                )?;
            }
            drop(particles);
            d.cmd_end_render_pass(self.frame.command);
            if let Some(timing) = &self.frame.timing {
                timing.end(self.frame.command);
            }
            if capture.is_some() {
                self.record_capture(index);
            }
            d.end_command_buffer(self.frame.command)?;
            let wait = [self.frame.acquire];
            let signal = [self.finished[index as usize]];
            let commands = [self.frame.command];
            // Timing is opt-in. The stronger acquire wait ensures its TOP
            // timestamp starts after image availability rather than including
            // a GPU wait for presentation. Normal rendering keeps its existing
            // COLOR_ATTACHMENT_OUTPUT wait and has no timing queries at all.
            let stages = [if self.frame.timing.is_some() {
                vk::PipelineStageFlags::TOP_OF_PIPE
            } else {
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
            }];
            let submit = vk::SubmitInfo::default()
                .wait_semaphores(&wait)
                .wait_dst_stage_mask(&stages)
                .command_buffers(&commands)
                .signal_semaphores(&signal);
            let serial = self
                .last_submit
                .checked_add(1)
                .ok_or("Graphics submission serial exhausted")?;
            d.reset_fences(&[self.frame.fence])?;
            d.queue_submit(self.ctx.queue, &[submit], self.frame.fence)?;
            self.last_submit = serial;
            // The readback target is unique. Even a failed present must
            // drain this submission before reusing the target.
            self.previous_independent = independent && capture.is_none();
            self.upload_stats.overlapped_submissions += u64::from(overlap);
            for (i, present) in passes.into_iter().enumerate() {
                self.upload_stats.post_frames[i] += u64::from(present);
                self.upload_stats.post_overlaps[i] += u64::from(present && overlap);
            }
            self.particles_used = self.particles.is_some();
            if let Some(gpu) = &mut self.particles {
                gpu.note_ground(ground_count);
            }
            if let Some(frame) = character_frame {
                self.character
                    .as_mut()
                    .ok_or("No character installed")?
                    .note_submission(frame)?;
                if let Some(gpu) = &mut self.particles {
                    gpu.note_submission(
                        frame.viewmodel_count().is_some(),
                        frame.particles.len(),
                        portrait.len(),
                    );
                }
            }
            let swaps = [self.swapchain];
            let indices = [index];
            let info = vk::PresentInfoKHR::default()
                .wait_semaphores(&signal)
                .swapchains(&swaps)
                .image_indices(&indices);
            let start = self.track_waits.then(std::time::Instant::now);
            let presented = self.ctx.swap_api.queue_present(self.ctx.queue, &info);
            if let (Some(fence), Some(acquire), Some(start)) = (fence, acquire, start) {
                self.completed_waits = Some(Waits {
                    fence,
                    acquire,
                    present: start.elapsed(),
                });
            }
            if let Some(timing) = &mut self.frame.timing {
                // A submitted image can fail to present. Suboptimal successes
                // count exactly as they do in App, even across a rebuild.
                timing
                    .frames
                    .note_present(&mut self.timed_presents, presented.is_ok());
            }
            let outcome = match presented {
                Ok(present_suboptimal) => {
                    if let Some(path) = capture {
                        self.write_capture(path)?;
                        self.upload_stats.captured_slot = Some(self.frame.index);
                        if let Some(gpu) = &mut self.character {
                            gpu.note_completion();
                        }
                    }
                    Ok(DrawOutcome {
                        presented: true,
                        needs_recreate: suboptimal || present_suboptimal,
                    })
                }
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => Ok(DrawOutcome {
                    presented: false,
                    needs_recreate: true,
                }),
                Err(e) => Err(e.into()),
            };
            if outcome.is_ok() {
                guard.completed();
            }
            outcome
        }
    }
}
