// A passive feature inventory. Never request a permission, instantiate a peer,
// read device/clipboard data, inspect user-agent strings or send these flags.
const has=read=>{try{return typeof read()==='function';}catch{return false;}};
function yes(read){try{return read()===true;}catch{return false;}}
function pickerNotBlocked(scope){
  try{
    const policy=scope.document?.permissionsPolicy??scope.document?.featurePolicy;
    if(typeof policy?.allowsFeature!=='function')return true;
    if(typeof policy.features==='function'&&!policy.features().includes('display-capture'))return true;
    return policy.allowsFeature('display-capture')===true;
  }catch{return false;}
}
export function browserSupport(scope){
  const core=yes(()=>scope.isSecureContext)&&has(()=>scope.fetch)&&
    has(()=>scope.AbortSignal?.timeout)&&has(()=>scope.MediaStream)&&
    has(()=>scope.TextEncoder)&&has(()=>scope.crypto?.subtle?.digest)&&
    has(()=>scope.RTCPeerConnection)&&
    has(()=>scope.RTCPeerConnection.prototype?.setLocalDescription)&&
    has(()=>scope.RTCPeerConnection.prototype?.setRemoteDescription);
  const sender=core&&has(()=>scope.RTCPeerConnection.prototype?.addTransceiver)&&
    has(()=>scope.RTCPeerConnection.prototype?.createDataChannel)&&
    has(()=>scope.RTCRtpSender?.prototype?.replaceTrack);
  const demo=sender&&has(()=>scope.HTMLCanvasElement?.prototype?.captureStream);
  const picker=sender&&has(()=>scope.navigator?.mediaDevices?.getDisplayMedia)&&pickerNotBlocked(scope);
  const timing=has(()=>scope.HTMLVideoElement?.prototype?.requestVideoFrameCallback)&&
               has(()=>scope.HTMLVideoElement?.prototype?.cancelVideoFrameCallback);
  const copy=has(()=>scope.navigator?.clipboard?.writeText);
  const full=yes(()=>scope.document?.fullscreenEnabled)&&has(()=>scope.Element?.prototype?.requestFullscreen);
  const summary=!core?'needBrowser':!demo&&!picker?'viewerOnly':!picker?'demoOnly':!demo?'windowOnly':'interfacesPresent';
  return Object.freeze({core,demo,picker,timing,copy,full,host:demo||picker,viewer:core,summary});
}

export function hostHint(support){
  if(!support.host)return 'sourceMissing';
  if(!support.picker)return 'hostDemo';
  if(!support.demo)return 'hostWindow';
  return 'hostReady';
}
