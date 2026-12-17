"""Exercise one-sided interruption and fresh consent in two LOCAL browser contexts.

The runner creates the local service, generates only the built-in chart, and
routes only that temporary service. No OS network settings, endpoint discovery,
real capture, screenshots, credentials or third-party services.
"""
import json
import os
import time
from urllib.parse import urlsplit

from e2e import expect, frame_ready, local_server, pair, sync_playwright

REVOKE_LIMIT_MS = 8000
FRAME_LIMIT_MS = 10000
RESTORED_WAIT_MS = 1200
ROLES = ("host", "viewer")
ACTIVE = ("#confirm", "#publish", "#share", "#demo", "#live", "#screen", "#marks",
          "#qualityPanel")
EMPTY = ("#messages", "#digits", "#peerLive", "#metrics", "#observedFrames",
         "#firstFrame", "#liveTime", "#ttl")


def elapsed(start):
    return (time.perf_counter_ns() - start + 999_999) // 1_000_000


def no_media(page):
    assert page.locator("#screen").evaluate("v=>v.srcObject===null")
    expect(page.locator("#screen")).not_to_be_visible()


def prepared(page):
    expect(page.locator("#landing")).to_be_visible()
    expect(page.locator("#create")).to_be_enabled()
    expect(page.locator("#join")).to_be_enabled()


def build_pages(browser, url, problems, requests):
    result = {}
    for role, width in zip(ROLES, (1280, 410)):
        ctx = browser.new_context(locale="zh-CN", viewport={"width": width, "height": 840},
                                  service_workers="block")
        def local_only(route):
            if route.request.url.startswith(url + "/"):
                route.continue_()
            else:
                problems.append("external request")
                route.abort()
        ctx.route("**/*", local_only)
        page = ctx.new_page()
        page.on("pageerror", lambda _: problems.append("page error"))
        def count_api(req, role=role):
            if req.url.startswith(url + "/api/"):
                requests[role].append(req.url[len(url + "/api/"):])
        page.on("request", count_api)
        page.goto(url)
        prepared(page)
        result[role] = page
    return result


def start_chart(host, viewer):
    no_media(host)
    no_media(viewer)
    host.locator("#demo").click()
    expect(host.locator("#jumpDraft")).to_be_visible()
    host.locator("#jumpDraft").click()
    expect(host.locator("#publish")).to_be_enabled(timeout=6000)
    no_media(viewer)
    # Observe the actual playback of this document's synthetic chart. Sample
    # using the same runner clock on both sides, including browser scheduling.
    viewer.locator("#screen").evaluate("""v=>{
      const observation={frames:0};window.localChartObservation=observation;
      function frame(){
        observation.frames++;
        if(observation.frames<3)v.requestVideoFrameCallback(frame);
      }
      v.requestVideoFrameCallback(frame);
    }""")
    start = time.perf_counter_ns()
    host.locator("#publish").click(timeout=4000)
    viewer.wait_for_function("()=>window.localChartObservation.frames>0", timeout=FRAME_LIMIT_MS)
    first = elapsed(start)
    assert 0 <= first <= FRAME_LIMIT_MS, "local first observation exceeded limit"
    viewer.wait_for_function("()=>window.localChartObservation.frames===3", timeout=FRAME_LIMIT_MS)
    frame_ready(viewer)
    for page in (host, viewer):
        page.locator("#screen").evaluate("""v=>{
          const tracks=v.srcObject.getTracks();
          if(tracks.length!==1||tracks[0].kind!=='video'||tracks[0].readyState!=='live')
            throw Error('expected one live synthetic video track');
          const previous=window.localChartTrack;
          if(previous&&(previous===tracks[0]||previous.readyState!=='ended'))
            throw Error('fresh grant must not reuse the previous track');
          window.localChartTrack=tracks[0];
        }""")
    return first


def cleared(page):
    return page.evaluate("""()=>document.querySelector('#landing').hidden===false&&
      document.querySelector('#live').hidden===true&&
      document.querySelector('#screen').srcObject===null&&
      window.localChartTrack?.readyState==='ended'""")


