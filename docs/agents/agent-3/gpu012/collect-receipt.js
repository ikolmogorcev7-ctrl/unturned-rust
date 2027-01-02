// Author-created bounded Node6/CJS metadata collector. No GPU/engine evaluation.
// Raw metadata is COPIED, not JSON.parse/stringify round-tripped: Vulkan u64
// limits may exceed Number.MAX_SAFE_INTEGER (notably UINT64_MAX on NVIDIA).
// node collect-receipt.js nvidia
// node collect-receipt.js software <verified-ci-head> <run-id> <job-id>
// Named flags --ci-head/--ci-run/--ci-job are equivalent to the three positionals.
'use strict';
var fs=require('fs'),path=require('path'),crypto=require('crypto'),cp=require('child_process');
var repo=path.resolve(__dirname,'../../../..');
var runtime='D:\\UnturnedRust\\agents\\agent-3\\outputs';
var assignedBase='b634ab4417729dc8ed8decbf9aee72819742cfd6a189a76e27febf9eb11526fb';
var freeze='c85d7cb3e9b058ebc38f7c4d8f22d9aedaa311a869b31fe4de5f7308e7451562';
var implementation='937f666ebf1010180d13d67d6d56742125b0944d060c4f0d3bb061aee38fd9ea';
function insist(v,reason){if(!v)throw new Error(reason);}
function sha(bytes){return crypto.createHash('sha256').update(bytes).digest('hex');}
function isSha(v){return typeof v==='string'&&/^[0-9a-f]{64}$/.test(v);}
function ownFile(name,limit,optional){
    var file=path.join(runtime,name);
    if(optional&&!fs.existsSync(file))return null;
    var resolved=fs.realpathSync(file),prefix=runtime.toLowerCase()+path.sep;
    insist(resolved.toLowerCase().indexOf(prefix)===0,'Artifact must resolve inside own Agent3 outputs');
    var info=fs.statSync(resolved);
    insist(info.isFile()&&info.size>0&&info.size<=limit,'Artifact byte/type bound: '+name);
    return resolved;
}
function artifact(file){var bytes=fs.readFileSync(file);return {local_path:file,bytes:bytes.length,sha256:sha(bytes),committed:false};}
function stable(v){
    if(v===null||typeof v!=='object')return JSON.stringify(v);
    if(Array.isArray(v))return '['+v.map(stable).join(',')+']';
    return '{'+Object.keys(v).sort().map(function(k){return JSON.stringify(k)+':'+stable(v[k]);}).join(',')+'}';
}
function safeNumbers(v){
    if(typeof v==='number')insist(Number.isFinite(v)&&(!Number.isInteger(v)||Number.isSafeInteger(v)),'Unsafe integer in collection data');
    else if(v&&typeof v==='object')Object.keys(v).forEach(function(k){safeNumbers(v[k]);});
}
function git(args){return cp.execFileSync('git',args,{cwd:repo,maxBuffer:1024*1024}).toString('utf8').trim();}
function source(file){
    var p=path.join(repo,file);insist(fs.statSync(p).size<=2*1024*1024,'Source byte bound');
    var bytes=Buffer.from(fs.readFileSync(p,'utf8').replace(/\r\n/g,'\n'),'utf8');
    return {path:file,canonical_utf8_lf_bytes:bytes.length,sha256:sha(bytes)};
}
var args=process.argv.slice(2),label=args[0],ci=null;
insist(typeof label==='string'&&/^[a-z0-9][a-z0-9-]{0,40}$/.test(label),'Usage: collect-receipt.js label [ci-head run job]');
if(args.length===4)ci={head:args[1],run:args[2],job:args[3]};
else if(args.length===7){
    var flags={};
    for(var i=1;i<args.length;i+=2){
        insist(['--ci-head','--ci-run','--ci-job'].indexOf(args[i])>=0&&!flags[args[i]],'Unknown/duplicate CI flag');
        flags[args[i]]=args[i+1];
    }
    ci={head:flags['--ci-head'],run:flags['--ci-run'],job:flags['--ci-job']};
}else insist(args.length===1,'CI binding requires all head/run/job arguments');
if(ci){
    insist(isSha(ci.head),'CI source head must be exact SHA');
    insist(/^[1-9][0-9]{0,19}$/.test(ci.run)&&/^[1-9][0-9]{0,19}$/.test(ci.job),'CI run/job must be positive exact decimal IDs');
}
insist(fs.realpathSync(runtime).toLowerCase()===runtime.toLowerCase(),'Own output directory must not redirect elsewhere');
var rawPath=ownFile('gpu012-'+label+'.json',1024*1024,false);
var actualPath=ownFile('gpu012-'+label+'-actual.json',16*1024*1024,false);
var auditPath=ownFile('gpu012-'+label+'-audit.json',256*1024,false);
var comparisonPath=ownFile('gpu012-'+label+'-comparisons.json',16*1024*1024,true);
var rawBytes=fs.readFileSync(rawPath),raw=rawBytes.toString('utf8').trim();
insist(raw[0]==='{'&&raw[raw.length-1]==='}','Raw metadata must be one JSON object');
// Parsing is ONLY for validation. No raw object or its unsafe u64 numbers are
// inserted into a new serialized collection or substituted for the raw text.
var record=JSON.parse(raw),actual=JSON.parse(fs.readFileSync(actualPath,'utf8'));
var audit=JSON.parse(fs.readFileSync(auditPath,'utf8'));
insist(record.task==='GPU-012'&&actual.task==='GPU-012'&&record.base===assignedBase,'Wrong task/base');
insist(!Object.prototype.hasOwnProperty.call(record,'collection'),'Raw metadata already has collection');
insist(record.head===actual.head&&audit.runtime_head===record.head,'Mixed runtime heads');
insist(stable(record.sources)===stable(actual.sources),'Mixed source fingerprints');
insist(record.math_failures===0&&record.fault_injections_verified===true,'Math/fault checks failed');
insist(record.original_pose_or_performance_proof===false,'Unexpected proof scope');
insist(audit.audit==='PASS'&&audit.validation_errors===0&&audit.validation_warnings===0&&audit.synchronization_validation===true,'Independent audit/validation failure');
insist(audit.fixtures===10&&audit.vertices===1801&&audit.gpu_coordinates===5403&&audit.engine_coordinates===5403&&audit.direct_coordinates===5403,'Frozen sample inventory changed');
insist(audit.output_padding_checks===1801&&audit.upload_hashes_verified===30&&audit.full_capacity_and_guard_hashes_verified===20&&audit.dispatches===20,'Audit transport/repeat inventory');
insist(audit.raw_full_capacity_readback_bytes_including_repeats===327680&&record.planned_full_capacity_readback_bytes_including_repeats===327680,'Execution readback budget');
insist(audit.receipt_bytes===rawBytes.length&&audit.receipt_sha256===sha(rawBytes),'Audit used another raw metadata file');
var actualArtifact=artifact(actualPath);
insist(audit.actual_bytes===actualArtifact.bytes&&audit.actual_sha256===actualArtifact.sha256,'Audit used another actual trace');
insist(record.sources.frozen_expected_utf8_lf_sha256===audit.frozen_expected_utf8_lf_sha256,'Expected fingerprint mismatch');
var fresh=JSON.parse(cp.execFileSync(process.execPath,[path.join(__dirname,'verify-readback.js'),rawPath,actualPath],{cwd:repo,maxBuffer:2*1024*1024}).toString('utf8'));
insist(stable(fresh)===stable(audit),'Provided audit differs from fresh independent readback verification');
safeNumbers(audit);
if(ci){
    insist(record.head===null||record.head===ci.head,'Runtime head disagrees with supplied CI workflow head');
    insist(audit.ci_workflow_binding_still_required===(record.head===null),'Audit CI binding policy');
}else{
    insist(isSha(record.head)&&audit.ci_workflow_binding_still_required===false,'Null runtime head needs explicit CI binding');
}
var notesHead=git(['rev-parse','HEAD']);
insist(isSha(notesHead),'Current notes SHA');
insist(git(['diff','--name-only',implementation,'HEAD','--','crates'])==='','Implementation source changed after the recorded GPU execution');
insist(git(['diff','--name-only','--','crates'])==='','Uncommitted implementation source changes');
var additional=[
    'crates/client/build.rs','crates/client/src/renderer/skin_probe_gpu.rs',
    'crates/client/src/renderer/skin_probe_gpu/vulkan.rs',
    'docs/contracts/GPU_SKIN_POSITIONS_V1.md','docs/contracts/NATIVE_RIG_V1.md',
    'docs/agents/agent-3/gpu012/verify-readback.js','docs/agents/agent-3/gpu012/collect-receipt.js'
].map(source);
var collection={
    assigned_base:assignedBase,pre_gpu_freeze_commit:freeze,implementation_head:implementation,current_notes_head:notesHead,
    serialization_policy:'Raw root JSON copied verbatim before final closing brace; no Number reserialization of raw integers',
    raw_metadata_artifact:artifact(rawPath),actual_trace_artifact:actualArtifact,
    independent_audit_artifact:artifact(auditPath),independent_audit:audit,
    full_comparisons_artifact:comparisonPath?artifact(comparisonPath):null,
    additional_source_hashes:additional,
    old_regression_proofs:'Not asserted by this collector; parent records only actually executed checks',
    not_run:['Original pose/bind/animation','Normals/tangents','Production draw-buffer consumption','Original runtime/golden','Performance'],
};
if(audit.physical_noncoherent_branch_executed===false)collection.not_run.push('Physical noncoherent memory branch');
if(ci){
    collection.workflow_binding={verified_source_head:ci.head,run_id_decimal:ci.run,job_id_decimal:ci.job,
        url:'https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/'+ci.run+'/job/'+ci.job,
        provenance:'Exact workflow/run/job binding supplied explicitly by caller after checking GitHub metadata'};
    collection.raw_head_null_reason=record.head===null?'Unchanged CI does not set GPU012_HEAD_SHA; raw null preserved and bound to workflow metadata':'Runtime head also matches supplied workflow metadata';
    collection.validation_manifest={source:'Remote CI manifest not collected; local NVIDIA manifest is not attributed to software CI',runtime_layer:record.device.validation_layer};
}else{
    var manifestPath='D:\\UnturnedRust\\session\\work\\validation\\nightly-16a0af0\\VkLayer_khronos_validation.json';
    insist(fs.statSync(manifestPath).size<=1024*1024,'Validation manifest bound');
    var manifestBytes=fs.readFileSync(manifestPath),manifest=JSON.parse(manifestBytes.toString('utf8'));
    collection.validation_manifest={local_path:manifestPath,bytes:manifestBytes.length,sha256:sha(manifestBytes),
        api_version:manifest.layer.api_version,implementation_version:manifest.layer.implementation_version};
}
safeNumbers(collection);
var prefix=raw.slice(0,-1),output=prefix+',"collection":'+JSON.stringify(collection)+'}\n';
insist(output.slice(0,prefix.length)===prefix,'Raw metadata prefix changed');
var maxToken=/"maintenance3_max_memory_allocation_size"\s*:\s*([0-9]+)/.exec(raw);
if(maxToken)insist(output.indexOf(maxToken[0])>=0,'Raw u64 Vulkan limit token changed');
JSON.parse(output); // Structural check only; parsed output is NEVER reserialized.
var outputPath=path.join(runtime,'gpu012-'+label+'-metadata.json');
fs.writeFileSync(outputPath,output);
console.log(JSON.stringify({output:outputPath,bytes:Buffer.byteLength(output,'utf8'),sha256:sha(Buffer.from(output,'utf8')),
    raw_json_copied_verbatim:true,preserved_max_allocation_decimal:maxToken?maxToken[1]:null,
    audit:'PASS',ci_workflow_bound:!!ci}));
