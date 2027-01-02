'use strict';

const assert = require('assert');
const path = require('path');
const {loadPinned, verifyLinks} = require('./link');

const repo = path.resolve(__dirname, '../../../..');
const base = '951a5abe9312ff9749113a00c759bcb6753633be177b5e88395c7804abf34c4e';
const fixture = loadPinned(repo);
let passed = 0;

function test(name, fn) {
  try {
    fn();
    passed++;
  } catch (error) {
    console.error('FAILED: ' + name);
    throw error;
  }
}

function copyReports() {
  return JSON.parse(JSON.stringify(fixture.reports));
}

function cpuSkins(reports) {
  return reports.cpu.cache_only_diagnostic.summary.skins;
}

function rejects(name, mutate, reason) {
  test(name, function () {
    const reports = copyReports();
    mutate(reports);
    assert.throws(function () { verifyLinks(reports); }, reason);
  });
}

function structuralRows(result) {
  return result.structural.matched.map(function (row) {
    return [row.ordinal, row.installed.name, row.authored.lod];
  });
}

function installedRows(result) {
  return result.installed.map(function (row) {
    return [
      row.ordinal, row.renderer_node, row.root_bone_node,
      row.identities.renderer.path_id, row.identities.mesh.path_id
    ];
  });
}

test('all seven pinned reports produce the two independently reviewed associations', function () {
  const {reports, inputs} = fixture;
  assert.deepStrictEqual(inputs.map(function (input) { return input.key; }),
    ['c008', 'c010', 'c012', 'lod', 'pair', 'exported', 'cpu']);
  const result = verifyLinks(reports);
  assert.deepStrictEqual(installedRows(result), [
    [0, 3, 9, '3516', '1815'],
    [1, 5, 9, '3506', '1818']
  ]);
  assert.deepStrictEqual(structuralRows(result), [
    [0, 'Model_0', 0],
    [1, 'Model_1', 1]
  ]);
});

test('installed relations use complete identities instead of report array order', function () {
  const reports = copyReports();
  reports.c008.skins.reverse();
  reports.c010.bindings.reverse();
  reports.c012.meshes.reverse();
  const result = verifyLinks(reports);
  const baseline = verifyLinks(fixture.reports);
  assert.deepStrictEqual(installedRows(result), installedRows(baseline));
  assert.deepStrictEqual(structuralRows(result), structuralRows(baseline));
});

test('a consistent synthetic ordinal permutation does not change model-to-LOD relations', function () {
  const reports = copyReports();
  const rows = cpuSkins(reports);
  rows.reverse();
  rows.forEach(function (row, ordinal) { row.ordinal = ordinal; });
  const result = verifyLinks(reports);
  assert.deepStrictEqual(installedRows(result), [
    [0, 5, 9, '3506', '1818'],
    [1, 3, 9, '3516', '1815']
  ]);
  assert.deepStrictEqual(structuralRows(result), [
    [0, 'Model_1', 1],
    [1, 'Model_0', 0]
  ]);
});

test('adjacent 64-bit pathIDs beyond Number precision remain distinct', function () {
  const reports = copyReports();
  const ids = ['9223372036854775806', '9223372036854775807'];
  [reports.c008.skins, reports.c010.bindings, reports.c012.meshes].forEach(function (rows) {
    rows.forEach(function (row, index) { row.renderer.path_id = ids[index]; });
  });
  const result = verifyLinks(reports);
  assert.deepStrictEqual(installedRows(result).map(function (row) { return row[3]; }), ids);
  assert.deepStrictEqual(structuralRows(result), structuralRows(verifyLinks(fixture.reports)));
});

rejects('the CPU expected generation differs from the exported generation', function (reports) {
  reports.cpu.cache_only_diagnostic.expected_generation = '8'.repeat(64);
}, /generation/i);

rejects('the export summary generation differs from its inner projection', function (reports) {
  reports.exported.original.generation = '8'.repeat(64);
}, /generation/i);

rejects('a source geometry generation differs from the accepted joined pair', function (reports) {
  reports.pair.original.source_geometry_payload_generation = '8'.repeat(64);
}, /generation/i);

rejects('the audited SDK revision differs from the authored hierarchy revision', function (reports) {
  reports.lod.source.revision = '8'.repeat(40);
}, /sdk|revision/i);

rejects('incomplete input loses a whole required report', function (reports) {
  delete reports.pair;
}, /report|input|missing/i);

rejects('swapped CPU renderer nodes leave the wrong geometry attached', function (reports) {
  const rows = cpuSkins(reports);
  const first = rows[0].renderer_node;
  rows[0].renderer_node = rows[1].renderer_node;
  rows[1].renderer_node = first;
}, /renderer|vertex|count|join/i);

rejects('distinct valid renderer and mesh IDs are mispaired', function (reports) {
  const bindings = reports.c010.bindings;
  const first = bindings[0].mesh;
  bindings[0].mesh = bindings[1].mesh;
  bindings[1].mesh = first;
}, /mesh|binding|join|identity/i);

rejects('CPU root bone cannot be inferred from another valid palette node', function (reports) {
  cpuSkins(reports)[0].root_bone_node = reports.c008.skins[0].palette[1];
}, /root.?bone|binding/i);

rejects('a matching pathID from another serialized file cannot resolve a renderer', function (reports) {
  reports.c010.bindings[0].renderer.serialized_file = 'other.assets';
}, /renderer|identity|file|join/i);

rejects('a matching pathID from another class cannot resolve a renderer', function (reports) {
  reports.c012.meshes[0].renderer.class_id = 43;
}, /renderer|identity|class|join/i);

rejects('an identity with the right file, class and pathID still needs the right size', function (reports) {
  reports.c012.meshes[0].mesh.object_bytes++;
}, /mesh|identity|bytes|size|join/i);

