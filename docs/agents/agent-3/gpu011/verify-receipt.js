// Author-created CPU audit of recorded GPU bits against the PRE-GPU fixture.
// It never evaluates WGSL/compute or generates expected values from GPU output.
// node verify-receipt.js <metadata.json> <actual-bits.json>
'use strict';
var fs = require('fs');
var path = require('path');
var crypto = require('crypto');
function insist(value, reason) { if (!value) throw new Error(reason); }
function read(file, limit) {
    insist(fs.statSync(file).size <= limit, 'Input exceeds audit byte budget');
    return JSON.parse(fs.readFileSync(file, 'utf8'));
}
function hash(bytes) { return crypto.createHash('sha256').update(bytes).digest('hex'); }
function wordsBytes(words) {
    var bytes = Buffer.alloc(words.length * 4);
    words.forEach(function (word, i) {
        insist(/^[0-9a-f]{8}$/.test(word), 'Invalid float word');
        bytes.writeUInt32LE(parseInt(word, 16), i * 4);
    });
    return bytes;
}
function value(word) {
    var number = wordsBytes([word]).readFloatLE(0);
    insist(Number.isFinite(number), 'Nonfinite GPU actual');
    return number;
}
var receipt = read(process.argv[2], 1024 * 1024);
var actual = read(process.argv[3], 16 * 1024 * 1024);
var frozenPath = path.join(__dirname, 'fixtures.json');
var frozen = read(frozenPath, 2 * 1024 * 1024);
var frozenHash = hash(Buffer.from(fs.readFileSync(frozenPath, 'utf8').replace(/\r\n/g, '\n'), 'utf8'));
insist(receipt.task === 'GPU-011' && actual.task === 'GPU-011', 'Wrong task');
insist(JSON.stringify(receipt.source_hashes) === JSON.stringify(actual.source_hashes) && receipt.head === actual.head, 'Mixed source/head traces');
insist(receipt.source_hashes.frozen_cpu_utf8_lf_sha256 === frozenHash, 'Frozen fixture hash mismatch');
insist(receipt.device.validation_errors === 0 && receipt.device.validation_warnings === 0, 'Validation failure');
insist(receipt.device.synchronization_validation === true, 'Synchronization validation missing');
insist(receipt.fault_injections_verified && receipt.math_failures === 0, 'Fault/math checks missing');
insist(receipt.fixtures.length === frozen.fixtures.length && actual.fixtures.length === frozen.fixtures.length, 'Fixture inventory');
var fields = ['rgb', 'world_position', 'normal', 'view'];
var passes = ['rgb', 'world_position', 'unit_normal', 'unit_view'];
var components = 0, exact = 0, samples = 0, clearPixels = 0;
var worstAbsolute = null, worstFraction = null, worstRelative = null;
var perPass = passes.map(function () { return {max_absolute:0, max_fraction:0}; });
frozen.fixtures.forEach(function (expected, index) {
    var frame = actual.fixtures[index], report = receipt.fixtures[index];
    insist(frame.fixture === expected.fixture.name && report.fixture === frame.fixture, 'Fixture order/name');
    insist(report.guards_ok && report.input_unchanged && report.repeat_bit_identical, 'Guard/repeat failure');
    insist(report.math.wrong_rgb_or_diagnostic === 0 && report.math.wrong_alpha_or_clear === 0, 'Wrong math');
    var input = frozen.quantized_inputs[index];
    var indexBytes = Buffer.alloc(input.indices.length * 4);
    input.indices.forEach(function (value, i) {indexBytes.writeUInt32LE(value, i * 4);});
    insist(hash(wordsBytes(input.uniform_words)) === report.actual_upload_sha256.uniform, 'Uniform input bits');
    insist(hash(wordsBytes(input.vertex_words)) === report.actual_upload_sha256.vertex, 'Vertex input bits');
    insist(hash(indexBytes) === report.actual_upload_sha256.indices, 'Index input bits');
    samples += expected.samples.length;
    clearPixels += expected.clear_pixels.length;
    insist(frame.passes.length === 4, 'Pass count');
    frame.passes.forEach(function (pass, passIndex) {
        insist(pass.pass === passes[passIndex], 'Pass order');
        insist(pass.samples.length === expected.samples.length && pass.clear.length === expected.clear_pixels.length, 'Mask inventory');
        pass.samples.forEach(function (pixel, sampleIndex) {
            var sample = expected.samples[sampleIndex];
            insist(JSON.stringify(pixel.pixel) === JSON.stringify(sample.pixel), 'Interior mask changed');
            insist(pixel.rgba_f32_bits.length === 4 && pixel.rgba_f32_bits[3] === '3f800000', 'Covered alpha');
            exact++;
            sample[fields[passIndex]].forEach(function (reference, channel) {
                var observed = value(pixel.rgba_f32_bits[channel]);
                var error = Math.abs(observed - reference);
                var allowed = passIndex === 0
                    ? frozen.criterion.rgb_absolute + frozen.criterion.rgb_relative * Math.abs(reference)
                    : frozen.criterion.diagnostic_absolute + frozen.criterion.diagnostic_relative * Math.abs(reference);
                var entry = {fixture:frame.fixture,pass:pass.pass,pixel:pixel.pixel,channel:channel,
                    actual:observed,actual_bits:pixel.rgba_f32_bits[channel],expected:reference,
                    absolute_error:error,relative_error:reference === 0 ? null : error / Math.abs(reference),
                    allowed_error:allowed,tolerance_fraction:error / allowed};
                insist(error <= allowed, 'Numeric criterion failed: ' + JSON.stringify(entry));
                if (!worstAbsolute || error >= worstAbsolute.absolute_error) worstAbsolute = entry;
                if (!worstFraction || entry.tolerance_fraction >= worstFraction.tolerance_fraction) worstFraction = entry;
                if (!worstRelative || (entry.relative_error || 0) >= (worstRelative.relative_error || 0)) worstRelative = entry;
                perPass[passIndex].max_absolute = Math.max(perPass[passIndex].max_absolute,error);
                perPass[passIndex].max_fraction = Math.max(perPass[passIndex].max_fraction,error / allowed);
                components++;
            });
        });
        pass.clear.forEach(function (pixel, clearIndex) {
            insist(JSON.stringify(pixel.pixel) === JSON.stringify(expected.clear_pixels[clearIndex]), 'Clear mask changed');
            insist(pixel.rgba_f32_bits.length === 4, 'Clear channel inventory');
            pixel.rgba_f32_bits.forEach(function (word, channel) {
                insist(value(word) === frozen.clear[channel], 'Clear changed'); exact++;
            });
        });
    });
});
insist(samples === 923 && clearPixels === 8764 && components === 11076 && exact === 143916, 'Audit scalar inventory');
console.log(JSON.stringify({audit:'PASS',source:'recorded GPU f32 bits against frozen independent CPU JSON',
    expected_utf8_lf_sha256:frozenHash,samples:samples,clear_pixels:clearPixels,components:components,
    exact_alpha_and_clear_checks:exact,worst_absolute:worstAbsolute,worst_fraction:worstFraction,
    worst_relative:worstRelative,per_pass:perPass}));
