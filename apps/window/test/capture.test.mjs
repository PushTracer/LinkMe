import {test} from 'node:test';
import assert from 'node:assert/strict';
import {PrivatePreview,allowedWindow,release} from '../client/capture.mjs';
import {readMessage,pointerAt,videoRect,shortCode} from '../client/peer.mjs';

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
test('nothing sends while a preview is open and confirmation is one-shot',()=>{
  for(const kind of ['window','browser']){
    const stream=fake(kind);const track=stream.getTracks()[0];
    const d=new PrivatePreview(stream,()=>assert.fail('not cancelled'));
    assert.equal(d.stream,stream);assert.equal(track.readyState,'live');
    assert.equal(d.take(),stream);assert.equal(d.take(),null);
    assert.equal(track.onended,null);assert.equal(track.onmute,null);
    release(stream);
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
