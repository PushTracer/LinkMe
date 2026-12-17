import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {readRegion,RegionDraft,overlaySize} from '../client/region.mjs';
import {Peer,readMessage,pointerAt,videoRect} from '../client/peer.mjs';

const box={type:'region',epoch:4,x:.2,y:.3,right:.9,bottom:.85};
const parse=value=>readMessage(JSON.stringify(value));
function side(role){
  const sent=[],received=[];
  const peer=Object.create(Peer.prototype);
  Object.assign(peer,{role,visible:true,active:true,epoch:4,pc:{connectionState:'connected'},
    handlers:{lost:()=>assert.fail('unexpected close'),data:v=>received.push(v)}});
  const channel={readyState:'open',bufferedAmount:0,send:value=>sent.push(JSON.parse(value))};
  peer.attach(channel);
  return {peer,sent,received,push:v=>channel.onmessage({data:JSON.stringify(v)})};
}

test('only normalized, ordered corners and a current numeric epoch are accepted',()=>{
  assert.deepEqual(readRegion(box),box);
  assert.deepEqual(parse(box),box);
  for(const patch of [{epoch:0},{epoch:-3},{epoch:2.1},{epoch:1e23},{right:NaN},{bottom:Infinity},
    {x:-.1},{y:1.1},{right:1.0001},{bottom:-.5},{x:.91},{y:.9},{x:.8999},{bottom:.301},
    {x:'0.2'},{right:true},{payload:'extra'},{type:'unknown'}]){
    assert.equal(parse({...box,...patch}),null,JSON.stringify(patch));
  }
});
test('letterboxes, first corner and tiny areas stay local; reverse selections work',()=>{
  const draft=new RegionDraft(4,1280,720,0);
  const rect=videoRect(800,600,1280,720);
  assert.equal(pointerAt(rect,95,10),null);
  assert.equal(draft.pick(null),null);
  assert.equal(draft.corner,null);
  assert.equal(draft.pick(pointerAt(rect,720,457.5)),null);
  assert.equal(draft.pick({x:.898,y:.849}),null);
  assert.deepEqual(draft.pick({x:.2,y:.3}),box);
  assert.equal(draft.pick({x:.1,y:.15}),null);
  assert.equal(draft.usable(4,1280,720,5),false);
});
test('keyboard moves stay inside the video and cannot encode other commands',()=>{
  const draft=new RegionDraft(5,1280,720,0);
  assert.equal(draft.move('F11'),false);
  for(let i=0;i<18;i++){draft.move('ArrowLeft');draft.move('ArrowDown');}
  assert.deepEqual(draft.cursor,{x:0,y:1});
  assert.equal(draft.pick(draft.cursor),null);
  draft.move('ArrowRight');draft.move('ArrowUp');
  assert.deepEqual(draft.pick(draft.cursor),{type:'region',epoch:5,x:0,y:.95,right:.05,bottom:1});
});
test('a resized, replaced, expired or clock-reversed selection cannot be reused',()=>{
  for(const changed of [[5,800,400,103],[4,799,400,103],[4,800,401,103],
                         [4,800,400,20100],[4,800,400,99],[4,800,400,NaN]]){
    const draft=new RegionDraft(4,800,400,100);
    assert.equal(draft.usable(4,800,400,101),true);
    draft.pick({x:.1,y:.2});
    assert.equal(draft.usable(...changed),false);
    assert.equal(draft.usable(4,800,400,104),false);
    assert.equal(draft.pick({x:.7,y:.9}),null);
  }
});
test('only the viewer can send a box; only its visible matching host accepts it',()=>{
  const viewer=side('helper'),host=side('host');
  assert.equal(viewer.peer.send(box),true);
  assert.equal(host.peer.send(box),false);
  assert.equal(viewer.peer.send({...box,epoch:3}),false);
  assert.equal(viewer.peer.send({...box,action:'unsupported'}),false);
  assert.deepEqual(viewer.sent,[box]);
  for(const endpoint of [host,viewer]){
    endpoint.push({...box,epoch:3});endpoint.push(box);
    endpoint.peer.visible=false;endpoint.push(box);
    assert.equal(endpoint.peer.send(box),false);
    endpoint.peer.visible=true;endpoint.peer.active=false;endpoint.push(box);
    assert.equal(endpoint.peer.send(box),false);
  }
  assert.deepEqual(host.received,[box]);
  assert.deepEqual(viewer.received,[]);
});
test('outbound payloads are limited to recognized fields, even in legacy types',()=>{
  const {peer,sent}=side('helper');
  assert.ok(peer.send({type:'chat',body:'Example',extra:'discard'}));
  assert.ok(peer.send({type:'pointer',x:.4,y:.5,epoch:4,other:'discard'}));
  assert.equal(peer.send({type:'demo',epoch:4}),false);
  assert.deepEqual(sent,[{type:'chat',body:'Example'},{type:'pointer',x:.4,y:.5,epoch:4}]);
});

test('two percent is inclusive despite floating point subtraction',()=>{
  assert.ok(readRegion({...box,x:.28,y:.1,right:.3,bottom:.12}));
  assert.equal(readRegion({...box,x:.28,y:.1,right:.299999,bottom:.12}),null);
});
test('large, portrait and odd-sized sources keep the overlay bounded',()=>{
  assert.deepEqual(overlaySize(1280,720),{width:1280,height:720});
  assert.deepEqual(overlaySize(7680,4320),{width:1920,height:1080});
  assert.deepEqual(overlaySize(2160,3840),{width:1080,height:1920});
  const {width,height}=overlaySize(4277,3115);
  assert.equal(width,1920);
  assert.ok(Math.abs(height-3115/4277*width)<.501);
  for(const bad of [0,-1,Infinity,65536,NaN,3.5,'200']){
    assert.equal(overlaySize(bad,500),null);
    assert.equal(overlaySize(500,bad),null);
  }
});

test('desktop, browser and Android use the same sixteen outline fixtures',()=>{
  const url=new URL('../../../test-v2/region-vectors.txt',import.meta.url);
  const cases=readFileSync(url,'utf8').trim().split(/\r?\n/);
  assert.equal(cases.length,16);
  for(const line of cases){
    const [x,y,x2,y2,...want]=line.split(' ').map(n=>Number(n)/1000);
    const draft=new RegionDraft(1,720,400,0);
    assert.equal(draft.pick({x,y}),null);
    const box=draft.pick({x:x2,y:y2});
    if(!want.length)assert.equal(box,null);
    else assert.deepEqual([box.x,box.y,box.right,box.bottom],want);
  }
});
