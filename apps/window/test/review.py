"""Synthetic two-party flow: a scrolled-off draft cannot unlock sharing."""
import os
import time

from e2e import expect, frame_ready, local_server, pair, sync_playwright


def scroll_away(host):
    host.evaluate("()=>window.scrollTo(0,document.documentElement.scrollHeight)")
    assert host.locator("#screen").evaluate("e=>e.getBoundingClientRect().bottom<0")


def not_sent(viewer):
    assert not viewer.locator("#screen").evaluate("e=>!!e.srcObject")
    expect(viewer.locator("#screen")).not_to_be_visible()


def replace_chart(host):
    # Synthetic chart only. Replace the local track with its own clone.
    host.locator("#screen").evaluate("""v=>{
        const stream=v.srcObject;
        window.oldChart=stream.getVideoTracks()[0];
        window.newChart=oldChart.clone();
        stream.removeTrack(oldChart);
        stream.addTrack(newChart);
    }""")
    expect(host.locator("#demo")).to_be_visible(timeout=4000)
    assert host.evaluate("oldChart.readyState==='ended' && newChart.readyState==='ended'")
    not_sent(host)


def main():
    if not __debug__:
        raise RuntimeError("Keep test assertions enabled.")
    with local_server() as (url, _), sync_playwright() as p:
        browser = p.chromium.launch(headless=True, channel=os.getenv("BROWSER_CHANNEL"),
                                    executable_path=os.getenv("CHROMIUM_BIN") or None)
        try:
            pages = [browser.new_context(locale="zh-CN", viewport={"width": w, "height": h}).new_page()
                     for w, h in [(390, 540), (1000, 810)]]
            errors = []
            for pg in pages:
                pg.on("pageerror", lambda _: errors.append("page error"))
                pg.on("request", lambda req: errors.append("external")
                      if not req.url.startswith(url + "/") else None)
                pg.goto(url)
            host, viewer = pages
            pair(host, viewer)
            publish = host.locator("#publish")
            host.locator("#demo").click()
            expect(publish).to_be_visible()
            scroll_away(host)
            host.wait_for_timeout(1600)
            expect(publish).to_be_disabled()
            expect(publish).to_have_text("请先查看预览")
            not_sent(viewer)
            print("OFFSCREEN_DRAFT_BLOCKED", flush=True)

            host.locator("#jumpDraft").click()
            expect(host.locator("#draftWarning")).to_be_focused()
            host.wait_for_timeout(450)
            scroll_away(host)
            host.wait_for_timeout(1200)
            expect(publish).to_be_disabled()
            not_sent(viewer)
            print("INTERRUPTED_REVIEW_BLOCKED", flush=True)

            host.locator("#jumpDraft").press("Enter")
            expect(host.locator("#screen")).to_be_in_viewport()
            expect(host.locator("#draftWarning")).to_be_focused()
            expect(publish).to_be_enabled(timeout=5000)
            scroll_away(host)
            expect(publish).to_be_enabled()
            not_sent(viewer)
            publish.click()
            frame_ready(viewer)
            host.locator("#stop").click()
            expect(viewer.locator("#screen")).not_to_be_visible()
            not_sent(viewer)
            print("VISIBLE_REVIEW_THEN_SCROLL_CONFIRM_REVOKE_OK", flush=True)

            started = time.monotonic()
            host.locator("#demo").click()
            expect(publish).to_be_visible()
            scroll_away(host)
            host.wait_for_timeout(1400)
            expect(publish).to_be_disabled()
            not_sent(viewer)
            # Keep this second draft offscreen. Reviewing it near the end
            # must not start a new 30-second grant. Hold a reference to
            # the synthetic local track to verify release, not just hiding.
            host.locator("#screen").evaluate("v=>{window.chartTrack=v.srcObject.getVideoTracks()[0]}")
            assert host.evaluate("chartTrack.readyState==='live'")
            host.wait_for_timeout(23100)
            not_sent(viewer)
            expect(publish).to_be_disabled()
            host.locator("#jumpDraft").click()
            expect(publish).to_be_enabled(timeout=3500)
            not_sent(viewer)
            expect(publish).not_to_be_visible(timeout=8500)
            elapsed = time.monotonic() - started
            assert 28 <= elapsed <= 36, elapsed
            assert host.evaluate("chartTrack.readyState==='ended'")
            not_sent(host)
            not_sent(viewer)
            expect(host.locator("#jumpDraft")).not_to_be_visible()
            print("REAL_EXPIRY_NO_EXTENSION_TRACK_ENDED", round(elapsed, 2), flush=True)
            for live in (False, True):
                host.locator("#demo").click()
                host.locator("#jumpDraft").click()
                expect(publish).to_be_enabled(timeout=5000)
                if live:
                    publish.click()
                    frame_ready(viewer)
                replace_chart(host)
                expect(viewer.locator("#screen")).not_to_be_visible(timeout=4000)
                not_sent(viewer)
                print("TRACK_CHANGE_REVOKED", "live" if live else "draft", flush=True)
            host.locator("#end").click()
            expect(viewer.locator("#landing")).to_be_visible()
            assert not errors, errors
            print("NEW_DRAFT_REQUIRES_FRESH_REVIEW_OK", flush=True)
        finally:
            browser.close()


if __name__ == "__main__":
    main()
