// Author-created metadata-only projection for Git. Full CPU/GPU actual traces
// remain in own Agent3 D outputs. Do not JSON-round-trip Vulkan u64 values.
// Usage: node compact-receipt.js full-ownD-receipt.json NEW-ownD-summary.json [comparison artifacts...]
'use strict';
var fs=require('fs'),path=require('path'),crypto=require('crypto');
var runtime=path.resolve('D:/UnturnedRust/agents/agent-3/outputs');
function insist(v,m){if(!v)throw new Error(m);}
function sha(b){return crypto.createHash('sha256').update(b).digest('hex');}
function own(p,exists){var full=exists?fs.realpathSync(p):path.join(fs.realpathSync(path.dirname(p)),path.basename(p));insist(full.toLowerCase().indexOf(runtime.toLowerCase()+path.sep)===0,'Own Agent3 outputs only');return full;}
var input=own(process.argv[2],true),output=own(process.argv[3],false),bytes=fs.readFileSync(input);
insist(bytes.length<1024*1024,'Bounded metadata receipt');
var raw=bytes.toString('utf8'),parsed=JSON.parse(raw),removed=[];
insist(parsed.task==='GPU-013'&&parsed.actual_manifest.length===8,'Completed GPU013 metadata');
var compact=raw.replace(/"engine_actual_xyz_words":(\[(?:"[0-9a-f]{8}"(?:,)?)*\])/g,function(all,array){
    var words=JSON.parse(array),buffer=Buffer.alloc(words.length*4);insist(words.length>=9&&words.length<=3072,'Bounded engine actual coordinate count');
    words.forEach(function(w,i){buffer.writeUInt32LE(parseInt(w,16),i*4);});
    var item={coordinates:words.length,bytes:buffer.length,sha256:sha(buffer)};removed.push(item);
    return '"engine_actual_xyz_words":null,"engine_actual_xyz_words_artifact":'+JSON.stringify(item);
});
insist(removed.length===8,'Exactly eight complete engine actual traces projected');
var extra=process.argv.slice(4).map(function(file){file=own(file,true);var info=fs.statSync(file);insist(info.isFile()&&info.size<=32*1024*1024,'Bounded local comparison artifact');return{path:file,bytes:info.size,sha256:sha(fs.readFileSync(file))};});
var provenance={metadata_only:true,full_local_receipt:{path:input,bytes:bytes.length,sha256:sha(bytes)},engine_actual_projection:removed,extra_local_artifacts:extra,
    boundary:'Full actual CPU words and GPU position/image bytes remain on D; independent verifier takes the full_local_receipt and raw binaries. All retained original numeric tokens, including u64 capabilities, are copied without reserialization.'};
compact=compact.replace(/}\s*$/,',"compact_collection":'+JSON.stringify(provenance)+'}');JSON.parse(compact);
fs.writeFileSync(output,compact,{flag:'wx'});console.log(JSON.stringify({compact:'PASS',path:output,bytes:Buffer.byteLength(compact),sha256:sha(Buffer.from(compact)),full_receipt:provenance.full_local_receipt}));
