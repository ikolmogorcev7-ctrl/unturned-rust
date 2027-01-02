'use strict';

const crypto = require('crypto');
const execFileSync = require('child_process').execFileSync;
const path = require('path');

const BASE = '951a5abe9312ff9749113a00c759bcb6753633be177b5e88395c7804abf34c4e';
const MAX_REPORT_BYTES = 1024 * 1024;
const INPUTS = [
  { key: 'c008', path: 'docs/agents/agent-2/CONTENT-008.json',
    oid: '253db4122a2a1f071f572e79c1a01d921bad54201db3e2aadc5c3fbe5b6a28a0',
    bytes: 43098, sha256: 'd8b7609edf17c4f76f8ac4e0f5542317f95bdf3d743202458d6440df8fe2d93c' },
  { key: 'c010', path: 'docs/agents/agent-2/content-010-receipt.json',
    oid: 'aa60f9ddc78403ed30d9318090315ccc702a91c689fa3bde37da3a66be02a798',
    bytes: 7188, sha256: '1a1679f4db6b8b18ec7127b2ec999d3f972a27a976e008eff54702b384d50a9f' },
  { key: 'c012', path: 'docs/agents/agent-2/content-012-receipt.json',
    oid: '03e82ac931b6fd2a9aae7c2c294ce71bd2662853a6bb2418cfd91cbcf8585884',
    bytes: 21412, sha256: '1c4166b2b511939c42b9313ddc4e6ae872f3deeb015a55e91ee7b276064cca5d' },
  { key: 'lod', path: 'docs/agents/agent-2/content017/witness.json',
    oid: 'ec6096498b818cae00a38c24bbee85da1d997bca12ce8c5c1409338e6e52cdbf',
    bytes: 4888, sha256: '4db4d5e26a852b2199bf254041cea09344abaafe9f1bfb869ee7ef310ad5abfd' },
  { key: 'pair', path: 'docs/reports/2026-12-12-source-pair.json',
    oid: 'df1ef9d9b5ca9e0da86e0e08382bd8e3165d275dce8964248717968ade8dbe2e',
    bytes: 8231, sha256: '7cd34d927080432c8e1c8fb31aca769a062a7aa2d190c3c44ff3e84193f1401d' },
  { key: 'exported', path: 'docs/reports/2026-12-13-character-export.json',
    oid: 'bf1acb8e12882eeef7c29cda92812d26f21fb01aaf14414858625601a8f69278',
    bytes: 9675, sha256: '29610bb25742e6db1988fb7ffa6035e87827f5b3867c69e48d3df9af896b4a68' },
  { key: 'cpu', path: 'docs/reports/2026-12-13-character-cpu.json',
    oid: '29e2324acc41c035e6229804fe86ba33c60951eef4d04b513af325964961125b',
    bytes: 10048, sha256: '02f7f2d3f0a11ccbe3388fcf8d66db1101878a93b288a165b0a0bb11c01fb7fc' },
];

function fact(condition, message) {
  if (!condition) throw new Error(message);
}

function localGit(repoRoot, args, maxBuffer) {
  return execFileSync('git', ['--no-lazy-fetch', '--no-replace-objects', '-C', repoRoot].concat(args), {
    env: Object.assign({}, process.env, { GIT_NO_LAZY_FETCH: '1', GIT_OPTIONAL_LOCKS: '0' }),
    maxBuffer: maxBuffer,
    stdio: ['ignore', 'pipe', 'pipe']
  });
}

