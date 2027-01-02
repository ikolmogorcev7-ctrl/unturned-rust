// GPU-010 metadata collector. No shader execution, no expected-value generation.
// Usage: node collect-receipt.js <raw GPU receipt> <destination JSON>
'use strict';
var fs = require('fs'), path = require('path'), cp = require('child_process'), crypto = require('crypto');
function insist(ok, message) { if (!ok) throw new Error(message); }
function sha(bytes) { return crypto.createHash('sha256').update(bytes).digest('hex'); }
function canonical(file) { return fs.readFileSync(file, 'utf8').replace(/\r\n/g, '\n'); }
function pretty(value, depth) {
    var pad = new Array(depth + 1).join('  '), inner = pad + '  ';
    if (value === null || typeof value !== 'object') return JSON.stringify(value);
    var keys = Object.keys(value);
    if (!keys.length) return Array.isArray(value) ? '[]' : '{}';
    var leaf = keys.every(function (k) { return value[k] === null || typeof value[k] !== 'object'; });
    if (leaf) return JSON.stringify(value);
    return (Array.isArray(value) ? '[\n' : '{\n') + keys.map(function (k) {
        return inner + (Array.isArray(value) ? '' : JSON.stringify(k) + ': ') + pretty(value[k], depth + 1);
    }).join(',\n') + '\n' + pad + (Array.isArray(value) ? ']' : '}');
}
insist(process.argv.length === 4, 'Expected raw input and destination paths');
var rawPath = fs.realpathSync(process.argv[2]);
insist(fs.statSync(rawPath).size <= 2 * 1024 * 1024, 'Raw receipt exceeds budget');
var raw = JSON.parse(fs.readFileSync(rawPath, 'utf8').replace(/^\uFEFF/, ''));
insist(raw.task === 'GPU-010' && raw.abi_version === 1, 'Wrong task/ABI');
insist(raw.device.validation_required && raw.device.synchronization_validation, 'Validation required');
insist(raw.device.validation_errors === 0 && !raw.device.device_lost_during_cleanup, 'Device/validation failure');
insist(raw.repeat_28_bit_identical && raw.fault_injections_verified, 'Repeat/fault checks missing');
insist(raw.criterion.absolute === 2e-5 && raw.criterion.relative === 3e-4, 'Criterion changed');
insist(raw.batches.length === 3, 'Batch inventory');
[1, 28, 64].forEach(function (count, index) {
    var b = raw.batches[index];
    insist(b.case_count === count && b.component_count === count * 34, 'Batch dimensions');
    insist(b.guards_ok && b.input_unchanged && b.wrong_math_components === 0, 'Guard/math failure');
    insist(b.untouched_tail_bytes === (64-count)*320 && b.prefix_guard_bytes >= 64 && b.suffix_guard_bytes === 64, 'Guard coverage');
});
insist(raw.batches[1].components.length === 952 && raw.quantized_inputs.length === 28, 'Full trace inventory');
var model = JSON.parse(canonical(path.join(__dirname, 'f32-preflight.json')));
raw.quantized_inputs.forEach(function (actual, index) {
    var predicted = model.cases[index];
    insist(actual.case === predicted.id, 'Case order mismatch');
    function normalize(words) { return words.map(function (word) {
        insist(/^(?:0x)?[0-9a-f]{8}$/i.test(word), 'Invalid hex word');
        return word.toLowerCase().replace(/^0x/, '');
    }); }
    insist(actual.input_words_f32_bits.length === 28 && predicted.quantized_input_bits.length === 28, 'Input word count');
    insist(JSON.stringify(normalize(actual.input_words_f32_bits)) === JSON.stringify(normalize(predicted.quantized_input_bits)), 'Quantized input bits mismatch');
});
var repo = path.resolve(__dirname, '../../../..');
function git(args) { return cp.execFileSync('git', args, {cwd:repo}).toString('utf8').trim(); }
var sources = [
    'crates/client/src/renderer/brdf_probe.wgsl', 'crates/client/src/renderer/brdf_probe_gpu.rs',
    'crates/client/src/renderer/brdf_probe_gpu/vulkan.rs', 'crates/client/src/renderer/brdf_probe_contract.rs',
    'crates/client/src/renderer/brdf_reference.rs', 'docs/agents/agent-3/gpu009/fixtures.json',
    'docs/agents/agent-3/gpu010/f32-preflight.json', 'docs/agents/agent-3/gpu010/independent-f32.ps1'
].map(function (p) { var bytes = Buffer.from(canonical(path.join(repo,p)), 'utf8'); return {path:p,canonical_utf8_lf_bytes:bytes.length,sha256:sha(bytes)}; });
var spv = fs.realpathSync(raw.shader_spv_path);
insist(spv.toLowerCase().indexOf('d:\\unturnedrust\\agents\\agent-3\\target\\') === 0, 'SPV outside own runtime');
var spvBytes = fs.readFileSync(spv);
var layerPath = 'D:\\UnturnedRust\\session\\work\\validation\\nightly-16a0af0\\VkLayer_khronos_validation.json';
var layerBytes = fs.readFileSync(layerPath);
var layer = JSON.parse(layerBytes.toString('utf8'));
raw.collection = {
    head:git(['rev-parse','HEAD']), implementation_head:raw.implementation_head,
    pre_gpu_criterion_commit:'84054c401c727639de633d894e033065323716c9d3016a78453a3084b9b0d686',
    source_hashes:sources, spirv:{bytes:spvBytes.length,sha256:sha(spvBytes)},
    validation_manifest:{api_version:layer.layer.api_version,implementation_version:layer.layer.implementation_version,sha256:sha(layerBytes)},
    test_environment:{VK_IMPLICIT_LAYER_PATH:'Agent3 empty temp directory',VK_LOADER_LAYERS_DISABLE:'~implicit~',Khronos_validation:'explicitly enabled, not disabled'},
    first_attempt:'FAILED before dispatch: two missing Overwolf implicit-layer JSON files; preserved in Agent3 outputs/gpu010-nvidia.log',
    quantized_bits_match_independent_preflight:true,
    limitation:'Noncoherent path is implemented; actual execution flag is device-specific. No original runtime/golden/performance/half proof.'
};
fs.writeFileSync(process.argv[3], pretty(raw, 0) + '\n', 'utf8');
process.stdout.write(JSON.stringify({device:raw.device.device_name,components:952,quantized_bits_verified:true,spirv_sha256:raw.collection.spirv.sha256}) + '\n');
