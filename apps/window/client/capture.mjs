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
export class PrivatePreview{
  constructor(stream,onClose,expiresMs=30000){
    if(!allowed(stream)){release(stream);throw new Error('rejectedSurface');}
    this.source=synthetic.has(stream)?'demo':'screen';this.stream=stream;
    this.track=stream.getVideoTracks()[0];
    this.expires=performance.now()+expiresMs;
    this.track.onended=this.track.onmute=()=>this.cancel();
    this.onClose=onClose;
    this.timer=setTimeout(()=>this.cancel(),expiresMs);
  }
  take(){
    if(!this.stream||!allowed(this.stream)||performance.now()>=this.expires){
      this.cancel();return null;
    }
    const stream=this.stream;
    this.detach();return stream;
  }
  detach(){
    clearTimeout(this.timer);
    this.track.onended=null;
    this.track.onmute=null;
    this.stream=null;
  }
  cancel(){
    if(!this.stream)return;
    const stream=this.stream;
    this.detach();release(stream);this.onClose();
  }
}