function loadPinned(repoRoot, runGit) {
  fact(typeof repoRoot === 'string' && path.isAbsolute(repoRoot), 'Expected absolute Git checkout path');
  const git = runGit || localGit;
  const reports = {};
  const inputs = INPUTS.map(pin => {
    const reference = '100644 blob ' + pin.oid + '\t' + pin.path + '\0';
    const tree = git(repoRoot, ['ls-tree', '-z', BASE, '--', pin.path], 1024);
    fact(tree.equals(Buffer.from(reference)), pin.key + ': Git ls-tree did not match pinned blob');
    const type = git(repoRoot, ['cat-file', '-t', pin.oid], 64);
    fact(type.equals(Buffer.from('blob\n')), pin.key + ': Git object is not a blob');
    const size = git(repoRoot, ['cat-file', '-s', pin.oid], 64);
    fact(pin.bytes > 0 && pin.bytes <= MAX_REPORT_BYTES &&
      size.equals(Buffer.from(String(pin.bytes) + '\n')), pin.key + ': wrong blob size before body read');
    const bytes = git(repoRoot, ['cat-file', 'blob', pin.oid], MAX_REPORT_BYTES);
    fact(bytes.length === pin.bytes && bytes.indexOf(13) === -1, pin.key + ': expected exact LF blob length');
    const sha256 = crypto.createHash('sha256').update(bytes).digest('hex');
    fact(sha256 === pin.sha256, pin.key + ': Git blob SHA-256 mismatch');
    reports[pin.key] = JSON.parse(bytes.toString('utf8'), (name, value) => {
      fact(typeof value !== 'number' || (Number.isFinite(value) && Math.abs(value) <= Number.MAX_SAFE_INTEGER),
        pin.key + ': unsupported JSON number at ' + name);
      return value;
    });
    return { key: pin.key, path: pin.path, git_blob: pin.oid, bytes: bytes.length, sha256: sha256 };
  });
  return { reports: reports, inputs: inputs };
}

function installedCount(value, context, minimum, maximum) {
    fact(Number.isSafeInteger(value) && value >= minimum && value <= maximum, 'Invalid ' + context);
    return value;
}

function installedDigest(value, context) {
    fact(typeof value === 'string' && /^[a-f0-9]{64}$/.test(value), 'Invalid SHA-256 for ' + context);
    return value;
}

function installedReceipt(entry, context) {
    return {
        bytes: installedCount(entry.bytes, context + ' bytes', 1, Number.MAX_SAFE_INTEGER),
        sha256: installedDigest(entry.sha256, context)
    };
}

function sameInstalledReceipt(actual, expected, context) {
    const a = installedReceipt(actual, context);
    const b = installedReceipt(expected, context);
    fact(a.bytes === b.bytes && a.sha256 === b.sha256, 'Conflicting ' + context + ' receipt');
}

function uniqueInstalled(rows, keyOf, context) {
    const index = new Map();
    rows.forEach(row => {
        const key = keyOf(row);
        fact(!index.has(key), 'Duplicate ' + context + ' key');
        index.set(key, row);
    });
    return index;
}

function matchInstalled(index, key, context) {
    fact(index.has(key), 'Missing ' + context + ' match');
    const row = index.get(key);
    index.delete(key);
    return row;
}

function sameInstalledList(left, right) {
    return Array.isArray(left) && Array.isArray(right) && left.length === right.length &&
        left.every((value, i) => value === right[i]);
}

function installedSources(entries, expectedCount, context) {
    fact(Array.isArray(entries) && entries.length === expectedCount, 'Unexpected source count in ' + context);
    const files = uniqueInstalled(entries, entry => {
        fact(typeof entry.path === 'string' && /^(Unturned_Data|Bundles)\/[A-Za-z0-9_.-]+$/.test(entry.path),
            'Invalid source path in ' + context);
        installedReceipt(entry, context + ' source');
        return entry.path.split('/')[1];
    }, context + ' source basename');
    return files;
}

function matchInstalledSources(entries, canonical, count, context) {
    const files = installedSources(entries, count, context);
    files.forEach((entry, basename) => {
        const expected = canonical.get(basename);
        fact(expected && entry.path === expected.path, 'Source path mismatch in ' + context);
        sameInstalledReceipt(entry, expected, context + ' source ' + basename);
    });
    return files;
}