rejects('a matching pathID with the wrong object SHA cannot resolve a Mesh', function (reports) {
  reports.c012.meshes[0].mesh.object_sha256 = 'f'.repeat(64);
}, /mesh|identity|sha|hash|join/i);

rejects('JSON Number is not an allowed representation of an identity pathID', function (reports) {
  reports.c010.bindings[0].renderer.path_id = 3516;
}, /path.?id|renderer|identity/i);

rejects('a duplicate CPU ordinal cannot conceal a missing ordinal', function (reports) {
  cpuSkins(reports)[1].ordinal = cpuSkins(reports)[0].ordinal;
}, /ordinal|duplicate/i);

rejects('a missing C012 row breaks completeness even with the remaining row intact', function (reports) {
  reports.c012.meshes.pop();
}, /mesh|row|complete|count|length/i);

rejects('replacing a C012 row with a duplicate breaks the reverse join', function (reports) {
  reports.c012.meshes[1] = reports.c012.meshes[0];
}, /mesh|renderer|row|duplicate|identity/i);

rejects('a missing authored LOD row breaks completeness', function (reports) {
  reports.lod.evidence.levels.pop();
}, /lod|row|complete|count|length/i);

rejects('corrupt CPU vertex data is rejected at the per-row join even when totals agree', function (reports) {
  const rows = cpuSkins(reports);
  rows[0].vertices++;
  rows[1].vertices--;
  rows[0].output_positions++;
  rows[1].output_positions--;
}, /vertex|vertice|output.positions|count|pairs/i);

rejects('corrupt CPU index counts fail even when triangle and source aggregate counts agree', function (reports) {
  const rows = cpuSkins(reports);
  rows[0].triangle_indices += 3;
  rows[0].source_index_count += 3;
  rows[1].triangle_indices -= 3;
  rows[1].source_index_count -= 3;
}, /indic|index|count/i);

rejects('corrupt exported file SHA breaks the CPU-to-export reference', function (reports) {
  reports.cpu.cache_only_diagnostic.cache_file_sha256 = 'e'.repeat(64);
}, /sha|hash|digest|export/i);

rejects('duplicated model names under Third are ambiguous', function (reports) {
  reports.c008.ordered_nodes[4].name = 'Model_0';
}, /ambiguous|same name|name|skeleton/i);

rejects('a model on a valid but unrelated parent cannot match Third', function (reports) {
  const nodes = reports.c008.ordered_nodes;
  nodes[1].children.shift();
  nodes[4].child_ordinal = 0;
  nodes[5].child_ordinal = 1;
  nodes[2].children.push(3);
  nodes[3].parent = 2;
  nodes[3].child_ordinal = nodes[2].children.length - 1;
}, /parent|third|child|structure/i);

rejects('reordered siblings with consistent back edges still contradict authored slots', function (reports) {
  const nodes = reports.c008.ordered_nodes;
  nodes[1].children = [4, 3, 5];
  nodes[3].child_ordinal = 1;
  nodes[4].child_ordinal = 0;
}, /order|ordinal|structure|slot|child/i);

rejects('changing authored renderer owner breaks the same-prefab join', function (reports) {
  reports.lod.evidence.levels[0].renderer.owner = reports.lod.evidence.levels[1].model.gameObject.fileID;
}, /owner|renderer|lod/i);

rejects('an authored renderer cannot reuse its owner fileID across classes', function (reports) {
  const level = reports.lod.evidence.levels[0];
  level.renderer.fileID = level.model.gameObject.fileID;
}, /duplicate|renderer|identity|file.?id/i);

const firstInput = fixture.inputs[0];
const tree = '100644 blob ' + firstInput.git_blob + '\t' + firstInput.path + '\0';
const readPlan = [
  [['ls-tree', '-z', base, '--', firstInput.path], 1024],
  [['cat-file', '-t', firstInput.git_blob], 64],
  [['cat-file', '-s', firstInput.git_blob], 64],
  [['cat-file', 'blob', firstInput.git_blob], 1024 * 1024]
];

function pinRefusal(name, responses, reason) {
  test(name, function () {
    const calls = [];
    function runGit(directory, args, maxBuffer) {
      assert.strictEqual(directory, repo);
      const step = calls.length;
      assert(step < responses.length, 'body or later report read after provenance refusal');
      assert.deepStrictEqual([args, maxBuffer], readPlan[step]);
      calls.push(args);
      return Buffer.from(responses[step]);
    }
    assert.throws(function () { loadPinned(repo, runGit); }, reason);
    assert.strictEqual(calls.length, responses.length);
  });
}

pinRefusal('wrong Git blob identity stops at ls-tree', [
  tree.replace(firstInput.git_blob, 'f'.repeat(firstInput.git_blob.length))
], /ls-tree|blob|identity|oid/i);
pinRefusal('non-blob object type stops before size and body', [
  tree, 'tree\n'
], /type|blob/i);
pinRefusal('oversized Git object stops before body', [
  tree, 'blob\n', '1048577\n'
], /size|bytes|limit|length/i);
pinRefusal('incorrect in-budget Git size stops before body', [
  tree, 'blob\n', String(firstInput.bytes - 1) + '\n'
], /size|bytes|length/i);
pinRefusal('short Git body fails the length recheck', [
  tree, 'blob\n', String(firstInput.bytes) + '\n', Buffer.alloc(17)
], /size|bytes|length/i);
pinRefusal('same-length corruption fails the SHA-256 gate', [
  tree, 'blob\n', String(firstInput.bytes) + '\n', Buffer.alloc(firstInput.bytes, 0x20)
], /sha|digest|hash/i);

console.log('CONTENT-018 checks passed: ' + passed);
