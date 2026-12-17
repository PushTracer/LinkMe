import {test} from 'node:test';
import assert from 'node:assert/strict';
import {FrameWindow,watchVideo} from '../client/quality.mjs';

test('the clock starts on attach, never on invitation or local preview',()=>{
  const meter=new FrameWindow(1000);
  assert.deepEqual(meter.sample(1500),{firstMs:null,observed:0,fps:null,quiet:false});
  assert.equal(meter.record(1600),true);
  for (let i=1;i<5;i++) meter.record(1600+i*80);
  assert.deepEqual(meter.sample(2000),{firstMs:600,observed:5,fps:5,quiet:false});
  assert.equal(meter.sample(2999).fps,5);
  assert.equal(meter.sample(3000).fps,0);
  assert.equal(meter.sample(5920).quiet,true);
  assert.equal(meter.sample(10000).fps,null);
  meter.record(10001);
  assert.equal(meter.sample(10002).quiet,false);
});
test('unknown and regressed timestamps never become valid observations',()=>{
  for(const x of [-1,NaN,Infinity]) assert.throws(()=>new FrameWindow(x));
  const meter=new FrameWindow(1);
  assert.ok(!meter.record(0));
  assert.equal(meter.sample(1500).fps,null);
  assert.equal(meter.sample(1400),null);
  assert.ok(!meter.record(1200));
  assert.equal(meter.sample(1800).observed,0);
});
test('stopping, replacing the stream or releasing its view detaches callbacks',()=>{
  let token=0,at=10;
  const callbacks=new Map();
  const video={srcObject:{},
    requestVideoFrameCallback(cb){callbacks.set(++token,cb);return token;},
    cancelVideoFrameCallback(id){callbacks.delete(id);}
  };
  assert.equal(watchVideo({srcObject:{}}),null);
  const a=watchVideo(video,()=>at);
  const old=callbacks.get(token);callbacks.delete(token);
  at=60;old();
  assert.equal(a.sample().observed,1);
  video.srcObject={};
  assert.equal(a.sample(),null);
  assert.equal(callbacks.size,0);
  const b=watchVideo(video,()=>at);
  old();
  assert.equal(b.sample().observed,0);
  b.close();b.close();
  assert.equal(callbacks.size,0);
  assert.equal(b.sample(),null);
});
