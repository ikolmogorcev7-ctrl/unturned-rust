// Bounded local metadata collection; full actual bits stay in Agent3 outputs.
// Run only after verify-receipt.js. No original data is read or copied.
'use strict';
var fs = require('fs'), path = require('path'), crypto = require('crypto'), cp = require('child_process');
var repo = path.resolve(__dirname, '../../../..');
var runtime = 'D:\\UnturnedRust\\agents\\agent-3\\outputs\\';
function insist(v, reason) {if (!v) throw new Error(reason);}
function hash(bytes) {return crypto.createHash('sha256').update(bytes).digest('hex');}
function own(name, limit) {
    var file = path.resolve(runtime, name);
    insist(file.toLowerCase().indexOf(runtime.toLowerCase()) === 0, 'Not own outputs');
    insist(fs.statSync(file).size <= limit, 'Artifact byte limit');
    return file;
}
var metadata = JSON.parse(fs.readFileSync(own('gpu011-nvidia.json', 1024*1024),'utf8'));
var audit = JSON.parse(fs.readFileSync(own('gpu011-nvidia-audit.json', 64*1024),'utf8'));
var head = cp.execFileSync('git',['rev-parse','HEAD'],{cwd:repo}).toString('utf8').trim();
insist(metadata.head === head && audit.audit === 'PASS', 'Wrong source head/audit');
var tracePath = own('gpu011-nvidia-actual.json',16*1024*1024);
var trace = fs.readFileSync(tracePath);
var layerPath = 'D:\\UnturnedRust\\session\\work\\validation\\nightly-16a0af0\\VkLayer_khronos_validation.json';
var layerBytes = fs.readFileSync(layerPath), layer = JSON.parse(layerBytes.toString('utf8'));
metadata.collection = {
    pre_gpu_freeze_commit:'097009459588c07c4ac177e4f05a3858c43fc5be8246d21ca84c6ded02b40c15',
    implementation_head:head,
    actual_trace:{local_path:tracePath,bytes:trace.length,sha256:hash(trace),committed:false},
    independent_audit:audit,
    additional_source_hashes:[
        'crates/client/build.rs','crates/client/src/renderer/brdf_raster_gpu.rs',
        'crates/client/src/renderer/brdf_raster_gpu/vulkan.rs',
        'crates/client/src/renderer/brdf_probe_contract.rs','crates/client/src/renderer/brdf_reference.rs',
        'docs/agents/agent-3/gpu009/fixtures.json','docs/agents/agent-3/gpu009/SOURCE_MANIFEST.md',
        'docs/agents/agent-3/gpu008/UNITY-BUILTIN-SHADERS-LICENSE.txt'
    ].map(function (file) {
        var bytes = Buffer.from(fs.readFileSync(path.join(repo,file),'utf8').replace(/\r\n/g,'\n'),'utf8');
        return {path:file,canonical_utf8_lf_bytes:bytes.length,sha256:hash(bytes)};
    }),
    validation_manifest:{api_version:layer.layer.api_version,implementation_version:layer.layer.implementation_version,sha256:hash(layerBytes)},
    checks:{workspace:'PASS900 ordinary invocations/31ignored',clippy:'PASS workspace/all-targets/locked/-Dwarnings',
        release:'PASS workspace/Naga/SPIRV',ownership_policy_cases:52,imported_ignored_functions:13,frame_gpu_functions:1,
        compute_regression:'PASS952 output words and784 input words equal acceptedNVIDIA baseline'},
    not_run:['Original Unity/runtime/golden','Performance','Production Standard/terrain integration','Exact top-left/edge parity','Physical noncoherent branch']
};
var output = path.join(runtime,'gpu011-nvidia-metadata.json');
fs.writeFileSync(output,JSON.stringify(metadata,null,2)+'\n');
console.log(JSON.stringify({output:output,bytes:fs.statSync(output).size,actual_trace_sha256:hash(trace),audit:audit.audit}));
