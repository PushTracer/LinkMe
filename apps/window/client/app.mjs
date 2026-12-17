import {chooseWindow,PrivatePreview,release,allowedWindow,tagSample} from './capture.mjs';
import {Peer,remainingTime,codeText,friendly,videoRect,pointerAt,sample} from './peer.mjs';
import {words} from './locale.mjs';
import {watchVideo} from './quality.mjs';
import {clock,PortalLease,SessionLease,clockHint} from './lease.mjs';
import {RegionDraft,overlaySize} from './region.mjs';
import {browserSupport,hostHint} from './capabilities.mjs';

const $=id=>document.getElementById(id);
const show=(id,on)=>{$(id).hidden=!on;};
const put=(id,value)=>{if($(id).textContent!==value)$(id).textContent=value;};
const time=remainingTime;
const portal=new PortalLease(Number(document.documentElement.dataset.portalMs));
let session=null,busy=false,uiEn=false,noticeKey='',portalError=false;
try{uiEn=localStorage.getItem('language')==='en';}catch{/* optional */}
let t=words(uiEn);
let support=browserSupport(window);
function buttons(){
  const locked=busy||!portal.read();
  $('create').disabled=locked||!support.host;
  $('join').disabled=$('code').disabled=locked||!support.viewer;
  $('name').disabled=locked||!support.viewer;
}
function displaySupport(announce=false){
  const summary=t(support.summary);
  put('supportSummary',summary);
  const watch=support.viewer&&!support.host,chart=support.demo&&!support.picker;
  put('headline',t(!support.core?'needBrowser':watch?'watchTitle':'headline'));
  put('lead',t(!support.core?'connectionHelp':watch?'watchLead':chart?'demoLead':'lead'));
  put('hostTitle',t(chart?'demoHost':'host'));put('hostBody',t(chart?'demoBody':'hostBody'));
  show('roleCards',support.viewer);show('identity',support.viewer);
  show('hostCard',support.host);$('roleCards').classList.toggle('viewerOnly',watch);
  if(!support.viewer){
    $('code').value=$('name').value='';
    $('supportPanel').open=true;
  }
  const key=!support.core?'unsupported':support.summary==='interfacesPresent'?'':hostHint(support);
  show('supportNote',!!key&&!!portal.read());put('supportNote',key?t(key):'');
  for(const field of ['core','demo','picker','timing','copy','full']){
    const id='check-'+field;
    $(id).dataset.state=support[field]?'present':'absent';
    put(id,t(support[field]?'supported':field==='copy'?'manualCopy':field==='timing'?'noTiming':'notSupported'));
  }
  put('checkResult',announce?t('checked')+summary:'');
  buttons();
}
$('refreshSupport').onclick=()=>{
  if(session||busy||!portal.read())return;
  support=browserSupport(window);displaySupport(true);
};
function notify(key=''){
  noticeKey=key;show('notice',!!key);put('notice',key?t(key):'');
}
function language(){
  t=words(uiEn);document.documentElement.lang=uiEn?'en':'zh-CN';
  document.title=t('title');put('lang',uiEn?'中文':'EN');
  $('lang').lang=uiEn?'zh-CN':'en';$('name').placeholder=t('defaultName');
  for(const e of document.querySelectorAll('[data-t]'))e.textContent=t(e.dataset.t);
  displaySupport();
  if(session)render(session);
  else portalStatus();
}
$('lang').onclick=()=>{
  uiEn=!uiEn;try{localStorage.setItem('language',uiEn?'en':'zh');}catch{/* optional */}
  language();notify(noticeKey);
};
language();

