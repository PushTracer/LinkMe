import {videoRect,sameSource,stopSource} from './peer.mjs';

/** A user gesture opens the platform picker. Never request audio, camera or full desktop. */
export function chooseWindow() {
  return navigator.mediaDevices.getDisplayMedia({
    audio:false, systemAudio:'exclude', monitorTypeSurfaces:'exclude',
    selfBrowserSurface:'exclude', surfaceSwitching:'exclude',
    video:{displaySurface:'window',width:{ideal:1280},height:{ideal:720},frameRate:{ideal:15,max:24}}
  });
}
export function release(stream){stopSource(stream);}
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

// Measure the actual object-fit: contain image, not the surrounding bars.
// The center must be exposed (including sticky controls), with at least
// half of each dimension inside the visual viewport. This is a presentation
// check only; it cannot determine whether a person actually looked at it.
export function previewInView(video){
  const doc=video?.ownerDocument,win=doc?.defaultView;
  if(!win||doc.hidden||video.hidden||!video.isConnected)return false;
  const box=video.getBoundingClientRect();
  const rect=videoRect(box.width,box.height,video.videoWidth,video.videoHeight);
  if(!rect)return false;
  const left=box.left+rect.left,top=box.top+rect.top;
  const vx=win.visualViewport;
  const {offsetLeft:x,offsetTop:y,width,height}=vx??{
    offsetLeft:0,offsetTop:0,width:win.innerWidth,height:win.innerHeight
  };
  const cx=left+rect.w/2,cy=top+rect.h/2;
  if(![left,top,x,y,width,height,cx,cy].every(Number.isFinite))return false;
  return Math.min(x+width,left+rect.w)-Math.max(x,left)>=rect.w/2&&
    Math.min(y+height,top+rect.h)-Math.max(y,top)>=rect.h/2&&
    doc.elementFromPoint(cx,cy)===video;
}

export class PrivatePreview {
  constructor(stream,onClose,expiresMs=30000,clock=()=>performance.now()){
    if(!allowed(stream)){release(stream);throw new Error('rejectedSurface');}
    this.source=synthetic.has(stream)?'demo':'screen';this.stream=stream;
    this.track=stream.getVideoTracks()[0];
    this.surface=this.track.getSettings?.().displaySurface;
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
      if(!Number.isFinite(now)||now<this.created||now>=this.expires||Number.isFinite(this.first))return;
      this.first=now;
      const view=player.ownerDocument?.defaultView;
      const observe=()=>{
        this.reviewPaint=null;
        if(!this.stream)return;
        this.review(this.clock());
        if(!this.reviewed&&view?.requestAnimationFrame)
          this.reviewPaint=view.requestAnimationFrame(observe);
      };
      observe();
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
  bound(){return sameSource(this.stream,this.track,this.surface)&&allowed(this.stream);}
  playing(){
    const v=this.player;
    return !!this.stream&&v?.srcObject===this.stream&&!v.paused&&!v.ended&&
      !v.error&&v.readyState>=2&&v.videoWidth>0&&v.videoHeight>0;
  }
  review(now){
    if(!this.playing()||!this.bound()||!Number.isFinite(now)||
       !Number.isFinite(this.first)||now<this.first||now>=this.expires||
       this.player.ownerDocument?.hidden){
      this.reviewFrom=null;
      return false;
    }
    // A completed review still permits scrolling to the action row. Before
    // that point, partial views may not be stitched together across gaps.
    if(this.reviewed)return true;
    if(!previewInView(this.player)){
      this.reviewFrom=null;
      return false;
    }
    if(this.reviewFrom==null||now<this.lastSample||
       (this.player.ownerDocument.defaultView.requestAnimationFrame&&now-this.lastSample>300))
      this.reviewFrom=now;
    this.lastSample=now;
    this.reviewed=now-this.reviewFrom>=REVIEW_MS;
    return this.reviewed;
  }
  ready(){return this.review(this.clock());}
  take(){
    const now=this.clock();
    if(!this.bound()||!Number.isFinite(now)||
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
    if(this.reviewPaint!=null)this.player.ownerDocument.defaultView.cancelAnimationFrame(this.reviewPaint);
    if(this.frame!=null)this.player.cancelVideoFrameCallback(this.frame);
    if(this.fallback)this.player.removeEventListener('playing',this.fallback);
    if(this.paint!=null)cancelAnimationFrame(this.paint);
    this.track.onended=null;
    this.track.onmute=null;
    this.player=null;this.stream=null;this.first=null;this.reviewFrom=null;this.reviewed=false;
  }
  cancel(){
    if(!this.stream)return;
    const stream=this.stream;
    this.detach();stopSource(stream,this.track);this.onClose();
  }
}
