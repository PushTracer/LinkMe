/** A user gesture opens the platform picker. Never request audio, camera or full desktop. */
export function chooseWindow() {
  return navigator.mediaDevices.getDisplayMedia({
    audio:false, systemAudio:'exclude', monitorTypeSurfaces:'exclude',
    selfBrowserSurface:'exclude', surfaceSwitching:'exclude',
    video:{displaySurface:'window',width:{ideal:1280},height:{ideal:720},frameRate:{ideal:15,max:24}}
  });
}
export function release(stream){
  for(const track of stream?.getTracks()??[]){
    track.onended=null;track.onmute=null;track.stop();
  }
}
export function allowedWindow(stream){
  const tracks=stream?.getTracks()??[];
  if(tracks.length!==1)return false;
  const [track]=tracks;
  return track.kind==='video'&&track.readyState==='live'&&!track.muted&&
    ['window','browser'].includes(track.getSettings?.().displaySurface);
}
const synthetic=new WeakSet();
export function tagSample(stream){synthetic.add(stream);return stream;}
function allowed(stream){
  if(!synthetic.has(stream))return allowedWindow(stream);
  const tracks=stream.getTracks();
  return tracks.length===1&&tracks[0].kind==='video'&&tracks[0].readyState==='live';
}
// Require a real frame in this draft's own player and time to review it.
// A quick second click while selecting the source must never publish it.
const REVIEW_MS=1000;

export class PrivatePreview {
  constructor(stream,onClose,expiresMs=30000,clock=()=>performance.now()){
    if(!allowed(stream)){release(stream);throw new Error('rejectedSurface');}
    this.source=synthetic.has(stream)?'demo':'screen';this.stream=stream;
    this.track=stream.getVideoTracks()[0];
    this.clock=clock;
    this.created=clock();
    if(!Number.isFinite(this.created)||this.created<0||
       !Number.isFinite(expiresMs)||expiresMs<=0||expiresMs>30000){
      release(stream);throw new Error('invalidDeadline');
    }
    this.expires=this.created+expiresMs;
    this.track.onended=this.track.onmute=()=>this.cancel();
    this.onClose=onClose;
    this.timer=setTimeout(()=>this.cancel(),expiresMs);
  }
  watch(player){
    if(!this.stream||this.player||player?.srcObject!==this.stream)return false;
    this.player=player;
    const presented=()=>{
      if(!this.playing())return;
      const now=this.clock();
      if(Number.isFinite(now)&&now>=this.created&&now<this.expires)this.first=now;
    };
    if(typeof player.requestVideoFrameCallback==='function' &&
       typeof player.cancelVideoFrameCallback==='function'){
      this.frame=player.requestVideoFrameCallback(presented);
    }else{
      // No frame callback: require local media playback and two paint turns.
      this.fallback=()=>{
        if(this.paint!=null||!this.playing())return;
        this.paint=requestAnimationFrame(()=>{
          this.paint=requestAnimationFrame(()=>{this.paint=null;presented();});
        });
      };
      player.addEventListener('playing',this.fallback);
      this.fallback();
    }
    return true;
  }
  playing(){
    const v=this.player;
    return !!this.stream&&v?.srcObject===this.stream&&!v.paused&&!v.ended&&
      !v.error&&v.readyState>=2&&v.videoWidth>0&&v.videoHeight>0;
  }
  ready(){
    const now=this.clock();
    return this.playing()&&allowed(this.stream)&&Number.isFinite(now)&&
      Number.isFinite(this.first)&&now>=this.first+REVIEW_MS&&now<this.expires;
  }
  take(){
    const now=this.clock();
    if(!this.stream||!allowed(this.stream)||!Number.isFinite(now)||
       now<this.created||now>=this.expires||
       (this.player&&this.player.srcObject!==this.stream)){
      this.cancel();return null;
    }
    if(!this.ready())return null;
    const stream=this.stream;
    this.detach();return stream;
  }
  detach(){
    clearTimeout(this.timer);
    if(this.frame!=null)this.player.cancelVideoFrameCallback(this.frame);
    if(this.fallback)this.player.removeEventListener('playing',this.fallback);
    if(this.paint!=null)cancelAnimationFrame(this.paint);
    this.track.onended=null;
    this.track.onmute=null;
    this.player=null;this.stream=null;this.first=null;
  }
  cancel(){
    if(!this.stream)return;
    const stream=this.stream;
    this.detach();release(stream);this.onClose();
  }
}
