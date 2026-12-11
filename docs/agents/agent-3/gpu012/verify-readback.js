// Author-created Node6/CJS audit. CPU expected remains the adjacent frozen file;
// GPU/engine actual bits are independent input artifacts, never an expected source.
// node verify-readback.js <own-D-receipt.json> <own-D-actual.json> [new-own-D-comparisons.json]
'use strict';
var fs=require('fs'), path=require('path'), crypto=require('crypto');
function insist(value,reason){if(!value)throw new Error(reason);}
function integer(value,minimum,maximum,label){insist(Number.isInteger(value)&&value>=minimum&&value<=maximum,label);}
function sha(bytes){return crypto.createHash('sha256').update(bytes).digest('hex');}
function isSha(value){return typeof value==='string'&&/^[0-9a-f]{64}$/.test(value);}
function word(value){insist(typeof value==='string'&&/^[0-9a-f]{8}$/.test(value),'Invalid canonical f32/u32 word');return parseInt(value,16);}
function wordBytes(words){
    var bytes=Buffer.alloc(words.length*4);
    words.forEach(function(value,index){bytes.writeUInt32LE(word(value),index*4);});
    return bytes;
}
function scalar(value){
    var bits=word(value), exponent=(bits>>>23)&255, mantissa=bits&0x7fffff;
    insist(exponent!==255,'Nonfinite active actual');
    insist(exponent!==0||mantissa===0,'Nonzero-subnormal active actual');
    var bytes=Buffer.alloc(4);bytes.writeUInt32LE(bits,0);return bytes.readFloatLE(0);
}
function wide(value){
    insist(typeof value==='string'&&/^[0-9a-f]{16}$/.test(value),'Invalid frozen f64 bits');
    var bytes=Buffer.alloc(8);bytes.writeUInt32BE(word(value.slice(0,8)),0);bytes.writeUInt32BE(word(value.slice(8)),4);
    var result=bytes.readDoubleBE(0);insist(Number.isFinite(result),'Nonfinite frozen f64');return result;
}
function wideBits(value){var bytes=Buffer.alloc(8);bytes.writeDoubleBE(value,0);return bytes.toString('hex');}
function stable(value){
    if(value===null||typeof value!=='object')return JSON.stringify(value);
    if(Array.isArray(value))return '['+value.map(stable).join(',')+']';
    return '{'+Object.keys(value).sort().map(function(key){return JSON.stringify(key)+':'+stable(value[key]);}).join(',')+'}';
}
function ownFile(file){
    // Lead integration and worker artifacts remain in their isolated D runtimes.
    // This only permits reading evidence; the optional writer below stays Agent3.
    var allowed=['D:\\UnturnedRust\\agents\\agent-1\\','D:\\UnturnedRust\\agents\\agent-3\\'];
    var resolved=fs.realpathSync(path.resolve(file));
    insist(allowed.some(function(root){return resolved.toLowerCase().indexOf(root.toLowerCase())===0;}),'Input must resolve inside lead or renderer D runtime');
    var info=fs.statSync(resolved);
    insist(info.isFile()&&info.size<=16*1024*1024,'Artifact must be a regular file within16MiB audit budget');
    return resolved;
}
function read(file){return JSON.parse(fs.readFileSync(file,'utf8'));}
// Metadata comparison tolerance addresses only decimal JSON reporting/parser
// rounding. The actual acceptance checks below use STRICT frozen T and2T.
function reportedNumber(actual,expected,label){
    if(expected===null){insist(actual===null,label);return;}
    insist(Number.isFinite(actual)&&Math.abs(actual-expected)<=1e-12+2e-12*Math.abs(expected),label);
}
function stats(){return {coordinates:0,failures:0,zero_reference_coordinates:0,worst_absolute:null,worst_relative:null,worst_fraction:null};}
function observe(result,entry){
    result.coordinates++;
    if(entry.tolerance_fraction>1)result.failures++;
    if(entry.relative_error===null)result.zero_reference_coordinates++;
    if(!result.worst_absolute||entry.absolute_error>=result.worst_absolute.absolute_error)result.worst_absolute=entry;
    if(!result.worst_fraction||entry.tolerance_fraction>=result.worst_fraction.tolerance_fraction)result.worst_fraction=entry;
    if(!result.worst_relative||(entry.relative_error||0)>=(result.worst_relative.relative_error||0))result.worst_relative=entry;
}
function comparison(name,vertex,coordinate,actual,actualBits,expected,s,t){
    var error=Math.abs(actual-expected);
    return {fixture:name,vertex:vertex,coordinate:coordinate,actual:actual,actual_bits:actualBits,
        expected:expected,s:s,t:t,absolute_error:error,relative_error:expected===0?null:error/Math.abs(expected),tolerance_fraction:error/t};
}
function verifyReport(record,truth,label){
    insist(record.coordinates===truth.coordinates&&record.failures===truth.failures,label+' counts');
    ['worst_absolute','worst_relative','worst_fraction'].forEach(function(which){
        var a=record[which],e=truth[which];
        insist(a.fixture===e.fixture&&a.vertex===e.vertex&&a.coordinate===e.coordinate&&a.actual_bits===e.actual_bits,label+' '+which+' location/bits');
        ['actual','expected','s','t','absolute_error','relative_error','tolerance_fraction'].forEach(function(field){reportedNumber(a[field],e[field],label+' '+which+' '+field);});
    });
}
function capability(device){
    insist(device.validation_required===true&&device.validation_layer==='VK_LAYER_KHRONOS_validation'&&device.synchronization_validation===true,'Required validation/sync missing');
    insist(device.validation_errors===0&&device.validation_warnings===0&&device.device_lost_during_cleanup===false,'Validation/device-loss failure');
    insist(device.shader_float16_enabled===false&&device.shader_float64_enabled===false&&device.optional_device_features_enabled===false,'Unexpected arithmetic/device features');
    insist(typeof device.queue_flags==='string'&&device.queue_flags.indexOf('COMPUTE')>=0,'Compute queue missing');
    insist(device.device_api_version>=4198400,'Vulkan1.1 required');
    insist(device.header_transport==='separate readonly storage binding0; no push constants'&&device.storage_bindings===4&&device.workgroup_size===64,'Wrong compute ABI');
    var required={max_storage_buffer_range:49152,max_per_stage_descriptor_storage_buffers:4,max_descriptor_set_storage_buffers:4,max_bound_descriptor_sets:1,
        maintenance3_max_per_set_descriptors:4,max_per_stage_resources:4,max_compute_work_group_invocations:64,max_memory_allocation_count:4};
    Object.keys(required).forEach(function(key){insist(device[key]>=required[key],'Insufficient '+key);});
    insist(device.max_compute_work_group_size[0]>=64&&device.max_compute_work_group_size[1]>=1&&device.max_compute_work_group_size[2]>=1,'Workgroup limits');
    insist(device.max_compute_work_group_count[0]>=16&&device.max_compute_work_group_count[1]>=1&&device.max_compute_work_group_count[2]>=1,'Dispatch limits');
    integer(device.storage_offset_alignment,1,65536,'Storage offset alignment');
    insist((device.storage_offset_alignment&(device.storage_offset_alignment-1))===0,'Storage offset alignment power-of-two');
    insist(device.logical_buffer_limit_bytes===262144&&device.each_allocation_limit_bytes===16777216,'Buffer/allocation policy');
    insist(device.output_capacity_bytes===16384&&device.quiet_nan_active_initialization_word==='7fc01234'&&device.tail_initialization_byte==='6b'&&device.guard_initialization_byte==='a5','Readback initialization policy');
    insist(device.dispatches_completed===20&&device.aggregate_raw_full_capacity_readback_bytes===327680&&device.aggregate_raw_readback_limit_bytes===4194304,'Execution/readback inventory');
    insist(typeof device.host_input_coherent==='boolean'&&typeof device.host_output_coherent==='boolean','Memory coherence observation');
    insist(device.noncoherent_path_executed===(!device.host_input_coherent||!device.host_output_coherent),'Memory branch observation');
    insist(typeof device.host_read_after==='string'&&device.host_read_after.indexOf('fence completion')>=0,'Host completion metadata');
}
function budget(frame,fixture,device){
    insist(stable(frame.budgets)===stable(frame.repeat_budgets),'Repeated resource byte charges changed');
    var b=frame.budgets, count=fixture.vertex_count, palette=fixture.palette_count;
    var sizes=[16,palette*64,count*48,16384], prefix=frame.prefix_guard_bytes,suffix=frame.suffix_guard_bytes;
    integer(prefix,64,65536,'Prefix guard limit');integer(suffix,64,65536,'Suffix guard limit');
    insist(prefix===device.prefix_guard_bytes&&suffix===device.suffix_guard_bytes&&prefix%device.storage_offset_alignment===0,'Descriptor/guard alignment');
    insist(frame.untouched_tail_bytes===(1024-count)*16,'Tail byte count');
    insist(b.header_payload_bytes===16&&b.palette_payload_bytes===sizes[1]&&b.vertex_payload_bytes===sizes[2]&&b.output_capacity_bytes===16384&&b.active_output_bytes===count*16&&b.tail_bytes===frame.untouched_tail_bytes,'Payload byte charges');
    insist(b.payload_total_bytes===sizes.reduce(function(a,b){return a+b;},0)&&b.payload_total_bytes<=81936,'Aggregate logical payload');
    insist(b.vertex_count===count&&b.palette_count===palette&&b.workgroups_x===Math.ceil(count/64),'Dispatch shape');
    insist(b.descriptor_offset_bytes===prefix&&b.prefix_guard_bytes_each===prefix&&b.suffix_guard_bytes_each===suffix,'Guard byte metadata');
    insist(b.logical_buffer_limit_bytes===262144&&b.each_allocation_limit_bytes===16777216&&b.driver_internal_allocations_rss_not_bounded===true,'Memory policy boundary');
    insist(b.logical_bytes_with_guards.length===4&&b.memory_allocation_bytes.length===4,'Allocation inventory');
    sizes.forEach(function(size,index){
        insist(b.logical_bytes_with_guards[index]===prefix+size+suffix&&b.logical_bytes_with_guards[index]<=262144,'Guarded logical bytes');
        integer(b.memory_allocation_bytes[index],b.logical_bytes_with_guards[index],16777216,'Actual allocation bytes');
        insist(b.memory_allocation_bytes[index]<=device.maintenance3_max_memory_allocation_size,'Device allocation capability');
    });
    insist(b.memory_allocation_total_bytes===b.memory_allocation_bytes.reduce(function(a,b){return a+b;},0),'Actual allocation sum');
    insist(b.quiet_nan_active_initialization_word==='7fc01234'&&b.tail_initialization_byte==='6b'&&b.guard_initialization_byte==='a5','Per-dispatch sentinel policy');
    return {prefix:prefix,suffix:suffix};
}
insist(process.argv.length===4||process.argv.length===5,'Usage: node verify-readback.js receipt actual [new-own-D-comparisons.json]');
var receiptFile=ownFile(process.argv[2]),actualFile=ownFile(process.argv[3]),frozenFile=path.join(__dirname,'fixtures.json');
insist(fs.statSync(frozenFile).size<=16*1024*1024,'Frozen fixture byte limit');
var receipt=read(receiptFile),actual=read(actualFile),frozenBytes=fs.readFileSync(frozenFile),frozen=JSON.parse(frozenBytes.toString('utf8'));
insist(receipt.task==='GPU-012'&&actual.task==='GPU-012'&&frozen.task==='GPU-012'&&frozen.schema==='gpu012-native-position-independent-v1','Wrong task/schema');
insist(receipt.head===actual.head&&Object.prototype.hasOwnProperty.call(actual,'head'),'Mixed/missing runtime heads');
if(receipt.head!==null)insist(typeof receipt.head==='string'&&/^(?:[0-9a-f]{40}|[0-9a-f]{64})$/.test(receipt.head),'Invalid runtime head');
insist(stable(receipt.sources)===stable(actual.sources),'Mixed source/compiled hashes');
var sourceKeys=Object.keys(receipt.sources);
insist(sourceKeys.length<=32,'Source hash inventory');
sourceKeys.filter(function(key){return /sha256$/.test(key);}).forEach(function(key){insist(isSha(receipt.sources[key]),'Malformed source hash '+key);});
['codec_utf8_lf_sha256','oracle_utf8_lf_sha256','fixtures_source_utf8_lf_sha256','frozen_expected_utf8_lf_sha256','shader_utf8_lf_sha256','spirv_sha256','engine_rig_utf8_lf_sha256','engine_affine_utf8_lf_sha256','engine_skin_utf8_lf_sha256'].forEach(function(key){insist(isSha(receipt.sources[key]),'Required source hash missing: '+key);});
insist(typeof receipt.sources.compiler==='string'&&receipt.sources.compiler.indexOf('Naga27.0.3 Options::default')>=0,'Compiler/options metadata missing');
var frozenHash=sha(Buffer.from(frozenBytes.toString('utf8').replace(/\r\n/g,'\n'),'utf8'));
insist(receipt.sources.frozen_expected_utf8_lf_sha256===frozenHash,'Frozen expected hash mismatch');
insist(receipt.base==='b634ab4417729dc8ed8decbf9aee72819742cfd6a189a76e27febf9eb11526fb','Wrong assigned base');
insist(receipt.math_failures===0&&receipt.fault_injections_verified===true&&receipt.original_pose_or_performance_proof===false,'Math/fault/boundary evidence missing');
insist(receipt.planned_full_capacity_readback_bytes_including_repeats===327680,'Planned full-capacity readback');
capability(receipt.device);
insist(frozen.fixture_count===10&&frozen.vertex_count===1801&&frozen.fixtures.length===10&&receipt.fixtures.length===10&&actual.fixtures.length===10,'Published fixture inventory');
var gamma64=64*Math.pow(2,-24)/(1-64*Math.pow(2,-24));
insist(wideBits(gamma64)===frozen.criterion.gamma64_bits&&wideBits(2e-6)===frozen.criterion.floor_bits,'Root criterion changed');
var gpu=stats(),engine=stats(),direct=stats(),comparisons=[],totalVertices=0,uploadHashes=0,outputHashes=0,differentWords=0;
var fixtureSummaries=[];
frozen.fixtures.forEach(function(fixture,index){
    var frame=receipt.fixtures[index],trace=actual.fixtures[index],count=fixture.vertex_count;
    integer(count,1,1024,'Fixture vertex count');integer(fixture.palette_count,1,256,'Fixture palette count');
    insist(frame.fixture===fixture.name&&trace.fixture===fixture.name&&frame.vertices===count&&frame.palette_entries===fixture.palette_count,'Fixture order/name/count');
    insist(frame.guards_ok===true&&frame.input_unchanged===true&&frame.repeat_bit_identical===true,'Guard/input/repeat failure');
    var guards=budget(frame,fixture,receipt.device);
    insist(trace.active_words.length===4*count&&trace.engine_xyz_words.length===3*count&&fixture.expected.length===count,'Active vertex word count');
    [['header',fixture.header_words,4],['palette',fixture.palette_words,fixture.palette_count*16],['vertices',fixture.vertex_words,count*12]].forEach(function(input){
        insist(input[1].length===input[2],'Frozen upload word count');
        insist(sha(wordBytes(input[1]))===frame.upload_sha256[input[0]],'Frozen upload hash '+input[0]);uploadHashes++;
    });
    var capacity=Buffer.alloc(16384,0x6b),activeBytes=wordBytes(trace.active_words);
    activeBytes.copy(capacity,0);
    insist(sha(capacity)===trace.full_capacity_sha256,'Full-capacity active/tail hash');
    var guarded=Buffer.alloc(guards.prefix+16384+guards.suffix,0xa5);capacity.copy(guarded,guards.prefix);
    insist(sha(guarded)===trace.guarded_output_sha256,'Full guarded-output hash');outputHashes+=2;
    var localGpu=stats(),localEngine=stats(),localDirect=stats();
    for(var vertex=0;vertex<count;vertex++) {
        insist(trace.active_words[vertex*4+3]==='00000000','Output padding is not canonical+0');
        var expected=fixture.expected[vertex];
        insist(expected.xyz_bits.length===3&&expected.s_bits.length===3&&expected.t_bits.length===3,'Frozen expected coordinate count');
        for(var coordinate=0;coordinate<3;coordinate++) {
            var gBits=trace.active_words[vertex*4+coordinate],cBits=trace.engine_xyz_words[vertex*3+coordinate];
            var g=scalar(gBits),c=scalar(cBits),reference=wide(expected.xyz_bits[coordinate]),s=wide(expected.s_bits[coordinate]),t=wide(expected.t_bits[coordinate]);
            insist(s>=0&&t>0&&wideBits(2e-6+gamma64*s)===expected.t_bits[coordinate],'Frozen S/T policy');
            var gEntry=comparison(fixture.name,vertex,coordinate,g,gBits,reference,s,t),cEntry=comparison(fixture.name,vertex,coordinate,c,cBits,reference,s,t);
            var directEntry=comparison(fixture.name,vertex,coordinate,g,gBits,c,s,2*t);
            insist(gEntry.absolute_error<=t&&cEntry.absolute_error<=t&&directEntry.absolute_error<=2*t,'Frozen T/2T failure at '+fixture.name+'/'+vertex+'/'+coordinate);
            observe(gpu,gEntry);observe(engine,cEntry);observe(direct,directEntry);
            observe(localGpu,gEntry);observe(localEngine,cEntry);observe(localDirect,directEntry);
            differentWords+=Number(gBits!==cBits);
            comparisons.push({fixture:fixture.name,vertex:vertex,coordinate:coordinate,expected_xyz_bits:expected.xyz_bits[coordinate],s_bits:expected.s_bits[coordinate],t_bits:expected.t_bits[coordinate],gpu:gEntry,engine_cpu:cEntry,direct_gpu_engine:directEntry});
        }
    }
    verifyReport(frame.gpu,localGpu,'GPU '+fixture.name);verifyReport(frame.engine_cpu,localEngine,'Engine '+fixture.name);
    reportedNumber(frame.direct_gpu_engine_max_fraction_of_2T,localDirect.worst_fraction.tolerance_fraction,'Direct2T '+fixture.name);
    fixtureSummaries.push({fixture:fixture.name,coordinates:count*3,gpu_max_fraction:localGpu.worst_fraction.tolerance_fraction,engine_max_fraction:localEngine.worst_fraction.tolerance_fraction,direct_max_fraction_of_2T:localDirect.worst_fraction.tolerance_fraction});
    totalVertices+=count;
});
insist(totalVertices===1801&&gpu.coordinates===5403&&engine.coordinates===5403&&direct.coordinates===5403&&uploadHashes===30&&outputHashes===20,'Final audit inventory');
var summary={audit:'PASS',kind:'Independent CPU audit of recorded f32 readback against frozen expected bits; no GPU/engine evaluation',
    runtime_head:receipt.head,ci_workflow_binding_still_required:receipt.head===null,
    device:receipt.device.device_name,driver_raw:receipt.device.driver_version_raw,
    frozen_expected_utf8_lf_sha256:frozenHash,actual_bytes:fs.statSync(actualFile).size,actual_sha256:sha(fs.readFileSync(actualFile)),
    receipt_bytes:fs.statSync(receiptFile).size,receipt_sha256:sha(fs.readFileSync(receiptFile)),
    fixtures:10,vertices:1801,gpu_coordinates:5403,engine_coordinates:5403,direct_coordinates:5403,
    output_padding_checks:1801,upload_hashes_verified:uploadHashes,full_capacity_and_guard_hashes_verified:outputHashes,
    raw_full_capacity_readback_bytes_including_repeats:327680,dispatches:20,
    validation_errors:0,validation_warnings:0,synchronization_validation:true,
    physical_noncoherent_branch_executed:receipt.device.noncoherent_path_executed,
    gpu_engine_differing_words:differentWords,direct_relative_reference:'engine CPU actual; null when zero',
    gpu:gpu,engine_cpu:engine,direct_gpu_engine_2T:direct,per_fixture:fixtureSummaries,
    evidence_boundary:'Input/guard/repeat booleans come from the audited host; output-capacity/tail/guard hashes are independently reconstructed; raw null runtime head must be bound to exact CI workflow metadata separately'};
var output=process.argv[4];
if(output) {
    var allowed='D:\\UnturnedRust\\agents\\agent-3\\outputs\\';output=path.resolve(output);
    insist(output.toLowerCase().indexOf(allowed.toLowerCase())===0,'Comparison output must remain in own Agent3 D outputs');
    var parent=fs.realpathSync(path.dirname(output)).toLowerCase();
    insist(parent===allowed.slice(0,-1).toLowerCase()||parent.indexOf(allowed.toLowerCase())===0,'Output parent resolves outside own outputs');
    fs.writeFileSync(output,JSON.stringify({summary:summary,comparisons:comparisons})+'\n',{flag:'wx'});
}
console.log(JSON.stringify(summary));
