'use strict';

// Synthetic Unity text containing only the fields used for these joins.
// The two model GOs deliberately straddle JavaScript Number's precision limit.
const assert = require('assert');
const checker = require('./verify-lods');
const model0 = '9007199254740992';
const model1 = '9007199254740993';
const guid0 = '246679131013f5246a6f32551d4f4b94';
const guid1 = 'c6470f913a4209046bf90adeda681408';
const prefab = 'Assets/Resources/Characters/Player_Client.prefab';
const oid = '034ac34951b89bd25ade63f05f142fed1bdc528b';
const sdk = require('path').resolve('fixture-only', 'no-sdk-access');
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

function ref(id) {
    return '{fileID: ' + id + '}';
}

function document(classID, id, type, fields) {
    return ['--- !u!' + classID + ' &' + id, type + ':'].concat(fields).join('\n');
}

function go(id, name, active, components) {
    return document('1', id, 'GameObject', ['  m_Component:']
        .concat(components.map(c => '  - component: ' + ref(c)),
            ['  m_Name: ' + name, '  m_IsActive: ' + active]));
}

function transform(id, owner, father, slot, children) {
    return document('4', id, 'Transform', ['  m_GameObject: ' + ref(owner)]
        .concat(children.length ? ['  m_Children:'].concat(children.map(c => '  - ' + ref(c))) :
            ['  m_Children: []'], ['  m_Father: ' + ref(father), '  m_RootOrder: ' + slot]));
}

function renderer(id, owner, enabled, guid) {
    return document('137', id, 'SkinnedMeshRenderer', [
        '  m_GameObject: ' + ref(owner), '  m_Enabled: ' + enabled,
        '  m_Mesh: {fileID: 4300004, guid: ' + guid + ', type: 3}'
    ]);
}

function row(height, id) {
    return ['  - screenRelativeHeight: ' + height, '    fadeTransitionWidth: NaN',
        '    renderers:', '    - renderer: ' + ref(id)];
}

function group() {
    return document('205', '20500000', 'LODGroup', [
        '  m_GameObject: ' + ref('100040'), '  serializedVersion: 2',
        '  m_LocalReferencePoint: {x: 0.125, y: -2, z: 3}', '  m_Size: 4.500',
        '  m_FadeMode: 0', '  m_AnimateCrossFading: 0', '  m_LastLODIsBillboard: 0', '  m_LODs:'
    ].concat(row('0.29770532', '13700004'), row('0', '13700000'), ['  m_Enabled: 1']));
}

function fixture() {
    // Document order deliberately differs from sibling and LOD order.
    return ['%YAML 1.1', '%TAG !u! tag:unity3d.com,2011:',
        go('11', 'Player_Client', '1', ['21']), transform('21', '11', '0', '0', ['22']),
        go('100040', 'Third', '0', ['22', '20500000']),
        transform('22', '100040', '21', '0', ['23', '25', '24']),
        go(model1, 'Model_1', '1', ['24', '13700000']),
        transform('24', model1, '22', '2', []), renderer('13700000', model1, '0', guid1),
        go('15', 'Skeleton', '0', ['25']), transform('25', '15', '22', '1', []),
        go(model0, 'Model_0', '1', ['23', '13700004']),
        transform('23', model0, '22', '0', []), renderer('13700004', model0, '1', guid0),
        group(), ''].join('\n');
}

function verify(source) {
    return checker.verifyGraph(Buffer.from(source, 'utf8'));
}

function replaced(text, before, after) {
    const offset = text.indexOf(before);
    assert(offset >= 0 && text.indexOf(before, offset + 1) < 0, 'non-unique test mutation: ' + before);
    return text.slice(0, offset) + after + text.slice(offset + before.length);
}

test('ordered references, external identities, activity and raw JSON tokens', () => {
    const graph = JSON.parse(JSON.stringify(verify(fixture())));
    assert.strictEqual(graph.hierarchy.player.active, '1');
    assert.strictEqual(graph.hierarchy.third.active, '0');
    assert.deepEqual(graph.hierarchy.third.children, ['23', '25', '24']);
    assert.strictEqual(graph.group.owner, graph.hierarchy.third.gameObject.fileID);
    assert.strictEqual(graph.group.enabled, '1');
    assert.strictEqual(graph.group.size, '4.500');
    assert.deepEqual(graph.group.localReferencePoint, {x: '0.125', y: '-2', z: '3'});
    assert.strictEqual(graph.levels.length, 2);
    const expected = [
        ['0.29770532', '13700004', '1', guid0],
        ['0', '13700000', '0', guid1]
    ];
    expected.forEach((value, i) => {
        const level = graph.levels[i];
        assert.strictEqual(level.screenRelativeHeight, value[0]);
        assert.strictEqual(level.renderer.fileID, value[1]);
        assert.strictEqual(level.renderer.enabled, value[2]);
        assert.strictEqual(level.model.active, '1');
        assert.strictEqual(level.renderer.owner, level.model.gameObject.fileID);
        assert.strictEqual(level.model.gameObject.fileID, [model0, model1][i]);
        assert.strictEqual(level.model.rootOrder, ['0', '2'][i]);
        assert.strictEqual(level.model.transform.fileID, graph.hierarchy.third.children[level.model.rootOrder]);
        assert.strictEqual(level.mesh.guid, value[3]);
        assert.strictEqual(level.mesh.fileID, '4300004');
        assert.strictEqual(level.mesh.type, '3');
        assert.strictEqual(level.fadeTransitionWidth, 'NaN');
    });
});

