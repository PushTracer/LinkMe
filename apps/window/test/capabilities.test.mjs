import {test} from 'node:test';
import assert from 'node:assert/strict';
import {browserSupport,hostHint} from '../client/capabilities.mjs';

function synthetic(){
  const called=[];
  const method=()=>{called.push('unsafe');throw new Error('must not execute');};
  function Session(){called.push('peer');}
  Session.prototype={setLocalDescription:method,setRemoteDescription:method,
    createDataChannel:method,addTransceiver:method};
  const scope={
    isSecureContext:true,fetch:method,AbortSignal:{timeout:method},
    MediaStream:method,TextEncoder:method,crypto:{subtle:{digest:method}},
    RTCPeerConnection:Session,RTCRtpSender:{prototype:{replaceTrack:method}},
    HTMLCanvasElement:{prototype:{captureStream:method}},
    navigator:{mediaDevices:{getDisplayMedia:method,getUserMedia:method,enumerateDevices:method},
      clipboard:{writeText:method,readText:method},permissions:{query:method}},
    HTMLVideoElement:{prototype:{requestVideoFrameCallback:method,cancelVideoFrameCallback:method}},
    Element:{prototype:{requestFullscreen:method}},
    document:{fullscreenEnabled:true,permissionsPolicy:{allowsFeature:f=>f==='display-capture'}}
  };
  return {scope,called};
}

test('passive inspection never starts a session, reads a clipboard or asks permission',()=>{
  const {scope,called}=synthetic();
  const result=browserSupport(scope);
  assert.deepEqual(result,{core:true,demo:true,picker:true,timing:true,copy:true,
    full:true,host:true,viewer:true,summary:'interfacesPresent'});
  assert.ok(Object.isFrozen(result));
  assert.equal(hostHint(result),'hostReady');
  assert.deepEqual(called,[]);
});

test('missing connection primitives stop both roles before an invitation',()=>{
  for(const field of ['isSecureContext','fetch','AbortSignal','TextEncoder','crypto',
    'RTCPeerConnection','MediaStream']){
    const {scope,called}=synthetic();
    delete scope[field];
    const result=browserSupport(scope);
    assert.equal(result.summary,'needBrowser',field);
    assert.ok(!result.viewer&&!result.host&&!result.demo&&!result.picker);
    assert.deepEqual(called,[]);
  }
});

test('viewing does not require a display picker or sending a track',()=>{
  const {scope,called}=synthetic();
  delete scope.RTCRtpSender;
  const result=browserSupport(scope);
  assert.ok(result.viewer&&!result.host);
  assert.equal(result.summary,'viewerOnly');
  assert.equal(hostHint(result),'sourceMissing');
  assert.deepEqual(called,[]);
});

test('blocked chooser uses synthetic content; absent canvas never auto-opens the chooser',()=>{
  const {scope,called}=synthetic();
  scope.document.permissionsPolicy.allowsFeature=()=>false;
  const demo=browserSupport(scope);
  assert.ok(demo.demo&&!demo.picker&&demo.host);
  assert.equal(demo.summary,'demoOnly');
  assert.equal(hostHint(demo),'hostDemo');
  delete scope.HTMLCanvasElement;
  assert.equal(browserSupport(scope).summary,'viewerOnly');
  delete scope.document.permissionsPolicy;
  const picker=browserSupport(scope);
  assert.ok(!picker.demo&&picker.picker&&picker.host);
  assert.equal(picker.summary,'windowOnly');
  assert.equal(hostHint(picker),'hostWindow');
  assert.deepEqual(called,[]);
});

test('unavailable optional interfaces and throwing getters never look like grant failures',()=>{
  const {scope,called}=synthetic();
  const throws=()=>{throw new Error('blocked');};
  Object.defineProperty(scope.navigator,'mediaDevices',{get:throws});
  Object.defineProperty(scope.navigator,'clipboard',{get:throws});
  delete scope.HTMLVideoElement.prototype.cancelVideoFrameCallback;
  scope.document.fullscreenEnabled=false;
  const result=browserSupport(scope);
  assert.ok(result.host&&result.viewer&&result.demo);
  assert.ok(!result.copy&&!result.timing&&!result.full&&!result.picker);
  assert.deepEqual(called,[]);
});
