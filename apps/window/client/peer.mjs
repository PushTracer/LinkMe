/** A single attended connection. No desktop input, camera, microphone or file I/O. */
import {isPoint,readRegion} from './region.mjs';
export const codeText=s=>s.replace(/[\s-]/g,'').toUpperCase();
export function remainingTime(ms) {
  const seconds=Math.max(0,Math.ceil(ms/1000));
  return [Math.floor(seconds/60),seconds%60].map(n=>String(n).padStart(2,'0')).join(':');
}
export const friendly=s=>(s.match(/.{1,4}/g)||[]).join(' ');
export function fingerprint(sdp){
  const fingerprints=new Set([...sdp.matchAll(/^a=fingerprint:sha-256 ((?:[0-9A-F]{2}:){31}[0-9A-F]{2})\r?$/gim)].map(m=>m[1].toUpperCase()));
  if(fingerprints.size!==1)throw new Error('bad-fingerprint');
  return [...fingerprints][0];
}
export async function shortCode(sid,offer,answer) {
  const material=['attended.1',sid,fingerprint(offer.sdp),fingerprint(answer.sdp)].join('|');
  const bytes=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(material));
  return String(new DataView(bytes).getUint32(0)%100000000).padStart(8,'0');
}
export function readMessage(text){
  if(typeof text!=='string'||text.length>2200)return null;
  let p;
  try{p=JSON.parse(text);}catch{return null;}
  if(!p||typeof p!=='object'||Array.isArray(p))return null;
  if(p.type==='chat'&&typeof p.body==='string'&&p.body.length<=400&&p.body.trim()&&!/[\p{Cc}\p{Cf}]/u.test(p.body))return {type:'chat',body:p.body};
  if(['ready','bye'].includes(p.type))return {type:p.type};
  if(!Number.isSafeInteger(p.epoch)||p.epoch<1)return null;
  if(p.type==='pointer'&&isPoint(p))return {type:'pointer',x:p.x,y:p.y,epoch:p.epoch};
  if(p.type==='region')return readRegion(p);
  if(['stop','screen','demo'].includes(p.type))return {type:p.type,epoch:p.epoch};
  return null;
}
function completeIce(pc){
  if(pc.iceGatheringState==='complete')return Promise.resolve();
  return new Promise((resolve,reject)=>{
    const finish=err=>{clearTimeout(timer);pc.removeEventListener('icegatheringstatechange',test);err?reject(err):resolve();};
    const test=()=>{if(pc.iceGatheringState==='complete')finish();};
    const timer=setTimeout(()=>finish(new Error('ice-timeout')),9000);
    pc.addEventListener('icegatheringstatechange',test);
  });
}
// A MediaStream is mutable. Consent belongs to the reviewed track and
// surface class, not to whatever happens to be in that container later.
export function sameSource(stream,track,surface){
  const tracks=stream?.getTracks()??[];
  return tracks.length===1&&!!track&&tracks[0]===track&&
    track.kind==='video'&&track.enabled!==false&&track.readyState==='live'&&
    track.getSettings?.().displaySurface===surface;
}
export function stopSource(stream,original){
  const tracks=new Set(stream?.getTracks()??[]);
  if(original)tracks.add(original);
  for(const track of tracks){
    track.onended=null;track.onmute=null;track.stop();
  }
}
export class Peer {
  constructor(role,handlers) {
    this.role=role;this.handlers=handlers;this.epoch=0;this.visible=false;
    this.pc=new RTCPeerConnection({iceServers:[],bundlePolicy:'max-bundle'});
    this.pc.onconnectionstatechange=()=>{
      if(this.closed)return;
      if(this.pc.connectionState==='failed'||this.pc.connectionState==='closed')this.handlers.lost();
      if(this.pc.connectionState==='disconnected')this.handlers.lost();
    };
    this.pc.ontrack=e=>{
      if(this.role!=='helper'||e.track.kind!=='video'||this.incoming){e.track.stop();this.handlers.lost();return;}
      this.incoming=e.track;
    };
    this.pc.ondatachannel=e=>{if(this.role!=='helper'||this.channel||e.channel.label!=='assist.1'){e.channel.close();this.handlers.lost();}else this.attach(e.channel);};
    if(role==='host'){
      this.sender=this.pc.addTransceiver('video',{direction:'sendonly'}).sender;
      this.attach(this.pc.createDataChannel('assist.1',{ordered:true}));
    }
  }
  attach(ch){
    this.channel=ch;
    ch.onclose=()=>{if(!this.closed)this.handlers.lost();};
    ch.onerror=()=>{if(!this.closed)this.handlers.lost();};
    this.windowAt=performance.now();this.rate=0;
    ch.onmessage=e=>{
      const now=performance.now();
      if(now-this.windowAt>1000){this.windowAt=now;this.rate=0;}
      if(++this.rate>40){this.handlers.lost();return;}
      const p=readMessage(e.data);
      if(!p)return;
      if(p.type==='bye'){this.handlers.lost();return;}
      if(p.type==='ready'){this.remoteReady=true;return;}
      if(!this.active)return;
      if(['screen','demo','stop'].includes(p.type)&&this.role!=='helper')return;
      if((p.type==='pointer'||p.type==='region')&&
         (this.role!=='host'||!this.visible||this.epoch!==p.epoch))return;
      if(p.type==='screen'||p.type==='demo'){
        if(p.epoch<=this.epoch||this.visible)return;
        this.epoch=p.epoch;this.visible=true;
      }
      if(p.type==='stop'){
        if(p.epoch!==this.epoch||!this.visible)return;
        this.visible=false;
      }
      this.handlers.data(p);
    };
  }
  get ready(){return !this.closed&&this.channel?.readyState==='open'&&this.pc.connectionState==='connected';}
  async local(){
    await this.pc.setLocalDescription();await completeIce(this.pc);
    const {type,sdp}=this.pc.localDescription;
    if(!/^a=candidate:/m.test(sdp))throw new Error('ice-timeout');
    fingerprint(sdp);return {type,sdp};
  }
  async remote(signal){
    fingerprint(signal.sdp);
    await this.pc.setRemoteDescription(signal);
  }
  async verification(sid){
    const {localDescription:l,remoteDescription:r}=this.pc;
    return this.role==='host'?shortCode(sid,l,r):shortCode(sid,r,l);
  }
  activate(){if(this.active||!this.ready)return;this.active=true;this.send({type:'ready'});}
  send(value){
    if(!this.ready||!this.active||this.channel.bufferedAmount>32768)return false;
    try{
      const payload=readMessage(JSON.stringify(value));
      if(!payload)return false;
      if((payload.type==='pointer'||payload.type==='region')&&
         (this.role!=='helper'||!this.visible||payload.epoch!==this.epoch))return false;
      if(['screen','demo','stop'].includes(payload.type)&&
         (this.role!=='host'||payload.epoch!==this.epoch))return false;
      // Only the allowlisted representation crosses this connection.
      this.channel.send(JSON.stringify(payload));return true;
    }catch{return false;}
  }
  sourceBound(){
    return sameSource(this.source,this.sourceTrack,this.sourceSurface);
  }
  clearMedia(){
    const stream=this.source,track=this.sourceTrack;
    this.source=null;this.sourceTrack=null;this.sourceSurface=null;
    stopSource(stream,track);
    if(this.cancelDemo)this.cancelDemo();
    this.cancelDemo=null;
  }
  async publish(stream,kind){
    if(this.closed||!this.active||this.role!=='host'||!this.remoteReady){stream.getTracks().forEach(t=>t.stop());throw new Error('permission');}
    const [track]=stream.getVideoTracks();
    if(!track||stream.getTracks().length!==1){stream.getTracks().forEach(t=>t.stop());throw new Error('track');}
    if("contentHint" in track)track.contentHint="detail";
    this.source=stream;this.sourceTrack=track;
    this.sourceSurface=track.getSettings?.().displaySurface;
    track.onended=()=>this.handlers.stopped();
    if(kind==='screen')track.onmute=()=>this.handlers.stopped();
    try{
      await this.sender.replaceTrack(track);
      if(this.closed||this.source!==stream||!this.sourceBound())throw new Error('ended');
      if(!this.send({type:kind,epoch:++this.epoch}))throw new Error('ended');
      this.visible=true;
    }catch(e){this.clearMedia();throw e;}
  }
  async stop(){
    this.clearMedia();
    if(!this.closed&&this.sender){
      if(this.visible&&!this.send({type:'stop',epoch:this.epoch})){this.handlers.lost();return;}
      this.visible=false;
      try{await this.sender.replaceTrack(null);}catch{this.handlers.lost();}
    }
  }
  close(){
    if(this.closed)return;
    this.send({type:'bye'});this.closed=true;this.active=false;
    this.clearMedia();this.incoming?.stop();this.channel?.close();this.pc.close();
  }
}
// Marker coordinates are normalized to the *rendered frame*, not its letterbox.
export function videoRect(width,height,vw,vh){
  if(![width,height,vw,vh].every(x=>Number.isFinite(x)&&x>0))return null;
  const scale=Math.min(width/vw,height/vh),w=vw*scale,h=vh*scale;
  return {left:(width-w)/2,top:(height-h)/2,w,h};
}
export function pointerAt(rect,x,y){
  if(!rect||!Number.isFinite(x)||!Number.isFinite(y)||x<rect.left||y<rect.top||x>rect.left+rect.w||y>rect.top+rect.h)return null;
  return {type:'pointer',x:(x-rect.left)/rect.w,y:(y-rect.top)/rect.h};
}
export function sample(peer,en){
  const c=document.createElement('canvas');c.width=1280;c.height=720;
  const ctx=c.getContext('2d');const start=performance.now();
  const draw=()=>{
    const t=(performance.now()-start)/1000;
    ctx.fillStyle='#143c38';ctx.fillRect(0,0,1280,720);
    ctx.fillStyle='#bcf9a4';ctx.font='600 26px sans-serif';ctx.fillText(en?'LOCAL TEST • NO DESKTOP CONTENT':'本机测试画面 · 不含真实桌面',76,90);
    ctx.fillStyle='#f2fff8';ctx.font='bold 70px sans-serif';ctx.fillText(en?'Shared canvas':'协作测试板',74,207);
    ctx.font='500 29px sans-serif';ctx.fillText(en?'Click any point in the viewing window to mark it.':'试试在观看端点击画面，在分享端查看标记。',78,272);
    for(let j=0;j<3;j++){
      ctx.strokeStyle=['#b5f495','#3daa97','#e1c093'][j];ctx.lineWidth=6;
      ctx.beginPath();for(let i=0;i<1130;i+=3){const y=455+Math.sin(i/136+t*1.2+j*.8)*79+Math.cos(i/49+t*.6+j)*25;ctx.lineTo(75+i,y);}ctx.stroke();
    }
    ctx.fillStyle='#feffff';ctx.font='600 29px monospace';ctx.fillText('LIVE   '+t.toFixed(1)+' s',75,642);
  };
  draw();const stream=c.captureStream(12);const id=setInterval(draw,80);peer.cancelDemo=()=>clearInterval(id);
  return stream;
}
