// Author-created independent CPU-f64 audit. Reads final uploaded f32 words from
// the adjacent synthetic snapshot, never GPU/engine actual or shader output.
// Node6 CommonJS, built-in modules only. Optional output must be a NEW own-D file.
'use strict';
var fs=require('fs'), path=require('path'), crypto=require('crypto');
function insist(v,m){if(!v)throw new Error(m);}
function integer(v,a,b,m){insist(Number.isInteger(v)&&v>=a&&v<=b,m);}
function word(s){insist(typeof s==='string'&&/^[0-9a-f]{8}$/.test(s),'canonical u32 word');return parseInt(s,16);}
function hex(v){return('00000000'+v.toString(16)).slice(-8);}
function f32(s){var b=Buffer.alloc(4);b.writeUInt32LE(word(s),0);return b.readFloatLE(0);}
function f64(s){insist(typeof s==='string'&&/^[0-9a-f]{16}$/.test(s),'canonical f64 word');var b=Buffer.alloc(8);b.writeUInt32BE(word(s.slice(0,8)),0);b.writeUInt32BE(word(s.slice(8)),4);return b.readDoubleBE(0);}
function bits(v){var b=Buffer.alloc(8);b.writeDoubleBE(v,0);return hex(b.readUInt32BE(0))+hex(b.readUInt32BE(4));}
function hash(b){return crypto.createHash('sha256').update(b).digest('hex');}
function rawWords(words){insist(Array.isArray(words)&&words.length<=32768,'bounded words');var b=Buffer.alloc(words.length*4);words.forEach(function(v,i){b.writeUInt32LE(word(v),i*4);});return b;}
function near(a,b,label){insist(Number.isFinite(a)&&Number.isFinite(b)&&Math.abs(a-b)<=1e-12+2e-12*Math.abs(b),label+': '+a+' vs '+b);}
function vecNear(a,b,label){insist(Array.isArray(b)&&a.length===b.length,label+' length');a.forEach(function(v,i){near(v,b[i],label+'/'+i);});}
function normalDomain(v,floor,maximum,label){insist(Number.isFinite(v)&&(v===0||(Math.abs(v)>=floor&&Math.abs(v)<=maximum)),label);}
var U=Math.pow(2,-24),G64=64*U/(1-64*U),G8=8*U/(1-8*U),G2=2*U/(1-2*U),SUB=1/256;
function skin(palette,pos,ids,weights){
    var xyz=[0,0,0],s=[0,0,0];
    for(var row=0;row<3;row++)for(var lane=0;lane<4;lane++){
        var weight=weights[lane];if(weight===0)continue; // BEFORE palette access.
        var m=palette[ids[lane]],x=m[row]*pos[0],y=m[4+row]*pos[1],z=m[8+row]*pos[2],t=m[12+row];
        xyz[row]+=weight*(((x+y)+z)+t);
        s[row]+=Math.abs(weight)*(Math.abs(x)+Math.abs(y)+Math.abs(z)+Math.abs(t));
    }
    return{xyz:xyz,s:s,t:s.map(function(v){return 2e-6+G64*v;})};
}
function transform(m,p,w){if(w===undefined)w=1;var v=[];for(var r=0;r<4;r++)v.push(((m[r]*p[0]+m[4+r]*p[1])+m[8+r]*p[2])+m[12+r]*w);return v;}
function screen(c){return[(c[0]/c[3]+1)*32,(1-c[1]/c[3])*32];}
function delta(a,b){return[a[0]-b[0],a[1]-b[1]];}
function cross(a,b){return a[0]*b[1]-a[1]*b[0];}
function length(a){return Math.sqrt(a[0]*a[0]+a[1]*a[1]);}
function det(s){return cross(delta(s[1],s[0]),delta(s[2],s[0]));}
function bary(s,p){var d=det(s);insist(Number.isFinite(d)&&Math.abs(d)>=1e-9,'nondegenerate barycentric denominator');var b=cross(delta(p,s[0]),delta(s[2],s[0]))/d,c=cross(delta(s[1],s[0]),delta(p,s[0]))/d;return[1-b-c,b,c];}
function distance(p,a,b){var v=delta(b,a),q=delta(p,a),t=Math.max(0,Math.min(1,(v[0]*q[0]+v[1]*q[1])/(v[0]*v[0]+v[1]*v[1])));return length([q[0]-t*v[0],q[1]-t*v[1]]);}
function interp(a,w){return a[0].map(function(_,c){return(w[0]*a[0][c]+w[1]*a[1][c])+w[2]*a[2][c];});}
function at(pixel,sc,w,world,uv,color,z){var l=bary(sc,[pixel[0]+0.5,pixel[1]+0.5]),inv=l.map(function(v,i){return v/w[i];}),den=(inv[0]+inv[1])+inv[2];insist(Number.isFinite(den)&&den>=1/16,'perspective denominator');var q=inv.map(function(v){return v/den;}),u=interp(uv,q);return{pixel:pixel,lambda:l,q:q,world:interp(world,q),uv_depth:[u[0],u[1],(l[0]*z[0]+l[1]*z[1])+l[2]*z[2]],color:interp(color,q)};}
function radius(rr,vp,e,world,clip){
    var wr=[],cr=[],sr=[];
    for(var r=0;r<3;r++){
        var propagated=0,scale=0;
        for(var c=0;c<3;c++){propagated+=Math.abs(rr[c*4+r])*e.t[c];scale+=Math.abs(rr[c*4+r])*(Math.abs(e.xyz[c])+e.t[c]);}
        wr[r]=propagated+G8*(scale+Math.abs(rr[12+r]));
    }
    for(var row=0;row<4;row++){
        var pr=0,sc=0;
        for(var col=0;col<3;col++){pr+=Math.abs(vp[col*4+row])*wr[col];sc+=Math.abs(vp[col*4+row])*(Math.abs(world[col])+wr[col]);}
        cr[row]=pr+G8*(sc+Math.abs(vp[12+row]));
    }
    insist(clip[3]>cr[3],'positive uncertain W');
    for(var axis=0;axis<2;axis++)sr[axis]=32*(cr[axis]+Math.abs(clip[axis]/clip[3])*cr[3])/(clip[3]-cr[3])+G8*(64+32*Math.abs(clip[axis]/clip[3]))+SUB;
    var nz=(cr[2]+Math.abs(clip[2]/clip[3])*cr[3])/(clip[3]-cr[3]);
    return{world:wr,clip:cr,screen:sr,ndcz:nz+G2*(Math.abs(clip[2]/clip[3])+nz)};
}
function gate(mode,v){return mode===0?1e-3+1e-4*Math.abs(v):5e-4+2e-3*Math.abs(v);}
function cornerScreen(s,r,corner){return s.map(function(v,i){return v.map(function(c,a){return c+((corner&(1<<(i*2+a)))===0?-r[i].screen[a]:r[i].screen[a]);});});}
function exact(a,b,label){insist(JSON.stringify(a)===JSON.stringify(b),label);}
function wrongAt(scene,pose,pixel,kind){
    if(kind==='wrong-index-selection')return{covered:false,certified:true};
    var ids=scene.indices,source=scene.poses[kind==='stale-A-for-B'?0:pose],local=ids.map(function(i){return kind==='no-deformation'?scene.vertices[i].position:source.skin[i].xyz;}),rr=scene.renderer;
    if(kind==='transpose-renderer')rr=rr.map(function(_,i){return scene.renderer[(i%4)*4+Math.floor(i/4)];});
    var world=local.map(function(p){var w=kind==='missing-renderer'?p:transform(rr,p,kind==='padding-W0'?0:1).slice(0,3);return kind==='double-renderer'?transform(scene.renderer,w).slice(0,3):w;}),clip=world.map(function(p){return transform(scene.vp,p,kind==='padding-W0'?0:1);});
    if(clip.every(function(c){return c[3]<=0;}))return{covered:false,certified:true};
    insist(clip.every(function(c){return c[3]>0;}),'wrong model crosses eye plane');var sc=clip.map(screen);
    if(kind==='missing-Y-flip'||kind==='double-Y-flip')sc=sc.map(function(s){return[s[0],64-s[1]];});
    var point=[pixel[0]+0.5,pixel[1]+0.5],l=bary(sc,point),edge=Infinity;for(var i=0;i<3;i++)edge=Math.min(edge,distance(point,sc[i],sc[(i+1)%3]));
    if(l.some(function(v){return v<0;}))return{covered:false,certified:edge>2};
    var ndcz=clip.map(function(c){return c[2]/c[3];}),depth=(l[0]*ndcz[0]+l[1]*ndcz[1])+l[2]*ndcz[2];
    if(depth<0||depth>1)return{covered:false,certified:edge>2&&(depth<-0.01||depth>1.01)};
    var ai=kind==='wrong-static-attribute-index'?[ids[1],ids[2],ids[0]]:ids,uv=ai.map(function(i){return scene.attrs[i].uv;}),rgb=ai.map(function(i){return scene.attrs[i].color;}),v=at(pixel,sc,clip.map(function(c){return c[3];}),world,uv,rgb,ndcz);
    if(kind==='affine-varyings'){v.world=interp(world,v.lambda);var u=interp(uv,v.lambda);v.uv_depth[0]=u[0];v.uv_depth[1]=u[1];v.color=interp(rgb,v.lambda);}
    if(kind==='perspective-NDC-depth')v.uv_depth[2]=interp(ndcz.map(function(z){return[z];}),v.q)[0];
    if(kind==='minus-one-to-one-depth')v.uv_depth[2]=2*v.uv_depth[2]-1;
    if(kind==='HDR-clamp')v.color=v.color.map(function(c){return Math.max(0,Math.min(1,c));});
    return{covered:true,certified:edge>2,value:v};
}
function auditControls(frozen,scenes){
    var names=['stale-A-for-B','no-deformation','wrong-index-selection','wrong-static-attribute-index','transpose-renderer','missing-renderer','double-renderer','affine-varyings','missing-Y-flip','double-Y-flip','perspective-NDC-depth','minus-one-to-one-depth','HDR-clamp','padding-W0'],controls=frozen.negative_controls.controls;
    exact(controls.map(function(c){return c.name;}),names,'fourteen wrong-model controls');var result=[];
    controls.forEach(function(c){insist(c.passed===true,'control did not pass');var max=0;
        if(c.worst_numeric!==null){var w=c.worst_numeric,index=scenes.map(function(s){return s.name;}).indexOf(w.scene);insist(index>=0,'control scene');integer(w.pose,0,1,'control pose');integer(w.pass,0,2,'control pass');integer(w.channel,0,2,'control channel');var scene=scenes[index],pose=frozen.scenes[index].poses[w.pose],sample=pose.samples.filter(function(s){return s.pixel[0]===w.pixel[0]&&s.pixel[1]===w.pixel[1];});insist(sample.length===1,'control numeric sample');var wrong=wrongAt(scene,w.pose,w.pixel,c.name);insist(wrong.covered,'designated numeric control is covered');var field=['world','uv_depth','color'][w.pass],expected=f64(sample[0][field+'_bits'][w.channel]),value=wrong.value[field][w.channel],absolute=Math.abs(value-expected),g=gate(w.pass,expected);near(expected,w.expected,'control frozen expected');near(value,w.wrong,'independent wrong model');near(absolute,w.absolute,'control abs');near(g,w.gate,'control gate');near(absolute/g,w.gate_fraction,'control fraction');near(absolute/g,c.max_gate_fraction,'designated worst fraction');max=absolute/g;}
        var exactCoverage=false;
        if(c.exact_coverage!==null){var q=c.exact_coverage,si=scenes.map(function(s){return s.name;}).indexOf(q.scene);insist(si>=0,'coverage control scene');integer(q.pose,0,1,'coverage pose');var positive=frozen.scenes[si].poses[q.pose],covered=positive.samples.some(function(s){return s.pixel[0]===q.pixel[0]&&s.pixel[1]===q.pixel[1];}),clear=positive.clear_pixels.some(function(p){return p[0]===q.pixel[0]&&p[1]===q.pixel[1];});insist(covered!==clear,'designated coverage mask');var bad=wrongAt(scenes[si],q.pose,q.pixel,c.name);insist(bad.covered!==covered&&bad.certified,'safe exact wrong-model coverage distinction');exactCoverage=true;}
        insist(max>=10||exactCoverage,'independent negative criterion');result.push({name:c.name,designated_gate_fraction:max,safe_exact_coverage:exactCoverage});
    });return result;
}
function writeNewOwnD(file,value){var full=path.resolve(file),prefix=path.resolve('D:/UnturnedRust/agents/agent-3/outputs')+path.sep;insist(full.toLowerCase().indexOf(prefix.toLowerCase())===0,'output must stay in own Agent3 D outputs');fs.writeFileSync(full,JSON.stringify(value),{flag:'wx'});}
function loadFrozen(){var file=path.join(__dirname,'fixtures.json');insist(fs.statSync(file).size<=16*1024*1024,'frozen input exceeds16MiB');var raw=fs.readFileSync(file);return{raw:raw,value:JSON.parse(raw.toString('utf8'))};}

