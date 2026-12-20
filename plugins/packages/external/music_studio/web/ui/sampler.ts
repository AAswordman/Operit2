import { LIMITS, noteName, type Sample } from "../../src/shared/model";
import { SAMPLE_RATE } from "../../src/shared/samples";
import { base64 } from "../host";
import { packClip } from "../audio/adpcm";
import { clipPcm } from "../audio/samples";
import { escapeHtml } from "./layout";

function waveform(values: Float32Array, channels: number): string {
  const frames = values.length/channels, bars = 240;
  let path = "";
  for (let i=0; i<bars; i++) {
    const first = Math.floor(frames*i/bars), last = Math.max(first+1,Math.floor(frames*(i+1)/bars));
    let peak = 0;
    for (let j=first*channels; j<last*channels; j++) peak = Math.max(peak,Math.abs(values[j]));
    const h = Math.max(1,Math.round(peak*30));
    path += `M${i*2+1} ${32-h}v${2*h}`;
  }
  return `<div class="clip-wave"><svg viewBox="0 0 480 64" preserveAspectRatio="none" aria-hidden="true"><path stroke="currentColor" d="${path}"/></svg><i></i></div>`;
}
function mark(scope: HTMLElement, start: number, end: number, frames: number): void {
  const marker=scope.querySelector<HTMLElement>(".clip-wave i")!;
  marker.style.left=start/frames*100+"%";
  marker.style.right=(1-end/frames)*100+"%";
}
function keys(root: number): string {
  return Array.from({length:128},(_,i)=>`<option value="${i}" ${i===root?"selected":""}>${noteName(i)} · ${i}</option>`).join("");
}
const seconds=(frames:number)=>(frames/SAMPLE_RATE).toFixed(3);
export function samplerPanel(s:Sample, knob:(key:string,label:string,value:number,min:number,max:number,step:number,group:string)=>string):string {
  return `<section class="synth-section clip-panel">
    <div class="clip-row"><strong>${escapeHtml(s.name)}</strong><span>${s.channels===2?"立体声":"单声道"} · ${seconds(s.frames)} s</span></div>
    ${waveform(clipPcm(s),s.channels)}
    <div class="clip-row">
      <label>原音<select data-sample="root" aria-label="原音">${keys(s.root)}</select></label>
      <select data-sample="mode" aria-label="演奏方式">${[["gate","跟随音符"],["loop","循环延音"],["once","完整播放"]].map(([v,n])=>`<option value="${v}" ${s.mode===v?"selected":""}>${n}</option>`).join("")}</select>
    </div>
    <div class="parameters">
      ${knob("transpose","半音",s.transpose,-24,24,1,"sample")}
      ${knob("fine","音分",s.fine,-100,100,1,"sample")}
      ${knob("start","起点 · 秒",s.start/SAMPLE_RATE,0,(s.end-32)/SAMPLE_RATE,.001,"sample")}
      ${knob("end","终点 · 秒",s.end/SAMPLE_RATE,(s.start+32)/SAMPLE_RATE,s.frames/SAMPLE_RATE,.001,"sample")}
    </div>
    ${s.source==="grand"||s.source==="low"?'<small>Salamander Grand Piano · Alexander Holm · CC BY 3.0</small>':""}
  </section>`;
}
export function sampleValue(key:string,value:number,s:Sample):number {
  if (key==="start") return Math.min(s.end-32,Math.round(value*SAMPLE_RATE));
  if (key==="end") return Math.max(s.start+32,Math.min(s.frames,Math.round(value*SAMPLE_RATE)));
  return value;
}
export function markSample(scope:HTMLElement,s:Sample):void {
  mark(scope,s.start,s.end,s.frames);
}

export async function chooseAudio():Promise<{name:string;bytes:ArrayBuffer}|null> {
  if (window.MusicHost) {
    const file=await window.MusicHost.pickAudio();
    if(!file)return null;
    return {name:file.name,bytes:Uint8Array.from(atob(file.data),c=>c.charCodeAt(0)).buffer};
  }
  const file=await new Promise<File|null>(resolve=>{
    const input=document.createElement("input");
    input.type="file"; input.accept="audio/*,.wav,.flac,.mp3,.m4a,.ogg";
    input.onchange=()=>resolve(input.files?.[0]??null);
    input.oncancel=()=>resolve(null);
    input.click();
  });
  if(!file)return null;
  if(file.size>LIMITS.audioBytes)throw Error("请选择 16 MiB 以内的音频");
  return {name:file.name,bytes:await file.arrayBuffer()};
}

