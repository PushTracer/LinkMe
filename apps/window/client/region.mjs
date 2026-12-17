// Pure geometry in normalized video coordinates. This is a short-lived
// annotation only: there is no device cursor, operating system input or file I/O.
export const isPoint=p=>!!p&&[p.x,p.y].every(v=>Number.isFinite(v)&&v>=0&&v<=1);
const clamp=x=>Math.max(0,Math.min(1,Math.round(x*1000)/1000));
const ttl=20000;
const size=0.02;
// A 4K or 8K source should not require a second full-sized video bitmap.
// Match object-fit: contain, with a bounded transparent drawing surface.
export function overlaySize(width,height){
  if(![width,height].every(v=>Number.isSafeInteger(v)&&v>0&&v<=65535))return null;
  const scale=Math.min(1,1920/width,1920/height);
  return {width:Math.max(1,Math.round(width*scale)),height:Math.max(1,Math.round(height*scale))};
}
export function readRegion(value){
  if(!value||value.type!=='region'||Object.keys(value).length!==6||
     !Number.isSafeInteger(value.epoch)||value.epoch<1)return null;
  const {x,y,right,bottom,epoch}=value;
  if(!isPoint({x,y})||!isPoint({x:right,y:bottom})||
     right-x+Number.EPSILON<size||bottom-y+Number.EPSILON<size)return null;
  return {type:'region',x,y,right,bottom,epoch};
}
// Only the completed box is shared. A first tap or an arrow key is local.
export class RegionDraft {
  constructor(epoch,width,height,now){
    if(!Number.isSafeInteger(epoch)||epoch<1||![width,height].every(v=>Number.isInteger(v)&&v>0)||
       !Number.isFinite(now)||now<0)throw new RangeError('invalid local region');
    this.epoch=epoch;this.width=width;this.height=height;this.start=now;
    this.cursor={x:0.5,y:0.5};this.corner=null;this.done=false;
  }
  usable(epoch,width,height,now){
    if(!(epoch===this.epoch&&width===this.width&&height===this.height&&
         Number.isFinite(now)&&now>=this.start&&now<this.start+ttl))this.done=true;
    return !this.done;
  }
  move(key){
    if(this.done)return false;
    const {x,y}=this.cursor;
    if(key==='ArrowLeft')this.cursor={x:clamp(x-.05),y};
    else if(key==='ArrowRight')this.cursor={x:clamp(x+.05),y};
    else if(key==='ArrowUp')this.cursor={x,y:clamp(y-.05)};
    else if(key==='ArrowDown')this.cursor={x,y:clamp(y+.05)};
    else return false;
    return true;
  }
  pick(p){
    if(this.done||!isPoint(p))return null;
    this.cursor={x:p.x,y:p.y};
    if(!this.corner){this.corner=this.cursor;return null;}
    const rect=readRegion({type:'region',epoch:this.epoch,
      x:Math.min(p.x,this.corner.x),y:Math.min(p.y,this.corner.y),
      right:Math.max(p.x,this.corner.x),bottom:Math.max(p.y,this.corner.y)});
    if(rect)this.done=true;
    return rect;
  }
}
