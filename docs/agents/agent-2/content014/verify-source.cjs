#!/usr/bin/env node
'use strict';
// Read-only evidence-consistency check. JSON is metadata, never a runtime proof.
// Run with UNTURNED_AGENT_ID=2; stdout may be redirected by the caller to own D:.
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const { execFileSync } = require('node:child_process');
const assert = require('node:assert/strict');

const PIN = 'c8f74c43e229e0510f246b17c0650c050ae0d203';
const BASE = 'cf3ce660121107ba3b3d8a778cb99e99d98b4cdc9e920f9ddbcf5c3b6a92b04a';
const CHECKOUT = 'D:\\UnturnedRust\\worktrees\\agent-2-content\\unturned-rust';
const CACHE = 'D:\\UnturnedRust\\agents\\agent-2\\cache';
const OUTPUTS = 'D:\\UnturnedRust\\agents\\agent-2\\outputs';
const SDK = 'D:\\UnturnedRust\\session\\work\\u3-sdk';
const LIMIT = Object.freeze({ maximum_files: 8, maximum_file_bytes: 1048576,
  maximum_source_bytes: 4194304, hash_chunk_bytes: 65536,
  maximum_tracked_output_bytes: 1048576, maximum_json_bytes: 524288,
  maximum_strings_bytes: 131072 });
const SOURCES = Object.freeze([
  ['HumanClothes.cs', 'content-008-sdk', 'Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs'],
  ['PlayerClothing.cs', 'content-008-sdk', 'Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs'],
  ['Player.cs', 'content-008-sdk', 'Assets/Runtime/Assembly-CSharp/Unturned/Player/Player.cs'],
  ['Player_Client.prefab', 'content-008-sdk', 'Assets/Resources/Characters/Player_Client.prefab'],
  ['ItemClothingAsset.cs', 'content-008-sdk', 'Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemClothingAsset.cs'],
  ['ItemShirtAsset.cs', 'content-008-sdk', 'Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemShirtAsset.cs'],
  ['ItemPantsAsset.cs', 'content-008-sdk', 'Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemPantsAsset.cs'],
  ['ItemVestAsset.cs', 'content014-sdk', 'Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemVestAsset.cs'],
]);
const DIRTY = Object.freeze(['hair', 'beard', 'skinColor', 'face', 'shirt', 'pants',
  'hat', 'backpack', 'vest', 'mask', 'glasses']);
const PROPERTIES = Object.freeze(['_SkinColor', '_FlipShirt', '_FaceAlbedoTexture',
  '_FaceEmissionTexture', '_ShirtAlbedoTexture', '_ShirtEmissionTexture',
  '_ShirtMetallicTexture', '_PantsAlbedoTexture', '_PantsEmissionTexture', '_PantsMetallicTexture']);
const PROPERTY_IDS = Object.freeze(['skinColor', 'flipShirt', 'faceAlbedoTexture',
  'faceEmissionTexture', 'shirtAlbedoTexture', 'shirtEmissionTexture',
  'shirtMetallicTexture', 'pantsAlbedoTexture', 'pantsEmissionTexture', 'pantsMetallicTexture']);
const WRITES = Object.freeze([
  [988, 0, 'SetColor', '_skinColor'], [995, 2, 'SetTexture', 'faceAlbedo'],
  [996, 3, 'SetTexture', 'faceEmission'], [1026, 4, 'SetTexture', 'null'],
  [1027, 5, 'SetTexture', 'null'], [1028, 6, 'SetTexture', 'null'],
  [1060, 7, 'SetTexture', 'null'], [1061, 8, 'SetTexture', 'null'],
  [1062, 9, 'SetTexture', 'null'],
]);
const ANCHORS = Object.freeze(['visual-setter', 'hand-setter', 'actual-setters',
  'face-setter', 'skin-setter', 'dirty', 'apply-entry', 'selection', 'skin-face-writes',
  'shirt-bare', 'restore', 'pants-bare', 'auxiliary-entry', 'auxiliary',
  'mesh-material-helpers', 'awake', 'property-declarations']);

