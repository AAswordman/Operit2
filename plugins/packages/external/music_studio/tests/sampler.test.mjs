import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { load } from './helpers.mjs';
const {DspRuntime}=await load('web/audio/dsp-runtime.ts');
const {sampleBuffers}=await load('web/audio/samples.ts');
const {packClip}=await load('web/audio/adpcm.ts');
const {emptyProject}=await load('src/shared/model.ts');
const {demoProject}=await load('src/shared/composition.ts');
const {applyOperations}=await load('src/shared/operations.ts');
const {parseProject}=await load('src/shared/validation.ts');
const {makeTrack}=await load('src/shared/presets.ts');
const {default:screen}=await load('src/ui/screen.ts');
const module=await WebAssembly.compile(await readFile('resources/dsp/studio.wasm'));

function project(channels=2) {
  const p=emptyProject(), t=makeTrack('sub-bass');p.tracks=[t];
  const frames=12000;
  const wave=Float32Array.from({length:frames*channels},(_,i)=>
    .5*Math.sin(Math.floor(i/channels)*2*Math.PI*(i%channels?330:220)/24000));
  return applyOperations(p,[{type:'sample.load',trackId:t.id,sample:{
    name:'tone.wav',source:'user',frames,channels,data:Buffer.from(packClip(wave,channels)).toString('base64'),
    root:57,transpose:0,fine:0,mode:'gate',start:0,end:frames}}]);
}
function render(p,pitch=57,gate=48000,chunk=128) {
  const r=new DspRuntime(module,48000);
  r.load(p,false,sampleBuffers(p));r.api.note(0,pitch,.75,gate);
  const l=new Float32Array(48000),right=l.slice();
  for(let i=0;i<l.length;i+=chunk){
    const n=Math.min(chunk,l.length-i);r.api.render(n);
    l.set(r.left.subarray(0,n),i);right.set(r.right.subarray(0,n),i);
  }
  assert.ok(l.every(Number.isFinite)&&right.every(Number.isFinite));
  return {l,right};
}
const rms=x=>Math.sqrt(x.reduce((a,v)=>a+v*v,0)/x.length);
function pitch(x){
  let n=0;
  for(let i=1201;i<=6000;i++)if(x[i-1]<0&&x[i]>=0)n++;
  return n*10;
}
test('stereo sample rate conversion and note pitch, semitones and cents agree',()=>{
  const p=project(),normal=render(p);
  assert.equal(pitch(normal.l),220);assert.equal(pitch(normal.right),330);
  assert.deepEqual(normal,render(p,57,48000,17));
  assert.ok(rms(normal.l.slice(25000))===0);
  const high=render(p,69);
  assert.ok(rms(high.l.slice(13000))===0);
  const tuned=applyOperations(p,[{type:'sample.set',trackId:p.tracks[0].id,patch:{transpose:11,fine:100}}]);
  assert.deepEqual(render(tuned),high);
  assert.equal(p.tracks[0].sample.transpose,0);
  assert.deepEqual(parseProject(JSON.parse(JSON.stringify(tuned))),tuned);
});
test('one-shot, gated and crossfaded loop regions respect their boundaries',()=>{
  const p=project(1),t=p.tracks[0];t.synth.release=.02;
  Object.assign(t.sample,{start:2000,end:6000});
  const gated=render(p,57,1200);
  assert.ok(rms(gated.l.slice(2200))===0);
  t.sample.mode='once';
  const once=render(p,57,1200);
  assert.ok(rms(once.l.slice(3000,6000))>.01);
  assert.equal(rms(once.l.slice(8100)),0);
  t.sample.mode='loop';
  const loop=render(p);
  assert.deepEqual(loop.l,loop.right);
  assert.ok(rms(loop.l.slice(40000))>.01);
  assert.deepEqual(loop,render(p,57,48000,7));
  Object.assign(t.sample,{end:2032,transpose:24});
  render(p,105);
});
test('corrupt clip data, invalid edits and oversized projects are rejected atomically',()=>{
  const p=project(),t=p.tracks[0];
  for(const patch of [{end:t.sample.frames+1},{start:500,end:505},{root:-1},{mode:'hold'},{data:'AAAA'}])
    assert.throws(()=>applyOperations(p,[{type:'sample.set',trackId:t.id,patch}]));
  assert.throws(()=>parseProject({...p,tracks:[{...t,sample:{...t.sample,data:'x'}}]}));
  const q=emptyProject(); q.tracks=Array.from({length:16},()=>makeTrack('sample-grand'));
  assert.throws(()=>parseProject(q),/采样容量/);
  const other=applyOperations(p,[{type:'track.preset',trackId:t.id,preset:'fm-keys'}]);
  assert.equal(other.tracks[0].sample,undefined);
  assert.ok(t.sample.data);
});
test('Coda bank decodes once per instrument and project JSON carries references only',()=>{
  const p=demoProject('operit-coda'),clips=sampleBuffers(p);
  assert.equal(clips.filter(Boolean).length,6);
  for(const t of p.tracks.slice(0,6)){
    assert.equal(t.synth.engine,'sampler');assert.equal(t.sample.data,undefined);
  }
  assert.ok(clips.filter(Boolean).every(x=>rms(x)>.03));
  assert.ok(clips.reduce((n,x)=>n+(x?.length??0)/2,0)<270*1024);
});
test('Coda reproduces the FL stem balance after sample playback and effects',()=>{
  const p=parseProject(demoProject('operit-coda')),rate=44100;
  const runtime=new DspRuntime(module,rate),left=new Float32Array(128),right=left.slice();
  // Integrated stereo RMS relative to cello, and R/L in dB, over the original 89 seconds.
  const relative=[-7.5,-4.4,-15.8,-8.4,0,-2.8,-6.7,-12.4,-12.3];
  const balance=[-.4,-1.8,-5.1,2.1,1.3,1.8,-.6,.2,-1.2];
  const levels=p.tracks.map((track,i)=>{
    const solo={...p,tracks:[track]};
    runtime.load(solo,false,sampleBuffers(solo));
    runtime.playing=true;
    let l=0,r=0;
    for(let frame=0;frame<89*rate;frame+=128){
      runtime.process(left,right);
      for(let k=0;k<128&&frame+k<89*rate;k++){
        l+=left[k]**2;
        r+=right[k]**2;
      }
    }
    const pan=10*Math.log10(r/l);
    assert.ok(Math.abs(pan-balance[i])<1,track.name+' R/L '+pan+' dB');
    return 10*Math.log10(l+r);
  });
  levels.forEach((value,i)=>{
    const delta=value-levels[4];
    assert.ok(Math.abs(delta-relative[i])<1.5,p.tracks[i].name+' relative to cello '+delta+' dB');
  });
});
test('native audio picker requests capped bytes and returns no filesystem path',async()=>{
  let bridge,reply={cancelled:true};
  const ctx={createWebViewController:()=>({addJavascriptInterface(_n,b){bridge=b;}}),
    useRef:(_k,v)=>({current:v}),useEffect(){},useState:(_k,v)=>[v,()=>{}],
    UI:{Box:props=>({props}),Text:props=>({props})},openFilePicker:async options=>{
      assert.deepEqual(options.mimeTypes,['audio/*']);assert.equal(options.maxContentBytes,16*1024*1024);return reply;
    }};
  globalThis.ToolPkg={readResource:async()=>'/studio.html'};
  try{await screen(ctx).props.onLoad();}finally{delete globalThis.ToolPkg;}
  assert.equal(await bridge.pickAudio(),null);
  reply={cancelled:false,files:[{path:'/tmp/file',name:'note.wav',contentBase64:'AAAA',size:3}]};
  assert.deepEqual(await bridge.pickAudio(),{name:'note.wav',data:'AAAA'});
});
