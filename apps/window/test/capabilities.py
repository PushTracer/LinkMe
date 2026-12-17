"""Exercise passive browser checks on synthetic sessions only.

A test may remove features in its own disposable context. It never grants a
permission, opens a picker, reads the OS clipboard or touches a real desktop.
"""
import os

from e2e import expect, frame_ready, local_server, no_overflow, snap, sync_playwright

MASKS = {
    "noCore": "Object.defineProperty(window,'RTCPeerConnection',{value:undefined});",
    "noPicker": "Object.defineProperty(navigator,'mediaDevices',{value:undefined});",
    "noDemo": "Object.defineProperty(HTMLCanvasElement.prototype,'captureStream',{value:undefined});",
    "manual": "Object.defineProperty(navigator,'clipboard',{value:undefined});",
    "noStats": "Object.defineProperty(HTMLVideoElement.prototype,'requestVideoFrameCallback',{value:undefined});",
}


def main():
    if not __debug__:
        raise RuntimeError("Leave test assertions on.")
    with local_server() as (url, _), sync_playwright() as p:
        browser = p.chromium.launch(headless=True, channel=os.getenv("BROWSER_CHANNEL"),
                                    executable_path=os.getenv("CHROMIUM_BIN") or None)
        errors, calls = [], []

        def landing(width, *masks):
            ctx = browser.new_context(locale="zh-CN", viewport={"width": width, "height": 840},
                                      color_scheme="dark" if width < 400 else "light")
            if masks:
                ctx.add_init_script("".join(MASKS[key] for key in masks))
            page = ctx.new_page()
            page.on("pageerror", lambda _: errors.append("page error"))
            page.on("request", lambda req: errors.append("external") if not req.url.startswith(url + "/")
                    else calls.append("action") if req.method != "GET" else None)
            page.goto(url)
            expect(page.locator("#supportPanel")).to_be_visible()
            if not page.locator("#supportPanel").evaluate("el => el.open"):
                page.locator("#supportPanel summary").click()
            page.locator("#refreshSupport").click()
            expect(page.locator("#checkResult")).to_contain_text("检查完成")
            no_overflow(page)
            return page

        try:
            unavailable = landing(320, "noCore")
            expect(unavailable.locator("#roleCards")).not_to_be_visible()
            expect(unavailable.locator("#identity")).not_to_be_visible()
            for key in ("#create", "#join", "#code", "#name"):
                expect(unavailable.locator(key)).to_be_disabled()
            expect(unavailable.locator("#supportNote")).to_contain_text("浏览器")
            unavailable.locator("#lang").click()
            expect(unavailable.locator("#supportSummary")).to_have_text("Session unsupported")
            expect(unavailable.locator("#check-core")).to_have_text("Unavailable")
            no_overflow(unavailable)
            snap(unavailable, "05-check-unsupported")
            unavailable.context.close()
            normal = landing(1280)
            expect(normal.locator("#check-core")).to_have_text("接口可用")
            expect(normal.locator("#check-demo")).to_have_text("接口可用")
            snap(normal, "05-check-desktop")
            if normal.locator("#check-picker").get_attribute("data-state") == "present":
                restricted = landing(710, "noDemo")
                expect(restricted.locator("#supportSummary")).to_have_text("仅可选择窗口")
                expect(restricted.locator("#create")).to_be_enabled()
                restricted.context.close()
            normal.context.close()
            host = landing(1120, "noPicker", "manual")
            viewer = landing(360, "noPicker", "noDemo", "noStats")
            expect(host.locator("#supportSummary")).to_have_text("仅可分享测试图")
            expect(host.locator("#check-copy")).to_have_text("需手动复制")
            expect(host.locator("#hostTitle")).to_have_text("演示测试图")
            expect(viewer.locator("#supportSummary")).to_have_text("仅可请求观看")
            expect(viewer.locator("#hostCard")).not_to_be_visible()
            expect(viewer.locator("#headline")).to_have_text("加入只读协助")
            expect(viewer.locator("#check-timing")).to_have_text("无法逐帧统计")
            expect(viewer.locator("#create")).to_be_disabled()
            expect(viewer.locator("#join")).to_be_enabled()
            snap(viewer, "05-check-view-only")
            viewer.locator("#lang").click()
            expect(viewer.locator("#supportSummary")).to_have_text("Viewing only")
            no_overflow(viewer)
            viewer.locator("#lang").click()
            assert not errors and not calls, "passive check must not start a session"
            print("PASSIVE_PREFLIGHT_NO_ACTIONS_OK", flush=True)

            host.locator("#create").click()
            expect(host.locator("#copy")).to_have_text("选中邀请码")
            host.locator("#copy").click()
            code = host.evaluate("window.getSelection().toString()")
            assert len(code.replace(" ", "")) == 12
            assert code == host.locator("#digits").inner_text()
            viewer.locator("#code").fill(code)
            viewer.locator("#join").click()
            expect(host.locator("#accept")).to_be_visible()
            expect(host.locator("#notice")).not_to_be_visible()
            host.locator("#accept").click()
            for page in (host, viewer):
                expect(page.locator("#confirm")).to_be_visible()
            assert host.locator("#digits").inner_text() == viewer.locator("#digits").inner_text()
            assert not host.evaluate("window.getSelection().toString()")
            host.locator("#confirm").click()
            viewer.locator("#confirm").click()
            expect(host.locator("#demo")).to_be_visible()
            expect(host.locator("#share")).not_to_be_visible()
            expect(viewer.locator("#share")).not_to_be_visible()
            expect(viewer.locator("#demo")).not_to_be_visible()
            host.locator("#demo").click()
            host.locator("#publish").click()
            frame_ready(viewer)
            expect(viewer.locator("#liveBadge")).to_have_attribute("data-playback", "unknown")
            viewer.locator("#end").click()
            for page in (host, viewer):
                expect(page.locator("#landing")).to_be_visible()
                assert page.locator("#digits").inner_text() == ""
                assert page.locator("#screen").evaluate("v => !v.srcObject")
            expect(viewer.locator("#create")).to_be_disabled()
            expect(viewer.locator("#join")).to_be_enabled()
            assert not errors, errors
            print("MANUAL_SELECTION_AND_VIEWER_ONLY_REVOKE_OK", flush=True)
        finally:
            browser.close()


if __name__ == "__main__":
    main()