function check(ok, message) { if (!ok) throw new Error(message); }
function integer(n, label) { check(Number.isSafeInteger(n) && n >= 0, `Invalid ${label}`); return n; }
function samePath(a, b) { return path.win32.normalize(a).toLowerCase() === path.win32.normalize(b).toLowerCase(); }
function plain(p) {
  const resolved = fs.realpathSync.native(p);
  check(samePath(resolved, p), `Reparse/alias path refused: ${p}`);
  for (let cursor = path.resolve(p);;) {
    check(!fs.lstatSync(cursor).isSymbolicLink(), `Symlink refused: ${cursor}`);
    const parent = path.dirname(cursor); if (parent === cursor) break; cursor = parent;
  }
  return resolved;
}
function digest(bytes) { return crypto.createHash('sha256').update(bytes).digest('hex'); }
function framedDigest(domain, bytes) {
  const length = Buffer.alloc(8); length.writeBigUInt64LE(BigInt(bytes.length));
  return crypto.createHash('sha256').update(domain).update(length).update(bytes).digest('hex');
}
function jsonFile(p) {
  plain(p); const stat = fs.statSync(p);
  check(stat.isFile() && stat.size <= LIMIT.maximum_json_bytes, `JSON byte cap: ${p}`);
  const bytes = fs.readFileSync(p); check(bytes.length === stat.size, `JSON changed: ${p}`);
  return { bytes, value: JSON.parse(bytes.toString('utf8')) };
}
function inventoryShape(i) {
  check(i.schema === 1 && i.task === 'CONTENT-014' && i.sdk_pin === PIN, 'Wrong inventory schema/task/pin');
  assert.deepEqual(i.limits, LIMIT, 'Inventory may not widen or omit explicit limits');
  check(Array.isArray(i.files) && i.files.length === 8, 'Expected exactly eight source files');
  i.files.forEach((f, n) => {
    const [name, group, sdkPath] = SOURCES[n];
    check(f.cache_file === name && f.cache_group === group && f.path === sdkPath, `Unapproved source path/order: ${n}`);
    check(/^[0-9a-f]{64}$/.test(f.sha256) && /^[0-9a-f]{40}$/.test(f.git_blob), `Invalid source digest: ${name}`);
    integer(f.bytes, 'source bytes');
  });
  check(i.initial_seven_bytes === 238361 && i.total_source_bytes === 239779, 'Unexpected source totals');
  check(i.files.slice(0, 7).reduce((n, f) => n + f.bytes, 0) === i.initial_seven_bytes, 'Initial-seven sum');
  check(i.files.reduce((n, f) => n + f.bytes, 0) === i.total_source_bytes, 'Eight-file sum');
}
// All stat/aggregate checks run before any source reader callback or allocation.
function admittedSources(files, statFile, readFile) {
  check(files.length <= LIMIT.maximum_files, 'Source file-count cap');
  let total = 0;
  const stats = files.map(f => {
    const s = statFile(f); integer(s.size, 'stat source size');
    check(s.isFile() && s.size <= LIMIT.maximum_file_bytes, `Source single-file cap: ${f.cache_file}`);
    total += s.size; check(Number.isSafeInteger(total) && total <= LIMIT.maximum_source_bytes, 'Source aggregate cap');
    check(s.size === f.bytes, `Source size mismatch: ${f.cache_file}`); return s;
  });
  for (let n = 0; n < files.length; n++) readFile(files[n], stats[n]);
  return total;
}
function afterHashes(f, actual, next) {
  check(actual.sha256 === f.sha256, `Source SHA256 mismatch: ${f.cache_file}`);
  check(actual.git_blob === f.git_blob, `Source Git blob mismatch: ${f.cache_file}`);
  return next();
}
function hashedSource(f, stat, next) {
  const p = path.join(CACHE, f.cache_group, f.cache_file);
  const fd = fs.openSync(p, 'r');
  try {
    const before = fs.fstatSync(fd);
    check(before.isFile() && before.size === stat.size && before.mtimeMs === stat.mtimeMs, 'Source changed before hash');
    const bytes = Buffer.alloc(stat.size), chunk = Buffer.alloc(LIMIT.hash_chunk_bytes);
    const sha = crypto.createHash('sha256'), blob = crypto.createHash('sha1');
    blob.update(`blob ${stat.size}\0`, 'ascii');
    let offset = 0, count;
    while ((count = fs.readSync(fd, chunk, 0, chunk.length, null)) !== 0) {
      check(offset + count <= stat.size, 'Source grew during read');
      const part = chunk.subarray(0, count); sha.update(part); blob.update(part);
      bytes.set(part, offset); offset += count;
    }
    const after = fs.fstatSync(fd);
    check(offset === stat.size && after.size === stat.size && after.mtimeMs === before.mtimeMs, 'Source changed/truncated during read');
    const actual = { sha256: sha.digest('hex'), git_blob: blob.digest('hex') };
    return afterHashes(f, actual, () => next(bytes, actual));
  } finally { fs.closeSync(fd); }
}
function pinnedTree(files) {
  plain(SDK);
  const raw = execFileSync('git', ['-C', SDK, 'ls-tree', '--full-tree', '-z', PIN, '--', ...files.map(f => f.path)],
    { encoding: 'utf8', maxBuffer: 65536, env: { ...process.env, GIT_NO_LAZY_FETCH: '1', GIT_OPTIONAL_LOCKS: '0', GIT_TERMINAL_PROMPT: '0' } });
  const entries = raw.split('\0').filter(Boolean).map(s => {
    const match = /^(100644) blob ([0-9a-f]{40})\t(.+)$/.exec(s);
    check(match, 'Unexpected pinned ls-tree entry'); return [match[3], match[2]];
  });
  check(entries.length === files.length, 'Pinned tree missing/duplicate source entry');
  const byPath = new Map(entries); check(byPath.size === files.length, 'Pinned tree duplicate source path');
  for (const f of files) check(byPath.get(f.path) === f.git_blob, `Pinned tree/blob mismatch: ${f.path}`);
}
function witnessShape(w) {
  check(w.schema === 'CONTENT014_SOURCE_WITNESS_V1' && w.task === 'CONTENT-014', 'Wrong witness schema/task');
  check(w.sdk_pin === PIN && w.assigned_base === BASE && w.inventory === 'inventory.json', 'Wrong witness pin/base/inventory');
  check(w.evidence_kind === 'SourceConditional; not executed Unity or effective runtime appearance', 'Witness must remain source-conditional');
  check(w.profile.provenance === 'AuthoredControl' && w.profile.selection === 'Player_Client/Third/Model_0,Model_1', 'Wrong controlled provenance/selection');
  assert.deepEqual(w.profile.context, { dedicated: false, isMine: false, isRagdoll: false, isServer: false,
    isPvP: true, isVisual: false, canWearPro: false }, 'Changed required context');
  check(w.profile.hand === false && w.profile.face === 0, 'Changed hand/face control');
  assert.deepEqual(w.profile.skin, [0.2, 0.3, 0.4, 1], 'Changed authored skin control');
  assert.deepEqual(w.property_keys, PROPERTIES, 'Missing/reordered property declaration metadata');
  assert.deepEqual(w.dirty_groups, DIRTY, 'Missing/reordered dirty groups');
  check(w.source_initialization.isVisual === true && w.source_initialization.face === 255
    && w.source_initialization.usingHumanMeshes === true && w.source_initialization.usingHumanMaterials === true, 'Changed initialization facts');
  check(w.source_initialization.shader_request.key === 'Standard/Clothes'
    && w.source_initialization.shader_request.line === 1653
    && w.source_initialization.shader_request.guard === 'static clothingShader == null', 'Wrong shader request/cache guard');
  check(w.source_initialization.awake_material.line === 1665
    && w.source_initialization.awake_material.binding_line === 1681, 'Wrong material initialization lines');
  check(w.selection.ignoreCosmeticPriority === false && w.selection.vest_fallback === 'NotEntered; vestReal null', 'Wrong bare selection');
  check(w.full_apply_tail.status === 'NonBodyAuxiliaryPending', 'Do not upgrade nonbody completion');
  check(w.full_apply_tail.reset.line === 1515 && w.full_apply_tail.reset.operation === 'markAllDirty(false)', 'Wrong reset metadata');
  assert.deepEqual(w.full_apply_tail.reset.groups, DIRTY, 'Reset must include all eleven dirty groups');
  check(w.full_apply_tail.reset.condition === 'Normal return reaches tail; not guaranteed after exception or dedicated early return', 'Reset requires normal completion qualification');
  assert.deepEqual(w.body_write_condition, { core_master_bundle: 'Usable',
    face_lookup_returns: 'BothNormalReturn; null result allowed',
    exception_prefix: 'SkinWrittenBeforeFaceLookups; face/shirt/pants may not be reached' }, 'Nine body writes require normal lookup completion, not just Awake');
  check(Array.isArray(w.anchors) && w.anchors.length >= ANCHORS.length && w.anchors.length <= 128, 'Anchor count');
  const ids = new Set(w.anchors.map(a => a.id)); check(ids.size === w.anchors.length, 'Duplicate anchor ID');
  for (const id of ANCHORS) check(ids.has(id), `Missing anchor: ${id}`);
  for (const a of w.anchors) {
    check(SOURCES.some(s => s[0] === a.file), `Anchor outside source slice: ${a.file}`);
    integer(a.start, 'anchor start'); integer(a.end, 'anchor end');
    check(a.start > 0 && a.end >= a.start && Array.isArray(a.tokens) && a.tokens.length > 0, `Invalid anchor: ${a.id}`);
    check(a.tokens.every(t => typeof t === 'string' && t.length > 0), `Invalid anchor tokens: ${a.id}`);
  }
  for (const s of w.setter_order) check(ids.has(s.anchor), `Missing setter anchor: ${s.anchor}`);
}
function anchorsFor(w, f, lines) {
  let count = 0;
  for (const a of w.anchors.filter(a => a.file === f.cache_file)) {
    check(a.end <= lines.length, `Anchor extent: ${a.id}`);
    const source = lines.slice(a.start - 1, a.end).join('\n');
    for (const token of a.tokens) check(source.includes(token), `Anchor token absent: ${a.id}: ${token}`);
    count++;
  }
  return count;
}
function humanRecipe(w, lines) {
  witnessShape(w);
  const line = n => { check(n > 0 && n <= lines.length, `Source line ${n}`); return lines[n - 1].trim(); };
  for (let n = 0; n < PROPERTIES.length; n++) {
    check(line(1731 + n) === `internal static readonly int ${PROPERTY_IDS[n]}PropertyID = Shader.PropertyToID("${PROPERTIES[n]}");`, `Property source line: ${PROPERTIES[n]}`);
  }
  check(Array.isArray(w.body_writes) && w.body_writes.length === 9, 'Expected nine body writes');
  w.body_writes.forEach((v, n) => {
    const [sourceLine, property, operation, value] = WRITES[n];
    check(v.order === n + 1 && v.line === sourceLine && v.property === PROPERTIES[property]
      && v.operation === operation, `Body write order/shape mismatch: ${n + 1}`);
    check(line(sourceLine) === `materialClothing.${operation}(${PROPERTY_IDS[property]}PropertyID, ${value});`, `Body write source mismatch: ${n + 1}`);
    if (n === 0) {
      check(v.value.status === 'AuthoredControl' && v.value.csharp_type === 'UnityEngine.Color/f32', 'Skin provenance/type');
      assert.deepEqual(v.value.components, w.profile.skin, 'Skin components mismatch');
      const bits = w.profile.skin.map(x => { const b = Buffer.alloc(4); b.writeFloatLE(x); return b.readUInt32LE().toString(16).padStart(8, '0'); });
      assert.deepEqual(v.value.bits, bits, 'Skin f32 bit framing');
    } else if (n < 3) {
      check(v.value.status === 'RequestedLookupResultPending', 'Face resource must remain a requested result');
      check(v.value.key === `Items/Faces/0/${n === 1 ? 'Texture' : 'Emission'}.png`, 'Wrong face lookup key');
    } else assert.deepEqual(v.value, { status: 'AssignNull' }, 'Null assignment must not become a shader/default texel');
  });
  check(w.body_writes.filter(v => v.value.status === 'AssignNull').length === 6, 'Six explicit null writes');
  check(line(993) === 'Texture2D faceAlbedo = Assets.coreMasterBundle.LoadAsset<Texture2D>("Items/Faces/" + face + "/Texture.png");', 'First face lookup source');
  check(line(994) === 'Texture2D faceEmission = Assets.coreMasterBundle.LoadAsset<Texture2D>("Items/Faces/" + face + "/Emission.png");', 'Second face lookup source');
  check(w.flip_shirt.status === 'NotWritten' && w.flip_shirt.visible_shirt_line === 1009, 'Bare flip must be NotWritten');
  assert.deepEqual(w.flip_shirt.bare_range, [1024, 1029], 'Wrong bare-shirt range');
  check(!lines.slice(1023, 1029).join('\n').includes('flipShirtPropertyID'), 'Unexpected bare flip write');
  check(line(1009) === 'materialClothing.SetFloat(flipShirtPropertyID, _isLeftHanded && shirtReal.ignoreHand ? 1.0f : 0.0f);', 'Visible-shirt flip dependency');
  check(line(774) === 'private void markAllDirty(bool isDirty)', 'Dirty setter parameter/source');
  DIRTY.forEach((group, n) => check(line(776 + n) === `${group}Dirty = isDirty;`, `Dirty assignment ${group}`));
  check(line(1683) === 'markAllDirty(true);' && line(1515) === 'markAllDirty(false);', 'Awake/reset dirty operations');
}
function negativeCases(w, lines, f, actual, files) {
  const passed = [];
  function refuses(name, run) { assert.throws(run, undefined, name); passed.push(name); }
  let callback = 0;
  refuses('wrong_source_hash_before_anchor_callback', () => afterHashes({ ...f, sha256: '0'.repeat(64) }, actual, () => callback++));
  check(callback === 0, 'Wrong-hash callback ran');
  const mutate = change => { const v = structuredClone(w); change(v); return v; };
  refuses('wrong_anchor', () => anchorsFor(mutate(v => { v.anchors[0].start = 1; v.anchors[0].end = 2; }), f, lines));
  refuses('missing_property', () => humanRecipe(mutate(v => v.property_keys.pop()), lines));
  refuses('reordered_write', () => humanRecipe(mutate(v => { [v.body_writes[0], v.body_writes[1]] = [v.body_writes[1], v.body_writes[0]]; }), lines));
  refuses('assign_null_as_default_texel', () => humanRecipe(mutate(v => { v.body_writes[3].value.status = 'DefaultWhiteTexel'; }), lines));
  refuses('fabricated_flip_write', () => humanRecipe(mutate(v => { v.flip_shirt.status = 'WrittenZero'; }), lines));
  refuses('missing_lookup_completion_condition', () => humanRecipe(mutate(v => { delete v.body_write_condition; }), lines));
  refuses('unconditional_dirty_reset', () => humanRecipe(mutate(v => { v.full_apply_tail.reset.condition = 'Always'; }), lines));
  let readers = 0;
  refuses('oversized_input_before_any_reader', () => admittedSources(files, entry => ({ size: entry === files[files.length - 1]
    ? LIMIT.maximum_file_bytes + 1 : entry.bytes, isFile: () => true }), () => readers++));
  check(readers === 0, 'Oversize source was read before all-input admission');
  return passed;
}
function markdownTargets(text) {
  const targets = [], definitions = new Map(); let references = 0;
  const normalize = s => s.trim().replace(/\s+/g, ' ').toLowerCase();
  const body = text.replace(/^\s*```[^\n]*\n[\s\S]*?^\s*```\s*$/gm, '');
  const definition = /^ {0,3}\[([^\]\r\n]+)\]:\s*(<[^>\r\n]+>|[^\s\r\n]+)(?:\s+"[^"]*")?\s*$/gm;
  for (const m of body.matchAll(definition)) {
    const key = normalize(m[1]); check(!definitions.has(key), `Duplicate Markdown reference: ${key}`);
    definitions.set(key, m[2]); targets.push(m[2]);
  }
  for (const m of body.matchAll(/\[[^\]\r\n]*\]\((<[^>\r\n]+>|[^)\s\r\n]+)(?:\s+"[^"]*")?\)/g)) targets.push(m[1]);
  for (const m of body.matchAll(/\[([^\]\r\n]+)\]\[([^\]\r\n]*)\]/g)) {
    const key = normalize(m[2] || m[1]); check(definitions.has(key), `Undefined Markdown reference: ${key}`); references++;
  }
  return { targets: targets.map(s => s.replace(/^<|>$/g, '')), references, definitions: definitions.size };
}
function headingIds(text) {
  const counts = new Map(), ids = new Set();
  for (const m of text.matchAll(/^ {0,3}#{1,6}\s+(.+?)\s*#*\s*$/gm)) {
    const base = m[1].replace(/\[([^\]]+)\]\([^)]*\)/g, '$1').replace(/[`*_~]/g, '')
      .trim().toLowerCase().replace(/[^\p{L}\p{N}\p{M}\s_-]/gu, '').replace(/\s/g, '-');
    const count = counts.get(base) || 0; counts.set(base, count + 1); ids.add(base + (count ? `-${count}` : ''));
  }
  for (const m of text.matchAll(/<a\s+(?:id|name)=["']([^"']+)["']/g)) ids.add(m[1]);
  return ids;
}
function documents() {
  const files = [path.join(__dirname, '..', 'CONTENT-014.md'), path.join(__dirname, '..', 'STATUS.md')];
  function visit(dir) {
    for (const e of fs.readdirSync(dir, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name, 'en'))) {
      const p = path.join(dir, e.name); check(!e.isSymbolicLink(), 'Output symlink refused');
      if (e.isDirectory()) visit(p); else { check(e.isFile(), `Non-file output: ${p}`); files.push(p); }
    }
  }
  visit(__dirname); let total = 0, strings = 0, relative = 0, references = 0, definitions = 0, fragments = 0;
  const links = [];
  for (const p of files) {
    plain(p); const stat = fs.statSync(p); check(stat.isFile(), `Output missing: ${p}`);
    total += stat.size; check(total <= LIMIT.maximum_tracked_output_bytes, 'Tracked output aggregate cap');
    if (p.endsWith('.json')) check(stat.size <= LIMIT.maximum_json_bytes, `Output JSON cap: ${p}`);
  }
  check(total <= LIMIT.maximum_strings_bytes, `Conservative entire document/helper byte cap: ${total}`);
  // Whole UTF8 document/helper bytes conservatively bound every contained string,
  // including full STATUS history, JSON keys, links, source code and punctuation.
  for (const p of files) {
    const bytes = fs.readFileSync(p); strings += bytes.length;
    check(strings <= LIMIT.maximum_strings_bytes, `Conservative document-string cap: ${strings}`);
    if (!p.endsWith('.md')) continue;
    const text = bytes.toString('utf8');
    const parsed = markdownTargets(text); references += parsed.references; definitions += parsed.definitions;
    for (const target of parsed.targets) {
      if (target.startsWith('https://')) {
        const u = new URL(target);
        if (u.hostname.toLowerCase() === 'github.com' && /^\/smartlydressedgames\/u3-sdk\/blob\//i.test(u.pathname)) {
          const suffix = u.pathname.replace(/^\/smartlydressedgames\/u3-sdk\/blob\//i, '');
          const split = suffix.indexOf('/'); check(suffix.slice(0, split) === PIN, 'Unpinned SDK GitHub link');
          links.push({ source: decodeURIComponent(suffix.slice(split + 1)), anchor: u.hash, document: path.basename(p) });
        }
      } else {
        check(!/^[a-z][a-z0-9+.-]*:/i.test(target), `Unexpected document URI: ${target}`);
        const [file, fragment] = target.split('#');
        const local = file ? path.resolve(path.dirname(p), decodeURIComponent(file)) : p;
        check(fs.existsSync(local), `Broken relative Markdown target: ${p}: ${target}`); relative++;
        if (fragment) {
          check(local.endsWith('.md') && fs.statSync(local).size <= LIMIT.maximum_file_bytes, 'Unsupported/large fragment target');
          check(headingIds(fs.readFileSync(local, 'utf8')).has(decodeURIComponent(fragment)), `Missing Markdown heading: ${target}`); fragments++;
        }
      }
    }
  }
  return { files: files.length, bytes: total, conservative_string_bytes: strings,
    relative_links: relative, references, definitions, fragments, links };
}
function main() {
  check(process.argv.length === 2, 'No arbitrary input/output paths or write options accepted');
  check(process.env.UNTURNED_AGENT_ID === '2', 'Require UNTURNED_AGENT_ID=2');
  check(samePath(path.resolve(__dirname, '../../../..'), CHECKOUT), 'Wrong assigned Agent2 checkout');
  plain(CHECKOUT); plain(CACHE); plain(OUTPUTS);
  for (const [key, expected] of [['UNTURNED_AGENT_CACHE', CACHE], ['UNTURNED_AGENT_OUTPUTS', OUTPUTS]]) {
    if (process.env[key]) check(samePath(process.env[key], expected), `Wrong own Agent2 ${key}`);
  }
  const inventory = jsonFile(path.join(__dirname, 'inventory.json'));
  const witness = jsonFile(path.join(__dirname, 'witness.json'));
  inventoryShape(inventory.value); witnessShape(witness.value);
  const docs = documents(); let treeChecked = false, anchorCount = 0, negatives;
  const lineCounts = new Map(), hashes = [];
  const total = admittedSources(inventory.value.files, f => {
    const p = path.join(CACHE, f.cache_group, f.cache_file); plain(p); return fs.statSync(p);
  }, (f, stat) => {
    if (!treeChecked) { pinnedTree(inventory.value.files); treeChecked = true; }
    hashedSource(f, stat, (bytes, actual) => {
      const lines = bytes.toString('utf8').split(/\r?\n/);
      if (lines[lines.length - 1] === '') lines.pop();
      lineCounts.set(f.path, lines.length);
      anchorCount += anchorsFor(witness.value, f, lines);
      if (f.cache_file === 'HumanClothes.cs') {
        humanRecipe(witness.value, lines);
        negatives = negativeCases(witness.value, lines, f, actual, inventory.value.files);
      }
      hashes.push({ path: f.path, bytes: bytes.length, ...actual, lines: lines.length });
    });
  });
  check(anchorCount === witness.value.anchors.length && negatives.length === 9, 'Incomplete anchor/selftest coverage');
  let checkedLinks = 0; const outsideSlice = [];
  for (const link of docs.links) {
    const count = lineCounts.get(link.source);
    if (count === undefined) { outsideSlice.push(link); continue; }
    const match = /^#L([0-9]+)(?:-L([0-9]+))?$/.exec(link.anchor);
    check(match, `Unsupported/missing SDK line anchor: ${link.document}`);
    const start = Number(match[1]), end = Number(match[2] || match[1]);
    check(start >= 1 && end >= start && end <= count, `SDK link extent: ${link.document}:${link.source}:${link.anchor}, file lines=${count}`); checkedLinks++;
  }
  const receipt = { schema: 'CONTENT014_EVIDENCE_VERIFICATION_V1', task: 'CONTENT-014',
    scope: 'Source evidence consistency only; not runtime proof', sdk_pin: PIN, assigned_base: BASE,
    inventory_fingerprint: framedDigest('CONTENT014_INVENTORY_BYTES_V1\0', inventory.bytes),
    recipe_fingerprint: framedDigest('CONTENT014_RECIPE_BYTES_V1\0', witness.bytes),
    inventory_sha256: digest(inventory.bytes), witness_sha256: digest(witness.bytes),
    source_files: hashes.length, source_bytes: total, hash_chunk_bytes: LIMIT.hash_chunk_bytes,
    hashes, anchors: anchorCount, declared_properties: 10, ordered_body_writes: 9,
    assign_null_writes: 6, requested_face_keys: 2, flip: 'NotWritten', dirty_groups: 11,
    reset: 'markAllDirty(false) only if normal completion reaches line1515',
    output_files: docs.files, output_bytes: docs.bytes, conservative_document_strings_bytes: docs.conservative_string_bytes,
    relative_markdown_links: docs.relative_links, checked_pinned_sdk_links: checkedLinks,
    markdown_reference_definitions: docs.definitions, markdown_reference_uses: docs.references,
    relative_heading_fragments: docs.fragments,
    sdk_links_outside_eight_file_slice_not_verified: outsideSlice.length,
    unverified_sdk_links: outsideSlice,
    negative_cases: negatives, negative_case_count: negatives.length,
    rust_gpu_unity_decode_runs: 0, writes: 0 };
  process.stdout.write(`${JSON.stringify(receipt, null, 2)}\n`);
}
try { main(); } catch (error) {
  process.stderr.write(`CONTENT-014 verification refused: ${error.message}\n`); process.exitCode = 1;
}