def both_cleared(pages, start):
    observed = {}
    while elapsed(start) <= REVOKE_LIMIT_MS and len(observed) != len(ROLES):
        for role, page in pages.items():
            if role not in observed and cleared(page):
                observed[role] = elapsed(start)
        if len(observed) != len(ROLES):
            pages["viewer"].wait_for_timeout(50)
    assert set(observed) == set(ROLES), "cleanup or exact track release not observed on both ends"
    assert max(observed.values()) <= REVOKE_LIMIT_MS
    for page in pages.values():
        for element in ACTIVE:
            expect(page.locator(element)).not_to_be_visible(timeout=1500)
        assert page.evaluate("(ids)=>ids.every(id=>!document.querySelector(id).textContent)", EMPTY)
        expect(page.locator("#chat")).to_have_value("")
        assert not page.evaluate("!!document.fullscreenElement")
        assert page.locator("#frame").get_attribute("role") is None
    return observed


def interruption(pages, url, mode, role):
    page = pages[role]
    blocked = []
    if mode == "api_lost":
        def fail_local_api(route):
            blocked.append(True)
            route.abort()
        page.route(url + "/api/**", fail_local_api)
        start = time.perf_counter_ns()
        observed = both_cleared(pages, start)
        assert blocked, "no authorized local API request was intercepted"
        expect(page.locator("#deadline")).to_contain_text("联系不上本机入口")
        page.unroute(url + "/api/**", fail_local_api)
    elif mode == "browser_offline":
        start = time.perf_counter_ns()
        page.context.set_offline(True)
        assert page.evaluate("navigator.onLine===false")
        observed = both_cleared(pages, start)
        page.context.set_offline(False)
        assert page.evaluate("navigator.onLine===true")
    else:
        raise ValueError("unknown local scenario")
    return observed


def restored(pages, role, old_invite, requests):
    # Clearing the fault is not an approval. Observe a quiet period on both
    # existing web pages before manually reloading the affected entry.
    actions = ("create", "join", "signal", "accept", "confirm", "poll")
    sizes = {key: len(val) for key, val in requests.items()}
    pages["viewer"].wait_for_timeout(RESTORED_WAIT_MS)
    for key, page in pages.items():
        assert not (set(actions) & set(requests[key][sizes[key]:])), "unexpected restart"
        assert cleared(page)
        no_media(page)
    pages[role].reload()
    for page in pages.values():
        prepared(page)
        no_media(page)
    viewer = pages["viewer"]
    viewer.locator("#code").fill(old_invite)
    viewer.locator("#join").click()
    expect(viewer.locator("#notice")).to_contain_text("邀请码无效")
    prepared(viewer)
    no_media(viewer)
    host = pages["host"]
    new_invite = pair(host, viewer)
    assert new_invite != old_invite, "old invite value was reused"
    return start_chart(host, viewer)


def case(browser, url, mode, role):
    problems = []
    requests = {r: [] for r in ROLES}
    pages = build_pages(browser, url, problems, requests)
    host, viewer = [pages[r] for r in ROLES]
    try:
        invite = pair(host, viewer)
        first = start_chart(host, viewer)
        host.locator("#chat").fill("Synthetic check")
        host.locator("#send").click()
        expect(viewer.locator("#messages")).to_contain_text("Synthetic check")
        viewer.locator("#frame").click()
        expect(host.locator("#marks")).to_be_visible(timeout=2500)
        stopped = interruption(pages, url, mode, role)
        fresh_first = restored(pages, role, invite, requests)
        start = time.perf_counter_ns()
        viewer.locator("#end").click()
        final = both_cleared(pages, start)
        assert not problems, problems
        result = {"scope": "loopback_only", "source": "synthetic",
                  "action": mode, "affected": role, "first_observed_ms": first,
                  "revoked_observed_ms": stopped,
                  "restored_without_session": True, "old_invite_rejected": True,
                  "fresh_consent_first_observed_ms": fresh_first,
                  "final_revoked_observed_ms": final}
        print(json.dumps(result, sort_keys=True), flush=True)
    finally:
        for page in pages.values():
            page.context.close()


def main():
    if not __debug__:
        raise RuntimeError("Keep verification assertions enabled.")
    with local_server() as (url, _), sync_playwright() as p:
        endpoint = urlsplit(url)
        assert endpoint.scheme == "http" and endpoint.hostname == "127.0.0.1"
        assert endpoint.port and not endpoint.path and not endpoint.query and not endpoint.fragment
        browser = p.chromium.launch(headless=True, channel=os.getenv("BROWSER_CHANNEL"),
                                    executable_path=os.getenv("CHROMIUM_BIN") or None)
        try:
            for mode in ("api_lost", "browser_offline"):
                for role in ROLES:
                    case(browser, url, mode, role)
        finally:
            browser.close()
    print("LOOPBACK_FRESH_CONSENT_AFTER_ONE_SIDED_INTERRUPTION_OK", flush=True)


if __name__ == "__main__":
    main()