function makeInstalledIdentityReader(sources) {
    const encountered = new Map();
    return function identity(object, expectedClass) {
        fact(object && typeof object.serialized_file === 'string' && sources.has(object.serialized_file),
            'Unknown serialized file for class ' + expectedClass);
        fact(object.class_id === expectedClass, 'Wrong object class, expected ' + expectedClass);
        const id = object.path_id;
        fact(typeof id === 'string' && /^-?[1-9][0-9]{0,18}$/.test(id), 'Invalid textual pathID');
        const digits = id[0] === '-' ? id.slice(1) : id;
        const max = id[0] === '-' ? '9223372036854775808' : '9223372036854775807';
        fact(digits.length < max.length || digits <= max, 'pathID outside signed 64-bit range');
        const bytes = installedCount(object.object_bytes, 'object bytes', 1, sources.get(object.serialized_file).bytes);
        const sha256 = installedDigest(object.object_sha256, 'class ' + expectedClass + ' object');
        const address = JSON.stringify([object.serialized_file, id]);
        const fullKey = JSON.stringify([object.serialized_file, id, expectedClass, bytes, sha256]);
        fact(!encountered.has(address) || encountered.get(address) === fullKey,
            'Conflicting object identity for file/pathID ' + address);
        encountered.set(address, fullKey);
        return fullKey;
    };
}

function installGraph(nodes, nodeCount, identity) {
    fact(Array.isArray(nodes) && nodes.length === nodeCount, 'Wrong C008 graph node count');
    uniqueInstalled(nodes, node => identity(node.transform, 4), 'C008 Transform');
    uniqueInstalled(nodes, node => identity(node.game_object, 1), 'C008 GameObject');
    const nodeAt = ordinal => nodes[installedCount(ordinal, 'C008 node ordinal', 0, nodeCount - 1)];
    fact(nodes[0].parent === null && nodes[0].child_ordinal === 0, 'Invalid C008 graph root');
    nodes.forEach((node, ordinal) => {
        fact(Array.isArray(node.children) && new Set(node.children).size === node.children.length,
            'Invalid or duplicate C008 child');
        node.children.forEach((child, slot) => {
            const childNode = nodeAt(child);
            fact(childNode.parent === ordinal && childNode.child_ordinal === slot, 'C008 child/parent/order mismatch');
        });
        if (ordinal !== 0) {
            const parent = nodeAt(node.parent);
            fact(parent.children[node.child_ordinal] === ordinal, 'Missing C008 parent/child back-link');
        }
    });
    const seen = new Set([0]);
    const pending = [0];
    for (let i = 0; i < pending.length; i++) {
        nodes[pending[i]].children.forEach(child => {
            fact(!seen.has(child), 'Cycle in C008 graph');
            seen.add(child);
            pending.push(child);
        });
    }
    fact(seen.size === nodes.length, 'Disconnected or cyclic C008 graph');
    return nodeAt;
}

