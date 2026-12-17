import {test} from 'node:test';
import assert from 'node:assert/strict';
import {PrivatePreview,allowedWindow,release,previewInView} from '../client/capture.mjs';
import {Peer,readMessage,pointerAt,videoRect,shortCode} from '../client/peer.mjs';

function fake(surface='window',audio=false){
  const make=kind=>({kind,readyState:'live',muted:false,getSettings(){return {displaySurface:surface};},
    stop(){this.readyState='ended';this.stops=(this.stops??0)+1;}});
  const tracks=[make('video')];if(audio)tracks.push(make('audio'));
  return {getTracks:()=>tracks,getVideoTracks:()=>[tracks[0]]};
}
test('full monitors, unknown sources and tracks carrying audio fail closed',()=>{
  for(const stream of [fake('monitor'),fake(''),fake('window',true)]){
    assert.equal(allowedWindow(stream),false);
    assert.throws(()=>new PrivatePreview(stream,()=>{}),/rejectedSurface/);
    assert.ok(stream.getTracks().every(t=>t.readyState==='ended'));
  }
});
function playerFor(stream){
  let presented;
  return {
    srcObject:stream,readyState:2,videoWidth:640,videoHeight:360,
    paused:false,ended:false,error:null,isConnected:true,
    ownerDocument:{hidden:false,defaultView:{innerWidth:640,innerHeight:360},
      elementFromPoint(){return this.target;}},
    getBoundingClientRect(){return {left:0,top:0,width:640,height:360};},
    requestVideoFrameCallback(f){presented=f;return 0;},
    cancelVideoFrameCallback(id){assert.equal(id,0);this.cancelled=true;},
    present(){this.ownerDocument.target=this;presented();}
  };
}

test('only the rendered draft can be confirmed, once, after the review interval',()=>{
  for(const kind of ['window','browser']){
    let now=0;
    const stream=fake(kind), track=stream.getTracks()[0];
    const d=new PrivatePreview(stream,()=>assert.fail('not cancelled'),30000,()=>now);
    const player=playerFor(stream);
    assert.equal(d.take(),null);
    assert.equal(d.watch(playerFor(fake())),false);
    assert.ok(d.watch(player));
    assert.equal(d.watch(player),false);
    now=5000;assert.equal(d.take(),null);
    player.present();
    now=5999;assert.equal(d.take(),null);
    assert.equal(track.readyState,'live');
    now=6000;assert.ok(d.ready());
    assert.equal(d.take(),stream);assert.equal(d.take(),null);
    assert.equal(track.onended,null);assert.equal(track.onmute,null);
    assert.ok(player.cancelled);player.present();assert.equal(d.ready(),false);
    release(stream);
  }
});

test('missing frame, paused player or replaced source cannot be confirmed',()=>{
  for(const update of [{paused:true},{ended:true},{error:{}},{readyState:1},{videoWidth:0},{videoHeight:0}]){
    let now=0;
    const stream=fake(),player=playerFor(stream);
    const d=new PrivatePreview(stream,()=>{},30000,()=>now);
    d.watch(player);Object.assign(player,update);player.present();
    now=2000;assert.equal(d.ready(),false);assert.equal(d.take(),null);d.cancel();
    assert.equal(stream.getTracks()[0].stops,1);
  }
  let now=0,cleared=false;
  const stream=fake(),player=playerFor(stream);
  const d=new PrivatePreview(stream,()=>cleared=true,30000,()=>now);
  d.watch(player);player.present();now=1500;assert.ok(d.ready());
  player.srcObject=fake();
  assert.equal(d.take(),null);assert.ok(cleared);
  assert.equal(stream.getTracks()[0].stops,1);
  assert.equal(player.srcObject.getTracks()[0].readyState,'live');
});

