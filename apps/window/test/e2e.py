"""Run two isolated browser contexts against local ephemeral app. No real screen access."""
import os
import subprocess
from contextlib import contextmanager
from pathlib import Path
from playwright.sync_api import sync_playwright,expect

ROOT=Path(__file__).resolve().parents[1]
REPORTS=ROOT/'reports'
REPORTS.mkdir(exist_ok=True)
expect.set_options(timeout=24000)
@contextmanager
def local_server():
    binary=os.environ.get('LINKME_BIN')
    if not binary: raise RuntimeError("Set LINKME_BIN to the built linkme-attended executable.")
    p=subprocess.Popen([binary,'--window-check'],cwd=ROOT,stdin=subprocess.PIPE,stdout=subprocess.PIPE,
                       text=True,creationflags=getattr(subprocess,'CREATE_NO_WINDOW',0))
    try:
        url=p.stdout.readline().strip().rstrip('/')
        assert url.startswith('http://127.0.0.1:'), 'Expected a local-only window service'
        yield url,p
    finally:
        if p.poll() is None:
            p.stdin.write('close\n');p.stdin.flush()
        assert p.wait(10)==0, 'Window companion did not exit'

def snap(page,key):
    page.screenshot(path=REPORTS/(key+'.png'),full_page=True)

def pair(host,viewer):
    host.locator('#name').fill('林晓 · 工作台')
    host.locator('#create').click()
    expect(host.locator('#copy')).to_be_visible()
    code=host.locator('#digits').inner_text()
    viewer.locator('#name').fill('江澈 · 平板')
    viewer.locator('#code').fill(code)
    viewer.locator('#join').click()
    expect(host.locator('#accept')).to_be_visible()
    expect(host.locator('#share')).not_to_be_visible()
    host.locator('#accept').click()
    expect(host.locator('#confirm')).to_be_visible()
    expect(viewer.locator('#confirm')).to_be_visible()
    a,b=[pg.locator('#digits').inner_text() for pg in [host,viewer]]
    assert a==b and len(a)==9,'verification mismatch'
    # Do not include the short-lived verification number in snapshots.
    host.locator('#confirm').click()
    expect(host.locator('#status')).to_contain_text('等待另一方')
    expect(host.locator('#live')).not_to_be_visible()
    viewer.locator('#confirm').click()
    for pg in host,viewer:
        expect(pg.locator('#live')).to_be_visible()
    return code

def frame_ready(pg, source=False):
    # Receivers may adapt resolution independently of the source. Require
    # advancing decoded video and matching synthetic colors, not a given codec size.
    pg.wait_for_function("""() => {const v=document.querySelector('#screen');
      return !!v.srcObject && !v.paused && v.videoWidth>=320 && v.videoHeight>=180 && v.currentTime>0.1}""",timeout=10000)
    data=pg.locator('#screen').evaluate("""async v=>{
      const t=v.currentTime;
      await new Promise(resolve=>setTimeout(resolve,400));
      const c=document.createElement('canvas');c.width=32;c.height=18;
      const g=c.getContext('2d');g.drawImage(v,0,0,32,18);
      const [r,b,k]=g.getImageData(0,0,1,1).data;
      return [v.videoWidth,v.videoHeight,v.currentTime-t,r,b,k]
    }""")
    width,height,advanced,red,green,blue=data
    if source: assert (width,height)==(1280,720)
    assert abs(width/height-16/9)<0.04 and advanced>0
    assert red < 50 and abs(green-60)<24 and abs(blue-56)<24
    print('SYNTHETIC_FRAME_OK',width,height,'time_advanced=yes',flush=True)

def no_overflow(pg):
    assert pg.evaluate('() => document.documentElement.scrollWidth<=innerWidth'),pg.url

