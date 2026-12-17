// No network or device APIs. Use the earlier of monotonic time and wall time
// deadlines: suspend, a reversed clock or a stale response must not renew access.
const PORTAL_MS=45*60*1000;
const SILENCE_MS=12600;
const SKEW_MS=2000;
const valid=n=>Number.isFinite(n)&&n>=0;
const duration=n=>Number.isSafeInteger(n)&&n>0&&n<=PORTAL_MS;
export const clock=()=>({mono:performance.now(),wall:Date.now()});
function elapsed(now,then){
  if(!valid(now?.mono)||!valid(now?.wall)||!valid(then?.mono)||!valid(then?.wall)||
     now.mono<then.mono||now.wall<then.wall)return Infinity;
  const monotonic=now.mono-then.mono,wall=now.wall-then.wall;
  return Math.abs(monotonic-wall)>=SKEW_MS?Infinity:Math.max(monotonic,wall);
}
export class PortalLease {
  constructor(ms,now=clock()){
    // Count from the beginning of navigation rather than script execution.
    this.origin={mono:0,wall:now.wall-now.mono};
    this.cutoff=duration(ms)?ms:0;
    this.last=now;
    this.interrupted=false;
  }
  read(now=clock()){
    const age=elapsed(now,this.origin),step=elapsed(now,this.last);
    if(this.cutoff&&(!Number.isFinite(age)||!Number.isFinite(step)))this.interrupted=true;
    const left=this.cutoff-age;
    if(this.interrupted||!(left>0))this.cutoff=0;
    this.last=now;
    return this.cutoff?left:0;
  }
  clamp(ms,sent,now=clock()){
    // The response was generated *after* this request started. Use the
    // request's start to avoid gaining time from delivery delays.
    const age=elapsed(now,sent);
    const start=elapsed(sent,this.origin);
    if(!duration(ms)||age>=ms||!Number.isFinite(start))return false;
    this.cutoff=Math.min(this.cutoff,start+ms);
    return this.read(now)>0;
  }
}
const expired=reason=>({left:0,limited:false,reason});
export class SessionLease {
  constructor(portal){this.portal=portal;}
  receive(view,sent,now=clock()){
    const age=elapsed(now,sent);
    if(this.revoked||(this.anchor&&!this.read(now).left))return false;
    if(!duration(view?.remaining)||!duration(view.portalRemaining)||
       view.remaining>view.portalRemaining||typeof view.portalLimited!=='boolean'||
       view.portalLimited!==(view.remaining===view.portalRemaining)||
       age>=Math.min(view.remaining,SILENCE_MS)||
       !this.portal.clamp(view.portalRemaining,sent,now)){
      this.revoked=true;
      return false;
    }
    const prior=this.anchor&&this.phase===view.state
      ? this.duration-elapsed(sent,this.anchor):Infinity;
    this.duration=Math.min(prior,view.remaining);
    this.anchor=sent;
    this.received=now;
    this.phase=view.state;
    this.limited=view.portalLimited;
    return this.read(now).left>0;
  }
  read(now=clock()){
    const portalLeft=this.portal.read(now);
    const sessionLeft=this.duration-elapsed(now,this.anchor);
    if(!portalLeft||this.revoked||!(sessionLeft>0)||elapsed(now,this.received)>=SILENCE_MS){
      this.revoked=true;
      return expired(!portalLeft?'portalExpired':'ended');
    }
    return {left:Math.min(portalLeft,sessionLeft),limited:this.limited||portalLeft<=sessionLeft,reason:''};
  }
}
export function clockHint(portalLeft,grant,active){
  if(portalLeft<=0)return 'portalExpired';
  if(portalLeft<=60000)return 'portalSoon';
  if(grant?.limited)return 'portalLimited';
  return active&&grant?.left<=60000?'sessionSoon':'';
}
