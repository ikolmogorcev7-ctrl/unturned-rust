use std::{env, fs, path::PathBuf};

fn main() {
    compile("src/scene.wgsl", "");
    compile("src/renderer/material.wgsl", "material_");
    compile("src/renderer/lambert.wgsl", "lambert_");
}

fn compile(path: &str, prefix: &str) {
    println!("cargo:rerun-if-changed={path}");
    let source = fs::read_to_string(path).expect("read shader");
    let module = naga::front::wgsl::parse_str(&source).expect("parse scene WGSL");
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::PUSH_CONSTANT,
    )
    .validate(&module)
    .expect("validate scene WGSL");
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
        .expect("compile SPIR-V");
        let bytes: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
        fs::write(
            PathBuf::from(env::var_os("OUT_DIR").unwrap()).join(format!("{prefix}{entry}.spv")),
            bytes,
        )
        .expect("write SPIR-V");
    }
}