/** Discard everything outside the selected region before project storage. */
export async function selectClip(file:{name:string;bytes:ArrayBuffer},newTrack:boolean):Promise<{sample:Sample;place:boolean}|null> {
  let buffer:AudioBuffer;
  try { buffer=await new OfflineAudioContext(2,1,SAMPLE_RATE).decodeAudioData(file.bytes); }
  catch { throw Error("无法解码这段音频，请尝试 WAV 或 MP3"); }
  if(buffer.length<32||buffer.numberOfChannels>2)throw Error("请选择单声道或立体声音频，时长至少 2 毫秒");
  const name=file.name.trim().slice(0,120)||"我的采样", channels=buffer.numberOfChannels;
  const max=Math.min(buffer.length,LIMITS.sampleSeconds*SAMPLE_RATE);
  const dialog=document.createElement("dialog");
  dialog.className="sample-dialog";
  dialog.innerHTML=`<form method="dialog">
    <div class="clip-row"><strong>截取采样</strong><button value="cancel" aria-label="取消导入">×</button></div>
    <div class="clip-name">${escapeHtml(name)}</div>
    ${waveform(buffer.getChannelData(0),1)}
    <label>起点 <input id="clip-start" type="range" min="0" max="${buffer.length-32}" step="1" value="0"><output></output></label>
    <label>长度 <input id="clip-length" type="range" min="32" max="${max}" value="${max}" step="1"><output></output></label>
    <div class="clip-row"><label>原音<select id="clip-root">${keys(60)}</select></label><small></small></div>
    ${newTrack ? '<label><input type="checkbox" id="clip-place">在播放头位置添加一个原音音符</label>' : ""}
    <div class="clip-row"><button type="button" id="clip-listen">试听选区</button><button class="primary" value="save">导入采样</button></div>
  </form>`;
  document.body.append(dialog);
  const start=dialog.querySelector<HTMLInputElement>("#clip-start")!, length=dialog.querySelector<HTMLInputElement>("#clip-length")!;
  const listen=dialog.querySelector<HTMLButtonElement>("#clip-listen")!;
  let player:AudioBufferSourceNode|undefined, context:AudioContext|undefined;
  const stop=()=>{player?.stop();player=undefined;listen.textContent="试听选区";};
  const refresh=()=>{
    stop();
    const at=Number(start.value);
    length.max=String(Math.min(max,buffer.length-at));
    const frames=Number(length.value);
    mark(dialog,at,at+frames,buffer.length);
    start.nextElementSibling!.textContent=seconds(at)+" s";
    length.nextElementSibling!.textContent=seconds(frames)+" s";
    dialog.querySelector("small")!.textContent=`最长 ${LIMITS.sampleSeconds} 秒 · 约 ${Math.ceil(frames*channels/2/1024)} KiB`;
  };
  start.oninput=length.oninput=refresh;
  listen.onclick=()=>{
    if(player){stop();return;}
    context??=new AudioContext();
    void context.resume();
    const node=context.createBufferSource();node.buffer=buffer;node.connect(context.destination);
    node.onended=()=>{if(player===node){player=undefined;listen.textContent="试听选区";}};
    player=node;listen.textContent="停止试听";node.start(0,Number(start.value)/SAMPLE_RATE,Number(length.value)/SAMPLE_RATE);
  };
  try {
    refresh();dialog.showModal();
    await new Promise<void>(resolve=>{dialog.onclose=()=>resolve();});
    if(dialog.returnValue!=="save")return null;
    const frames=Number(length.value), at=Number(start.value), pcm=new Float32Array(frames*channels);
    for(let c=0;c<channels;c++){
      const x=buffer.getChannelData(c);
      for(let i=0;i<frames;i++)pcm[i*channels+c]=x[at+i];
    }
    const place=dialog.querySelector<HTMLInputElement>("#clip-place")?.checked??false;
    return {place,sample:{name,source:"user",frames,channels,root:Number(dialog.querySelector<HTMLSelectElement>("#clip-root")!.value),
      start:0,end:frames,mode:"gate",transpose:0,fine:0,data:base64(packClip(pcm,channels))}};
  } finally {stop();void context?.close();dialog.remove();}
}