function portalStatus(grant){
  const left=portal.read();
  put('portalTime',time(left));show('portalLine',!session&&left>0);
  const key=portal.interrupted?'clockChanged':portalError?'localLost':clockHint(left,grant,session?.view?.state==='active');
  put('deadline',key?t(key):'');show('deadline',!!key);
  if(!left){
    for(const id of ['code','name']){
      $(id).disabled=true;$(id).value='';
    }
    $('create').disabled=$('join').disabled=true;
    show('supportPanel',false);show('supportNote',false);
    const badge=portal.interrupted?'pageStopped':portalError?'localUnavailable':'localClosed';
    $('localBadge').dataset.t=badge;put('localBadge',t(badge));
    if(noticeKey)notify();
  }
}
function stillOpen(s){
  if(!isCurrent(s))return false;
  const grant=s.lease.read();
  if(!grant.left)stopLocal(s,grant.reason);
  return !!grant.left;
}
function updateClocks(s,grant){
  portalStatus(grant);
  put('ttl',time(grant.left));
  const draft=s.draft;
  const value=time(draft?Math.min(grant.left,draft.expires-performance.now()):grant.left);
  put('liveTime',value);
  const label=draft?'draftLeft':grant.limited?'portalLeft':'sessionLeft';
  $('liveTime').setAttribute('aria-label',t(label)+' '+value);
}
const heartbeat=setInterval(()=>{
  const s=session;
  if(s&&stillOpen(s)){
    if(s.role==='host'&&s.kind&&(!s.peer.sourceBound()||
       (s.kind==='screen'&&!allowedWindow(s.peer.source))))stopSharing(s);
    if(s.draft&&!s.draft.bound())s.draft.cancel();
    if(!isCurrent(s))return;
    updateClocks(s,s.lease.read());
    playback(s);
    if(s.draft)previewAction(s);
    const video=$('screen');
    put('metrics',video.srcObject&&video.videoWidth?video.videoWidth+' × '+video.videoHeight:'');
  }else{
    portalStatus();
    if(!portal.read())clearInterval(heartbeat);
  }
},400);