function linkInstalled(reports) {
    const {c008, c010, c012, pair, exported, cpu} = reports;
    const diagnostic = cpu.cache_only_diagnostic;
    const summary = diagnostic.summary;
    const paired = pair.original;
    const exportRun = exported.original;
    const projection = exportRun.source_and_projection;
    fact(c008.task === 'CONTENT-008' && c010.task === 'CONTENT-010' && c012.task === 'CONTENT-012' &&
        pair.task === 'CHAR-RIG001B2B1' && exported.task === 'CHAR-RIG001B2B2B' &&
        cpu.task === 'CHAR-RIG001B2B2C', 'Unexpected installed-side report task');

    const generation = installedDigest(diagnostic.expected_generation, 'UPOSCHR1 generation');
    fact(generation === exportRun.generation && generation === projection.generation,
        'CPU/export UPOSCHR1 generation mismatch');
    fact(diagnostic.export_receipt === 'docs/reports/2026-12-13-character-export.json' &&
        typeof diagnostic.path === 'string' && diagnostic.path === exportRun.cache_path,
        'CPU references a different export receipt');
    const cache = installedReceipt({bytes: diagnostic.cache_bytes, sha256: diagnostic.cache_file_sha256},
        'UPOSCHR1 cache file');
    [exportRun, projection].forEach(record => sameInstalledReceipt(cache,
        {bytes: record.cache_file_bytes, sha256: record.cache_file_sha256}, 'CPU/export cache file'));
    fact(summary.evidence.cache_validated === true && summary.evidence.expected_key_matched === true,
        'CPU receipt lacks cache or expected generation admission');

    const graph = installedDigest(c010.graph_fingerprint, 'C010 source graph');
    const geometry = installedDigest(c012.payload_generation, 'C012 geometry generation');
    const rigGeneration = installedDigest(paired.source_rig_content_generation, 'source-pair rig generation');
    fact(graph === c012.source_graph_fingerprint && graph === paired.source_graph_generation &&
        geometry === paired.source_geometry_payload_generation, 'C010/C012/source-pair generation mismatch');
    fact(c008.reports.length === 2, 'Missing C008 repeat');
    sameInstalledReceipt(c008.reports[0], c008.reports[1], 'C008 repeat');
    sameInstalledReceipt(c008.reports[0], c010.compatibility.c008, 'C008 full audit quoted by C010');
    sameInstalledReceipt(c008.reports[0], c012.compatibility.c008, 'C008 full audit quoted by C012');
    sameInstalledReceipt(c010.report, c012.compatibility.c010, 'C010 full audit quoted by C012');
    sameInstalledReceipt(c010.report, paired.accepted_c010, 'source-pair C010 baseline');
    sameInstalledReceipt(c012.report, paired.accepted_c012, 'source-pair C012 baseline');
    fact(projection.C010_unchanged === true && projection.C012_unchanged === true,
        'Export receipt lacks C010/C012 carry-through');
    const exportBaselineNames = [exportRun.C010_baseline, exportRun.C012_baseline];
    fact(exportBaselineNames.every(name => typeof name === 'string' && /^[a-z0-9-]+\.json$/.test(name)) &&
        exportBaselineNames[0] !== exportBaselineNames[1], 'Missing export baseline names');

    const sources = installedSources(paired.sources, 4, 'source-pair');
    const c008Files = matchInstalledSources(c008.sources, sources, 3, 'C008');
    const c010Files = matchInstalledSources(c010.sources, sources, 4, 'C010');
    matchInstalledSources(c012.sources, sources, 4, 'C012');
    matchInstalledSources(projection.sources, sources, 4, 'export');
    const core = c010Files.get('core.masterbundle');
    fact(core && c010.layout.source.path === core.path && !c008Files.has('core.masterbundle'),
        'C010 core witness source path differs');
    sameInstalledReceipt(c010.layout.source, core, 'C010 core witness');
    fact(exportRun.source_count === sources.size &&
        exportRun.source_bytes === Array.from(sources.values()).reduce((sum, entry) => sum + entry.bytes, 0),
        'Export source manifest totals mismatch');

    const nodes = c008.ordered_nodes;
    const nodeCount = installedCount(c008.node_count, 'source node count', 1, 256);
    fact(nodeCount === summary.node_count && nodeCount === projection.nodes && nodeCount === paired.nodes,
        'Node count differs between C008, pair, export and CPU');
    const identity = makeInstalledIdentityReader(c008Files);
    const nodeAt = installGraph(nodes, nodeCount, identity);
    const count = installedCount(summary.skin_count, 'CPU skin count', 2, 2);
    fact(count === projection.skins && count === paired.meshes && count === paired.bindings &&
        [summary.skins, diagnostic.frame_nodes, c008.skins, c010.bindings, c012.meshes]
            .every(rows => Array.isArray(rows) && rows.length === count),
        'Report skin count mismatch');
    const skinKey = skin => JSON.stringify([identity(skin.renderer, 137), identity(skin.mesh, 43)]);
    const indexedC008 = uniqueInstalled(c008.skins, skin => skin.node, 'C008 renderer node');
    const indexedC010 = uniqueInstalled(c010.bindings, skinKey, 'C010 binding');
    const indexedC012 = uniqueInstalled(c012.meshes, skinKey, 'C012 geometry');
    uniqueInstalled(c008.skins, skin => identity(skin.renderer, 137), 'C008 renderer object');
    uniqueInstalled(c008.skins, skin => identity(skin.mesh, 43), 'C008 Mesh object');

    const linked = summary.skins.map((row, i) => {
        fact(row.ordinal === i, 'CPU ordinal sequence mismatch');
        nodeAt(row.frame_node);
        fact(row.frame_node === diagnostic.frame_nodes[i], 'CPU frame node and invocation differ');
        const rendererNode = nodeAt(row.renderer_node);
        const rootBone = nodeAt(row.root_bone_node);
        const skin008 = matchInstalled(indexedC008, row.renderer_node, 'CPU renderer_node/C008 skin');
        const key = skinKey(skin008);
        const skin010 = matchInstalled(indexedC010, key, 'C008/C010 renderer and Mesh identities');
        const skin012 = matchInstalled(indexedC012, key, 'C008/C012 renderer and Mesh identities');
        fact(skin008.root_bone === null, 'Unexpected C008 rootBone evidence');
        fact(skin010.status === 'resolved' && skin010.graph_node === row.root_bone_node &&
            identity(skin010.target, 4) === identity(rootBone.transform, 4) &&
            identity(skin010.owner, 1) === identity(rootBone.game_object, 1),
            'CPU/C010 root bone or C008 target/owner mismatch');
        fact(skin010.raw_root_bone.file_id === 0 &&
            skin010.renderer.serialized_file === skin010.target.serialized_file &&
            skin010.raw_root_bone.path_id === rootBone.transform.path_id,
            'C010 local raw rootBone reference mismatch');
        fact(skin010.observed_name === rootBone.name &&
            nodeAt(rootBone.parent).transform.serialized_file === skin010.target.serialized_file &&
            skin010.parent === nodeAt(rootBone.parent).transform.path_id &&
            rootBone.children.every(child => nodeAt(child).transform.serialized_file === skin010.target.serialized_file) &&
            sameInstalledList(skin010.ordered_children, rootBone.children.map(child => nodeAt(child).transform.path_id)),
            'C010 rootBone graph parent, children or name mismatch');

        const vertices = installedCount(row.vertices, 'CPU vertex count', 1, 100000);
        const indices = installedCount(row.triangle_indices, 'CPU triangle index count', 3, 300000);
        const sourceIndices = installedCount(row.source_index_count, 'CPU source index count', 1, 300000);
        const submeshes = installedCount(row.submeshes, 'CPU submesh count', 1, 8);
        fact(vertices === row.output_positions && vertices === skin008.vertex_count &&
            vertices === skin012.vertex_count && vertices === skin012.influences.vertex_count,
            'CPU/C008/C012 vertex count mismatch');
        fact(submeshes === skin012.sub_meshes.length && sourceIndices === skin012.index_count &&
            indices % 3 === 0, 'CPU/C012 index or submesh count mismatch');
        let authoredIndices = 0;
        let decodedIndices = 0;
        skin012.sub_meshes.forEach((sub, ordinal) => {
            fact(sub.ordinal === ordinal && sub.source.topology === 0 &&
                sub.decoded_representation === 'public_decoder_u32_unreordered', 'Unsupported C012 submesh profile');
            authoredIndices += installedCount(sub.source.index_count, 'C012 source submesh indices', 0, 300000);
            decodedIndices += installedCount(sub.decoded_index_count, 'C012 decoded submesh indices', 0, 300000);
            fact(sub.source.index_count === sub.decoded_index_count,
                'C012 source and decoded submesh index counts differ');
        });
        fact(sourceIndices === authoredIndices && indices === decodedIndices,
            'CPU/C012 source or decoded triangle index count mismatch');
        const influences = skin012.influences;
        const dimension = row.influence_dimension;
        const authoredPairs = vertices * dimension;
        const paddingPairs = vertices * (4 - dimension);
        const paletteEntries = installedCount(row.palette_entries, 'CPU palette count', 1, 256);
        fact((dimension === 2 || dimension === 4) && dimension === influences.dimension &&
            authoredPairs === row.authored_pairs && authoredPairs === influences.weight_scalar_count &&
            authoredPairs === influences.index_scalar_count && row.padding_pairs === paddingPairs &&
            influences.status === 'authored_components_verified_source_only',
            'CPU/C012 influence dimension or pair count mismatch');
        fact(paletteEntries === skin008.bind_pose_count && paletteEntries === skin008.palette.length,
            'CPU/C008 palette or bind-pose count mismatch');
        skin008.palette.forEach(nodeAt);
        return {
            ordinal: row.ordinal, renderer_node: row.renderer_node, root_bone_node: row.root_bone_node,
            frame_node: row.frame_node,
            identities: {
                renderer: skin008.renderer, mesh: skin008.mesh,
                rendererOwner: rendererNode.game_object, rendererTransform: rendererNode.transform,
                rootBoneOwner: rootBone.game_object, rootBoneTransform: rootBone.transform
            },
            counts: {vertices, indices, sourceIndices, submeshes, paletteEntries, dimension, authoredPairs, paddingPairs},
            sourceGeometryPayloadFingerprint: installedDigest(skin012.payload_fingerprint, 'C012 mesh payload')
        };
    });
    fact(indexedC008.size === 0 && indexedC010.size === 0 && indexedC012.size === 0,
        'Unused installed renderer or geometry entry');
    const sum = name => linked.reduce((total, row) => total + row.counts[name], 0);
    const vertices = sum('vertices');
    const indices = sum('indices');
    const pairs = sum('authoredPairs');
    fact(vertices === summary.output_positions && vertices === projection.vertices && vertices === paired.vertices &&
        vertices === c012.counters.retained_vertices && indices === summary.triangle_indices &&
        indices === projection.indices && indices === paired.indices && indices === c012.counters.retained_indices &&
        pairs === summary.authored_pairs && pairs === projection.authored_pairs && pairs === paired.authored_influence_pairs &&
        pairs === c012.counters.retained_influence_pairs && sum('submeshes') === c012.counters.retained_sub_meshes &&
        sum('paletteEntries') === paired.authored_binds && paired.authored_binds === c012.counters.retained_bind_references,
        'CPU/export/source-pair/C012 aggregate size or influence count mismatch');

    return {
        installedNodes: nodes,
        linked: linked,
        lineage: {
            generation, cache, sourceGraphGeneration: graph, sourceGeometryGeneration: geometry,
            sourceRigContentGeneration: rigGeneration, sourceFingerprints: Array.from(sources.values()),
            cacheToSource: 'Declared exporter and CPU cache receipt match; rows correspond by renderer_node, rootBone and counts',
            sourceIdentity: 'Full object keys coincide across C008, C010 and C012'
        },
        reportReferences: {
            c008: installedReceipt(c008.reports[0], 'C008'),
            c010: installedReceipt(c010.report, 'C010'),
            c012: installedReceipt(c012.report, 'C012'),
            exportBaselineNames: { c010: exportBaselineNames[0], c012: exportBaselineNames[1] },
            exportRuntimeMetadata: installedReceipt(exportRun.metadata, 'export runtime metadata'),
            cpuStdout: installedReceipt({bytes: diagnostic.stdout_bytes_each, sha256: diagnostic.stdout_sha256_each},
                'CPU stdout')
        },
        missingFields: [
            'CPU summary skin rows lack serialized-file/class/pathID/size/SHA keys for renderer, Mesh and node objects.',
            'Export receipt has no per-ordinal full object identity table or explicit live-pair graph/geometry generation hashes.',
            'Export baseline filenames are declared without corresponding byte lengths and SHA-256 values.',
            'Full C008/C010/C012 audits, export runtime metadata, raw CPU stdout and cache bytes are referenced by metadata.',
            'The seven reports do not allow recomputing the original cache, claimed original-object hashes or live source generations.'
        ]
    };
}