function auditFrozen(loaded){
    var frozen=loaded.value;
    insist(frozen.schema==='gpu013-compute-indexed-draw-independent-v1'&&frozen.task==='GPU-013','wrong task/schema');
    integer(frozen.scenes.length,1,4,'scene count');
    exact(frozen.scenes.map(function(s){return word(s.uploads.header_words[1]);}),[3,65,513,1024],'chosen vertex inventory');exact(frozen.scenes.map(function(s){return word(s.uploads.header_words[2]);}),[1,17,17,256],'chosen palette inventory');
    exact(frozen.constants.dimensions,[64,64],'extent');exact(frozen.constants.passes,['worldP','UV+depth','linearRGB'],'pass order');
    exact(frozen.constants.constants_bits,[[1e-3,1e-4,5e-4,2e-3].map(bits)],'fixed gate bits');
    insist(frozen.constants.u_bits===bits(U)&&frozen.constants.band_pixels===2&&frozen.constants.subpixel_endpoint_radius===SUB,'fixed model constants');
    exact(frozen.constants.band_subpixel_bits,[2,SUB].map(bits),'band/subpixel exact bits');exact(frozen.constants.gamma_2_8_64_bits,[G2,G8,G64].map(bits),'gamma exact bits');exact(frozen.constants.model_fraction_negative_margin_bits,[0.5,10].map(bits),'fixed bound/negative-control criteria');
    exact(frozen.constants.clear,[-17,-19,-23,-29],'clear');
    exact(frozen.constants.clear_f32_bits,['c1880000','c1980000','c1b80000','c1e80000'],'clear exact f32 bits');
    var domain={renderer_linear_max:4,renderer_translation_max:8,VP_max:8,new_matrix_min_power:-16,referenced_world_abs_max:16,W_bounds:[1,8],NDC_z_bounds_bits:[0.05,0.95].map(bits),screen_xy_bounds:[4,60],triangle_area_min:100,altitude_min:12,perspective_denominator_min_bits:[1/16].map(bits),corner_lambda_q_min_power:-8,f32_lambda_q_min_power:-16,catalog_skin_abs_min_power:-8,catalog_skin_abs_max:4,renderer_lattice_power:-3,VP_lattice_power:-23,static_abs_min_power:-8,lattice_conservative_power:-120,normal_f32_min_power:-126};
    exact(Object.keys(frozen.constants.domain).sort(),Object.keys(domain).sort(),'complete numeric domain keys');Object.keys(domain).forEach(function(k){exact(frozen.constants.domain[k],domain[k],'domain/'+k);});
    var counts={scenes:frozen.scenes.length,poses:0,vertices:0,skin_coordinates:0,exact_f64_words:0,samples:0,raster_coordinates:0,clear_pixels:0,upload_words:0,model_corners:0};
    var scenes=[],names={},maxFraction=0,maxSnapshotDifference=0,uploadHashes=[],sentinelLanes=[false,false,false,false],slot255Graphics=0;
    function compareBits(v,reference,label){insist(Number.isFinite(v)&&Number.isFinite(f64(reference)),label+' finite');insist(bits(v)===reference,label+' independent f64 bits');counts.exact_f64_words++;}
    frozen.scenes.forEach(function(scene,sceneIndex){
        insist(typeof scene.name==='string'&&scene.name.length>0&&scene.name.length<=128&&!names[scene.name],'scene name');names[scene.name]=true;
        var u=scene.uploads,h=u.header_words;insist(h.length===4&&word(h[0])===1&&word(h[3])===0,'header16');
        var n=word(h[1]),pn=word(h[2]);integer(n,3,1024,'vertex count');integer(pn,1,256,'palette count');
        insist(u.vertex_words.length===n*12&&u.static_words.length===n*8&&u.uniform_words.length===32,'exact source/static/uniform counts');
        integer(u.index_words.length,3,2048*3,'index count');insist(u.index_words.length%3===0,'triangle list');
        insist(u.palette_words.length===2&&scene.poses.length===2,'two poses');
        var rr=u.uniform_words.slice(0,16).map(f32),vp=u.uniform_words.slice(16).map(f32);
        rr.forEach(function(v,i){normalDomain(v,Math.pow(2,-16),i>=12?8:4,'renderer domain');});
        vp.forEach(function(v){normalDomain(v,Math.pow(2,-16),8,'VP domain');});
        rr.forEach(function(v){insist(Number.isInteger(v*8),'catalog renderer lattice2^-3');});vp.forEach(function(v){insist(Number.isInteger(v*Math.pow(2,23)),'catalog VP lattice2^-23');});
        insist(rr[3]===0&&rr[7]===0&&rr[11]===0&&rr[15]===1,'renderer affine row');
        var indices=u.index_words.map(word);indices.forEach(function(v){integer(v,0,n-1,'index range');});
        insist(indices.length===3,'bounded one-triangle positive catalog');
        insist(indices.indexOf(n-1)>=0,'draw really references last/partial-workgroup vertex');
        var vertices=[],attrs=[];
        for(var i=0;i<n;i++){
            var start=i*12,pos=u.vertex_words.slice(start,start+3).map(f32),ids=u.vertex_words.slice(start+4,start+8).map(word),weights=u.vertex_words.slice(start+8,start+12).map(f32),sum=0;
            insist(u.vertex_words[start+3]==='00000000','source padding');pos.forEach(function(v){normalDomain(v,Math.pow(2,-12),64,'source position domain');});
            weights.forEach(function(v,lane){integer(ids[lane],0,65535,'u16 index');insist(Number.isFinite(v)&&v>=0&&v<=1&&(v===0||v>=Math.pow(2,-16)),'weight domain');if(v>0)insist(ids[lane]<pn,'active palette index');if(v===0&&ids[lane]===65535)sentinelLanes[lane]=true;if(v>0&&ids[lane]===255&&indices.indexOf(i)>=0)slot255Graphics++;sum+=v;});
            insist(Math.abs(sum-1)<=1e-4,'unchanged actual-f32 weight sum');vertices.push({position:pos,indices:ids,weights:weights});
            var off=i*8;[2,3,7].forEach(function(c){insist(u.static_words[off+c]==='00000000','static canonical padding');});
            var uv=u.static_words.slice(off,off+2).map(f32),rgb=u.static_words.slice(off+4,off+7).map(f32);
            uv.forEach(function(v){insist(Number.isFinite(v)&&v>=0&&v<=1&&(v===0||v>=Math.pow(2,-8)),'UV range/lattice magnitude');});rgb.forEach(function(v){insist(Number.isFinite(v)&&v>=0&&v<=2&&(v===0||v>=Math.pow(2,-8)),'RGB range/lattice magnitude');});attrs.push({uv:uv,color:rgb});
        }
        var hashes={scene:scene.name,header:hash(rawWords(h)),vertices:hash(rawWords(u.vertex_words)),static_attributes:hash(rawWords(u.static_words)),indices:hash(rawWords(u.index_words)),uniform:hash(rawWords(u.uniform_words)),palettes:[]};
        counts.upload_words+=h.length+u.vertex_words.length+u.static_words.length+u.index_words.length+u.uniform_words.length;
        var prepared={name:scene.name,n:n,pn:pn,indices:indices,vertices:vertices,attrs:attrs,renderer:rr,vp:vp,poses:[],uploads:u,hashes:hashes};
        scene.poses.forEach(function(pose,poseIndex){
            insist(pose.name===(poseIndex===0?'A':'B'),'pose order');
            var words=u.palette_words[poseIndex];insist(words.length===pn*16,'exact palette count');hashes.palettes.push(hash(rawWords(words)));counts.upload_words+=words.length;
            var palette=[];
            for(var slot=0;slot<pn;slot++){
                var m=words.slice(slot*16,slot*16+16).map(f32);
                m.forEach(function(v,index){normalDomain(v,Math.pow(2,-12),index>=12?64:16,'palette domain');});
                insist(m[3]===0&&m[7]===0&&m[11]===0&&m[15]===1,'palette affine row');palette.push(m);
            }
            insist(pose.skin.length===n&&pose.world.length===n&&pose.clip.length===n&&pose.screens.length===n,'expected vertex inventory');
            var ps={skin:[],world:[],clip:[],screens:[],radius:[],samples:[],clear_pixels:pose.clear_pixels,frozen:pose,palette:palette};
            vertices.forEach(function(v,vi){
                var e=skin(palette,v.position,v.indices,v.weights),record=pose.skin[vi];
                ['xyz','s','t'].forEach(function(k){for(var c=0;c<3;c++){compareBits(e[k][c],record[k+'_bits'][c],scene.name+'/'+poseIndex+'/'+vi+'/'+k+'/'+c);near(e[k][c],record[k][c],'skin JSON rounding');}});
                var world=transform(rr,e.xyz).slice(0,3),clip=transform(vp,world),sc=screen(clip);
                vecNear(world,pose.world[vi],'world');vecNear(clip,pose.clip[vi],'clip');vecNear(sc,pose.screens[vi],'screen');
                world.forEach(function(v,c){compareBits(v,pose.world_bits[vi][c],'world exact bits');});clip.forEach(function(v,c){compareBits(v,pose.clip_bits[vi][c],'clip exact bits');});sc.forEach(function(v,c){compareBits(v,pose.screens_bits[vi][c],'screen exact bits');});
                world.forEach(function(v,c){maxSnapshotDifference=Math.max(maxSnapshotDifference,Math.abs(v-pose.world[vi][c]));});
                clip.forEach(function(v,c){maxSnapshotDifference=Math.max(maxSnapshotDifference,Math.abs(v-pose.clip[vi][c]));});
                ps.skin.push(e);ps.world.push(world);ps.clip.push(clip);ps.screens.push(sc);ps.radius.push(radius(rr,vp,e,world,clip));
            });
            var sc=indices.map(function(i){return ps.screens[i];}),r=indices.map(function(i){return ps.radius[i];}),worlds=indices.map(function(i){return ps.world[i];}),uvs=indices.map(function(i){return attrs[i].uv;}),colors=indices.map(function(i){return attrs[i].color;}),w=indices.map(function(i){return ps.clip[i][3];}),z=indices.map(function(i){return ps.clip[i][2]/ps.clip[i][3];});
            var rho=Math.max.apply(null,r.map(function(v){return length(v.screen);})),longest=0,minArea=Infinity,minAltitude=Infinity;
            indices.forEach(function(id){var c=ps.clip[id],rad=ps.radius[id],ndc=c[2]/c[3];insist(ps.world[id].every(function(v,component){return Math.abs(v)+rad.world[component]<=16;}),'referenced uncertain world bound');ps.skin[id].xyz.forEach(function(v,component){insist(Math.abs(v)-ps.skin[id].t[component]>=Math.pow(2,-8)&&Math.abs(v)+ps.skin[id].t[component]<=4,'referenced skin lattice interval');});insist(c[3]-rad.clip[3]>=1&&c[3]+rad.clip[3]<=8&&ndc-rad.ndcz>=0.05&&ndc+rad.ndcz<=0.95,'uncertain clip/depth domain');ps.screens[id].forEach(function(v,c){insist(v-rad.screen[c]>=4&&v+rad.screen[c]<=60,'uncertain screen box');});});
            for(var edge=0;edge<3;edge++)longest=Math.max(longest,length(delta(sc[edge],sc[(edge+1)%3]))+2*rho);
            for(var corner=0;corner<64;corner++){var area=Math.sign(det(sc))*det(cornerScreen(sc,r,corner))*0.5,alt=2*area/longest;insist(area>=100&&alt>=12,'all-corner triangle conditioning');minArea=Math.min(minArea,area);minAltitude=Math.min(minAltitude,alt);}
            var candidates=[],clear=[];
            for(var y=0;y<64;y++)for(var x=0;x<64;x++){
                var pixel=[x,y],p=[x+0.5,y+0.5],l=bary(sc,p),d=Infinity;
                for(var edgeIndex=0;edgeIndex<3;edgeIndex++)d=Math.min(d,distance(p,sc[edgeIndex],sc[(edgeIndex+1)%3]));
                if(d<2+rho)continue;
                if(l.every(function(v){return v>=0;}))candidates.push(at(pixel,sc,w,worlds,uvs,colors,z));else clear.push(pixel);
            }
            var samples=candidates.length<=256?candidates:Array.from({length:256},function(_,i){return candidates[Math.floor(i*candidates.length/256)];});
            integer(samples.length,32,256,'safe interior samples');exact(samples.map(function(s){return s.pixel;}),pose.samples.map(function(s){return s.pixel;}),'sample mask');exact(clear,pose.clear_pixels,'complete clear mask');
            var maxima=[0,0,0],maxAbs=[0,0,0],condition=1+64*longest/(2*minArea);
            samples.forEach(function(sample,si){
                var f=pose.samples[si];insist(f.triangle===0,'triangle id');vecNear(sample.lambda,f.lambda,'lambda');vecNear(sample.q,f.q,'perspective weights');
                ['world','uv_depth','color'].forEach(function(k){for(var c=0;c<3;c++){compareBits(sample[k][c],f[k+'_bits'][c],scene.name+'/'+poseIndex+'/'+si+'/'+k+'/'+c);near(sample[k][c],f[k][c],'sample JSON rounding');}});
                var maxError=[[0,0,0],[0,0,0],[0,0,0]];
                for(var box=0;box<512;box++){
                    var points=cornerScreen(sc,r,box&63),cw=w.map(function(v,i){return v+((box&(1<<(6+i)))===0?-r[i].clip[3]:r[i].clip[3]);}),v=at(sample.pixel,points,cw,worlds,uvs,colors,z);
                    insist(v.lambda.every(function(x){return x>=Math.pow(2,-8);})&&v.q.every(function(x){return x>=Math.pow(2,-8);}), 'corner sample coverage/convexity margin');
                    ['world','uv_depth','color'].forEach(function(k,pass){for(var c=0;c<3;c++)maxError[pass][c]=Math.max(maxError[pass][c],Math.abs(v[k][c]-sample[k][c]));});counts.model_corners++;
                }
                ['world','uv_depth','color'].forEach(function(k,pass){for(var c=0;c<3;c++){
                    var maxAttribute,attributeRadius=0;
                    if(pass===0){maxAttribute=Math.max.apply(null,worlds.map(function(v,i){return Math.abs(v[c])+r[i].world[c];}));attributeRadius=Math.max.apply(null,r.map(function(v){return v.world[c];}));}
                    else if(pass===1&&c===2){maxAttribute=Math.max.apply(null,z.map(Math.abs));attributeRadius=Math.max.apply(null,r.map(function(v){return v.ndcz;}));}
                    else if(pass===1)maxAttribute=Math.max.apply(null,uvs.map(function(v){return v[c];}));
                    else maxAttribute=Math.max.apply(null,colors.map(function(v){return v[c];}));
                    var bound=maxError[pass][c]+attributeRadius+G64*(1+maxAttribute)*condition+1e-10,fraction=bound/gate(pass,sample[k][c]);
                    insist(fraction<=0.5,'pre-GPU predicted fraction <=0.5');maxima[pass]=Math.max(maxima[pass],fraction);maxAbs[pass]=Math.max(maxAbs[pass],bound);maxFraction=Math.max(maxFraction,fraction);
                }});
                ps.samples.push(sample);
            });
            vecNear(maxima,pose.conditioning.per_pass_predicted_gate_fraction,'predicted fraction');vecNear(maxAbs,pose.conditioning.per_pass_predicted_absolute,'predicted absolute');near(minArea,pose.conditioning.minimum_corner_area,'minimum corner area');near(minAltitude,pose.conditioning.minimum_altitude_bound,'minimum altitude');near(rho,pose.conditioning.mask_vertex_motion_radius,'mask radius');
            counts.poses++;counts.vertices+=n;counts.skin_coordinates+=n*3;counts.samples+=samples.length;counts.raster_coordinates+=samples.length*9;counts.clear_pixels+=clear.length;prepared.poses.push(ps);
        });
        insist(hashes.palettes[0]!==hashes.palettes[1],'distinct A/B palette');scenes.push(prepared);uploadHashes.push(hashes);
    });
    var raster=frozen.scenes.length*4*3*64*64*16,positions=frozen.scenes.length*4*1024*16;
    insist(sentinelLanes.every(function(v){return v;})&&slot255Graphics>0,'all zero-weight65535 lanes and active graphics slot255');
    insist(frozen.plan.scene_count===frozen.scenes.length&&frozen.plan.frame_count===frozen.scenes.length*4&&frozen.plan.draw_count===frozen.scenes.length*12&&frozen.plan.raster_bytes===raster&&frozen.plan.position_bytes===positions&&frozen.plan.total_readback_bytes===raster+positions&&raster+positions<=4*1024*1024,'complete raw plan');
    var negativeControls=auditControls(frozen,scenes);
    return{frozen:frozen,scenes:scenes,summary:{task:'GPU-013',kind:'independent CPU-f64 reference audit; no GPU execution',pass:true,frozen_sha256:hash(loaded.raw),counts:counts,max_exact_bit_difference:0,max_json_snapshot_difference:maxSnapshotDifference,max_predicted_gate_fraction:maxFraction,zero_weight65535_all_lanes:sentinelLanes,active_graphics_slot255_influences:slot255Graphics,planned_raw_gpu_readback_bytes:raster+positions,negative_controls:negativeControls,upload_sha256:uploadHashes}};
}
module.exports={insist:insist,integer:integer,word:word,f32:f32,f64:f64,bits:bits,hash:hash,rawWords:rawWords,near:near,exact:exact,gate:gate,loadFrozen:loadFrozen,auditFrozen:auditFrozen,writeNewOwnD:writeNewOwnD};
if(require.main===module){insist(process.argv.length<=3,'Only optional own-D new output path supported');var result=auditFrozen(loadFrozen());if(process.argv[2])writeNewOwnD(process.argv[2],result.summary);console.log(JSON.stringify(result.summary));}