def main():
    with local_server() as (url,server), sync_playwright() as p:
        channel=os.environ.get("BROWSER_CHANNEL")
        browser=p.chromium.launch(headless=True,channel=channel,executable_path=os.getenv('CHROMIUM_BIN') or None)
        a=browser.new_context(viewport={'width':1380,'height':880},locale='zh-CN')
        b=browser.new_context(viewport={'width':410,'height':850},locale='zh-CN',has_touch=True)
        host,viewer=a.new_page(),b.new_page()
        errors=[];external=[];responses=[]
        for pg in host,viewer:
            pg.on('pageerror',lambda exc: errors.append(str(exc)))
            pg.on('request',lambda req: external.append(req.url) if not req.url.startswith(url) else None)
            pg.on('response',lambda r:responses.append([r.status,r.url]) if r.status>=400 else None)
            pg.goto(url)
            expect(pg.locator('#portalLine')).to_be_visible()
            assert pg.locator('#portalTime').inner_text().split(':')[0] in {'44','45'}
            expect(pg.locator('#deadline')).not_to_be_visible()
            no_overflow(pg)
        try:
            snap(host,'01-desktop');snap(viewer,'01-phone')
            viewer.locator('#lang').click()
            expect(viewer.locator('h1').first).to_have_text('Share on your terms.')
            viewer.reload()
            expect(viewer.locator('#join')).to_have_text('Request to join')
            snap(viewer,'01-phone-en');no_overflow(viewer)
            # Prove denial tears down the room and prevents code reuse.
            host.locator('#create').click();expect(host.locator('#copy')).to_be_visible()
            previous=host.locator('#digits').inner_text()
            viewer.locator('#code').fill(previous);viewer.locator('#join').click()
            expect(host.locator('#accept')).to_be_visible();host.locator('#cancel').click()
            expect(viewer.locator('#landing')).to_be_visible()
            viewer.locator('#code').fill(previous);viewer.locator('#join').click()
            expect(viewer.locator('#notice')).to_contain_text('invalid')
            print('DENY_AND_REPLAY_OK',flush=True)
            viewer.locator('#lang').click()
            pair(host,viewer)
            for pg in host,viewer:
                no_overflow(pg)
                expect(pg.locator('#screen')).not_to_be_visible()
            assert host.evaluate("() => !localStorage.getItem('token') && !sessionStorage.getItem('token')")
            expect(viewer.locator('#share')).not_to_be_visible()
            print('BILATERAL_CONFIRM_OK',flush=True)
            # Do not open or auto-accept a system picker in unattended tests.
            expect(host.locator('#publish')).not_to_be_visible()
            expect(host.locator('#draftWarning')).not_to_be_visible()
            host.locator('#demo').click()
            expect(host.locator('#publish')).to_be_visible()
            expect(host.locator('#publish')).to_be_disabled()
            # A second press while loading must not publish anything.
            host.locator('#publish').evaluate('button => button.click()')
            frame_ready(host,True)
            expect(host.locator('#publish')).to_be_enabled()
            host.locator('#publish').evaluate('button => button.click()')
            expect(host.locator('#discard')).to_be_visible()
            print('LOCAL_REVIEW_BEFORE_CONFIRM_OK',flush=True)
            expect(viewer.locator('#screen')).not_to_be_visible()
            assert viewer.evaluate("() => !document.querySelector('#screen').srcObject")
            host.locator('#discard').click()
            assert host.evaluate("() => !document.querySelector('#screen').srcObject")
            expect(viewer.locator('#screen')).not_to_be_visible()
            # Suppress only observation of the first frame on this test player.
            # We do not change connectivity or claim a network failure.
            player=viewer.locator('#screen')
            player.evaluate("""v => {
              v.requestVideoFrameCallback = callback => {v.heldFrame=callback;return -1;};
              v.cancelVideoFrameCallback = () => {v.heldFrame=null;};
            }""")
            host.locator('#demo').click()
            expect(host.locator('#publish')).to_be_disabled()
            host.locator('#publish').click()
            badge=viewer.locator('#liveBadge')
            note=viewer.locator('#playbackNote')
            expect(badge).to_have_attribute('data-playback','waiting')
            expect(badge).to_have_text('等待第一帧')
            assert viewer.locator('#frame').get_attribute('role') is None
            expect(viewer.locator('#full')).not_to_be_visible()
            expect(badge).to_have_attribute('data-playback','missing',timeout=7500)
            expect(note).to_be_visible()
            expect(note).to_contain_text('尚未观察到第一帧')
            assert viewer.locator('#firstFrame').text_content()=='—'
            assert viewer.locator('#observedFrames').text_content()=='0'
            assert viewer.locator('#qualityPanel').get_attribute('open') is None
            viewer.locator('#lang').click()
            expect(badge).to_have_text('No first frame yet')
            expect(note).to_contain_text('No frame observed yet.')
            viewer.set_viewport_size({'width':320,'height':800})
            no_overflow(viewer)
            snap(viewer,'02-missing-observation')
            viewer.set_viewport_size({'width':410,'height':850})
            viewer.locator('#lang').click()
            player.evaluate("""v => {
              const callback=v.heldFrame;
              delete v.requestVideoFrameCallback; delete v.cancelVideoFrameCallback; delete v.heldFrame;
              v.requestVideoFrameCallback(callback);
            }""")
            expect(badge).to_have_attribute('data-playback','playing',timeout=6000)
            expect(note).not_to_be_visible()
            print('NO_FIRST_FRAME_OBSERVATION_AND_RECOVERY_OK',flush=True)
            frame_ready(host,True);frame_ready(viewer)
            expect(host.locator('#qualityPanel')).not_to_be_visible()
            expect(viewer.locator('#qualityPanel')).to_be_visible()
            viewer.locator('#qualityPanel summary').click()
            viewer.wait_for_function("""() => {
                const read = k => document.getElementById(k).textContent;
                return read('firstFrame').endsWith(' ms') && Number(read('observedFrames')) >= 3 &&
                       read('renderRate').endsWith(' fps');
            }""",timeout=8000)
            assert viewer.locator('#frame').get_attribute('role')=='button'
            viewer.locator('#frame').focus();viewer.keyboard.press('Enter')
            expect(host.locator('#marks')).to_be_visible(timeout=3000)
            expect(host.locator('#marks')).not_to_be_visible(timeout=4000)
            viewer.keyboard.press('Space')
            expect(host.locator('#marks')).to_be_visible(timeout=3000)
            expect(host.locator('#marks')).not_to_be_visible(timeout=4000)
            viewer.emulate_media(color_scheme="dark", reduced_motion="reduce")
            viewer.locator('#lang').click()
            expect(viewer.locator('#qualityPanel summary')).to_have_text('Playback details')
            expect(viewer.locator('#messages .event').first).to_have_text('Both confirmed · This session only')
            for size in (320,390,760):
                viewer.set_viewport_size({'width':size,'height':800})
                no_overflow(viewer)
            snap(viewer,'02-night-playback')
            viewer.set_viewport_size({'width':410,'height':850})
            viewer.locator('#lang').click()
            viewer.emulate_media(color_scheme="light", reduced_motion="no-preference")
            expect(viewer.locator('#messages .event').first).to_have_text('双方已确认 · 仅本次有效')
            print('LOCAL_RENDER_STATS_AND_KEYBOARD_MARKS_OK',flush=True)
            print('PRIVATE_PREVIEW_AND_DISCARD_OK',flush=True)
            # Pausing this synthetic player exercises a real gap in rendering.
            player.evaluate("v => v.pause()")
            expect(badge).to_have_attribute('data-playback','quiet',timeout=7500)
            expect(note).to_be_visible()
            expect(note).to_contain_text('静态内容')
            player.evaluate("v => v.play()")
            expect(badge).to_have_attribute('data-playback','playing',timeout=6000)
            expect(note).not_to_be_visible()
            print('STALE_PICTURE_AND_RESUME_OK',flush=True)
            malicious='<sample>text only</sample>'
            viewer.locator('#chat').fill(malicious)
            viewer.locator('#send').click()
            expect(host.locator('#messages')).to_contain_text(malicious)
            assert host.locator('#messages sample').count()==0
            host.locator('#chat').fill('这是一条双端消息。');host.locator('#send').click()
            expect(viewer.locator('#messages')).to_contain_text('双端消息')
            viewer.locator('#frame').click()
            expect(host.locator('#marks')).to_be_visible(timeout=3000)
            expect(host.locator('#marks')).not_to_be_visible(timeout=4000)
            print('REAL_RTC_STREAM_CHAT_ANNOTATION_OK',flush=True)
            host.keyboard.press('Escape')
            for pg in host,viewer: expect(pg.locator('#screen')).not_to_be_visible()
            assert viewer.evaluate("() => !document.querySelector('#screen').srcObject")
            expect(viewer.locator('#qualityPanel')).not_to_be_visible()
            assert viewer.locator('#frame').get_attribute('role') is None
            assert viewer.locator('#qualityPanel').get_attribute('open') is None
            for metric in ('firstFrame','observedFrames','renderRate'):
                assert viewer.locator('#'+metric).text_content()==''
            assert badge.get_attribute('data-playback') is None
            assert note.text_content()==''
            print('RECEIVER_STATS_REVOKED_OK',flush=True)
            # A browser with no per-frame API must not claim live or missing.
            player.evaluate("v => {v.requestVideoFrameCallback=undefined;}")
            host.locator('#demo').click();host.locator('#publish').click();frame_ready(viewer)
            expect(badge).to_have_attribute('data-playback','unknown')
            expect(note).to_contain_text('未提供逐帧数据')
            assert viewer.locator('#observedFrames').text_content()=='—'
            player.evaluate("v => {delete v.requestVideoFrameCallback;}")
            host.locator('#stop').click()
            expect(viewer.locator('#screen')).not_to_be_visible()
            host.locator('#demo').click();host.locator('#publish').click();frame_ready(viewer)
            expect(badge).to_have_attribute('data-playback','playing')
            expect(note).not_to_be_visible()
            assert int(viewer.locator('#firstFrame').text_content().split()[0]) < 4000
            print('UNSUPPORTED_AND_RESTART_FRAME_STATE_OK',flush=True)
            host.locator('#end').click()
            for pg in host,viewer:
                expect(pg.locator('#landing')).to_be_visible()
                assert pg.locator('#messages').inner_text()==''
                assert pg.locator('#digits').inner_text()==''
            print('REVOKE_AND_CLEAR_OK',flush=True)
            pair(host,viewer)
            host.locator('#demo').click();host.locator('#publish').click();frame_ready(viewer)
            host.locator('#chat').fill('请标记你要讨论的位置。');host.locator('#send').click()
            viewer.locator('#chat').fill('这段曲线的变化很明显。');viewer.locator('#send').click()
            expect(host.locator('#messages')).to_contain_text('曲线')
            viewer.locator('#frame').click()
            expect(host.locator('#marks')).to_be_visible(timeout=3000)
            snap(host,'03-session-host');snap(viewer,'03-viewer-phone')
            viewer.set_viewport_size({'width':1080,'height':760})
            snap(viewer,'04-tablet');no_overflow(viewer)
            if viewer.locator('#full').is_visible():
                viewer.locator('#full').click()
                viewer.wait_for_function('!!document.fullscreenElement',timeout=5000)
                viewer.evaluate("document.exitFullscreen()")
            viewer.close();expect(host.locator('#landing')).to_be_visible()
            print('DISCONNECT_AND_CLEANUP_OK',flush=True)
            viewer=b.new_page()
            viewer.on('pageerror',lambda exc: errors.append(str(exc)))
            viewer.on('request',lambda req: external.append(req.url) if not req.url.startswith(url) else None)
            viewer.goto(url)
            pair(host,viewer)
            host.locator('#demo').click()
            host.locator('#publish').click()
            frame_ready(viewer)
            server.stdin.write('close\n');server.stdin.flush()
            assert server.wait(6)==0
            for pg in host,viewer:
                expect(pg.locator('#landing')).to_be_visible(timeout=6000)
                assert pg.evaluate("() => !document.querySelector('#screen').srcObject")
                assert pg.locator('#messages').inner_text()==''
                # Either the peer closed first or the transport failed first.
                # In either case a dead local launcher must not offer retry loops.
                if pg.locator('#create').is_enabled():
                    pg.locator('#create').click()
                expect(pg.locator('#deadline')).to_contain_text('联系不上本机入口',timeout=6000)
                expect(pg.locator('#create')).to_be_disabled()
                expect(pg.locator('#join')).to_be_disabled()
                assert not pg.locator('#name').input_value()
            print('NATIVE_CLOSE_CLEARS_BOTH_VIEWS_OK',flush=True)
            assert not external, 'external request observed'
            assert not errors,errors
            assert all(status in (410,404) for status,_ in responses),responses
            print('E2E_OK',flush=True)
        except BaseException:
            for pg,name in [(host,'host'),(viewer,'viewer')]:
                if not pg.is_closed():
                    if pg.locator('#pending').is_hidden(): snap(pg,'error-'+name)
                    print(name,'page status:',pg.locator('#notice').inner_text()[:160],flush=True)
            print('errors',errors,'http',responses,flush=True)
            raise
        finally:browser.close()
if __name__=='__main__':main()
