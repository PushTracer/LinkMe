"""Exercise expiry in two isolated browser contexts using only a synthetic chart.

Default: shorten ONLY the displayed launcher's local deadline in test HTML.
--wall-clock: no substitutions. Keep the genuine service up for 45 minutes;
exercise one continuous share until its 30-minute grant expires and a new share
until the launcher closes. Never use a private desktop, microphone or camera.
"""
import argparse
import errno
import os
import re
import socket
import time
from urllib.parse import urlsplit

from e2e import expect, frame_ready, local_server, no_overflow, pair, sync_playwright
from soak import absent, remaining


def cleared(pages, *, launcher):
    for page in pages:
        expect(page.locator("#landing")).to_be_visible(timeout=9000)
        absent(page)
        for field in ("#messages", "#digits", "#peerLive", "#metrics", "#liveTime", "#ttl"):
            assert not page.locator(field).inner_text(), field
        if launcher:
            expect(page.locator("#deadline")).to_contain_text("本机入口已到期", timeout=4000)
            expect(page.locator("#localBadge")).to_have_text("入口已关闭")
            for action in ("#create", "#join", "#name", "#code"):
                expect(page.locator(action)).to_be_disabled()
            for field in ("#name", "#code"):
                assert not page.locator(field).input_value()
            expect(page.locator("#portalLine")).not_to_be_visible()
        else:
            expect(page.locator("#create")).to_be_enabled()
            expect(page.locator("#join")).to_be_enabled()
            expect(page.locator("#portalLine")).to_be_visible()


def exercise(pages, errors, lower, upper, *, launcher):
    host, viewer = pages
    pair(host, viewer)
    start = time.monotonic()
    seconds = remaining(host)
    assert lower <= seconds <= upper, seconds
    for page in pages:
        assert abs(seconds - remaining(page)) <= 2
        if launcher:
            expect(page.locator("#deadline")).to_contain_text("本机入口")
        no_overflow(page)
    host.locator("#demo").click()
    expect(host.locator("#publish")).to_be_visible()
    assert remaining(host) <= min(30, seconds)
    host.locator("#publish").click()
    frame_ready(viewer)
    host.locator("#chat").fill("Timing check")
    host.locator("#send").click()
    expect(viewer.locator("#messages")).to_contain_text("Timing check")
    viewer.locator("#frame").click()
    expect(host.locator("#marks")).to_be_visible()
    print("ACTIVE", "launcher" if launcher else "session", seconds, flush=True)
    count = previous = previous_mark = 0
    while (left := start + seconds - time.monotonic()) > 3:
        assert not errors, errors
        for page in pages:
            assert abs(remaining(page) - left) <= 3
            assert page.locator("#live").is_visible()
        if not count:
            viewer.wait_for_function("Number(document.querySelector('#observedFrames').textContent)>0",
                                     timeout=4000)
        current = int(viewer.locator("#observedFrames").text_content())
        assert current > previous, ("no fresh observation", count)
        previous = current
        count += 1
        if left <= 56:
            for page in pages:
                expect(page.locator("#deadline")).to_contain_text("一分钟内")
        elapsed = time.monotonic() - start
        if elapsed - previous_mark >= 298:
            previous_mark = elapsed
            print("CHECKPOINT", round(elapsed), count, current, flush=True)
            viewer.locator("#frame").click()
            expect(host.locator("#marks")).to_be_visible()
        host.wait_for_timeout(max(1000, min(10000, int((left - 2) * 1000))))
    cleared(pages, launcher=launcher)
    elapsed = time.monotonic() - start
    assert abs(seconds - elapsed) < 5
    assert count and previous
    print("GRANT_CLEARED", round(elapsed, 2), "samples", count, "observed", previous, flush=True)


def require_refusal(url):
    # Only the exact loopback address returned by our own test process.
    endpoint = urlsplit(url)
    assert endpoint.hostname == "127.0.0.1" and endpoint.port
    # A closed Windows loopback socket can take over two seconds to return
    # WSAECONNREFUSED. A timeout, any other code, or a live listener MUST fail.
    with socket.socket() as sock:
        sock.settimeout(6)
        started = time.monotonic()
        code = sock.connect_ex((endpoint.hostname, endpoint.port))
        delay = time.monotonic() - started
        print("LISTENER_RESULT", code, "elapsed", round(delay, 3), flush=True)
        assert code in (errno.ECONNREFUSED, 10061), "Listener closure was not verified"


def check_shutdown():
    if not __debug__:
        raise RuntimeError("Leave verification assertions on.")
    with local_server() as (url, _):
        endpoint = urlsplit(url)
        assert endpoint.hostname == "127.0.0.1" and endpoint.port
        # First verify the SAME endpoint was accepting local connections.
        with socket.create_connection((endpoint.hostname, endpoint.port), timeout=3):
            pass
    require_refusal(url)
    print("MANUAL_EXIT_LISTENER_CLOSED", flush=True)