class LocalFailure extends Error {}
function checkPortalError(e){
  if(e?.message==='portalExpired')portal.cutoff=0;
  if(e instanceof LocalFailure&&portal.read()){
    portalError=true;
    portal.cutoff=0;
  }
}
async function api(action,body={},token,keepalive=false){
  const headers={'Content-Type':'application/json'};
  if(token)headers.Authorization='Bearer '+token;
  let response,data;
  try{
    response=await fetch('/api/'+action,{
      method:'POST',headers,body:JSON.stringify(body),credentials:'omit',redirect:'error',
      cache:'no-store',referrerPolicy:'no-referrer',keepalive,signal:AbortSignal.timeout(10000)
    });
    data=await response.json();
  }catch{throw new LocalFailure('localLost');}
  if(!response.ok)throw new Error(data.error);
  return data;
}
function isCurrent(s){return session===s&&!s.closed;}
function previewAction(s){
  const draft=s.draft;
  if(!draft||!isCurrent(s))return;
  const ready=draft.ready()&&!document.hidden;
  $('publish').disabled=!ready;
  put('publish',t(ready?(draft.source==='demo'?'publishDemo':'publish'):
    !Number.isFinite(draft.first)?'waitDraft':draft.reviewFrom==null?'findDraft':'checkDraft'));
}
function clearPlayback(s){
  resetBox(s);show('boxMode',false);
  if(['boxTimeout','markFailed'].includes(noticeKey))notify();
  s.observer?.close();s.observer=null;
  for(const id of ['firstFrame','observedFrames','renderRate'])put(id,'');
  $('qualityPanel').open=false;show('qualityPanel',false);show('playbackNote',false);
  delete $('liveBadge').dataset.playback;
  put('playbackNote','');put('liveBadge','');s.canMark=false;
  for(const attr of ['aria-label','role','tabindex'])$('frame').removeAttribute(attr);
}
// Keep a focused message field accessible when controls appear above it.
// Honor deliberate scrolling away and never move focus to an offscreen field.
function visibleEditor(){
  const input=$('chat');
  if(document.hidden||document.activeElement!==input||document.fullscreenElement)return false;
  const bounds=input.getBoundingClientRect();
  return bounds.bottom>0&&bounds.top<innerHeight;
}
function preserveEditor(wasVisible){
  if(!wasVisible||document.activeElement!==$('chat'))return;
  const input=$('chat'),bounds=input.getBoundingClientRect();
  if(bounds.bottom>innerHeight+0.5||bounds.top<-.5){
    input.scrollIntoView({block:'nearest',inline:'nearest'});
  }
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
  const editing=$('liveBadge').dataset.playback!==state&&visibleEditor();
  $('liveBadge').dataset.playback=state;
  put('liveBadge',t(badge[state]??(s.kind==='screen'?'screenOn':'demoOn')));
  show('playbackNote',!!note[state]);put('playbackNote',note[state]?t(note[state]):'');
  // A missing callback isn't a network diagnosis. Do not enable markers
  // before the *current* player's media is ready.
  const video=$('screen');
  s.canMark=state==='playing'||state==='quiet'||
    (state==='unknown'&&video.readyState>=2&&video.videoWidth>0&&!video.paused);
  show('full',s.canMark&&support.full);
  show('boxMode',s.canMark);
  if(s.box&&(!s.canMark||!validBox(s))){
    resetBox(s);notify('boxTimeout');
  }
  if(s.canMark){
    $('frame').setAttribute('role','button');$('frame').tabIndex=0;
    $('frame').setAttribute('aria-label',t(s.box?boxHint(s):'markCenter'));
  }else{
    for(const attr of ['aria-label','role','tabindex'])$('frame').removeAttribute(attr);
  }
  markHelp(s);
  preserveEditor(editing);
}
function stopLocal(s,key='closed',remote=true){
  if(!isCurrent(s))return;
  clearPlayback(s);
  s.closed=true;session=null;
  s.draft?.cancel();s.draft=null;s.peer?.close();clearTimeout(s.tick);clearTimeout(s.markerTimer);
  if(remote)void api('end',{},s.token,true).catch(()=>{});
  s.token='';s.security='';s.view=null;
  if(document.fullscreenElement)void document.exitFullscreen().catch(()=>{});
  $('screen').srcObject=null;$('messages').replaceChildren();$('chat').value='';$('code').value='';
  for(const id of ['digits','peerName','peerLive','metrics'])put(id,'');
  for(const id of ['pending','live','copy','confirm','accept','screen','marks'])show(id,false);
  for(const id of ['ttl','liveTime'])put(id,'');
  $('liveTime').removeAttribute('aria-label');
  show('landing',true);portalStatus();
  if(portal.read()){
    displaySupport();notify(key);
    $(support.host?'create':support.viewer?'code':'refreshSupport').focus();
  }
  else{notify();$('deadline').focus();}
}
function fail(s,e){
  if(!isCurrent(s))return;
  checkPortalError(e);
  const reason=s.lease.read().reason;
  stopLocal(s,reason||(e?.message==='ended'?'ended':e?.message==='ice-timeout'?'noIce':'network'));
}
function submitAction(s,action,body={}){
  if(!isCurrent(s))return;
  clearTimeout(s.tick);
  s.serial=s.serial.then(async()=>{
    if(!stillOpen(s))return;
    const sent=clock();
    const view=await api(action,body,s.token);
    if(!isCurrent(s))return;
    if(!s.lease.receive(view,sent)){stopLocal(s,s.lease.read().reason);return;}
    if(s.view.state==='waiting'&&view.state!=='waiting'&&
       ['copied','selectedCode','copyFailed'].includes(noticeKey))notify();
    s.view=view;
    await advance(s);
    if(!stillOpen(s))return;
    render(s);clearTimeout(s.tick);
    s.tick=setTimeout(()=>submitAction(s,'poll'),view.state==='active'?450:480);
  }).catch(e=>fail(s,e));
}
async function begin(role){
  if(session||busy||!portal.read())return;
  support=browserSupport(window);displaySupport();
  if(!(role==='host'?support.host:support.viewer)){notify(support.core?'sourceMissing':'unsupported');return;}
  const name=$('name').value.trim()||t('defaultName');
  const code=codeText($('code').value);
  if(role==='helper'&&!/^[A-HJ-NP-Z2-9]{12}$/.test(code)){notify('invalid');return;}
  busy=true;buttons();notify();
  try{
    const sent=clock();
    const v=role==='host'?await api('create',{name}):await api('join',{name,code});
    const token=v.token;delete v.token;
    const lease=new SessionLease(portal);
    const s={role,token,view:v,lease,serial:Promise.resolve(),kind:null};
    session=s;$('code').value='';
    if(!lease.receive(v,sent)){stopLocal(s,lease.read().reason);return;}
    render(s);$('status').focus();
    submitAction(s,'poll');
  }catch(e){
    checkPortalError(e);
    if(portal.read())notify(e.message);
    else portalStatus();
  }finally{busy=false;buttons();}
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
// A disappearing button must not abandon keyboard users at the document root.
// Focus only a non-action label. Never auto-focus consent, and never interrupt
// a user typing in chat or still interacting with an available control.
function sceneFocus(s,stage,target){
  if(s.scene===stage)return;
  const initial=!s.scene;
  s.scene=stage;
  if(initial||document.hidden||!isCurrent(s))return;
  const a=document.activeElement;
  if(a&&a!==document.body&&!a.closest('[hidden]')&&!a.matches(':disabled')&&
     !['status','peerLive','liveBadge','draftWarning'].includes(a.id)&&
     !(a.id==='frame'&&!s.kind))return;
  $(target).focus();
}
function render(s){
  if(!isCurrent(s))return;
  const v=s.view,host=s.role==='host',p=s.peer;
  const live=v.state==='active'&&p?.active&&p.remoteReady;
  show('landing',false);show('pending',!live);show('live',live);
  const grant=s.lease.read();
  if(!grant.left){stopLocal(s,grant.reason);return;}
  updateClocks(s,grant);
  if(live){
    const phase=s.draft?'preview':s.kind?'shown':s.choosing?'choosing':'connected';
    const editing=s.scene!==phase&&visibleEditor();
    put('digits','');
    show('qualityPanel',!host&&!!s.kind);
    put('peerLive',v.peer);
    if(host||!s.kind)put('liveBadge',t(s.draft?'preview':s.kind==='screen'?'screenOn':s.kind==='demo'?'demoOn':'connected'));
    show('stop',host&&!!s.kind);
    show('share',host&&support.picker&&!s.kind&&!s.draft);
    show('demo',host&&support.demo&&!s.kind&&!s.draft);
    for(const id of ['publish','discard','draftWarning','jumpDraft'])show(id,host&&!!s.draft);
    if(s.draft)previewAction(s);
    show('empty',!s.kind&&!s.draft);show('screen',!!(s.kind||s.draft));
    put('screenText',t(host?hostHint(support):'guestReady'));
    if(!host&&s.kind)playback(s);
    else{show('full',false);put('tip',s.kind?t('marker'):'');}
    $('share').disabled=$('demo').disabled=!!s.choosing;
    if(!s.introduced){s.introduced=true;line('ready','event');}
    sceneFocus(s,phase,phase==='preview'?'draftWarning':'liveBadge');
    preserveEditor(editing);
    return;
  }
  const waiting=v.state==='waiting',pending=v.state==='pending',verify=v.state==='verify'&&!!s.security;
  const k=waiting?'waiting':pending?(host?'pendingHost':'pendingHelper'):verify?'verify':'negotiating';
  put('status',t(verify&&v.confirmed?'confirmed':k));put('hint',t(k+'Hint'));
  show('copy',waiting);put('copy',t(support.copy?'copy':'selectCode'));
  show('accept',pending&&host);show('peerLine',!!v.peer);put('peerName',v.peer||'');
  show('challenge',waiting||verify);put('challengeLabel',t(waiting?'codeTitle':'secure'));
  put('digits',waiting?friendly(v.code):verify?friendly(s.security):'');
  show('confirm',verify&&!v.confirmed);put('cancel',t(verify?'mismatch':pending&&host?'deny':'cancel'));
  $('confirm').disabled=s.askedConfirm===true;$('accept').disabled=s.askedAccept===true;
  sceneFocus(s,verify&&v.confirmed?'confirmed':k,'status');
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
  if(!stillOpen(s)||!s.peer.active)return;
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
  }else if((m.type==='pointer'||m.type==='region')&&s.kind)drawMarker(s,m);
}
function allowed(s){
  return isCurrent(s)&&s.role==='host'&&s.view.state==='active'&&s.peer?.ready&&s.peer.remoteReady&&
    stillOpen(s);
}
async function startSharing(kind){
  const s=session;if(!s||!allowed(s)||s.kind||s.choosing||s.draft)return;
  support=browserSupport(window);
  if(!(kind==='screen'?support.picker:support.demo)){
    render(s);notify(hostHint(support));return;
  }
  s.choosing=true;notify();render(s);
  let stream;
  try{
    if(kind==='screen'&&!navigator.mediaDevices?.getDisplayMedia){notify('noShare');return;}
    stream=kind==='screen'?await chooseWindow():tagSample(sample(s.peer,uiEn));
    if(!allowed(s)||(kind==='screen'&&document.hidden)){release(stream);s.peer.clearMedia();return;}
    s.draft=new PrivatePreview(stream,()=>{
      if(!isCurrent(s))return;
      s.peer.clearMedia();s.draft=null;attachStream(null);notify('previewStopped');render(s);
    },Math.min(30000,s.lease.read().left));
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
  if(!allowed(s)||document.hidden){s.draft?.cancel();return;}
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
  s.kind=null;attachStream(null);clearMark(s);render(s);line('stopped','event');
}
function clearMark(s){
  clearTimeout(s.markerTimer);
  const canvas=$('marks');
  show('marks',false);delete canvas.dataset.kind;
  if(canvas.width!==1||canvas.height!==1){canvas.width=1;canvas.height=1;}
}
function resetBox(s){
  s.box=null;s.smallBox=false;
  delete $('frame').dataset.selecting;
  $('boxMode').setAttribute('aria-pressed','false');put('boxMode',t('boxMode'));
  clearMark(s);
}
function validBox(s){
  const v=$('screen');
  return !!s.box&&s.box.usable(s.peer?.epoch,v.videoWidth,v.videoHeight,performance.now());
}
function boxHint(s){return s.smallBox?'boxSmall':s.box?.corner?'boxSecond':'boxFirst';}
function markHelp(s){
  let text=s.canMark?t('noInput'):'';
  if(s.box){
    const {x,y}=s.box.cursor;
    text=t(boxHint(s))+' '+Math.round(x*100)+'% · '+Math.round(y*100)+'%';
  }
  $('boxMode').setAttribute('aria-pressed',String(!!s.box));
  put('boxMode',t(s.box?'boxCancel':'boxMode'));put('tip',text);
}
function drawMarker(s,m){
  const canvas=$('marks'),v=$('screen'),geometry=overlaySize(v.videoWidth,v.videoHeight);
  if(!geometry||!s.kind)return;
  const {width:w,height:h}=geometry;
  if(canvas.width!==w||canvas.height!==h){canvas.width=w;canvas.height=h;}
  const ctx=canvas.getContext('2d');if(!ctx)return;
  ctx.clearRect(0,0,w,h);
  ctx.beginPath();
  const ring=p=>{const r=Math.max(8,w/62);ctx.moveTo(p.x*w+r,p.y*h);ctx.arc(p.x*w,p.y*h,r,0,Math.PI*2);};
  const outline=(a,b)=>ctx.rect(a.x*w,a.y*h,(b.x-a.x)*w,(b.y-a.y)*h);
  if(m.type==='region'){
    outline(m,{x:m.right,y:m.bottom});
  }else if(m.type==='draft'){
    const {cursor,corner}=s.box;
    if(corner){ring(corner);outline(corner,cursor);}
    ring(cursor);
  }else ring(m);
  ctx.strokeStyle='#102820';ctx.lineWidth=Math.max(5,w*.006);ctx.stroke();
  ctx.lineWidth=Math.max(2.5,w*.003);
  ctx.strokeStyle=m.type==='draft'?'#ffda8b':'#b5f495';
  ctx.stroke();canvas.dataset.kind=m.type;show('marks',true);clearTimeout(s.markerTimer);
  if(m.type!=='draft'){
    s.markerTimer=setTimeout(()=>{if(isCurrent(s))clearMark(s);},m.type==='region'?4000:1600);
  }
}
function canAnnotate(s){
  const v=$('screen');
  return !!s&&stillOpen(s)&&s.role==='helper'&&s.kind&&s.peer.visible&&s.canMark&&
    !document.hidden&&!!overlaySize(v.videoWidth,v.videoHeight);
}
function cancelBox(s,elapsed=false){
  if(!s?.box)return;
  resetBox(s);markHelp(s);
  $('frame').setAttribute('aria-label',t('markCenter'));
  if(elapsed)notify('boxTimeout');
}
$('boxMode').onclick=()=>{
  const s=session,v=$('screen');
  if(!canAnnotate(s))return;
  if(s.box){cancelBox(s);return;}
  clearMark(s);notify();
  s.box=new RegionDraft(s.peer.epoch,v.videoWidth,v.videoHeight,performance.now());
  $('frame').dataset.selecting='true';
  $('frame').setAttribute('aria-label',t('boxFirst'));
  markHelp(s);drawMarker(s,{type:'draft'});$('frame').focus();
  $('frame').scrollIntoView({block:'nearest',inline:'nearest'});
};
function sendMark(e,center=false){
  const s=session,v=$('screen');if(!canAnnotate(s))return;
  const box=v.getBoundingClientRect(),rect=videoRect(box.width,box.height,v.videoWidth,v.videoHeight);
  const point=center&&s.box?s.box.cursor:pointerAt(rect,center?box.width/2:e.clientX-box.left,center?box.height/2:e.clientY-box.top);
  if(!point)return;
  let mark;
  if(s.box){
    if(!validBox(s)){cancelBox(s,true);return;}
    const second=!!s.box.corner;
    mark=s.box.pick(point);
    if(!mark){
      s.smallBox=second;markHelp(s);drawMarker(s,{type:'draft'});
      $('frame').setAttribute('aria-label',t(boxHint(s)));
      return;
    }
    cancelBox(s);
  }else mark={...point,epoch:s.peer.epoch};
  if(s.peer.send(mark))drawMarker(s,mark);
  else notify('markFailed');
}
$('frame').onclick=e=>sendMark(e,e.detail===0);
$('frame').onkeydown=e=>{
  const s=session;
  if(s?.box&&e.key.startsWith('Arrow')&&!e.ctrlKey&&!e.metaKey&&!e.altKey){
    e.preventDefault();
    if(!canAnnotate(s))return;
    if(!validBox(s)){cancelBox(s,true);return;}
    if(s.box.move(e.key)){s.smallBox=false;drawMarker(s,{type:'draft'});markHelp(s);}
    return;
  }
  if(e.key==='Enter'||e.key===' '){
    e.preventDefault();
    if(!e.repeat&&!e.ctrlKey&&!e.metaKey&&!e.altKey)sendMark(e,true);
  }
};
document.addEventListener('fullscreenchange',()=>cancelBox(session));
$('create').onclick=()=>begin('host');
$('joinForm').onsubmit=e=>{e.preventDefault();void begin('helper');};
$('copy').onclick=async()=>{
  const s=session;if(!s||!stillOpen(s)||!s.view.code)return;
  const code=s.view.code;
  if(support.copy){
    try{await navigator.clipboard.writeText(code);if(isCurrent(s)&&s.view.code===code)notify('copied');return;}
    catch{/* Select the visible text for a manual copy instead. */}
  }
  if(!isCurrent(s)||s.view.code!==code)return;
  try{
    const visible=document.createRange();visible.selectNodeContents($('digits'));
    const selected=window.getSelection();selected.removeAllRanges();selected.addRange(visible);
    notify('selectedCode');
  }catch{notify('copyFailed');}
};
$('accept').onclick=()=>{if(!session||session.askedAccept)return;session.askedAccept=true;$('accept').disabled=true;$('status').focus();submitAction(session,'accept');};
$('confirm').onclick=()=>{if(!session||session.askedConfirm||!session.security)return;session.askedConfirm=true;$('confirm').disabled=true;$('status').focus();submitAction(session,'confirm');};
$('cancel').onclick=$('end').onclick=()=>{if(session)stopLocal(session);};
$('share').onclick=()=>startSharing('screen');$('demo').onclick=()=>startSharing('demo');
$('publish').onclick=e=>{
  if(e.isTrusted&&e.detail<=1)void publishWindow();
};
$('discard').onclick=()=>session?.draft?.cancel();
$('jumpDraft').onclick=()=>{
  if(!session?.draft||document.hidden)return;
  $('draftWarning').focus({preventScroll:true});
  $('screen').scrollIntoView({block:'center',inline:'nearest'});
};
$('stop').onclick=()=>{if(session)stopSharing(session);};
$('full').onclick=()=>{if(!document.fullscreenElement)void $('frame').requestFullscreen().catch(()=>notify('noFull'));};
$('chatForm').onsubmit=e=>{
  e.preventDefault();const s=session,text=$('chat').value.trim();
  if(!s||!text||!stillOpen(s))return;
  if(!s.peer.send({type:'chat',body:text})){notify('badMessage');return;}
  line(text,'me');$('chat').value='';notify();
};
document.addEventListener('visibilitychange',()=>{
  const s=session;if(!s||!document.hidden)return;
  cancelBox(s);
  if(s.role!=='host')return;
  if(s.draft)s.draft.cancel();
  if(s.kind==='screen'||s.peer?.source?.getVideoTracks()[0]?.getSettings()?.displaySurface)stopSharing(s);
});
addEventListener('pagehide',()=>{if(session)stopLocal(session);});
addEventListener('offline',()=>{if(session)stopLocal(session,'network');});
addEventListener('keydown',e=>{
  if(!session||e.key!=='Escape'||document.fullscreenElement)return;
  if(session.box)cancelBox(session);
  else if(session.draft)session.draft.cancel();
  else if(session.role==='host'&&session.kind)stopSharing(session);
  else if($('live').hidden)stopLocal(session);
});
