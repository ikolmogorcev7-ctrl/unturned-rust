'use strict';

const crypto = require('crypto');
const execFileSync = require('child_process').execFileSync;
const path = require('path');

// This extractor understands the document headers and selected mappings of the
// pinned Unity prefab. Unsupported syntax in a selected field is an error.
const MAX_PREFAB_BYTES = 64 * 1024;
const CLASS_NAMES = {
  '1': 'GameObject', '4': 'Transform', '65': 'BoxCollider', '82': 'AudioSource',
  '108': 'Light', '111': 'Animation', '114': 'MonoBehaviour',
  '137': 'SkinnedMeshRenderer', '205': 'LODGroup'
};
const LOCAL_REF = /^\{fileID: (0|-?[1-9]\d*)\}$/;
const NUMBER_TOKEN = /^-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?$/;

function requireFact(condition, explanation) {
  if (!condition) throw new Error(explanation);
}

function capture(text, pattern, context) {
  const match = pattern.exec(text);
  requireFact(match, 'Unsupported ' + context);
  return match.slice(1);
}

function documents(bytes) {
  requireFact(Buffer.isBuffer(bytes) && bytes.length <= MAX_PREFAB_BYTES, 'Expected prefab Buffer <= 64 KiB');
  const text = bytes.toString('utf8');
  // ASCII only in the supported source. Reject tabs, NUL and non-ASCII,
  // rather than normalizing an identifier with a lossy encoding.
  requireFact(!/[^\x20-\x7e\n]/.test(text.replace(/\r\n/g, '\n')), 'Invalid prefab text');
  const lines = text.split(/\r?\n/);
  const docs = new Map();
  let i = 0;
  if (lines[0] === '%YAML 1.1' && lines[1] === '%TAG !u! tag:unity3d.com,2011:') i = 2;
  while (i < lines.length) {
    if (lines[i] === '' && i === lines.length - 1) break;
    const start = i + 1;
    const ids = capture(lines[i++], /^--- !u!([1-9]\d*) &(-?[1-9]\d*)$/, 'document header at ' + start);
    const classID = ids[0], fileID = ids[1];
    requireFact(!docs.has(fileID), 'Duplicate document fileID ' + fileID);
    requireFact(CLASS_NAMES[classID] && lines[i++] === CLASS_NAMES[classID] + ':', 'Class/tag mismatch ' + fileID);
    const fields = new Map();
    let current;
    while (i < lines.length && lines[i].slice(0, 3) !== '---') {
      const row = lines[i++];
      if (row === '' && i === lines.length) break;
      const key = /^  ([A-Za-z_][A-Za-z_0-9]*):(?: (.*))?$/.exec(row);
      if (key) {
        requireFact(!fields.has(key[1]), 'Duplicate field ' + fileID + '/' + key[1]);
        current = {token: key[2] || '', line: i, tail: []};
        fields.set(key[1], current);
      } else {
        requireFact(current && /^(?:  - |    \S|     +\S)/.test(row), 'Unexpected indentation at line ' + i);
        current.tail.push(row);
      }
    }
    const last = i === lines.length && lines[i - 1] === '' ? i - 1 : i;
    docs.set(fileID, {fileID: fileID, classID: classID, lines: [start, last], fields: fields});
  }
  return docs;
}

function field(doc, key) {
  const value = doc.fields.get(key);
  requireFact(value, 'Missing ' + doc.fileID + '/' + key);
  return value;
}

function scalar(doc, key, pattern) {
  const f = field(doc, key);
  requireFact(f.tail.length === 0 && pattern.test(f.token), 'Invalid scalar ' + doc.fileID + '/' + key);
  return f.token;
}

function localRef(doc, key) {
  return capture(scalar(doc, key, LOCAL_REF), LOCAL_REF, key)[0];
}

function refs(doc, key, pattern) {
  const f = field(doc, key);
  if (f.token === '[]' && !f.tail.length) return [];
  requireFact(!f.token && f.tail.length, 'Invalid list ' + doc.fileID + '/' + key);
  const ids = f.tail.map(function (row) { return capture(row, pattern, key)[0]; });
  requireFact(new Set(ids).size === ids.length, 'Duplicate reference in ' + doc.fileID + '/' + key);
  return ids;
}

function identity(doc) {
  return {classID: doc.classID, fileID: doc.fileID, lines: doc.lines};
}

