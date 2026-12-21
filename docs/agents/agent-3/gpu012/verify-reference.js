// Author-created CPU-only audit of GPU-012's pre-GPU numerical reference.
// Reads ONLY the adjacent synthetic fixtures.json. Expected values are computed
// from its transmitted f32 words, never from engine/GPU result arrays or WGSL.
// Compatible with the installed Brackets Node6; no BigInt or dependencies.
// node verify-reference.js [D:\UnturnedRust\agents\agent-3\outputs\new-audit.json]
'use strict';
var fs = require('fs'), path = require('path'), crypto = require('crypto');
function insist(value, reason) {if (!value) throw new Error(reason);}
function integer(value, low, high, label) {
    insist(Number.isInteger(value) && value >= low && value <= high, label);
}
function word(value) {
    insist(typeof value === 'string' && /^[0-9a-f]{8}$/.test(value), 'Invalid canonical u32 word');
    return parseInt(value, 16); // At most32 bits: exact in JS Number.
}
function f32(value) {
    var bytes = Buffer.alloc(4);
    bytes.writeUInt32LE(word(value), 0);
    return bytes.readFloatLE(0);
}
function f64(value) {
    insist(typeof value === 'string' && /^[0-9a-f]{16}$/.test(value), 'Invalid f64 bits');
    var bytes = Buffer.alloc(8);
    // Decode the high/low32bit parts separately: never round a64bit integer
    // through Number's53bit integer precision, and never rely on host endian.
    bytes.writeUInt32BE(word(value.slice(0,8)), 0);
    bytes.writeUInt32BE(word(value.slice(8)), 4);
    return bytes.readDoubleBE(0);
}
function hex32(value) {return ('00000000' + value.toString(16)).slice(-8);}
function f64Bits(value) {
    var bytes = Buffer.alloc(8);
    bytes.writeDoubleBE(value, 0);
    return hex32(bytes.readUInt32BE(0)) + hex32(bytes.readUInt32BE(4));
}
function magnitude(value, maximum, label) {
    insist(Number.isFinite(value) && (value === 0 || (Math.abs(value) >= Math.pow(2,-12) && Math.abs(value) <= maximum)), label);
}
insist(process.argv.length <= 3, 'Only an optional new output path is supported');
var source = path.join(__dirname, 'fixtures.json');
insist(fs.statSync(source).size <= 16*1024*1024, 'Frozen fixture exceeds16MiB audit budget');
var sourceBytes = fs.readFileSync(source), frozen = JSON.parse(sourceBytes.toString('utf8'));
insist(frozen.schema === 'gpu012-native-position-independent-v1' && frozen.task === 'GPU-012', 'Wrong frozen schema/task');
insist(Array.isArray(frozen.fixtures), 'Fixture array missing');
integer(frozen.fixtures.length,1,16,'Fixture limit');
insist(frozen.fixture_count === frozen.fixtures.length, 'Fixture inventory');
var u = Math.pow(2,-24), gamma64 = (64*u)/(1-64*u), floor = 2e-6;
insist(f64Bits(u) === frozen.criterion.u_bits && f64Bits(gamma64) === frozen.criterion.gamma64_bits && f64Bits(floor) === frozen.criterion.floor_bits, 'Root criterion changed');
var counts = {vertices:0,coordinates:0,exact_f64_words:0,uploaded_words:0};
var maximumDifference = 0, maximumJsonRoundingDifference = 0, controls = {}, independentControls = {};
frozen.fixtures.forEach(function (fixture) {
    integer(fixture.vertex_count,1,1024,'Vertex limit');
    integer(fixture.palette_count,1,256,'Palette limit');
    insist(fixture.header_words.length === 4 && word(fixture.header_words[0]) === 1 && word(fixture.header_words[1]) === fixture.vertex_count && word(fixture.header_words[2]) === fixture.palette_count && word(fixture.header_words[3]) === 0,'Header16 mismatch');
    insist(fixture.palette_words.length === fixture.palette_count*16 && fixture.vertex_words.length === fixture.vertex_count*12 && fixture.expected.length === fixture.vertex_count,'Exact wire/count lengths');
    counts.vertices += fixture.vertex_count;
    counts.uploaded_words += 4+fixture.palette_words.length+fixture.vertex_words.length;
    var palette = [];
    for (var entry=0;entry<fixture.palette_count;entry++) {
        var matrix = fixture.palette_words.slice(entry*16,entry*16+16).map(f32);
        for(var col=0;col<4;col++)for(var row=0;row<3;row++)magnitude(matrix[col*4+row],col===3?64:16,'Matrix numerical domain');
        insist(matrix[3] === 0 && matrix[7] === 0 && matrix[11] === 0 && matrix[15] === 1,'Affine row');
        // Independent determinant sanity check, not a replacement for the
        // retained native Affine::from_cols validation/f32 inverse policy.
        var determinant=matrix[0]*(matrix[5]*matrix[10]-matrix[9]*matrix[6])-matrix[4]*(matrix[1]*matrix[10]-matrix[9]*matrix[2])+matrix[8]*(matrix[1]*matrix[6]-matrix[5]*matrix[2]);
        insist(Number.isFinite(determinant) && determinant !== 0,'Singular palette entry');
        palette.push(matrix);
    }
    for(var vertex=0;vertex<fixture.vertex_count;vertex++) {
        var base=vertex*12;
        var position=fixture.vertex_words.slice(base,base+3).map(f32);
        position.forEach(function(value){magnitude(value,64,'Position numerical domain');});
        insist(fixture.vertex_words[base+3] === '00000000','Position padding');
        var indices=fixture.vertex_words.slice(base+4,base+8).map(word);
        var weights=fixture.vertex_words.slice(base+8,base+12).map(f32), sum=0;
        weights.forEach(function(weight,lane){
            insist(indices[lane] <= 65535,'Raw u16 index');
            insist(Number.isFinite(weight) && weight >= 0 && weight <= 1 && (weight === 0 || weight >= Math.pow(2,-16)),'Weight domain');
            if(weight>0)insist(indices[lane]<fixture.palette_count,'Positive weight index');
            sum+=weight;
        });
        insist(Math.abs(sum-1)<=1e-4,'Unchanged weight sum');
        for(var coordinate=0;coordinate<3;coordinate++) {
            var expected=0, s=0;
            for(var lane=0;lane<4;lane++) {
                var weight=weights[lane];
                if(weight===0)continue; // Includes signed zero BEFORE indexing.
                var matrix=palette[indices[lane]];
                var x=matrix[coordinate]*position[0], y=matrix[4+coordinate]*position[1], z=matrix[8+coordinate]*position[2], translation=matrix[12+coordinate];
                expected += weight*(((x+y)+z)+translation);
                // Sum absolute UNCOMBINED terms BEFORE cancellation.
                s += Math.abs(weight)*(Math.abs(x)+Math.abs(y)+Math.abs(z)+Math.abs(translation));
            }
            var t=floor+gamma64*s, record=fixture.expected[vertex];
            [expected,s,t].forEach(function(value,index){
                var field=['xyz','s','t'][index], reference=f64(record[field+'_bits'][coordinate]);
                insist(Number.isFinite(value) && Number.isFinite(reference),'Nonfinite scalar reference');
                maximumDifference=Math.max(maximumDifference,Math.abs(value-reference));
                insist(f64Bits(value) === record[field+'_bits'][coordinate], 'Independent f64 bits differ: '+fixture.name+'/'+vertex+'/'+coordinate+'/'+field);
                counts.exact_f64_words++;
                var descriptive=record[field][coordinate];
                insist(Number.isFinite(descriptive) && Math.abs(descriptive-reference)<=1e-12+2e-12*Math.abs(reference),'Descriptive JSON disagrees with frozen bits');
                maximumJsonRoundingDifference=Math.max(maximumJsonRoundingDifference,Math.abs(descriptive-reference));
            });
            counts.coordinates++;
        }
        if(vertex===0) {
            var transposed=[0,0,0], noTranslation=[0,0,0], wrongOrder=[0,0,0];
            for(var lane=0;lane<4;lane++) {
                if(weights[lane]===0)continue;
                var matrix=palette[indices[lane]], other=palette[palette.length-1-indices[lane]];
                for(var coordinate=0;coordinate<3;coordinate++) {
                    transposed[coordinate] += weights[lane]*((matrix[coordinate*4]*position[0]+matrix[coordinate*4+1]*position[1])+matrix[coordinate*4+2]*position[2]);
                    noTranslation[coordinate] += weights[lane]*((matrix[coordinate]*position[0]+matrix[4+coordinate]*position[1])+matrix[8+coordinate]*position[2]);
                    wrongOrder[coordinate] += weights[lane]*(((other[coordinate]*position[0]+other[4+coordinate]*position[1])+other[8+coordinate]*position[2])+other[12+coordinate]);
                }
            }
            var reference=fixture.expected[0].xyz_bits.map(f64), gate=fixture.expected[0].t_bits.map(f64);
            function margin(values){return Math.max.apply(null,values.map(function(value,coordinate){return Math.abs(value-reference[coordinate])/gate[coordinate];}));}
            var normalized=reference.map(function(value){return value/sum;});
            independentControls[fixture.name]={transposed_matrix_fraction:margin(transposed),forgotten_translation_fraction:margin(noTranslation),
                geometric_w_zero_fraction:margin(noTranslation),normalized_weights_fraction:margin(normalized),
                homogeneous_division_fraction:margin(normalized),wrong_palette_order_fraction:margin(wrongOrder)};
            if(fixture.hand_first!==null)insist(fixture.hand_first.every(function(value,coordinate){return value===reference[coordinate];}),'Hand anchor mismatch');
        }
    }
});
insist(counts.vertices === frozen.vertex_count,'Total vertex count');
var readback=frozen.fixtures.length*2*1024*16;
insist(readback<=4*1024*1024 && readback === frozen.aggregate_raw_readback_bytes_including_repeats,'Planned readback including repeats');
frozen.discrimination.forEach(function(control){
    Object.keys(control).filter(function(key){return /_fraction$/.test(key);}).forEach(function(key){
        insist(Number.isFinite(control[key]) && control[key]>=0,'Invalid control margin');
        var independentlyComputed=independentControls[control.fixture][key];
        insist(Math.abs(independentlyComputed-control[key])<=1e-12+2e-12*Math.abs(control[key]),'Discrimination margin changed');
        controls[key]=Math.max(controls[key]||0,independentlyComputed);
    });
});
['transposed_matrix_fraction','forgotten_translation_fraction','geometric_w_zero_fraction','normalized_weights_fraction','homogeneous_division_fraction','wrong_palette_order_fraction'].forEach(function(key){insist(controls[key]>10,'Weak frozen discrimination: '+key);});
// The published catalog is intentionally fixed; expanding it is a new freeze,
// not silently accepting a different collection after seeing GPU values.
insist(frozen.fixture_count===10 && counts.vertices===1801 && counts.coordinates===5403 && counts.exact_f64_words===16209 && counts.uploaded_words===27684,'Published GPU012 inventory changed');
var report={audit:'PASS',kind:'CPU-only independent scalar reference audit; no GPU/engine deformation',
    source_utf8_lf_sha256:crypto.createHash('sha256').update(Buffer.from(sourceBytes.toString('utf8').replace(/\r\n/g,'\n'),'utf8')).digest('hex'),
    fixtures:frozen.fixture_count,vertices:counts.vertices,coordinates:counts.coordinates,
    independent_xyz_s_t_comparisons:counts.exact_f64_words,exact_f64_words:counts.exact_f64_words,
    max_abs_f64_difference:maximumDifference,json_numeric_rounding_max_difference:maximumJsonRoundingDifference,
    uploaded_words:counts.uploaded_words,raw_readback_bytes_including_repeats:readback,control_max_margins:controls,
    scope:'f64 expected/S/T and layout/domain checks; native inverse and f32/FMA preflight remain separate required checks'};
var output=process.argv[2];
if(output) {
    var allowed='D:\\UnturnedRust\\agents\\agent-3\\outputs\\';
    output=path.resolve(output);
    insist(output.toLowerCase().indexOf(allowed.toLowerCase())===0,'Audit output must remain in Agent3 D outputs');
    var parent=fs.realpathSync(path.dirname(output)).toLowerCase();
    insist(parent===allowed.slice(0,-1).toLowerCase() || parent.indexOf(allowed.toLowerCase())===0,'Output parent resolves outside own outputs');
    fs.writeFileSync(output,JSON.stringify(report)+'\n',{flag:'wx'}); // Preserve prior evidence.
}
console.log(JSON.stringify(report));
