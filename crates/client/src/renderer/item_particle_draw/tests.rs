//! Handles are opaque labels for pure functions. No loader, device or dispatch.
use super::*;
use ash::vk::Handle;

fn window(id: u64, offset: u64, bytes: u64) -> BufferRange {
    BufferRange {
        buffer: vk::Buffer::from_raw(id),
        size: offset + bytes,
        offset,
        bytes,
    }
}

#[test]
fn vertex_stream_and_static_indices_match_the_shader() {
    assert_eq!(
        (MAX_QUADS, MAX_OUTPUT, MAX_VERTEX_BYTES, INDEX_BYTES),
        (128, 640, 102400, 1536)
    );
    assert_eq!((size_of::<Vertex>(), size_of::<Quad>()), (40, 160));
    let s = state();
    assert_eq!(
        (s.stream.binding, s.stream.stride, s.stream.input_rate),
        (0, 40, vk::VertexInputRate::VERTEX)
    );
    let four = vk::Format::R32G32B32A32_SFLOAT;
    assert_eq!(
        s.attributes
            .map(|a| (a.binding, a.location, a.offset, a.format)),
        [
            (0, 0, 0, four),
            (0, 1, 16, vk::Format::R32G32_SFLOAT),
            (0, 2, 24, four)
        ]
    );
    assert_eq!(s.assembly.topology, vk::PrimitiveTopology::TRIANGLE_LIST);
    assert_eq!(s.assembly.primitive_restart_enable, vk::FALSE);
    assert_eq!(INDICES.iter().max(), Some(&511));
}

#[test]
fn one_fragment_image_and_straight_alpha_over_read_only_depth() {
    let b = binding();
    assert_eq!(
        (
            b.binding,
            b.descriptor_type,
            b.descriptor_count,
            b.stage_flags
        ),
        (
            0,
            vk::DescriptorType::SAMPLED_IMAGE,
            1,
            vk::ShaderStageFlags::FRAGMENT
        )
    );
    assert!(b.p_immutable_samplers.is_null());
    let view = vk::ImageView::from_raw(1);
    let sample = sampled_image(view);
    assert_eq!(
        (sample.sampler, sample.image_view, sample.image_layout),
        (
            vk::Sampler::null(),
            view,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
        )
    );
    let s = state();
    assert_eq!(
        (s.viewport.viewport_count, s.viewport.scissor_count),
        (1, 1)
    );
    assert!(s.viewport.p_viewports.is_null() && s.viewport.p_scissors.is_null());
    assert_eq!(
        s.dynamic,
        [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR]
    );
    assert_eq!(s.raster.polygon_mode, vk::PolygonMode::FILL);
    assert_eq!(s.raster.front_face, vk::FrontFace::COUNTER_CLOCKWISE);
    assert_eq!(s.raster.cull_mode, vk::CullModeFlags::BACK);
    assert_eq!(s.raster.rasterizer_discard_enable, vk::FALSE);
    assert_eq!(
        s.samples.rasterization_samples,
        vk::SampleCountFlags::TYPE_1
    );
    assert_eq!(s.samples.alpha_to_coverage_enable, vk::FALSE);
    assert_eq!(
        (
            s.depth.depth_test_enable,
            s.depth.depth_write_enable,
            s.depth.depth_compare_op
        ),
        (vk::TRUE, vk::FALSE, vk::CompareOp::LESS_OR_EQUAL)
    );
    assert_eq!(s.depth.stencil_test_enable, vk::FALSE);
    let b = s.blend;
    assert_eq!(b.blend_enable, vk::TRUE);
    assert_eq!(b.color_write_mask, vk::ColorComponentFlags::RGBA);
    for blend in [
        (
            b.src_color_blend_factor,
            b.dst_color_blend_factor,
            b.color_blend_op,
        ),
        (
            b.src_alpha_blend_factor,
            b.dst_alpha_blend_factor,
            b.alpha_blend_op,
        ),
    ] {
        assert_eq!(
            blend,
            (
                vk::BlendFactor::SRC_ALPHA,
                vk::BlendFactor::ONE_MINUS_SRC_ALPHA,
                vk::BlendOp::ADD
            )
        );
    }
}

#[test]
fn empty_does_not_touch_state_or_require_handles() {
    let empty = window(0, 0, 0);
    assert_eq!(validate(empty, empty, 0), Ok(()));
    assert_eq!(
        commands(vk::CommandBuffer::null(), empty, empty, 0, |_| panic!()),
        Ok(())
    );
}