function rejects(name, before, after) {
    test(name, () => {
        const mutated = replaced(fixture(), before, after);
        assert.throws(() => verify(mutated));
    });
}

rejects('unknown renderer ID', '    - renderer: ' + ref('13700004'), '    - renderer: ' + ref('99'));
rejects('duplicate ID across classes', '--- !u!4 &23', '--- !u!4 &' + model1);
rejects('missing required group field', '  serializedVersion: 2\n', '');
rejects('duplicate mandatory field', '  m_Size: 4.500', '  m_Size: 4.500\n  m_Size: 4.500');
rejects('wrong renderer class and document type', '!u!137 &13700004\nSkinnedMeshRenderer:',
    '!u!23 &13700004\nMeshRenderer:');
rejects('reordered complete LOD rows',
    row('0.29770532', '13700004').concat(row('0', '13700000')).join('\n'),
    row('0', '13700000').concat(row('0.29770532', '13700004')).join('\n'));
rejects('same renderer reused across both LOD rows', '    - renderer: ' + ref('13700000'),
    '    - renderer: ' + ref('13700004'));
rejects('second LOD has no renderer', '\n    - renderer: ' + ref('13700000'), '');
rejects('extra renderer on same row', '    - renderer: ' + ref('13700004'),
    '    - renderer: ' + ref('13700004') + '\n    - renderer: ' + ref('13700000'));
rejects('LOD group belongs to another GO', group(), group().replace(ref('100040'), ref('15')));
rejects('second class205 owned by Third', group(),
    group() + '\n' + group().replace('&20500000', '&20500001'));
rejects('GO omits component back-link', '  - component: ' + ref('13700004') + '\n', '');
rejects('second GO also claims renderer', '  m_Name: Skeleton',
    '  - component: ' + ref('13700000') + '\n  m_Name: Skeleton');
rejects('renderer claims sibling owner', renderer('13700004', model0, '1', guid0),
    renderer('13700004', model1, '1', guid0));
rejects('parent points at unrelated existing Transform', transform('24', model1, '22', '2', []),
    transform('24', model1, '25', '2', []));
rejects('wrong child slot despite matching parent', transform('24', model1, '22', '2', []),
    transform('24', model1, '22', '1', []));
test('model and skeleton exchange slots with consistent reverse edges', () => {
    let source = replaced(fixture(), transform('22', '100040', '21', '0', ['23', '25', '24']),
        transform('22', '100040', '21', '0', ['25', '23', '24']));
    source = replaced(source, transform('23', model0, '22', '0', []),
        transform('23', model0, '22', '1', []));
    source = replaced(source, transform('25', '15', '22', '1', []),
        transform('25', '15', '22', '0', []));
    assert.throws(() => verify(source));
});
rejects('same fileID cannot alias two mesh GUIDs', guid1, guid0);
rejects('foreign Mesh type', guid1 + ', type: 3', guid1 + ', type: 2');

const tree = '100644 blob ' + oid + '\t' + prefab + '\0';

function pinnedRefusal(name, responses, expectedOperations, errorPattern) {
    test(name, () => {
        const operations = [];
        function runGit(directory, args, maxBuffer) {
            assert.strictEqual(directory, sdk);
            assert(maxBuffer > 0 && maxBuffer <= 64 * 1024, 'bounded Git output');
            if (args[0] === 'ls-tree') {
                assert.deepEqual(args, ['ls-tree', '-z', 'c8f74c43e229e0510f246b17c0650c050ae0d203', '--', prefab]);
            } else {
                assert.deepEqual(args, ['cat-file', args[1], oid]);
            }
            operations.push(args[0] === 'ls-tree' ? 'tree' : args[1]);
            const response = responses[operations.length - 1];
            assert(response !== undefined, 'unexpected read');
            return Buffer.isBuffer(response) ? response : Buffer.from(response, 'utf8');
        }
        assert.throws(() => checker.readPinned(sdk, runGit), errorPattern);
        assert.deepEqual(operations, expectedOperations);
    });
}

pinnedRefusal('wrong ls-tree OID stops before size/body',
    [tree.replace(oid, 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb')], ['tree'], /ls-tree/);
pinnedRefusal('second ls-tree entry is ambiguous', [tree + tree], ['tree'], /ls-tree/);
pinnedRefusal('oversized object stops before body', [tree, '65537\n'], ['tree', '-s'], /size/);
pinnedRefusal('wrong exact size stops before body', [tree, '49106\n'], ['tree', '-s'], /size/);
pinnedRefusal('truncated body with pinned advertised size', [tree, '49107\n', Buffer.alloc(17)],
    ['tree', '-s', 'blob'], /length/);
pinnedRefusal('same length and wrong SHA-256', [tree, '49107\n', Buffer.alloc(49107)],
    ['tree', '-s', 'blob'], /SHA-256/);

test('graph input cap also applies without provenance wrapper', () => {
    assert.throws(() => checker.verifyGraph(Buffer.alloc(65537)), /64\s*KiB|65536|size|budget|cap/i);
});

console.log('CONTENT-017 synthetic checks passed: ' + passed);
