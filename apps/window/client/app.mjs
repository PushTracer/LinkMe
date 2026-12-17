import {chooseWindow,PrivatePreview,release,allowedWindow,tagSample} from './capture.mjs';
import {Peer,remainingTime,codeText,friendly,videoRect,pointerAt,sample} from './peer.mjs';
import {words} from './locale.mjs';
import {watchVideo} from './quality.mjs';

const $=id=>document.getElementById(id);
const show=(id,on)=>{$(id).hidden=!on;};
const put=(id,value)=>{if($(id).textContent!==value)$(id).textContent=value;};
const time=remainingTime;
let session=null,busy=false,uiEn=false,noticeKey='';
try{uiEn=localStorage.getItem('language')==='en';}catch{/* optional */}
let t=words(uiEn);
function notify(key=''){
  noticeKey=key;show('notice',!!key);put('notice',key?t(key):'');
}
function language(){
  t=words(uiEn);document.documentElement.lang=uiEn?'en':'zh-CN';
  document.title=t('title');put('lang',uiEn?'中文':'EN');
  $('lang').lang=uiEn?'zh-CN':'en';$('name').placeholder=t('defaultName');
  for(const e of document.querySelectorAll('[data-t]'))e.textContent=t(e.dataset.t);
  if(session)render(session);
}
$('lang').onclick=()=>{
  uiEn=!uiEn;try{localStorage.setItem('language',uiEn?'en':'zh');}catch{/* optional */}
  language();notify(noticeKey);
};
language();