#[test]
fn all_prefixes_reconstruct_the_same_triangles_and_order() {
    let cmd = vk::CommandBuffer::from_raw(3);
    for n in 1..=640usize {
        let v = window(1, 260, n as u64 * 160);
        let i = window(2, 6, n.min(128) as u64 * 12);
        let (mut binds, mut draws, mut seen) = (0, 0, 0);
        commands(cmd, v, i, n, |op| match op {
            Command::Bind { buffer, offset } => {
                assert_eq!((buffer, offset, draws), (i.buffer, 6, 0));
                binds += 1;
            }
            Command::Draw {
                buffer,
                offset,
                index_count,
            } => {
                assert_eq!(binds, 1);
                assert_eq!((buffer, offset), (v.buffer, 260 + 20480 * draws as u64));
                assert_eq!(index_count as usize, 6 * (n - seen).min(128));
                assert!(u64::from(index_count) * 2 <= i.bytes);
                for triangle_pair in INDICES[..index_count as usize].as_chunks::<6>().0 {
                    let reconstructed = triangle_pair
                        .iter()
                        .map(|&index| (offset - 260) as usize / 40 + usize::from(index));
                    assert!(reconstructed.eq([0, 1, 2, 2, 3, 0].map(|idx| 4 * seen + idx)));
                    seen += 1;
                }
                draws += 1;
            }
        })
        .unwrap();
        assert_eq!((binds, draws, seen), (1, n.div_ceil(128), n));
    }
}

#[test]
fn independent_windows_can_share_read_only_indices_across_passes_and_frames() {
    let cmd = vk::CommandBuffer::from_raw(3);
    let i = window(2, 0, 1536);
    let mut spans = Vec::new();
    for slot in [2, 0, 1, 5, 4, 3] {
        let v = BufferRange {
            size: 6 * 102400,
            ..window(1, slot * 102400, 102400)
        };
        commands(cmd, v, i, 640, |op| {
            if let Command::Draw {
                offset,
                index_count,
                ..
            } = op
            {
                assert_eq!(index_count, 768);
                spans.push(offset);
            }
        })
        .unwrap();
    }
    spans.sort_unstable();
    assert!(spans.into_iter().eq((0..30).map(|k| k * 20480)));
}

#[test]
fn reject_before_any_bind_even_if_only_the_last_quad_would_fail() {
    let cmd = vk::CommandBuffer::from_raw(3);
    let v = window(1, 4, 102400);
    let i = window(2, 2, 1536);
    for (cmd, v, i, n, error) in [
        (
            vk::CommandBuffer::null(),
            v,
            i,
            1,
            Error::MissingCommandBuffer,
        ),
        (cmd, v, i, 641, Error::TooManyQuads),
        (cmd, v, i, usize::MAX, Error::TooManyQuads),
        (cmd, window(0, 0, 160), i, 1, Error::VertexRange),
        (cmd, v, window(0, 0, 12), 1, Error::IndexRange),
        (cmd, window(1, 2, 160), i, 1, Error::VertexRange),
        (cmd, v, window(2, 1, 12), 1, Error::IndexRange),
        (cmd, window(1, 4, 102399), i, 640, Error::VertexRange),
        (cmd, v, window(2, 0, 1535), 129, Error::IndexRange),
        (
            cmd,
            BufferRange {
                size: v.size - 1,
                ..v
            },
            i,
            1,
            Error::VertexRange,
        ),
        (
            cmd,
            v,
            BufferRange {
                size: i.size - 1,
                ..i
            },
            1,
            Error::IndexRange,
        ),
        (
            cmd,
            BufferRange {
                size: u64::MAX,
                offset: u64::MAX - 3,
                ..v
            },
            i,
            1,
            Error::VertexRange,
        ),
        (
            cmd,
            v,
            BufferRange {
                size: u64::MAX,
                offset: u64::MAX - 1,
                ..i
            },
            1,
            Error::IndexRange,
        ),
    ] {
        assert_eq!(
            commands(cmd, v, i, n, |_| panic!("partial submission")),
            Err(error)
        );
    }
}

#[test]
fn shared_buffer_allows_touching_but_not_overlapping_or_conflicting_windows() {
    let v = BufferRange {
        size: 172,
        ..window(1, 0, 160)
    };
    let i = window(1, 160, 12);
    assert!(validate(v, i, 1).is_ok());
    assert_eq!(
        validate(BufferRange { bytes: 161, ..v }, i, 1),
        Err(Error::AliasedRanges)
    );
    assert_eq!(validate(window(1, 0, 160), i, 1), Err(Error::AliasedRanges));
    assert!(validate(window(1, 12, 160), BufferRange { offset: 0, ..i }, 1).is_ok());
    let end = u64::MAX - 3;
    let v = window(4, end - 102400, 102400);
    assert_eq!(validate(v, i, 640), Err(Error::IndexRange));
    let full_indices = window(1, 0, 1536);
    commands(vk::CommandBuffer::from_raw(3), v, full_indices, 640, |op| {
        if let Command::Draw { offset, .. } = op {
            assert!(offset + 20480 <= end);
        }
    })
    .unwrap();
}

