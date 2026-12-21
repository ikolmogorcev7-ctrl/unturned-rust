use std::{env, fs, path::PathBuf};

fn main() {
    compile("src/scene.wgsl", "");
    compile(
        "src/renderer/upload/frame_probe/shaders.wgsl",
        "frame_probe_",
    );
    compile("src/renderer/outline.wgsl", "outline_");
    compile("src/renderer/ground.wgsl", "ground_");
    compile("src/renderer/item_billboards.wgsl", "item_billboards_");
    compile("src/renderer/halo.wgsl", "halo_");
    compile_held(&["src/renderer/overlay.wgsl"], "overlay_");
    compile("src/renderer/blur.wgsl", "blur_");
    compile("src/renderer/grayscale.wgsl", "grayscale_");
    compile("src/renderer/material.wgsl", "material_");
    compile("src/renderer/lambert.wgsl", "lambert_");
    compile_compute("src/renderer/brdf_probe.wgsl");
    compile_raster("src/renderer/brdf_raster.wgsl");
    compile_skin_compute("src/renderer/skin_probe.wgsl");
    compile_skin_draw("src/renderer/skin_draw.wgsl");
    compile_held(
        &[
            "src/character_capture/held_upload/vertex.wgsl",
            "src/renderer/character_equipped.wgsl",
        ],
        "character_equipped_",
    );
    compile("src/renderer/character.wgsl", "character_");
    compile("src/renderer/character_surface.wgsl", "character_surface_");
    compile(
        "src/renderer/character_surface_lit.wgsl",
        "character_surface_lit_",
    );
}

fn compile_skin_draw(path: &str) {
    println!("cargo:rerun-if-changed={path}");
    let source = fs::read_to_string(path).expect("read skin draw WGSL");
    let module = naga::front::wgsl::parse_str(&source).expect("parse skin draw WGSL");
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::PUSH_CONSTANT,
    )
    .validate(&module)
    .expect("validate skin draw WGSL");
    for (stage, entry) in [
        (naga::ShaderStage::Vertex, "vs_main"),
        (naga::ShaderStage::Fragment, "fs_main"),
    ] {
        let words = naga::back::spv::write_vec(
            &module,
            &info,
            &naga::back::spv::Options::default(),
            Some(&naga::back::spv::PipelineOptions {
                shader_stage: stage,
                entry_point: entry.to_owned(),
            }),
        )
        .expect("compile skin draw SPIR-V");
        let bytes: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
        fs::write(
            PathBuf::from(env::var_os("OUT_DIR").unwrap()).join(format!("skin_draw_{entry}.spv")),
            bytes,
        )
        .expect("write skin draw SPIR-V");
    }
}

fn compile_skin_compute(path: &str) {
    println!("cargo:rerun-if-changed={path}");
    let source = fs::read_to_string(path).expect("read skin position probe WGSL");
    let module = naga::front::wgsl::parse_str(&source).expect("parse skin position probe WGSL");
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .expect("validate skin position probe WGSL");
    let words = naga::back::spv::write_vec(
        &module,
        &info,
        &naga::back::spv::Options::default(),
        Some(&naga::back::spv::PipelineOptions {
            shader_stage: naga::ShaderStage::Compute,
            entry_point: "cs_main".to_owned(),
        }),
    )
    .expect("compile skin position probe SPIR-V");
    let bytes: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("skin_probe_cs_main.spv"),
        bytes,
    )
    .expect("write skin position probe SPIR-V");
}

fn compile_compute(path: &str) {
    println!("cargo:rerun-if-changed={path}");
    let source = probe_source(path);
    let module = naga::front::wgsl::parse_str(&source).expect("parse compute probe WGSL");
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::PUSH_CONSTANT,
    )
    .validate(&module)
    .expect("validate compute probe WGSL");
    let words = naga::back::spv::write_vec(
        &module,
        &info,
        &naga::back::spv::Options::default(),
        Some(&naga::back::spv::PipelineOptions {
            shader_stage: naga::ShaderStage::Compute,
            entry_point: "cs_main".to_owned(),
        }),
    )
    .expect("compile compute probe SPIR-V");
    let bytes: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("brdf_probe_cs_main.spv"),
        bytes,
    )
    .expect("write compute probe SPIR-V");
}