test('a late frame, expiry or invalid clock never releases a stream to the peer',()=>{
  for(const next of [30001,30020,0,NaN,Infinity]){
    let now=1;
    const stream=fake();const player=playerFor(stream);
    const d=new PrivatePreview(stream,()=>{},30000,()=>now);
    d.watch(player);now=29900;player.present();now=next;
    assert.equal(d.take(),null);assert.equal(d.stream,null);
    assert.equal(stream.getTracks()[0].stops,1);
  }
});
test('native stop, mute and user dismissal all release and clear exactly once',()=>{
  for(const cause of ['onended','onmute','cancel']){
    const s=fake();const track=s.getTracks()[0];let count=0;
    const d=new PrivatePreview(s,()=>count++);
    if(cause==='cancel')d.cancel();else track[cause]();
    d.cancel();assert.equal(d.take(),null);assert.equal(track.stops,1);assert.equal(count,1);
  }
});
test('expiry revokes even without a browser callback',async()=>{
  const s=fake();let ended=false;
  const d=new PrivatePreview(s,()=>ended=true,10);
  await new Promise(r=>setTimeout(r,25));
  assert.ok(ended);assert.equal(d.take(),null);assert.equal(s.getTracks()[0].readyState,'ended');
});
test('markers map to content, never letterboxes; unsupported payloads rejected',()=>{
  const r=videoRect(900,600,1280,720);
  assert.deepEqual(pointerAt(r,450,300),{type:'pointer',x:0.5,y:0.5});
  assert.equal(pointerAt(r,450,3),null);
  assert.equal(pointerAt(r,Infinity,3),null);
  for(const m of [{type:'key'},{type:'command'},{type:'pointer',x:9,y:9},{type:'chat',body:'\u202e'}]){
    assert.equal(readMessage(JSON.stringify(m)),null);
  }
});
test('confirmation binds both peer fingerprints and the unique session',async()=>{
  const signal=n=>({sdp:'a=fingerprint:sha-256 '+Array(32).fill(n).join(':')+'\r\n'});
  const a=signal('A1'),b=signal('B2'),c=signal('C3');
  const code=await shortCode('one',a,b);
  assert.match(code,/^\d{8}$/);assert.notEqual(code,await shortCode('two',a,b));
  assert.notEqual(code,await shortCode('one',a,c));
  await assert.rejects(shortCode('one',{sdp:''},b),/bad-fingerprint/);
});

test('old or unnumbered media events cannot cross a stopped view',()=>{
  for(const kind of ['screen','demo','stop','pointer']){
    for(const epoch of [0,-1,undefined,0.5,Number.MAX_SAFE_INTEGER+1]){
      assert.equal(readMessage(JSON.stringify({type:kind,x:0.5,y:0.25,epoch})),null);
    }
    assert.equal(readMessage(JSON.stringify({type:kind,x:0.5,y:0.25,epoch:3})).epoch,3);
  }
});

test('legacy video fallback waits for playback, two paint turns and the same review time',()=>{
  const previous=[globalThis.requestAnimationFrame,globalThis.cancelAnimationFrame];
  let now=0,notify,next=0;
  const pending=new Map();
  globalThis.requestAnimationFrame=f=>{pending.set(++next,f);return next;};
  globalThis.cancelAnimationFrame=id=>pending.delete(id);
  const turn=()=>{const batch=[...pending.values()];pending.clear();for(const f of batch)f();};
  try{
    for(const cancelHalfway of [true,false]){
      now=0;
      const stream=fake(),player=playerFor(stream);
      player.ownerDocument.target=player;
      delete player.requestVideoFrameCallback;
      player.paused=true;
      player.addEventListener=(key,f)=>{assert.equal(key,'playing');notify=f;};
      player.removeEventListener=(key,f)=>{assert.equal(key,'playing');assert.equal(f,notify);notify=null;};
      const d=new PrivatePreview(stream,()=>{},30000,()=>now);
      assert.ok(d.watch(player));assert.equal(pending.size,0);
      player.paused=false;notify();turn();assert.equal(d.first,undefined);
      if(cancelHalfway){
        d.cancel();assert.equal(pending.size,0);assert.equal(notify,null);
        continue;
      }
      turn();assert.equal(d.first,0);assert.equal(d.take(),null);
      now=1000;assert.equal(d.take(),stream);assert.equal(notify,null);release(stream);
    }
  }finally{
    const names=['requestAnimationFrame','cancelAnimationFrame'];
    names.forEach((name,i)=>{if(previous[i]===undefined)delete globalThis[name];else globalThis[name]=previous[i];});
  }
});


