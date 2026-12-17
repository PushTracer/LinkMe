"""Negative-path check for an isolated machine with NO browser ICE candidate.

This test never changes network settings. A machine offering candidates is
not the environment for this negative test; run e2e.py there instead.
"""
import os

from e2e import expect, local_server, sync_playwright


def main():
    if not __debug__:
        raise RuntimeError("Leave verification assertions on.")
    with local_server() as (url, _), sync_playwright() as p:
        browser = p.chromium.launch(headless=True, channel=os.getenv("BROWSER_CHANNEL"),
                                    executable_path=os.getenv("CHROMIUM_BIN") or None)
        try:
            host, viewer = [browser.new_context(locale="zh-CN").new_page() for _ in range(2)]
            observed = []
            for page in [host, viewer]:
                page.on("pageerror", lambda _: observed.append("error"))
                page.on("request", lambda req: observed.append("external") if not req.url.startswith(url + "/") else None)
                page.goto(url)
            host.locator("#create").click()
            expect(host.locator("#copy")).to_be_visible()
            code = host.locator("#digits").inner_text()
            viewer.locator("#code").fill(code)
            viewer.locator("#join").click()
            expect(host.locator("#accept")).to_be_visible()
            host.locator("#accept").click()
            expect(host.locator("#notice")).to_contain_text("未找到可用的直连网络接口", timeout=18000)
            for page in [host, viewer]:
                expect(page.locator("#landing")).to_be_visible(timeout=7000)
                for control in ("#share", "#demo", "#confirm", "#live", "#screen", "#qualityPanel"):
                    expect(page.locator(control)).not_to_be_visible()
                assert page.locator("#screen").evaluate("v => !v.srcObject")
                for field in ("#messages", "#digits", "#peerLive", "#metrics"):
                    assert page.locator(field).text_content() == ""
            viewer.locator("#code").fill(code)
            viewer.locator("#join").click()
            expect(viewer.locator("#notice")).to_contain_text("邀请码无效")
            assert not observed, observed
            print("NO_ICE_REVOKES_BOTH_AND_FORBIDS_REPLAY_OK", flush=True)
        finally:
            browser.close()


if __name__ == "__main__":
    main()