#[test]
fn rollback_every_acquisition_frontier_and_retire_success_once() {
    fn acquired(n: usize) -> Handles {
        let id = |step: u64| if step <= n as u64 { step } else { 0 };
        Handles {
            set_layout: vk::DescriptorSetLayout::from_raw(id(1)),
            pool: vk::DescriptorPool::from_raw(id(2)),
            set: vk::DescriptorSet::from_raw(id(3)),
            layout: vk::PipelineLayout::from_raw(id(4)),
            shaders: [
                vk::ShaderModule::from_raw(id(5)),
                vk::ShaderModule::from_raw(id(6)),
            ],
            pipeline: vk::Pipeline::from_raw(id(7)),
        }
    }
    let h = acquired(7);
    let order = [
        (7, Child::Pipeline(h.pipeline)),
        (6, Child::Shader(h.shaders[1])),
        (5, Child::Shader(h.shaders[0])),
        (4, Child::Layout(h.layout)),
        (2, Child::Pool(h.pool)),
        (1, Child::SetLayout(h.set_layout)),
    ];
    for n in 0..=7 {
        let mut live = acquired(n);
        let mut released = Vec::new();
        live.release(|c| released.push(c));
        assert!(
            released.into_iter().eq(order
                .into_iter()
                .filter(|(step, _)| *step <= n)
                .map(|(_, c)| c))
        );
        assert_eq!(live.set, vk::DescriptorSet::null());
        live.release(|_| panic!("duplicate free"));
    }
    let mut live = h;
    let mut freed = Vec::new();
    live.release_shaders(|c| freed.push(c));
    assert_eq!(freed, [order[1].1, order[2].1]);
    freed.clear();
    live.release(|c| freed.push(c));
    assert_eq!(freed, [order[0].1, order[3].1, order[4].1, order[5].1]);
}

#[test]
fn pipeline_failure_keeps_driver_error_and_releases_non_null_results() {
    let a = vk::Pipeline::from_raw(1);
    let b = vk::Pipeline::from_raw(2);
    let null = vk::Pipeline::null();
    let err = vk::Result::ERROR_OUT_OF_DEVICE_MEMORY;
    for (result, expected) in [
        (
            Err((vec![a, null, b], err)),
            Error::Vulkan("create_graphics_pipelines", err),
        ),
        (Ok(vec![a, b]), Error::PipelineResult),
    ] {
        let mut released = Vec::new();
        assert_eq!(one_pipeline(result, |p| released.push(p)), Err(expected));
        assert_eq!(released, [Child::Pipeline(a), Child::Pipeline(b)]);
    }
    for result in [vec![], vec![null]] {
        assert_eq!(
            one_pipeline(Ok(result), |_| panic!()),
            Err(Error::PipelineResult)
        );
    }
    assert_eq!(one_pipeline(Ok(vec![a]), |_| panic!()), Ok(a));
}

#[test]
fn setup_checks_before_creation() {
    let pass = vk::RenderPass::from_raw(1);
    let view = vk::ImageView::from_raw(2);
    assert_eq!(
        prepare(vk::RenderPass::null(), view, &[], &[]),
        Err(Error::MissingPass)
    );
    assert_eq!(
        prepare(pass, vk::ImageView::null(), &[], &[]),
        Err(Error::MissingImage)
    );
    // Header and a single OpEntryPoint only. Never submitted as a shader.
    let entry = [
        0x07230203_u32,
        0x10000,
        0,
        2,
        0,
        (5 << 16) | 15,
        0,
        1,
        u32::from_le_bytes(*b"vs_m"),
        u32::from_le_bytes(*b"ain\0"),
    ];
    let bytes = |w: &[u32]| {
        w.iter()
            .copied()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>()
    };
    let vs = bytes(&entry);
    for end in 0..vs.len() {
        assert_eq!(
            prepare(pass, view, &vs[..end], &[]),
            Err(Error::InvalidShader(VS))
        );
    }
    for (i, bad) in [
        (0, 0),
        (1, 0x10100),
        (3, 0),
        (4, 1),
        (5, 15),
        (5, 6 << 16),
        (6, 4),
        (8, 0),
    ] {
        let mut broken = entry;
        broken[i] = bad;
        assert_eq!(
            prepare(pass, view, &bytes(&broken), &[]),
            Err(Error::InvalidShader(VS))
        );
    }
    assert_eq!(prepare(pass, view, &vs, &vs), Err(Error::InvalidShader(FS)));
}

#[test]
#[ignore = "CPU check of the two local GPU-062 Naga build outputs"]
fn local_spirv() {
    let root = std::path::PathBuf::from(std::env::var_os("GPU064_SPV").expect("GPU064_SPV"));
    let vs = std::fs::read(root.join("vs_main.spv")).unwrap();
    let fs = std::fs::read(root.join("fs_main.spv")).unwrap();
    let pass = vk::RenderPass::from_raw(1);
    let image = vk::ImageView::from_raw(2);
    let code = prepare(pass, image, &vs, &fs).unwrap();
    for (words, original) in code.iter().zip([&vs, &fs]) {
        assert!(
            words
                .iter()
                .flat_map(|x| x.to_le_bytes())
                .eq(original.iter().copied())
        );
    }
    assert_eq!(
        prepare(pass, image, &fs, &vs),
        Err(Error::InvalidShader(VS))
    );
    assert_eq!(
        prepare(pass, image, &vs, &fs[..fs.len() - 1]),
        Err(Error::InvalidShader(FS))
    );
    println!("SPIR-V words vs={} fs={}", code[0].len(), code[1].len());
}
