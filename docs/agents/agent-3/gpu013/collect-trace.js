// Author-created Node6/CJS log transport collector. Does not execute a shader.
// GPU013 raw JSON is preserved as text, including Vulkan u64 integer tokens.
// Usage: node collect-trace.js label ownD-log freeze-sha tested-head [run job]
'use strict';
var fs=require('fs'),path=require('path'),crypto=require('crypto');
var runtime='D:\\UnturnedRust\\agents\\agent-3\\outputs';
var label=process.argv[2],logFile=process.argv[3],freeze=process.argv[4],head=process.argv[5];
function insist(v,s){if(!v)throw new Error(s);}
function sha(b){return crypto.createHash('sha256').update(b).digest('hex');}
function exactWrite(file,bytes){if(fs.existsSync(file)){insist(fs.readFileSync(file).equals(bytes),'Preserve differing prior evidence: '+file);}else fs.writeFileSync(file,bytes,{flag:'wx'});}
function own(file){var real=fs.realpathSync(file);insist(real.toLowerCase().indexOf(runtime.toLowerCase()+path.sep)===0,'Must resolve in own Agent3 outputs');return real;}
insist(/^[a-z0-9-]{1,48}$/.test(label||''),'Bounded output label');
insist(/^[a-f0-9]{64}$/.test(freeze||'')&&/^[a-f0-9]{64}$/.test(head||''),'Exact freeze/tested heads');
logFile=own(logFile);insist(fs.statSync(logFile).size<32*1024*1024,'Bounded GPU log');
var log=fs.readFileSync(logFile,'utf8'),groups={},raw=null;
log.split(/\r?\n/).forEach(function(line){
    var mark='GPU013_RAW_CHUNK=',at=line.indexOf(mark);
    if(at>=0){var text=line.slice(at+mark.length),v=JSON.parse(text.slice(0,text.lastIndexOf('}')+1));
        insist(Number.isInteger(v.scene)&&v.scene>=0&&v.scene<4&&Number.isInteger(v.pose)&&v.pose>=0&&v.pose<2,'Chunk scene/pose');
        insist(/^(positions_capacity|image[012])$/.test(v.kind),'Chunk role');
        insist(v.bytes===(v.kind==='positions_capacity'?16384:65536),'Exact payload length');
        insist(v.chunks===Math.ceil(v.bytes/4096)&&Number.isInteger(v.sequence)&&v.sequence>=0&&v.sequence<v.chunks,'Chunk count/sequence');
        insist(typeof v.hex==='string'&&v.hex.length<=8192&&v.hex.length%2===0&&/^[0-9a-f]+$/.test(v.hex),'Chunk hex');
        insist(/^[a-f0-9]{64}$/.test(v.sha256),'Chunk digest');
        var key=[v.scene,v.pose,v.kind].join('/'),g=groups[key];
        if(!g)g=groups[key]={scene:v.scene,pose:v.pose,kind:v.kind,bytes:v.bytes,sha256:v.sha256,chunks:new Array(v.chunks)};
        insist(g.sha256===v.sha256&&g.chunks.length===v.chunks&&!g.chunks[v.sequence],'Unique consistent chunk');
        g.chunks[v.sequence]=Buffer.from(v.hex,'hex');
    }
    mark='GPU013_DRAW_JSON=';at=line.indexOf(mark);
    if(at>=0){insist(raw===null,'Exactly one complete calibration metadata record');var tail=line.slice(at+mark.length);raw=tail.slice(0,tail.lastIndexOf('}')+1);}
});
insist(raw!==null,'Missing complete metadata');var meta=JSON.parse(raw);
insist(meta.task==='GPU-013'&&meta.base==='5d737d4d5c8b2235036d9b1ad5caf7e64eef1fa3ae89ad8a5e8d2363fd1f7a25','Task/base');
var ci=process.argv[6]!==undefined;
if(ci){insist(/^[0-9]+$/.test(process.argv[6])&&/^[0-9]+$/.test(process.argv[7]||''),'Verified external workflow run/job');insist(meta.head===null||meta.head===head,'CI raw runtime head conflict');}
else insist(meta.head===head,'Hardware raw runtime head');
insist(meta.device.validation_errors===0&&meta.device.synchronization_validation===true,'Mandatory clean validation/synchronization');
insist(meta.device.scenes_completed===4&&meta.device.frames_completed===16&&meta.device.compute_dispatches_completed===16&&meta.device.indexed_draws_completed===48,'Full execution inventory');
insist(meta.device.raw_acceptance_output_bytes===3407872,'Complete repeated output budget');
insist(meta.frames.length===16&&meta.actual_manifest.length===8&&Object.keys(groups).length===32,'Full frame/unique payload inventory');
var artifacts=[],seen={};
meta.actual_manifest.forEach(function(entry){
    insist(Number.isInteger(entry.scene)&&entry.scene>=0&&entry.scene<4&&Number.isInteger(entry.pose)&&entry.pose>=0&&entry.pose<2,'Manifest scene/pose');
    var unique=entry.scene+'/'+entry.pose;insist(!seen[unique],'Exactly eight distinct scene/pose entries');seen[unique]=true;
    var prefix=entry.scene+'/'+entry.pose+'/',bytes=[],roles=['positions_capacity','image0','image1','image2'];
    insist(entry.payloads.length===4,'Exactly four unique payload roles');
    roles.forEach(function(role){var g=groups[prefix+role];insist(g&&g.chunks.filter(Boolean).length===g.chunks.length,'All chunks present');var b=Buffer.concat(g.chunks);insist(b.length===g.bytes&&sha(b)===g.sha256,'Reconstructed raw bytes/hash');
        var declared=entry.payloads.filter(function(p){return p.kind===role;});insist(declared.length===1&&declared[0].sha256===sha(b)&&declared[0].bytes===b.length,'Manifest payload digest');bytes.push(b);
    });
    var bundle=Buffer.concat(bytes),file=path.join(runtime,'gpu013-'+label+'-scene'+entry.scene+'-pose'+entry.pose+'.bin');
    insist(bundle.length===212992,'Capacity + three image spans');exactWrite(file,bundle);
    artifacts.push({scene:entry.scene,pose:entry.pose,path:file,bytes:bundle.length,sha256:sha(bundle),layout:'positions_capacity@0:16384,image0@16384:65536,image1@81920:65536,image2@147456:65536'});
});
insist(Object.keys(seen).length===8,'All eight unique scene/pose bundles');
var frameSeen={};
meta.frames.forEach(function(frame,i){
    var scene=Math.floor(i/4),number=i%4,pose=number%2,key=scene+'/'+number;
    insist(frame.frame===number&&frame.pose===pose&&!frameSeen[key],'Ordered unique complete frame inventory');frameSeen[key]=true;
    insist(frame.positions_capacity_sha256===groups[scene+'/'+pose+'/positions_capacity'].sha256,'Every position/repeat hash');
    insist(frame.image_sha256.length===3&&frame.image_sha256.every(function(h,m){return h===groups[scene+'/'+pose+'/image'+m].sha256;}),'Every full image/repeat hash');
    insist(frame.guards_ok===true&&frame.input_unchanged===true&&frame.repeat_checked===(number>=2),'Every frame guard/input/repeat verdict');
    insist(frame.raster.numeric_failures===0&&frame.raster.exact_failures===0&&frame.gpu012_gpu.failures===0&&frame.gpu012_engine.failures===0,'Successful math verdicts');
});
var collection={assigned_base:meta.base,pre_gpu_freeze:freeze,tested_source_head:head,
    workflow_binding:ci?{head:head,run:process.argv[6],job:process.argv[7],runtime_head_preserved:meta.head}:null,
    actual_binary_artifacts:artifacts,retained_unique_raw_bytes:artifacts.reduce(function(n,a){return n+a.bytes;},0),
    charged_repeated_raw_bytes:3407872,raw_metadata_bytes:Buffer.byteLength(raw),raw_metadata_sha256:sha(Buffer.from(raw)),
    source_log:{path:logFile,bytes:fs.statSync(logFile).size,sha256:sha(fs.readFileSync(logFile))},
    collection_boundary:'Transport reconstruction and declared inventory only; independent numerical audit is separate. Original raw numeric tokens preserved.'};
var output=raw.replace(/}\s*$/,',"collection":'+JSON.stringify(collection)+'}');JSON.parse(output);
var receipt=path.join(runtime,'gpu013-'+label+'-receipt.json');exactWrite(receipt,Buffer.from(output));
console.log(JSON.stringify({collection:'PASS',label:label,receipt:receipt,bytes:Buffer.byteLength(output),sha256:sha(Buffer.from(output)),unique_raw_bytes:collection.retained_unique_raw_bytes,charged_repeated_raw_bytes:3407872,artifacts:artifacts}));