function verifyGraph(bytes) {
  const docs = documents(bytes);
  const owners = new Map();
  const components = new Map();
  const transforms = new Map();
  function get(id, expected) {
    const doc = docs.get(id);
    requireFact(doc && (!expected || doc.classID === expected), 'Unresolved or wrong class for fileID ' + id);
    return doc;
  }
  docs.forEach(function (doc) {
    if (doc.classID === '1') {
      const ids = refs(doc, 'm_Component', /^  - component: \{fileID: (-?[1-9]\d*)\}$/);
      components.set(doc.fileID, ids.map(function (id) {
        const part = get(id);
        requireFact(part.classID !== '1' && !owners.has(id), 'Multiple or invalid component owners for ' + id);
        owners.set(id, doc.fileID);
        return part;
      }));
    }
    if (doc.classID === '4') {
      transforms.set(doc.fileID, {
        doc: doc, parent: localRef(doc, 'm_Father'),
        children: refs(doc, 'm_Children', /^  - \{fileID: (-?[1-9]\d*)\}$/),
        order: scalar(doc, 'm_RootOrder', /^(?:0|[1-9]\d*)$/)
      });
    }
  });
  const childrenListed = new Set();
  docs.forEach(function (doc) {
    if (doc.classID !== '1') {
      requireFact(localRef(doc, 'm_GameObject') === owners.get(doc.fileID), 'Wrong or absent owner of ' + doc.fileID);
    }
    if (doc.classID === '4') {
      transforms.get(doc.fileID).children.forEach(function (id, index) {
        const child = transforms.get(id);
        requireFact(child && child.parent === doc.fileID && child.order === String(index) &&
          !childrenListed.has(id), 'Wrong child, parent or order for ' + id);
        childrenListed.add(id);
      });
    }
  });
  transforms.forEach(function (t) {
    requireFact(t.parent === '0' || childrenListed.has(t.doc.fileID), 'Missing parent edge ' + t.doc.fileID);
  });

  function owned(go, cls) {
    const matches = components.get(go.fileID).filter(function (doc) { return doc.classID === cls; });
    requireFact(matches.length === 1, 'Expected one class ' + cls + ' on ' + go.fileID);
    return matches[0];
  }
  function hierarchy(go, expectedName) {
    const name = scalar(go, 'm_Name', /^\S+$/);
    requireFact(name === expectedName, 'Unexpected owner name ' + name);
    const transform = owned(go, '4');
    const t = transforms.get(transform.fileID);
    return {name: name, gameObject: identity(go), active: scalar(go, 'm_IsActive', /^[01]$/),
      transform: identity(transform), father: t.parent, rootOrder: t.order, children: t.children};
  }

  const thirdGO = get('100040', '1');
  const third = hierarchy(thirdGO, 'Third');
  const rootTransform = get(third.father, '4');
  const player = hierarchy(get(owners.get(rootTransform.fileID), '1'), 'Player_Client');
  requireFact(player.father === '0' && player.transform.fileID === third.father, 'Invalid prefab root');
  const groupDoc = owned(thirdGO, '205');
  requireFact(groupDoc.fileID === '20500000', 'Unexpected Third LODGroup');
  const point = capture(scalar(groupDoc, 'm_LocalReferencePoint', /^\{[^}]+\}$/),
    /^\{x: ([^,]+), y: ([^,]+), z: ([^}]+)\}$/, 'reference point');
  requireFact(point.every(function (s) { return NUMBER_TOKEN.test(s); }), 'Invalid reference point');
  const group = Object.assign(identity(groupDoc), {
    owner: thirdGO.fileID, serializedVersion: scalar(groupDoc, 'serializedVersion', /^\d+$/),
    enabled: scalar(groupDoc, 'm_Enabled', /^[01]$/),
    localReferencePoint: {x: point[0], y: point[1], z: point[2]},
    size: scalar(groupDoc, 'm_Size', NUMBER_TOKEN), fadeMode: scalar(groupDoc, 'm_FadeMode', /^\d+$/),
    animateCrossFading: scalar(groupDoc, 'm_AnimateCrossFading', /^[01]$/),
    lastLODIsBillboard: scalar(groupDoc, 'm_LastLODIsBillboard', /^[01]$/)
  });

  const lods = field(groupDoc, 'm_LODs');
  requireFact(!lods.token && lods.tail.length === 8, 'Expected exactly two authored LODs with one renderer each');
  const controls = [
    ['0.29770532', '13700004', 'Model_0', '246679131013f5246a6f32551d4f4b94'],
    ['0', '13700000', 'Model_1', 'c6470f913a4209046bf90adeda681408']
  ];
  const levels = controls.map(function (check, level) {
    const i = level * 4;
    const height = capture(lods.tail[i], /^  - screenRelativeHeight: (\S+)$/, 'LOD height')[0];
    const fade = capture(lods.tail[i + 1], /^    fadeTransitionWidth: (\S+)$/, 'fade width')[0];
    requireFact(lods.tail[i + 2] === '    renderers:', 'Missing renderer list');
    const id = capture(lods.tail[i + 3], /^    - renderer: \{fileID: (-?[1-9]\d*)\}$/, 'LOD renderer')[0];
    const r = get(id, '137');
    const go = get(owners.get(id), '1');
    const model = hierarchy(go, check[2]);
    requireFact(owned(go, '137') === r && model.father === third.transform.fileID, 'Wrong renderer or model parent');
    const mesh = capture(scalar(r, 'm_Mesh', /^\{[^}]+\}$/),
      /^\{fileID: (-?[1-9]\d*), guid: ([a-f0-9]{32}), type: (\d+)\}$/, 'external Mesh PPtr');
    requireFact(id === check[1] && height === check[0] && fade === 'NaN' &&
      mesh[0] === '4300004' && mesh[1] === check[3] && mesh[2] === '3', 'Unexpected LOD association ' + level);
    return {level: level, lines: [lods.line + i + 1, lods.line + i + 4],
      screenRelativeHeight: height, fadeTransitionWidth: fade, model: model,
      renderer: Object.assign(identity(r), {owner: go.fileID, enabled: scalar(r, 'm_Enabled', /^[01]$/)}),
      mesh: {fileID: mesh[0], guid: mesh[1], type: mesh[2], line: field(r, 'm_Mesh').line}};
  });
  requireFact(player.children[0] === third.transform.fileID, 'Expected Third in the first Player_Client slot');
  requireFact(third.children.length === 3 && third.children[0] === levels[0].model.transform.fileID &&
    third.children[2] === levels[1].model.transform.fileID, 'Unexpected Third child slots');
  const skeleton = hierarchy(get(owners.get(third.children[1]), '1'), 'Skeleton');
  return {hierarchy: {player: player, third: third, skeleton: skeleton}, group: group, levels: levels};
}

