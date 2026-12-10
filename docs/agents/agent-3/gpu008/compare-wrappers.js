// GPU-008 authored metadata comparison helper. No original source payload included.
// Usage: node compare-wrappers.js <read-only-sdk-git-dir> <local-2022.3.62f3-source-dir>
// Reads four fixed files/blobs only; no network, writes, Editor, or compilation.
'use strict';
var cp = require('child_process');
var fs = require('fs');
var path = require('path');
var crypto = require('crypto');
var sdk = process.argv[2];
var archive = process.argv[3];
var commit = 'c8f74c43e229e0510f246b17c0650c050ae0d203';
var pairs = [
  {
    builtin: 'Standard.shader', sdk: 'StandardDecalable.shader',
    builtinSha: '8c8979174ab21b57b500f964454a4710806a1885ff4271b7dc43af649ae28d38',
    sdkSha: '2856924e641f8cfa246ea43a4a2e85d9e80bff44bc79cef6298d09aef7b3abf9'
  },
  {
    builtin: 'StandardSpecular.shader', sdk: 'StandardSpecularDecalable.shader',
    builtinSha: 'b69b2acd51e8ec928be51304c1bdfd25ae219b6fd25298e96e25f52da6e4eaaa',
    sdkSha: '221b6a7495d66e6f0a8da852afd0e7551d8189e490316c1ff56c98a63a6ca5c5'
  }
];
function digest(bytes) { return crypto.createHash('sha256').update(bytes).digest('hex'); }
function normalize(text) {
  return text.replace(/\/\/ Begin Unturned Changes[\s\S]*?\/\/ End Unturned Changes/, '')
    .replace(/ \(Decalable\)/g, '')
    .replace(/\[Normal\]\s*/g, '')
    .replace(/shader_feature_(?:local_fragment|fragment|local)/g, 'shader_feature')
    .split(/\r?\n/).map(function (line) {
      return line.replace(/\/\/.*$/, '')
        .replace(/(#pragma shader_feature)\s+(?:_|___)\s+/, '$1 ')
        .trim().replace(/\s+/g, ' ');
    }).filter(function (line) { return line.length > 0; }).join('\n');
}
function count(text, expression) { return (text.match(expression) || []).length; }
try {
  if (!sdk || !archive || process.argv.length !== 4) {
    throw new Error('Expected SDK Git directory and extracted matching Unity source directory');
  }
  pairs.forEach(function (pair) {
    var builtinPath = path.join(archive, 'DefaultResourcesExtra', pair.builtin);
    var stat = fs.statSync(builtinPath);
    if (!stat.isFile() || stat.size > 128 * 1024) {
      throw new Error('Built-in wrapper type/128KiB budget exceeded');
    }
    var builtinBytes = fs.readFileSync(builtinPath);
    // --no-lazy-fetch prevents reading a missing partial-clone blob from silently fetching.
    var sdkBytes = cp.execFileSync('git', ['--no-lazy-fetch', '-C', sdk, 'show',
      commit + ':Assets/Game/Sources/Shaders/Standard/' + pair.sdk], { maxBuffer: 128 * 1024 });
    if (digest(builtinBytes) !== pair.builtinSha || digest(sdkBytes) !== pair.sdkSha) {
      throw new Error('Source hash mismatch for ' + pair.sdk);
    }
    var builtinText = builtinBytes.toString('utf8');
    var sdkText = sdkBytes.toString('utf8');
    if (normalize(builtinText) !== normalize(sdkText)) {
      throw new Error('Unexplained normalized source difference for ' + pair.sdk);
    }
    process.stdout.write(JSON.stringify({
      builtin: pair.builtin, sdk: pair.sdk, source_hashes_verified: true,
      normalized_equal: true, compiled_equivalence: 'NOT_TESTED',
      builtin_normal_attributes: count(builtinText, /\[Normal\]/g),
      sdk_normal_attributes: count(sdkText, /\[Normal\]/g),
      builtin_local_pragmas: count(builtinText, /#pragma shader_feature_local(?:_fragment)? /g),
      builtin_fragment_pragmas: count(builtinText, /#pragma shader_feature_fragment /g),
      sdk_unqualified_feature_pragmas: count(sdkText, /#pragma shader_feature /g)
    }) + '\n');
  });
} catch (error) {
  process.stderr.write(String(error.message || error) + '\n');
  process.exitCode = 1;
}