def check_clock_step():
    """Inject a drift in one disposable test page, never in the OS or server."""
    if not __debug__:
        raise RuntimeError("Leave verification assertions on.")
    with local_server() as (url, _), sync_playwright() as p:
        browser = p.chromium.launch(headless=True, channel=os.getenv("BROWSER_CHANNEL"),
                                    executable_path=os.getenv("CHROMIUM_BIN") or None)
        errors = []
        try:
            for stage, offset in (("draft", 2500), ("sharing", -2500), ("viewer", 2500)):
                pages = [browser.new_context(locale="zh-CN", viewport={"width": width, "height": 840})
                         .new_page() for width in (1280, 360)]
                host, viewer = pages
                for page in pages:
                    page.on("pageerror", lambda _: errors.append("page error"))
                    page.on("request", lambda r: errors.append("external") if not r.url.startswith(url + "/") else None)
                    page.goto(url)
                pair(host, viewer)
                host.locator("#demo").click()
                expect(host.locator("#publish")).to_be_enabled(timeout=9000)
                expect(host.locator("#screen")).to_be_visible()
                track = host.locator("#screen").evaluate_handle("v => v.srcObject.getVideoTracks()[0]")
                assert track.evaluate("t => t.readyState") == "live"
                if stage != "draft":
                    host.locator("#publish").click()
                    frame_ready(viewer)
                    viewer.locator("#chat").fill("Temporary text")
                    viewer.locator("#send").click()
                    expect(host.locator("#messages")).to_contain_text("Temporary text")
                else:
                    absent(viewer)
                affected = viewer if stage == "viewer" else host
                undo = affected.evaluate_handle("""delta => {
                  const original=Date.now;
                  Date.now=()=>original()+delta;
                  return ()=>{Date.now=original;};
                }""", offset)
                expect(affected.locator("#deadline")).to_contain_text("计时异常", timeout=6000)
                undo.evaluate("restore => restore()")
                undo.dispose()
                for page in pages:
                    expect(page.locator("#landing")).to_be_visible(timeout=12000)
                    absent(page)
                    for field in ("#messages", "#digits", "#metrics", "#ttl", "#liveTime"):
                        assert not page.locator(field).text_content()
                    for field in ("#chat", "#code"):
                        assert not page.locator(field).input_value()
                    for action in ("#confirm", "#publish", "#live", "#marks", "#qualityPanel"):
                        expect(page.locator(action)).not_to_be_visible()
                assert track.evaluate("t => t.readyState") == "ended"
                track.dispose()
                for field in ("#create", "#join", "#name", "#code"):
                    expect(affected.locator(field)).to_be_disabled()
                affected.locator("#lang").click()
                expect(affected.locator("#deadline")).to_contain_text("timer changed")
                expect(affected.locator("#localBadge")).to_have_text("Page stopped")
                expect(affected.locator("#create")).to_be_disabled()
                no_overflow(affected)
                for page in pages:
                    page.context.close()
                assert not errors, errors
                print("PAGE_CLOCK_STEP_CLEARS_BOTH", stage, flush=True)
        finally:
            browser.close()


def run(wall_clock):
    if not __debug__:
        raise RuntimeError("Leave test assertions on.")
    with local_server() as (url, _), sync_playwright() as p:
        launch = time.monotonic()
        browser = p.chromium.launch(headless=True, channel=os.getenv("BROWSER_CHANNEL"),
                                    executable_path=os.getenv("CHROMIUM_BIN") or None)
        errors = []
        try:
            pages = [browser.new_context(locale="zh-CN", viewport={"width": width, "height": 840})
                     .new_page() for width in (1280, 360)]
            for page in pages:
                page.on("pageerror", lambda _: errors.append("page error"))
                page.on("request", lambda r: errors.append("external") if not r.url.startswith(url + "/") else None)
                if not wall_clock:
                    def shorter(route):
                        response = route.fetch()
                        ms = int((20 - (time.monotonic() - launch)) * 1000)
                        assert 14000 < ms <= 20000
                        content, replaced = re.subn(r'data-portal-ms="\d+"',
                                                    f'data-portal-ms="{ms}"', response.text())
                        assert replaced == 1
                        route.fulfill(response=response, body=content)

                    page.route(url + "/", shorter)
                page.goto(url)
                expect(page.locator("#portalLine")).to_be_visible()
                no_overflow(page)
            if wall_clock:
                exercise(pages, errors, 1790, 1800, launcher=False)
                exercise(pages, errors, 860, 900, launcher=True)
                elapsed = time.monotonic() - launch
                assert 2694 <= elapsed <= 2708
                pages[0].wait_for_timeout(1500)
                require_refusal(url)
                print("WALL_CLOCK_BOTH_CLEARED_LISTENER_CLOSED", round(elapsed, 2), flush=True)
            else:
                exercise(pages, errors, 10, 20, launcher=True)
                print("SHORTENED_BROWSER_DEADLINE_OK", flush=True)
            for page in pages:
                page.locator("#lang").click()
                expect(page.locator("#deadline")).to_contain_text("Local preview expired")
                no_overflow(page)
            assert not errors, errors
        finally:
            browser.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    cases = parser.add_mutually_exclusive_group()
    cases.add_argument("--wall-clock", action="store_true")
    cases.add_argument("--manual-close", action="store_true")
    cases.add_argument("--clock-step", action="store_true", help="interrupt a disposable page clock")
    options = parser.parse_args()
    if options.clock_step:
        check_clock_step()
    elif options.manual_close:
        check_shutdown()
    else:
        run(options.wall_clock)
