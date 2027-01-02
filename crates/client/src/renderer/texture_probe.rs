//! GPU-003 synthetic fragment probe, compiled only in tests.
//!
//! Equivalent operation: sample the resident array at an explicit LOD, multiply
//! RGB by the existing vertex color (white in the fixture), and return sampled
//! alpha unchanged. No cutoff, blend policy or transfer function is implemented
//! here: image/view and render-target formats perform the tested conversions.
//!
//! The small core SPIR-V 1.0 module avoids changing Cargo/build.rs or the product
//! WGSL. Opcodes/enumerants match the workspace's existing build dependency
//! spirv 0.3.0+sdk-1.3.268.0, autogen_spirv.rs (Op, Decoration, ImageOperands).
//! Reference: https://registry.khronos.org/SPIR-V/specs/unified1/SPIRV.html

fn instruction(words: &mut Vec<u32>, opcode: u16, operands: &[u32]) {
    words.push(((operands.len() as u32 + 1) << 16) | u32::from(opcode));
    words.extend_from_slice(operands);
}

/// `fs_main(color@0, uv@1, flat layer@2) -> textureSampleLevel(...) * (color, 1)`.
/// IDs 1..39 are module-local; the bound is therefore 40. Only constant LOD0/1
/// are used by the fixtures; this helper does not interpret source material data.
pub(super) fn fragment_spirv(lod: f32) -> Vec<u32> {
    assert!(lod.is_finite() && lod >= 0.);
    let mut words = vec![0x0723_0203, 0x0001_0000, 0, 40, 0];
    let mut emit = |opcode, operands: &[u32]| instruction(&mut words, opcode, operands);

    emit(17, &[1]); // OpCapability Shader
    emit(14, &[0, 1]); // OpMemoryModel Logical GLSL450
    // OpEntryPoint Fragment %25 "fs_main" %color %uv %layer %output
    emit(15, &[4, 25, 0x6d5f_7366, 0x006e_6961, 21, 22, 23, 24]);
    emit(16, &[25, 7]); // OpExecutionMode OriginUpperLeft
    for (variable, location) in [(21, 0), (22, 1), (23, 2), (24, 0)] {
        emit(71, &[variable, 30, location]); // OpDecorate Location
    }
    emit(71, &[23, 14]); // OpDecorate layer Flat
    emit(71, &[19, 34, 0]); // texture DescriptorSet0
    emit(71, &[19, 33, 0]); // texture Binding0
    emit(71, &[20, 34, 0]); // sampler DescriptorSet0
    emit(71, &[20, 33, 1]); // sampler Binding1

    emit(19, &[1]); // %1 = OpTypeVoid
    emit(22, &[2, 32]); // %2 = OpTypeFloat32
    emit(21, &[3, 32, 1]); // %3 = OpTypeInt32 signed
    emit(23, &[4, 2, 2]); // %4 = vec2
    emit(23, &[5, 2, 3]); // %5 = vec3
    emit(23, &[6, 2, 4]); // %6 = vec4
    emit(25, &[7, 2, 1, 0, 1, 0, 1, 0]); // %7 = 2D array sampled float image
    emit(26, &[8]); // %8 = sampler
    emit(27, &[9, 7]); // %9 = sampled image
    emit(32, &[10, 0, 7]); // UniformConstant pointer to image
    emit(32, &[11, 0, 8]); // UniformConstant pointer to sampler
    emit(32, &[12, 1, 5]); // Input pointer to color vec3
    emit(32, &[13, 1, 4]); // Input pointer to UV vec2
    emit(32, &[14, 1, 3]); // Input pointer to layer int
    emit(32, &[15, 3, 6]); // Output pointer to vec4
    emit(33, &[16, 1]); // void function type
    emit(43, &[2, 17, 1_f32.to_bits()]); // constant1
    emit(43, &[2, 18, lod.to_bits()]); // constant explicit LOD
    emit(59, &[10, 19, 0]); // texture variable
    emit(59, &[11, 20, 0]); // sampler variable
    emit(59, &[12, 21, 1]); // color variable
    emit(59, &[13, 22, 1]); // UV variable
    emit(59, &[14, 23, 1]); // layer variable
    emit(59, &[15, 24, 3]); // output variable

    emit(54, &[1, 25, 0, 16]); // OpFunction void fs_main
    emit(248, &[26]); // OpLabel
    emit(61, &[7, 27, 19]); // load image
    emit(61, &[8, 28, 20]); // load sampler
    emit(86, &[9, 29, 27, 28]); // OpSampledImage
    emit(61, &[4, 30, 22]); // load UV
    emit(61, &[3, 31, 23]); // load layer
    emit(111, &[2, 32, 31]); // OpConvertSToF layer
    emit(81, &[2, 33, 30, 0]); // UV.x
    emit(81, &[2, 34, 30, 1]); // UV.y
    emit(80, &[5, 35, 33, 34, 32]); // vec3(UV, layer)
    emit(88, &[6, 36, 29, 35, 2, 18]); // OpImageSampleExplicitLod, Lod mask2
    emit(61, &[5, 37, 21]); // load color
    emit(80, &[6, 38, 37, 17]); // vec4(color,1)
    emit(133, &[6, 39, 36, 38]); // OpFMul; alpha multiplied only by1
    emit(62, &[24, 39]); // store output
    emit(253, &[]); // OpReturn
    emit(56, &[]); // OpFunctionEnd
    words
}
