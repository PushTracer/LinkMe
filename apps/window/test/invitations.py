"""Real elapsed-time checks of three unfinished local invitations, no media."""
import os
import time

from e2e import expect, local_server, sync_playwright


def invite(host):
    before = time.monotonic()
    host.locator("#create").click()
    expect(host.locator("#copy")).to_be_visible()
    code = host.locator("#digits").inner_text()
    assert len(code.replace(" ", "")) == 12
    return before, code


def request(host, guest):
    _, code = invite(host)
    guest.locator("#code").fill(code)
    before = time.monotonic()
    guest.locator("#join").click()
    expect(host.locator("#accept")).to_be_visible()
    return before, code


def cleared(pages):
    for page in pages:
        expect(page.locator("#landing")).to_be_visible(timeout=8000)
        expect(page.locator("#create")).to_be_enabled()
        expect(page.locator("#join")).to_be_enabled()
        for field in ("#digits", "#peerName", "#peerLive", "#ttl", "#liveTime", "#messages", "#metrics"):
            assert not page.locator(field).text_content()
        for field in ("#confirm", "#accept", "#copy", "#live", "#screen", "#marks", "#boxMode"):
            expect(page.locator(field)).not_to_be_visible()
        assert page.locator("#screen").evaluate("v=>v.srcObject===null")


def main():
    if not __debug__:
        raise RuntimeError("Keep assertions enabled.")
    with local_server() as (url, _), sync_playwright() as p:
        browser = p.chromium.launch(headless=True, channel=os.getenv("BROWSER_CHANNEL"),
                                    executable_path=os.getenv("CHROMIUM_BIN") or None)
        errors = []
        try:
            pages = [browser.new_context(locale="zh-CN", viewport={"width": width, "height": 820}).new_page()
                     for width in (360, 1120, 375, 1280, 320)]
            for page in pages:
                page.on("pageerror", lambda _: errors.append("error"))
                page.on("request", lambda req: errors.append("external") if not req.url.startswith(url+"/") else None)
                page.goto(url)
            alone, waiting, pending, verified, other = pages
            opened, old = invite(alone)
            requested, unused = request(waiting, pending)
            _, unconfirmed = request(verified, other)
            accepted = time.monotonic()
            verified.locator("#accept").click()
            for page in (verified, other):
                expect(page.locator("#confirm")).to_be_visible()
            assert verified.locator("#digits").inner_text() == other.locator("#digits").inner_text()
            verified.locator("#confirm").click()
            expect(verified.locator("#status")).to_contain_text("等待另一方")
            print("THREE_UNFINISHED_SESSIONS", flush=True)
            # Wait at the real deadlines, never adjust a system or page clock.
            while time.monotonic()-requested < 54:
                for page in pages:
                    expect(page.locator("#pending")).to_be_visible()
                    assert page.locator("#screen").evaluate("v=>!v.srcObject")
                    expect(page.locator("#live")).not_to_be_visible()
                alone.wait_for_timeout(2500)
            expect(waiting.locator("#landing")).to_be_visible(timeout=16000)
            assert 56 <= time.monotonic()-requested <= 70
            cleared([waiting, pending])
            expect(verified.locator("#landing")).to_be_visible(timeout=16000)
            assert 56 <= time.monotonic()-accepted <= 72
            cleared([verified, other])
            print("UNANSWERED_AND_SINGLE_CONFIRMATION_EXPIRED", flush=True)
            expect(alone.locator("#copy")).to_be_visible()
            expect(alone.locator("#landing")).to_be_visible(timeout=70000)
            assert 116 <= time.monotonic()-opened <= 130
            cleared([alone])
            for page, code in [(pending, old), (other, unused), (alone, unconfirmed)]:
                page.locator("#code").fill(code)
                page.locator("#join").click()
                expect(page.locator("#notice")).to_contain_text("邀请码无效")
                expect(page.locator("#live")).not_to_be_visible()
            # An expired invitation does not close the entire launcher.
            _, fresh = invite(waiting)
            assert fresh not in (unused, old, unconfirmed)
            waiting.locator("#cancel").click()
            cleared([waiting])
            assert not errors, errors
            print("UNUSED_INVITE_EXPIRED_ALL_REPLAYS_REFUSED_FRESH_INVITE_OK", flush=True)
        finally:
            browser.close()


if __name__ == "__main__":
    main()
