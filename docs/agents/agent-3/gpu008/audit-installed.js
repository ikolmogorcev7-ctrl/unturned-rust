// GPU-008 authored metadata verifier. No Unity/asset decoder or shader payload.
// Usage: node audit-installed.js <CONTENT-001 snapshot> <read-only installation>
// Emits metadata to stdout; writes no files and starts no game/editor.
'use strict';
var fs = require('fs');
var path = require('path');
var crypto = require('crypto');
var expectedSnapshot = '049f5c153d943c717bab1716dcf5408eb4004d73f97eedee68b8a5470222d570';
function requireThat(ok, message) { if (!ok) throw new Error(message); }
function sha(bytes) { return crypto.createHash('sha256').update(bytes).digest('hex'); }
function hashFile(name, expectedBytes) {
    var st = fs.statSync(name);
    requireThat(st.isFile() && st.size === expectedBytes && st.size <= 512 * 1024 * 1024,
        'File size/type differs or exceeds source budget: ' + name);
    var fd = fs.openSync(name, 'r');
    var buffer = new Buffer(65536);
    var h = crypto.createHash('sha256');
    var total = 0;
    try {
        for (;;) {
            var n = fs.readSync(fd, buffer, 0, buffer.length, null);
            if (!n) break;
            total += n;
            requireThat(total <= expectedBytes, 'Source grew during read');
            h.update(buffer.slice(0, n));
        }
    } finally { fs.closeSync(fd); }
    requireThat(total === expectedBytes, 'Source shrank during read');
    return h.digest('hex');
}
function pretty(value, depth) {
    var pad = new Array(depth + 1).join('  ');
    var inner = pad + '  ';
    if (value === null || typeof value !== 'object') return JSON.stringify(value);
    var keys = Object.keys(value);
    if (!keys.length) return Array.isArray(value) ? '[]' : '{}';
    if (Array.isArray(value) && value.every(function (v) { return v === null || typeof v !== 'object'; })) {
        return JSON.stringify(value);
    }
    // Keep metadata leaf records compact; programs/texture bytes never enter the result.
    if (!Array.isArray(value) && keys.every(function (k) {
        return value[k] === null || typeof value[k] !== 'object' ||
            (Array.isArray(value[k]) && value[k].every(function (v) { return v === null || typeof v !== 'object'; }));
    })) return JSON.stringify(value);
    var lines = keys.map(function (key) {
        return inner + (Array.isArray(value) ? '' : JSON.stringify(key) + ': ') + pretty(value[key], depth + 1);
    });
    return (Array.isArray(value) ? '[\n' : '{\n') + lines.join(',\n') + '\n' + pad + (Array.isArray(value) ? ']' : '}');
}
requireThat(process.argv.length === 4, 'Expected snapshot and installation paths');
var snapshotPath = fs.realpathSync(process.argv[2]);
requireThat(fs.statSync(snapshotPath).size <= 8 * 1024 * 1024, 'Snapshot exceeds 8MiB budget');
var bytes = fs.readFileSync(snapshotPath);
requireThat(sha(bytes) === expectedSnapshot, 'Wrong CONTENT-001 snapshot');
var audit = JSON.parse(bytes.toString('utf8'));
requireThat(audit.schema === 1 && audit.sources_verified_unchanged === true, 'Unsupported/unverified snapshot');
requireThat(audit.sources.length === 19 && audit.manifest.nodes.length === 98, 'Unexpected bounded source graph');
var root = fs.realpathSync(process.argv[3]);
var rootPrefix = root.toLowerCase() + path.sep;
var sources = audit.sources.map(function (source) {
    requireThat(!path.isAbsolute(source.path) && source.path.split(/[\\/]/).every(function (part) {
        return part && part !== '.' && part !== '..' && part.indexOf(':') < 0;
    }), 'Unsafe source-relative path');
    var resolved = fs.realpathSync(path.join(root, source.path));
    requireThat(resolved.toLowerCase().indexOf(rootPrefix) === 0, 'Source escaped installation root');
    requireThat(hashFile(resolved, source.bytes) === source.sha256, 'Source hash changed: ' + source.path);
    return {path: source.path, bytes: source.bytes, sha256: source.sha256};
});
var nodes = audit.manifest.nodes;
var byId = {};
nodes.forEach(function (node, i) { requireThat(!byId[node.id], 'Duplicate node identity'); byId[node.id] = {node: node, index: i}; });
function witness(node) {
    return {pointer: '/manifest/nodes/' + byId[node.id].index, path_id: node.facts.path_id,
        object_sha256: node.object_sha256, unity_version: node.facts.unity_version};
}
function targetId(ref) { requireThat(byId[ref.target], 'Unresolved selected reference'); return byId[ref.target].node.facts.path_id; }
var propertySets = [];
var materials = nodes.filter(function (n) { return n.kind === 'material'; }).map(function (node) {
    var f = node.facts;
    var out = witness(node);
    out.name = f.name;
    out.references = node.references.map(function (ref) { return {slot: ref.slot, target_path_id: targetId(ref)}; });
    var properties = {floats: f.floats, integers: f.integers, colors: f.colors, keywords: f.keywords,
        tags: f.tags, custom_render_queue: f.custom_render_queue, disabled_shader_passes: f.disabled_shader_passes,
        enable_instancing_variants: f.enable_instancing_variants, lightmap_flags: f.lightmap_flags,
        unparsed_trailing_bytes: f.unparsed_trailing_bytes};
    var text = JSON.stringify(properties);
    var match = -1;
    propertySets.forEach(function (existing, index) { if (JSON.stringify(existing) === text) match = index; });
    if (match < 0) { match = propertySets.length; propertySets.push(properties); }
    out.property_set = match;
    out.texture_slots = f.texture_slots;
    return out;
});
function walk(start) {
    var seen = {};
    var pending = [start];
    while (pending.length) {
        var id = pending.pop();
        if (seen[id]) continue;
        seen[id] = true;
        var node = byId[id];
        requireThat(node, 'Broken graph link');
        node.node.references.forEach(function (ref) { pending.push(ref.target); });
    }
    return seen;
}
materials.forEach(function (out) {
    var materialId = nodes[Number(out.pointer.split('/').pop())].id;
    out.reachable_from_definitions = nodes.filter(function (n) {
        return n.kind === 'definition' && walk(n.id)[materialId];
    }).map(function (n) { return {guid: n.facts.definition.guid, name: n.facts.definition.name}; });
});
var shaders = nodes.filter(function (n) { return n.kind === 'shader'; }).map(function (node) {
    var out = witness(node);
    out.name = node.facts.name;
    out.declared_properties = node.facts.declared_shader_properties.map(function (p) {
        return {name: p.m_Name, raw_type: p.m_Type, raw_flags: p.m_Flags,
            raw_default: [p['m_DefValue[0]'], p['m_DefValue[1]'], p['m_DefValue[2]'], p['m_DefValue[3]']],
            texture_default_name: p.m_DefTexture.m_DefaultName, raw_texture_dimension: p.m_DefTexture.m_TexDim};
    });
    var passMap = {};
    Object.keys(node.facts).forEach(function (key) {
        var m = /^pass_state\/subshader\/(\d+)\/pass\/(\d+)\/(.*)$/.exec(key);
        if (!m) return;
        var id = m[1] + '/' + m[2];
        if (!passMap[id]) passMap[id] = {subshader_index: Number(m[1]), pass_index: Number(m[2]), raw_states: {}};
        passMap[id].raw_states[m[3]] = node.facts[key];
    });
    out.passes = Object.keys(passMap).map(function (key) {
        var p = passMap[key];
        p.recorded_state_count = Object.keys(p.raw_states).length;
        p.rt_blend_groups = [];
        for (var rt = 0; rt <= 7; rt++) {
            var blend = {};
            Object.keys(p.raw_states).filter(function (k) { return k.indexOf('rtBlend' + rt + '/') === 0; }).forEach(function (k) {
                blend[k.split('/')[1]] = p.raw_states[k];
                delete p.raw_states[k];
            });
            requireThat(Object.keys(blend).length === 7, 'Missing raw RT state fields');
            var match = -1;
            p.rt_blend_groups.forEach(function (g, index) { if (JSON.stringify(g.raw_states) === JSON.stringify(blend)) match = index; });
            if (match < 0) p.rt_blend_groups.push({render_targets: [rt], raw_states: blend});
            else p.rt_blend_groups[match].render_targets.push(rt);
        }
        requireThat(p.recorded_state_count === 64 && Object.keys(p.raw_states).length === 8, 'Unexpected pass state shape');
        return p;
    });
    return out;
});
var textures = nodes.filter(function (n) { return n.kind === 'texture'; }).map(function (node) {
    var out = witness(node);
    out.raw_metadata = {};
    Object.keys(node.facts).filter(function (key) { return key.indexOf('m_') === 0 || key === 'name'; }).forEach(function (key) {
        out.raw_metadata[key] = node.facts[key];
    });
    return out;
});
var report = {schema: 1, task: 'GPU-008', scope: 'Selected installed metadata; no programs or original payload; not a runtime DTO',
    snapshot_sha256: expectedSnapshot, selected_sources_rehashed: sources.length, sources: sources,
    source_identity: {origin: 'original', container_sha256: audit.sources.filter(function (s) { return s.path === 'Bundles/core.masterbundle'; })[0].sha256,
        serialized_file: 'CAB-13bab8a01683773dc7e9ece82d58bc7a', entry_name_sha256: '201083da6703bd506959ff779223ffa67621d39f5b3603a571dee1d5a8b99103'},
    materials: materials, saved_property_sets: propertySets, shaders: shaders, textures: textures,
    limits: {snapshot_bytes: 8388608, source_file_bytes: 536870912, hash_buffer_bytes: 65536},
    missing: ['Compiled program/variant identity and effective platform defines', 'Runtime selected pass/LOD/render path',
        'Original runtime/golden frame', 'Normal-map packing witness (all selected normal slots are null)',
        'Installed texture raw-enum semantic mapping and original import settings']};
requireThat(materials.length === 7 && propertySets.length === 2 && shaders.length === 2 && textures.length === 6,
    'Unexpected selected material slice');
process.stdout.write(pretty(report, 0) + '\n');
