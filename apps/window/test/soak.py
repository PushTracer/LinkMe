"""Wall-clock consent regression. Two fresh contexts, synthetic content only.

The run takes 30 minutes. It samples short live-video intervals, not a
30-minute continuous video stream. Do not run Python with -O.
"""
import os
import time

from e2e import expect, frame_ready, local_server, pair, sync_playwright


def absent(page):
    expect(page.locator("#screen")).not_to_be_visible(timeout=6000)
    assert page.locator("#screen").evaluate("v => !v.srcObject")


def remaining(page):
    stamp = page.locator("#liveTime").inner_text().split(":")
    assert len(stamp) == 2 and all(n.isdigit() for n in stamp)
    return 60 * int(stamp[0]) + int(stamp[1])


def main():
    if not __debug__:
        raise RuntimeError("Leave test assertions on.")
    with local_server() as (url, _), sync_playwright() as p:
        browser = p.chromium.launch(headless=True, channel=os.getenv("BROWSER_CHANNEL"),
                                    executable_path=os.getenv("CHROMIUM_BIN") or None)
        try:
            pages = [browser.new_context(locale="zh-CN").new_page() for _ in range(2)]
            host, viewer = pages
            errors = []
            for page in pages:
                page.on("pageerror", lambda _: errors.append("page error"))
                page.on("request", lambda r: errors.append("external request") if not r.url.startswith(url + "/") else None)
                page.goto(url)
            pair(host, viewer)
            started = time.monotonic()
            left = remaining(host)
            assert 1794 <= left <= 1800
            host.locator("#demo").click()
            expect(host.locator("#publish")).to_be_visible()
            draft = time.monotonic()
            absent(viewer)
            expect(host.locator("#publish")).not_to_be_visible(timeout=35000)
            elapsed = time.monotonic() - draft
            assert 28 <= elapsed <= 36, elapsed
            for page in pages:
                absent(page)
            print("REAL_PRIVATE_TIMEOUT_OK", round(elapsed, 2), flush=True)
            # Keep the native helper and two separate contexts alive, checking
            # the consent clock throughout. The machine must not suspend.
            for index, milestone in enumerate((35, 300, 600, 900, 1200, 1500, 1770)):
                while time.monotonic() - started < milestone:
                    to_go = milestone - (time.monotonic() - started)
                    host.wait_for_timeout(max(1, int(min(10, to_go) * 1000)))
                    assert not errors
                    for page in pages:
                        expect(page.locator("#live")).to_be_visible(timeout=3000)
                        now = remaining(page)
                        assert abs(now - left + time.monotonic() - started) < 5
                host.locator("#demo").click()
                host.locator("#publish").click()
                frame_ready(viewer)
                viewer.locator("#frame").click()
                expect(host.locator("#marks")).to_be_visible(timeout=3000)
                viewer.locator("#chat").fill("Sample " + str(index))
                viewer.locator("#send").click()
                expect(host.locator("#messages")).to_contain_text("Sample " + str(index))
                print("WALL_CLOCK_SAMPLE", index + 1, remaining(host), flush=True)
                if milestone < 1770:
                    host.locator("#stop").click()
                    for page in pages:
                        absent(page)
            for page in pages:
                expect(page.locator("#landing")).to_be_visible(timeout=43000)
                absent(page)
                for field in ("#messages", "#digits", "#peerLive", "#metrics"):
                    assert page.locator(field).inner_text() == ""
            elapsed = time.monotonic() - started
            assert left - 4 <= elapsed <= left + 7, elapsed
            assert not errors, errors
            print("WALL_CLOCK_EXPIRY_CLEARS_BOTH_OK", round(elapsed, 2), flush=True)
        finally:
            browser.close()


if __name__ == "__main__":
    main()
