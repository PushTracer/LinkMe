import {test} from 'node:test';
import assert from 'node:assert/strict';
import {PortalLease,SessionLease,clockHint} from '../client/lease.mjs';

const at=(ms,wall=ms)=>({mono:ms,wall:1700000000000+wall});
const response=(remaining,portalRemaining,state='active')=>({
  remaining,portalRemaining,state,portalLimited:remaining===portalRemaining
});
test('late load, slow responses and repeated polls never push back the launcher deadline',()=>{
  const portal=new PortalLease(8000,at(300));
  const lease=new SessionLease(portal);
  assert.equal(portal.read(at(350)),7650);
  assert.equal(lease.receive(response(7600,7600,'waiting'),at(400),at(1200)),true);
  assert.deepEqual(lease.read(at(1200)),{left:6800,limited:true,reason:''});
  assert.equal(lease.receive(response(6000,6000,'active'),at(2000),at(2150)),true);
  assert.equal(lease.receive(response(1800000,2600000),at(2500),at(2600)),true);
  assert.equal(lease.read(at(7999)).left,1);
  assert.equal(lease.read(at(8000)).reason,'portalExpired');
  assert.equal(lease.receive(response(300,300),at(8000),at(8001)),false);
  assert.equal(portal.read(at(8200)),0);
});
test('acquiring a new phase may change its limit, a poll of that phase cannot',()=>{
  const portal=new PortalLease(2700000,at(0));
  const lease=new SessionLease(portal);
  assert.ok(lease.receive(response(45000,2699900,'negotiating'),at(100),at(113)));
  assert.ok(lease.receive(response(1800000,2699600),at(400),at(901)));
  assert.ok(lease.receive(response(1800000,2698700),at(1300),at(1600)));
  assert.deepEqual(lease.read(at(1600)),{left:1798800,limited:false,reason:''});
  assert.equal(lease.read(at(14200)).reason,'ended');
  assert.equal(lease.receive(response(1790000,2670000),at(14201),at(14202)),false);
  assert.ok(portal.read(at(15000))>0);
});
test('suspend, clock reversal and non-finite time invalidate rather than revive',()=>{
  for(const jump of [at(801,100000),at(200,700),at(720,100),at(700,NaN),null]){
    const portal=new PortalLease(60000,at(0));
    const lease=new SessionLease(portal);
    assert.ok(lease.receive(response(30000,59900),at(100),at(200)));
    assert.ok(lease.read(at(700)).left>0);
    assert.equal(lease.read(jump).left,0);
    assert.equal(lease.read(at(800)).left,0);
  }
});
test('bad or late server grants are never adopted',()=>{
  for(const fields of [{remaining:null},{remaining:120},{remaining:-1},{remaining:2.5},
    {remaining:NaN},{remaining:Infinity},{portalRemaining:10},{portalRemaining:2700001},
    {portalLimited:1},{portalLimited:true}]){
    const lease=new SessionLease(new PortalLease(90000,at(0)));
    assert.equal(lease.receive({...response(15000,80000),...fields},at(200),at(320)),false);
    assert.equal(lease.read(at(500)).left,0);
  }
  const lease=new SessionLease(new PortalLease(200000,at(0)));
  assert.equal(lease.receive(response(30000,60000),at(1),at(12601)),false);
  for(const expiry of [0,NaN,Infinity,2700001,-1])assert.equal(new PortalLease(expiry,at(0)).read(at(1)),0);
});
test('the warning distinguishes the local launcher from ordinary grant expiry',()=>{
  assert.equal(clockHint(0,null,false),'portalExpired');
  assert.equal(clockHint(60000,null,false),'portalSoon');
  assert.equal(clockHint(920000,{limited:true,left:920000},true),'portalLimited');
  assert.equal(clockHint(220000,{limited:false,left:40000},true),'sessionSoon');
  assert.equal(clockHint(220000,{limited:false,left:40000},false),'');
  assert.equal(clockHint(220000,null,false),'');
});

test('a small suspend or wall-clock step invalidates the page before the silence timeout',()=>{
  for(const jump of [at(250,2250),at(2250,250),at(1500,1400),at(1500,NaN)]){
    const portal=new PortalLease(80000,at(0));
    const lease=new SessionLease(portal);
    assert.ok(lease.receive(response(60000,79900),at(100),at(110)));
    if(jump.mono===1500&&Number.isFinite(jump.wall))assert.ok(lease.read(at(1450)).left>0);
    assert.equal(lease.read(jump).left,0);
    assert.equal(portal.interrupted,true);
    assert.equal(portal.read(at(2600)),0);
    assert.equal(portal.interrupted,true);
    assert.equal(lease.receive(response(50000,69000),at(2700),at(2701)),false);
  }
});
test('sub-threshold drift consumes the larger interval; ordinary expiry tells the truth',()=>{
  for(const next of [at(2001,2),at(2,2001)]){
    const portal=new PortalLease(5000,at(0));
    assert.equal(portal.read(next),2999);
    assert.equal(portal.interrupted,false);
    assert.equal(portal.read(at(5100)),0);
    assert.equal(portal.interrupted,false);
    assert.equal(portal.read(at(5101,9800)),0);
    assert.equal(portal.interrupted,false);
  }
});