const sourcePin = Object.freeze({
  revision: 'c8f74c43e229e0510f246b17c0650c050ae0d203',
  path: 'Assets/Resources/Characters/Player_Client.prefab',
  blob: '034ac34951b89bd25ade63f05f142fed1bdc528b',
  bytes: 49107,
  sha256: 'b98e4df57e8fceb78bd6abb61c8abbffccf72c60a38d3a96d5dd463b0882f8f3'
});

function verifyPins(bytes) {
  if (!Buffer.isBuffer(bytes) || bytes.length !== sourcePin.bytes) {
    throw new Error('SDK prefab length differs from pinned 49107 bytes');
  }
  const hash = crypto.createHash('sha256').update(bytes).digest('hex');
  if (hash !== sourcePin.sha256) throw new Error('SDK prefab SHA-256 mismatch');
}

function localGit(sdk, args, maxBuffer) {
  return execFileSync('git', ['--no-lazy-fetch', '--no-replace-objects', '-C', sdk].concat(args), {
    env: Object.assign({}, process.env, { GIT_NO_LAZY_FETCH: '1', GIT_OPTIONAL_LOCKS: '0' }),
    maxBuffer: maxBuffer,
    stdio: ['ignore', 'pipe', 'pipe']
  });
}

function readPinned(sdk, runGit) {
  if (!sdk || !path.isAbsolute(sdk)) throw new Error('Supply an absolute path to the local SDK');
  const git = runGit || localGit;
  const entry = git(sdk, ['ls-tree', '-z', sourcePin.revision, '--', sourcePin.path], 1024);
  const expected = '100644 blob ' + sourcePin.blob + '\t' + sourcePin.path + '\0';
  if (!entry.equals(Buffer.from(expected))) throw new Error('Unexpected SDK ls-tree entry');
  const size = git(sdk, ['cat-file', '-s', sourcePin.blob], 64);
  if (!size.equals(Buffer.from(String(sourcePin.bytes) + '\n'))) {
    throw new Error('SDK blob size differs from pinned 49107 bytes before body read');
  }
  const bytes = git(sdk, ['cat-file', 'blob', sourcePin.blob], MAX_PREFAB_BYTES);
  verifyPins(bytes);
  return bytes;
}

module.exports = {verifyGraph, readPinned, verifyPins};

if (require.main === module) {
  try {
    if (process.argv.length !== 3) throw new Error('Usage: node verify-lods.js <absolute SDK directory>');
    const graph = verifyGraph(readPinned(process.argv[2]));
    const witness = {
      task: 'CONTENT-017',
      source: sourcePin,
      method: 'Local Git ls-tree, cat-file size and SHA-256 before authored prefab graph traversal',
      evidence: graph,
      unknown: [
        'Installed bundle object identities', 'LOD threshold equality', 'Camera and quality bias',
        'Culling and selected live LOD', 'Runtime mesh replacement', 'Renderer frame and deformation'
      ]
    };
    process.stdout.write(JSON.stringify(witness, null, 2) + '\n');
  } catch (error) {
    process.stderr.write(error.message + '\n');
    process.exitCode = 1;
  }
}