test('preview visibility measures the image center, occlusion and zoom, not the bars',()=>{
  const player=playerFor(fake()),doc=player.ownerDocument,win=doc.defaultView;
  assert.equal(previewInView(player),false);
  doc.target=player;assert.equal(previewInView(player),true);
  player.getBoundingClientRect=()=>({left:0,top:0,width:640,height:800});
  win.innerHeight=380;assert.equal(previewInView(player),false);
  win.innerHeight=800;assert.equal(previewInView(player),true);
  win.visualViewport={width:640,height:200,offsetLeft:0,offsetTop:330};
  assert.equal(previewInView(player),true);
  win.visualViewport.offsetTop=490;assert.equal(previewInView(player),false);
  win.visualViewport.offsetTop=NaN;assert.equal(previewInView(player),false);
  delete win.visualViewport;
  for(const flag of ['hidden','isConnected']){
    player[flag]=flag==='hidden';assert.equal(previewInView(player),false);
    player[flag]=!player[flag];
  }
  doc.hidden=true;assert.equal(previewInView(player),false);
});

test('scrolling or pausing before one continuous second resets review, not the deadline',()=>{
  for(const reason of ['scroll','sticky','pause']){
    let now=0;
    const stream=fake(),player=playerFor(stream),doc=player.ownerDocument;
    const d=new PrivatePreview(stream,()=>{},30000,()=>now);
    d.watch(player);player.present();
    now=750;assert.equal(d.ready(),false);
    if(reason==='scroll')doc.defaultView.innerHeight=120;
    if(reason==='sticky')doc.target=null;
    if(reason==='pause')player.paused=true;
    now=2200;assert.equal(d.take(),null);assert.equal(d.reviewFrom,null);
    player.paused=false;doc.target=player;doc.defaultView.innerHeight=360;
    now=2800;assert.equal(d.ready(),false);
    now=3799;assert.equal(d.take(),null);now=3800;assert.ok(d.ready());
    doc.target=null;assert.equal(d.expires,30000);assert.equal(d.take(),stream);
    release(stream);
  }
});

test('paint gaps do not complete review, stale callbacks cannot retain a source',()=>{
  let now=0,scheduled=null;
  const stream=fake(),player=playerFor(stream),win=player.ownerDocument.defaultView;
  win.requestAnimationFrame=f=>{scheduled=f;return 0;};
  win.cancelAnimationFrame=id=>{assert.equal(id,0);scheduled=null;};
  const d=new PrivatePreview(stream,()=>{},30000,()=>now);
  d.watch(player);player.present();
  now=1100;scheduled();assert.equal(d.ready(),false);
  now=1250;scheduled();assert.equal(d.ready(),false);
  const delayed=scheduled;d.cancel();assert.equal(scheduled,null);
  delayed();assert.equal(scheduled,null);
  assert.equal(d.take(),null);assert.equal(stream.getTracks()[0].stops,1);
});

test('a draft cannot transfer consent to another track or surface class',()=>{
  for(const reason of ['replace','class','extra','disabled']){
    let now=0,closed=0;
    const stream=fake(),player=playerFor(stream),tracks=stream.getTracks();
    const previous=tracks[0],replacement=fake().getTracks()[0];
    const d=new PrivatePreview(stream,()=>closed++,30000,()=>now);
    d.watch(player);player.present();now=1200;assert.ok(d.ready());
    if(reason==='replace')tracks[0]=replacement;
    if(reason==='extra')tracks.push(replacement);
    if(reason==='class')previous.getSettings=()=>({displaySurface:'browser'});
    if(reason==='disabled')previous.enabled=false;
    assert.equal(d.ready(),false);assert.equal(d.take(),null);
    assert.equal(previous.stops,1);assert.equal(closed,1);
    if(tracks.includes(replacement))assert.equal(replacement.stops,1);
  }
});

test('stopping a changed stream also ends the originally transmitted track',()=>{
  const peer=Object.create(Peer.prototype),stream=fake();
  const [original]=stream.getTracks(),[other]=fake().getTracks();
  Object.assign(peer,{source:stream,sourceTrack:original,sourceSurface:'window'});
  assert.ok(peer.sourceBound());
  stream.getTracks()[0]=other;
  assert.equal(peer.sourceBound(),false);
  peer.clearMedia();peer.clearMedia();
  assert.equal(original.stops,1);assert.equal(other.stops,1);
  assert.equal(peer.source,null);assert.equal(peer.sourceTrack,null);
});