function linkStructure(authoredReport, installedNodes, linked) {
  // All object tokens remain in their reported namespace. Compare only the
  // named path through verified owner/child edges and each model's slot.
  fact(authoredReport && authoredReport.task === 'CONTENT-017' && authoredReport.evidence,
    'Missing CONTENT-017 hierarchy evidence');
  const evidence = authoredReport.evidence;
  fact(evidence.hierarchy && Array.isArray(evidence.levels) && evidence.levels.length === 2,
    'Expected both authored LOD rows and hierarchy');
  const {player, third, skeleton} = evidence.hierarchy;
  const models = evidence.levels.map(row => row && row.model);
  const authoredIDs = new Set();

  function claim(object, classID) {
    fact(object && object.classID === classID && typeof object.fileID === 'string' &&
      /^-?[1-9]\d*$/.test(object.fileID), 'Invalid authored class ' + classID + ' or fileID');
    fact(!authoredIDs.has(object.fileID), 'Ambiguous authored document fileID ' + object.fileID);
    authoredIDs.add(object.fileID);
  }

  const namedDocs = [player, third, skeleton].concat(models);
  namedDocs.forEach(node => {
    fact(node && typeof node.name === 'string' && node.name.length > 0 &&
      Array.isArray(node.children), 'Missing authored named hierarchy node');
    claim(node.gameObject, '1');
    claim(node.transform, '4');
  });
  const authoredChildren = new Set();
  namedDocs.forEach(node => node.children.forEach(child => {
    fact(typeof child === 'string' && /^-?[1-9]\d*$/.test(child) &&
      !authoredChildren.has(child), 'Ambiguous authored child reference ' + child);
    authoredChildren.add(child);
  }));
  const group = evidence.group;
  claim(group, '205');
  fact(group.owner === third.gameObject.fileID, 'Wrong authored LOD group owner');
  const meshReferences = new Set();
  evidence.levels.forEach((row, i) => {
    fact(row.level === i, 'Authored LOD row order differs from its indices');
    claim(row.renderer, '137');
    fact(row.renderer.owner === row.model.gameObject.fileID, 'Wrong authored renderer owner');
    const mesh = row.mesh;
    fact(mesh && typeof mesh.guid === 'string' && /^[a-f0-9]{32}$/.test(mesh.guid) &&
      typeof mesh.fileID === 'string' && /^-?[1-9]\d*$/.test(mesh.fileID) && mesh.type === '3',
      'Invalid authored Mesh reference');
    const meshKey = JSON.stringify([mesh.guid, mesh.fileID, mesh.type]);
    fact(!meshReferences.has(meshKey), 'Ambiguous repeated authored Mesh reference');
    meshReferences.add(meshKey);
    fact(typeof row.screenRelativeHeight === 'string' && row.fadeTransitionWidth === 'NaN',
      'Missing authored LOD threshold tokens');
  });
  const authoredTransforms = new Set(namedDocs.map(node => node.transform.fileID));
  authoredChildren.forEach(child => {
    fact(!authoredIDs.has(child) || authoredTransforms.has(child),
      'Authored child reference resolves to a non-Transform ' + child);
  });

  fact(player.name === 'Player_Client' && player.father === '0' && player.rootOrder === '0' &&
    !authoredChildren.has(player.transform.fileID), 'Invalid authored Player_Client root');
  fact(third.name === 'Third' && skeleton.name === 'Skeleton', 'Missing authored Third or Skeleton');
  function authoredSlot(node, parent) {
    const slot = parent.children.indexOf(node.transform.fileID);
    fact(slot >= 0 && node.father === parent.transform.fileID && node.rootOrder === String(slot),
      'Wrong authored parent or child order for ' + node.name);
    return slot;
  }
  const authoredThirdSlot = authoredSlot(third, player);
  const authoredSkeletonSlot = authoredSlot(skeleton, third);
  const modelSlots = models.map(node => authoredSlot(node, third));
  fact(third.children.length === 3 && new Set([skeleton.name].concat(models.map(n => n.name))).size === 3,
    'Ambiguous authored names under Third');

  fact(Array.isArray(installedNodes) && installedNodes.length > 0 && installedNodes.length <= 256,
    'Missing installed ordered nodes');
  // The installed join has already validated each reciprocal tree edge.
  const roots = installedNodes.map((node, i) => node.parent === null ? i : -1).filter(i => i >= 0);
  fact(roots.length === 1 && installedNodes[roots[0]].name === player.name &&
    installedNodes[roots[0]].child_ordinal === 0, 'Invalid or ambiguous installed Player_Client root');
  const rootIndex = roots[0];

  function matchChild(parentIndex, authored, expectedSlot) {
    const parent = installedNodes[parentIndex];
    const indices = parent.children.filter(i => installedNodes[i].name === authored.name);
    fact(indices.length === 1, 'Missing or ambiguous installed name ' + authored.name + ' under ' + parent.name);
    const child = installedNodes[indices[0]];
    fact(child.child_ordinal === expectedSlot && child.children.length === authored.children.length,
      'Installed child order or child count differs for ' + authored.name);
    return indices[0];
  }
  fact(installedNodes[rootIndex].children.length === player.children.length,
    'Player_Client child count differs');
  const thirdIndex = matchChild(rootIndex, third, authoredThirdSlot);
  const skeletonIndex = matchChild(thirdIndex, skeleton, authoredSkeletonSlot);
  const modelIndices = models.map((model, i) => matchChild(thirdIndex, model, modelSlots[i]));

  function objectMatches(a, b) {
    return a && b && ['serialized_file', 'class_id', 'path_id', 'object_bytes', 'object_sha256']
      .every(k => a[k] === b[k]);
  }
  fact(Array.isArray(linked) && linked.length === evidence.levels.length, 'Missing linked cache records');
  const usedLods = new Set();
  const ordinals = new Set();
  const matched = linked.map(row => {
    fact(row && Number.isInteger(row.ordinal) && row.ordinal >= 0 && row.ordinal < linked.length &&
      !ordinals.has(row.ordinal), 'Ambiguous cache ordinal in structural join');
    ordinals.add(row.ordinal);
    const levelIndex = modelIndices.indexOf(row.renderer_node);
    fact(levelIndex !== -1 && !usedLods.has(levelIndex),
      'No unique authored model for installed renderer node ' + row.renderer_node);
    usedLods.add(levelIndex);
    const installed = installedNodes[row.renderer_node];
    fact(row.identities && objectMatches(row.identities.rendererOwner, installed.game_object) &&
      objectMatches(row.identities.rendererTransform, installed.transform),
      'Installed renderer owner or Transform differs from the matched level node');
    const authored = evidence.levels[levelIndex];
    return {
      ordinal: row.ordinal,
      installed: {node: row.renderer_node, name: installed.name, child_ordinal: installed.child_ordinal},
      authored: {
        lod: authored.level, name: authored.model.name, child_ordinal: modelSlots[levelIndex],
        group_file_id: group.fileID, game_object_file_id: authored.model.gameObject.fileID,
        transform_file_id: authored.model.transform.fileID, renderer_file_id: authored.renderer.fileID,
        mesh: authored.mesh, screen_relative_height: authored.screenRelativeHeight,
        fade_transition_width: authored.fadeTransitionWidth
      }
    };
  });
  return {
    method: 'StructuralCorrespondenceOnly',
    context: {
      installed: {player_node: rootIndex, third_node: thirdIndex, skeleton_node: skeletonIndex,
        third_children: installedNodes[thirdIndex].children.slice()},
      authored: {player_transform: player.transform.fileID, third_transform: third.transform.fileID,
        skeleton_transform: skeleton.transform.fileID, third_children: third.children.slice()}
    },
    matched: matched,
    limitations: [
      'No SDK fileID/GUID to installed serialized_file/path_id mapping in the reports.',
      'C017 has ordered references but lacks records for other Player_Client and Skeleton children.',
      'SDK geometry, runtime LOD, pose and effective material are unresolved.'
    ]
  };
}