fn probe_source(path: &str) -> String {
    const SHARED: &str = "src/renderer/brdf_shared.wgsl";
    println!("cargo:rerun-if-changed={SHARED}");
    let shared = fs::read_to_string(SHARED).expect("read shared probe BRDF WGSL");
    let wrapper = fs::read_to_string(path).expect("read probe WGSL wrapper");
    format!("{shared}\n{wrapper}")
}

fn compile_raster(path: &str) {
    println!("cargo:rerun-if-changed={path}");
    let source = probe_source(path);
    let module = naga::front::wgsl::parse_str(&source).expect("parse raster probe WGSL");
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::PUSH_CONSTANT,
    )
    .validate(&module)
    .expect("validate raster probe WGSL");
    for (stage, entry) in [
        (naga::ShaderStage::Vertex, "vs_main"),
        (naga::ShaderStage::Fragment, "fs_main"),
    ] {
        let words = naga::back::spv::write_vec(
            &module,
            &info,
            &naga::back::spv::Options::default(),
            Some(&naga::back::spv::PipelineOptions {
                shader_stage: stage,
                entry_point: entry.to_owned(),
            }),
        )
        .expect("compile raster probe SPIR-V");
        let bytes: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
        fs::write(
            PathBuf::from(env::var_os("OUT_DIR").unwrap()).join(format!("brdf_raster_{entry}.spv")),
            bytes,
        )
        .expect("write raster probe SPIR-V");
    }
}

// GPU-053/054/055 are also compiled against a standalone 2D sheet in
// tests. Scene and inventory provide their own texture addressing.
fn compile_held(entries: &[&str], prefix: &str) {
    let mut source = String::new();
    for path in [
        "src/character_capture/held_material/sample.wgsl",
        "src/character_capture/held_mips/level.wgsl",
    ]
    .into_iter()
    .chain(entries.iter().copied())
    {
        println!("cargo:rerun-if-changed={path}");
        source.push_str(&fs::read_to_string(path).expect("equipment shader"));
        source.push('\n');
    }
    let fetch = "textureLoad(sheet, xy, 0)";
    assert_eq!(source.matches(fetch).count(), 1);
    let source = source
        .replace("texture_2d<f32>", "texture_2d_array<f32>")
        .replace(fetch, "item_texel(sheet, xy)");
    compile_source(&source, prefix);
}

fn compile(path: &str, prefix: &str) {
    println!("cargo:rerun-if-changed={path}");
    let source = fs::read_to_string(path).expect("read shader");
    compile_source(&source, prefix)
}
fn compile_source(source: &str, prefix: &str) {
    let module = naga::front::wgsl::parse_str(source).expect("parse scene WGSL");
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::PUSH_CONSTANT,
    )
    .validate(&module)
    .expect("validate scene WGSL");
    for (stage, entry) in [
        (naga::ShaderStage::Vertex, "vs_main"),
        (naga::ShaderStage::Fragment, "fs_main"),
    ]
    .into_iter()
    .chain((prefix.is_empty()).then_some((naga::ShaderStage::Vertex, "vs_body")))
    {
        let words = naga::back::spv::write_vec(
            &module,
            &info,
            &naga::back::spv::Options::default(),
            Some(&naga::back::spv::PipelineOptions {
                shader_stage: stage,
                entry_point: entry.to_owned(),
            }),
        )
        .expect("compile SPIR-V");
        let bytes: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
        fs::write(
            PathBuf::from(env::var_os("OUT_DIR").unwrap()).join(format!("{prefix}{entry}.spv")),
            bytes,
        )
        .expect("write SPIR-V");
    }
}