async function api(action,body={},token,keepalive=false){
  const headers={'Content-Type':'application/json'};
  if(token)headers.Authorization='Bearer '+token;
  const response=await fetch('/api/'+action,{
    method:'POST',headers,body:JSON.stringify(body),credentials:'omit',redirect:'error',
    cache:'no-store',referrerPolicy:'no-referrer',keepalive,signal:AbortSignal.timeout(10000)
  });
  const data=await response.json();if(!response.ok)throw new Error(data.error);return data;
}
function isCurrent(s){return session===s&&!s.closed;}
function previewAction(s){
  const draft=s.draft;
  if(!draft||!isCurrent(s))return;
  const ready=draft.ready()&&!document.hidden;
  $('publish').disabled=!ready;
  put('publish',t(ready?(draft.source==='demo'?'publishDemo':'publish'):
    Number.isFinite(draft.first)?'checkDraft':'waitDraft'));
}
function clearPlayback(s){
  s.observer?.close();s.observer=null;
  for(const id of ['firstFrame','observedFrames','renderRate'])put(id,'');
  $('qualityPanel').open=false;show('qualityPanel',false);show('playbackNote',false);
  delete $('liveBadge').dataset.playback;
  put('playbackNote','');put('liveBadge','');s.canMark=false;
  for(const attr of ['aria-label','role','tabindex'])$('frame').removeAttribute(attr);
}
function playback(s){
  if(!isCurrent(s)||s.role!=='helper'||!s.kind)return;
  const q=s.observer?.sample();
  put('firstFrame',q?.firstMs==null?'—':q.firstMs+' ms');
  put('observedFrames',String(q?.observed??'—'));
  put('renderRate',q?.fps==null?'—':q.fps.toFixed(1)+' fps');
  const state=q?.state??'unknown';
  const badge={waiting:'frameWait',missing:'frameMissing',quiet:'frameQuiet',unknown:'frameUnknown'};
  const note={missing:'missingHint',quiet:'quiet',unknown:'unknownHint'};
  $('liveBadge').dataset.playback=state;
  put('liveBadge',t(badge[state]??(s.kind==='screen'?'screenOn':'demoOn')));
  show('playbackNote',!!note[state]);put('playbackNote',note[state]?t(note[state]):'');
  // A missing callback isn't a network diagnosis. Do not enable markers
  // before the *current* player's media is ready.
  const video=$('screen');
  s.canMark=state==='playing'||state==='quiet'||
    (state==='unknown'&&video.readyState>=2&&video.videoWidth>0&&!video.paused);
  show('full',s.canMark&&!!document.fullscreenEnabled);
  if(s.canMark){
    $('frame').setAttribute('role','button');$('frame').tabIndex=0;
    $('frame').setAttribute('aria-label',t('markCenter'));
  }else{
    for(const attr of ['aria-label','role','tabindex'])$('frame').removeAttribute(attr);
  }
  put('tip',s.canMark?t('noInput'):'');
}
function stopLocal(s,key='closed',remote=true){
  if(!isCurrent(s))return;
  clearPlayback(s);
  s.closed=true;session=null;
  s.draft?.cancel();s.draft=null;s.peer?.close();clearTimeout(s.tick);clearTimeout(s.markerTimer);clearInterval(s.watchdog);
  if(remote)void api('end',{},s.token,true).catch(()=>{});
  s.token='';s.security='';s.view=null;
  if(document.fullscreenElement)void document.exitFullscreen().catch(()=>{});
  $('screen').srcObject=null;$('messages').replaceChildren();$('chat').value='';$('code').value='';
  for(const id of ['digits','peerName','peerLive','metrics'])put(id,'');
  for(const id of ['pending','live','copy','confirm','accept','screen','marks'])show(id,false);
  show('landing',true);notify(key);$('create').focus();
}
function fail(s,e){if(isCurrent(s))stopLocal(s,e?.message==='ended'?'ended':e?.message==='ice-timeout'?'noIce':'network');}
function submitAction(s,action,body={}){
  if(!isCurrent(s))return;
  clearTimeout(s.tick);
  s.serial=s.serial.then(async()=>{
    if(!isCurrent(s))return;
    const view=await api(action,body,s.token);
    if(!isCurrent(s))return;
    s.view=view;
    s.lastResponse=Date.now();s.until=Date.now()+view.remaining;
    await advance(s);
    if(!isCurrent(s))return;
    render(s);clearTimeout(s.tick);
    s.tick=setTimeout(()=>submitAction(s,'poll'),view.state==='active'?450:480);
  }).catch(e=>fail(s,e));
}
async function begin(role){
  if(session||busy)return;
  if(!window.RTCPeerConnection||!crypto.subtle||!window.isSecureContext){notify('unsupported');return;}
  const name=$('name').value.trim()||t('defaultName');
  const code=codeText($('code').value);
  if(role==='helper'&&!/^[A-HJ-NP-Z2-9]{12}$/.test(code)){notify('invalid');return;}
  busy=true;$('join').disabled=$('create').disabled=true;notify();
  try{
    const v=role==='host'?await api('create',{name}):await api('join',{name,code});
    const token=v.token;delete v.token;
    const s={role,token,view:v,until:Date.now()+v.remaining,lastResponse:Date.now(),serial:Promise.resolve(),kind:null};
    session=s;$('code').value='';render(s);$('status').focus();
    s.watchdog=setInterval(()=>{
      if(!isCurrent(s))return;
      const remaining=s.until-Date.now();
      if(s.kind==='screen'&&!allowedWindow(s.peer?.source))stopSharing(s);
      if(s.draft?.source==='screen'&&!allowedWindow(s.draft.stream))s.draft.cancel();
      if(remaining<=0||Date.now()<s.lastResponse||Date.now()-s.lastResponse>12600){stopLocal(s,'ended');return;}
      put('ttl',time(remaining));put('liveTime',time(remaining));
      playback(s);
      if(s.draft){
        previewAction(s);
        put('liveTime',time(s.draft.expires-performance.now()));
        $('liveTime').setAttribute('aria-label',t('draftLeft')+' '+$('liveTime').textContent);
      }
      const video=$('screen');put('metrics',video.srcObject&&video.videoWidth?video.videoWidth+' × '+video.videoHeight:'');
    },500);
    submitAction(s,'poll');
  }catch(e){notify(e.message);}
  finally{busy=false;$('join').disabled=$('create').disabled=false;}
}
async function advance(s){
  const v=s.view;
  if(v.state==='pending'||v.state==='waiting')return;
  if(!s.peer){
    s.peer=new Peer(s.role,{
      data:p=>{if(isCurrent(s))receive(s,p);},
      stopped:()=>{if(isCurrent(s))stopSharing(s);},
      lost:()=>{if(isCurrent(s))stopLocal(s,'ended');}
    });
  }
  const p=s.peer;
  if(v.signal&&!p.pc.remoteDescription)await p.remote(v.signal);
  if(!isCurrent(s))return;
  if(v.state==='negotiating'&&!p.pc.localDescription&&(s.role==='host'||p.pc.remoteDescription)){
    const desc=await p.local();if(isCurrent(s))submitAction(s,'signal',desc);return;
  }
  if(v.state==='verify'&&p.ready&&!s.security)s.security=await p.verification(v.id);
  if(v.state==='active'&&p.ready&&s.security)p.activate();
}
function render(s){
  if(!isCurrent(s))return;
  const v=s.view,host=s.role==='host',p=s.peer;
  const live=v.state==='active'&&p?.active&&p.remoteReady;
  show('landing',false);show('pending',!live);show('live',live);
  put('ttl',time(Math.max(0,s.until-Date.now())));
  if(live){
    put('digits','');put('liveTime',time(s.draft?s.draft.expires-performance.now():s.until-Date.now()));
    if(s.draft)$('liveTime').setAttribute('aria-label',t('draftLeft')+' '+$('liveTime').textContent);
    else $('liveTime').removeAttribute('aria-label');
    show('qualityPanel',!host&&!!s.kind);
    put('peerLive',v.peer);
    if(host||!s.kind)put('liveBadge',t(s.draft?'preview':s.kind==='screen'?'screenOn':s.kind==='demo'?'demoOn':'connected'));
    show('stop',host&&!!s.kind);show('share',host&&!s.kind&&!s.draft);show('demo',host&&!s.kind&&!s.draft);
    for(const id of ['publish','discard','draftWarning'])show(id,host&&!!s.draft);
    if(s.draft)previewAction(s);
    show('empty',!s.kind&&!s.draft);show('screen',!!(s.kind||s.draft));
    put('screenText',t(host?'hostReady':'guestReady'));
    if(!host&&s.kind)playback(s);
    else{show('full',false);put('tip',s.kind?t('marker'):'');}
    $('share').disabled=$('demo').disabled=!!s.choosing;
    if(!s.introduced){s.introduced=true;line('ready','event');}
    return;
  }
  const waiting=v.state==='waiting',pending=v.state==='pending',verify=v.state==='verify'&&!!s.security;
  const k=waiting?'waiting':pending?(host?'pendingHost':'pendingHelper'):verify?'verify':'negotiating';
  put('status',t(verify&&v.confirmed?'confirmed':k));put('hint',t(k+'Hint'));
  show('copy',waiting);show('accept',pending&&host);show('peerLine',!!v.peer);put('peerName',v.peer||'');
  show('challenge',waiting||verify);put('challengeLabel',t(waiting?'codeTitle':'secure'));
  put('digits',waiting?friendly(v.code):verify?friendly(s.security):'');
  show('confirm',verify&&!v.confirmed);put('cancel',t(verify?'mismatch':pending&&host?'deny':'cancel'));
  $('confirm').disabled=s.askedConfirm===true;$('accept').disabled=s.askedAccept===true;
}
function line(text,side){
  const node=document.createElement('div');node.className=side;node.dir='auto';
  if(side==='event'){node.dataset.t=text;node.textContent=t(text);}else node.textContent=text;
  const log=$('messages');log.appendChild(node);while(log.childElementCount>80)log.firstChild.remove();
  log.scrollTop=log.scrollHeight;
}
function attachStream(stream){
  const v=$('screen');v.srcObject=stream;if(!stream)put('metrics','');if(stream)void v.play().catch(()=>{});
}
function receive(s,m){
  if(!s.peer.active)return;
  if(m.type==='chat')line(m.body,'them');
  if(s.role==='helper'){
    if(m.type==='screen'||m.type==='demo'){
      if(!s.peer.incoming){stopLocal(s,'network');return;}
      clearPlayback(s);s.kind=m.type;attachStream(new MediaStream([s.peer.incoming]));
      s.observer=watchVideo($('screen'));playback(s);render(s);
    }else if(m.type==='stop'){
      if(document.fullscreenElement)void document.exitFullscreen().catch(()=>{});
      clearPlayback(s);s.kind=null;attachStream(null);line('muted','event');show('marks',false);render(s);
    }
  }else if(m.type==='pointer'&&s.kind)drawMarker(s,m);
}
function allowed(s){
  return isCurrent(s)&&s.role==='host'&&s.view.state==='active'&&s.peer?.ready&&s.peer.remoteReady&&
    Date.now()<s.until&&Date.now()>=s.lastResponse&&Date.now()-s.lastResponse<12600;
}
async function startSharing(kind){
  const s=session;if(!s||!allowed(s)||s.kind||s.choosing||s.draft)return;
  s.choosing=true;notify();render(s);
  let stream;
  try{
    if(kind==='screen'&&!navigator.mediaDevices?.getDisplayMedia){notify('noShare');return;}
    stream=kind==='screen'?await chooseWindow():tagSample(sample(s.peer,uiEn));
    if(!allowed(s)||(kind==='screen'&&document.hidden)){release(stream);s.peer.clearMedia();return;}
    s.draft=new PrivatePreview(stream,()=>{
      if(!isCurrent(s))return;
      s.peer.clearMedia();s.draft=null;attachStream(null);notify('previewStopped');render(s);
    });
    attachStream(stream);
    if(!s.draft.watch($('screen')))throw new Error('previewUnbound');
  }catch(e){
    if(s.draft&&s.draft.stream===stream){s.draft.cancel();return;}
    release(stream);s.peer.clearMedia();
    if(isCurrent(s))notify(e?.message==='rejectedSurface'?'rejectedSurface':'chooseFailed');
  }finally{if(isCurrent(s)){s.choosing=false;render(s);}}
}
async function publishWindow(){
  const s=session;if(!s||!s.draft||s.choosing)return;
  if(!allowed(s)||document.hidden){s.draft.cancel();return;}
  const draft=s.draft;
  if(!draft.ready())return;
  const source=draft.source;const stream=draft.take();
  if(!stream)return;
  s.draft=null;
  if(!stream||(source==='screen'&&!allowedWindow(stream))){release(stream);attachStream(null);render(s);return;}
  s.choosing=true;notify();render(s);
  try{
    await s.peer.publish(stream,source);
    if(allowed(s)&&s.peer.source===stream){s.kind=source;attachStream(stream);}
    else{release(stream);if(isCurrent(s))stopSharing(s);}
  }catch{
    release(stream);attachStream(null);if(isCurrent(s))notify('chooseFailed');
  }finally{if(isCurrent(s)){s.choosing=false;render(s);}}
}
function stopSharing(s){
  if(!isCurrent(s)||s.role!=='host')return;
  void s.peer.stop();
  if(!isCurrent(s))return;
  s.kind=null;attachStream(null);show('marks',false);render(s);line('stopped','event');
}
function drawMarker(s,m){
  const canvas=$('marks'),v=$('screen');
  if(!v.videoWidth||!s.kind||v.videoWidth*v.videoHeight>16000000)return;
  canvas.width=v.videoWidth;canvas.height=v.videoHeight;
  const ctx=canvas.getContext('2d'),x=m.x*canvas.width,y=m.y*canvas.height,r=Math.max(12,canvas.width/55);
  ctx.beginPath();ctx.arc(x,y,r,0,Math.PI*2);ctx.strokeStyle='#102820';ctx.lineWidth=9;ctx.stroke();
  ctx.lineWidth=5;ctx.strokeStyle='#b5f495';ctx.stroke();show('marks',true);clearTimeout(s.markerTimer);
  s.markerTimer=setTimeout(()=>{if(isCurrent(s))show('marks',false);},1600);
}
function sendMark(e,center=false){
  const s=session,v=$('screen');if(!s||s.role!=='helper'||!s.kind||!s.peer.visible||!s.canMark)return;
  const box=v.getBoundingClientRect(),rect=videoRect(box.width,box.height,v.videoWidth,v.videoHeight);
  const m=pointerAt(rect,center?box.width/2:e.clientX-box.left,center?box.height/2:e.clientY-box.top);
  if(m&&s.peer.send({...m,epoch:s.peer.epoch}))drawMarker(s,m);
}
$('frame').onclick=e=>sendMark(e,e.detail===0);
$('frame').onkeydown=e=>{
  if((e.key==='Enter'||e.key===' ')&&!e.repeat){e.preventDefault();sendMark(e,true);}
};
$('create').onclick=()=>begin('host');
$('joinForm').onsubmit=e=>{e.preventDefault();void begin('helper');};
$('copy').onclick=async()=>{try{await navigator.clipboard.writeText(session.view.code);notify('copied');}catch{notify('copyFailed');}};
$('accept').onclick=()=>{if(!session||session.askedAccept)return;session.askedAccept=true;$('accept').disabled=true;submitAction(session,'accept');};
$('confirm').onclick=()=>{if(!session||session.askedConfirm||!session.security)return;session.askedConfirm=true;$('confirm').disabled=true;submitAction(session,'confirm');};
$('cancel').onclick=$('end').onclick=()=>{if(session)stopLocal(session);};
$('share').onclick=()=>startSharing('screen');$('demo').onclick=()=>startSharing('demo');
$('publish').onclick=e=>{
  if(e.isTrusted&&e.detail<=1)void publishWindow();
};
$('discard').onclick=()=>session?.draft?.cancel();
$('stop').onclick=()=>{if(session)stopSharing(session);};
$('full').onclick=()=>{if(!document.fullscreenElement)void $('frame').requestFullscreen().catch(()=>notify('noFull'));};
$('chatForm').onsubmit=e=>{
  e.preventDefault();const s=session,text=$('chat').value.trim();
  if(!s||!text)return;
  if(!s.peer.send({type:'chat',body:text})){notify('badMessage');return;}
  line(text,'me');$('chat').value='';notify();
};
document.addEventListener('visibilitychange',()=>{
  const s=session;if(!s||!document.hidden||s.role!=='host')return;
  if(s.draft)s.draft.cancel();
  if(s.kind==='screen'||s.peer?.source?.getVideoTracks()[0]?.getSettings()?.displaySurface)stopSharing(s);
});
addEventListener('pagehide',()=>{if(session)stopLocal(session);});
addEventListener('offline',()=>{if(session)stopLocal(session,'network');});
addEventListener('keydown',e=>{
  if(!session||e.key!=='Escape'||document.fullscreenElement)return;
  if(session.draft)session.draft.cancel();
  else if(session.role==='host'&&session.kind)stopSharing(session);
  else if($('live').hidden)stopLocal(session);
});