// Semantic validation also runs on unpinned test data.
function verifyLinks(reports) {
  fact(reports && INPUTS.every(pin => reports[pin.key]), 'Expected all seven input reports');
  const sdkRevision = reports.c008.sdk_revision;
  fact(typeof sdkRevision === 'string' && /^[a-f0-9]{40}$/.test(sdkRevision) &&
    reports.lod.source && reports.lod.source.revision === sdkRevision,
    'C008 and C017 SDK revisions disagree');
  const chain = linkInstalled(reports);
  return {
    lineage: chain.lineage,
    installed: chain.linked,
    structural: linkStructure(reports.lod, chain.installedNodes, chain.linked),
    report_references: chain.reportReferences,
    missing_fields: chain.missingFields
  };
}

module.exports = { loadPinned, verifyLinks };

if (require.main === module) {
  try {
    fact(process.argv.length === 2, 'Run link.js from the Git checkout root without arguments');
    const pinned = loadPinned(process.cwd());
    const witness = {
      task: 'CONTENT-018',
      base: BASE,
      method: 'Seven pinned Git metadata reports, exact blob size and LF SHA-256 before structural validation',
      inputs: pinned.inputs,
      result: verifyLinks(pinned.reports)
    };
    process.stdout.write(JSON.stringify(witness, null, 2) + '\n');
  } catch (error) {
    process.stderr.write(error.message + '\n');
    process.exitCode = 1;
  }
}
