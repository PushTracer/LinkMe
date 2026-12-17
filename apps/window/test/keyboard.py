"""Keyboard-only flows in isolated synthetic browser contexts. No real capture."""
import os

from e2e import expect, frame_ready, local_server, sync_playwright


def checks(page):
    result = page.evaluate("""()=>{
        const all=[...document.querySelectorAll('button,input,summary,[role=button]')];
        const issues=all.filter(node=>{
            const r=node.getBoundingClientRect();
            return r.width>0&&r.height>0&&(
                r.width<24||r.height<24||r.left < -1||r.right>innerWidth+1||
                (node.nodeName!=='INPUT' && node.scrollWidth>node.clientWidth+2)
            );
        });
        return [document.documentElement.scrollWidth-innerWidth,issues.map(n=>n.id||n.nodeName)];
    }""")
    assert result == [0, []], result


def focused(page, control):
    element = page.locator("#"+control)
    expect(element).to_be_focused()
    expect(element).to_be_in_viewport()
    assert element.evaluate("e=>!e.disabled && !!e.getClientRects().length")


def press(page, control):
    page.locator("#"+control).press("Enter")


def new_tab(browser, url, width, mode, forced, errors):
    ctx = browser.new_context(locale="zh-CN", viewport={"width": width, "height": 660},
                              color_scheme=mode, forced_colors=forced, reduced_motion="reduce")
    page = ctx.new_page()
    page.on("pageerror", lambda _: errors.append("page error"))
    page.on("request", lambda req: errors.append("external") if not req.url.startswith(url + "/") else None)
    page.goto(url)
    return page


def landing(browser, url, errors):
    for width, mode, forced in [(320, "light", "active"), (375, "dark", "none"), (1024, "dark", "active")]:
        page = new_tab(browser, url, width, mode, forced, errors)
        try:
            for language in ("zh-CN", "en"):
                if language == "en":
                    press(page, "lang")
                expect(page.locator("html")).to_have_attribute("lang", language)
                expect(page.locator("#create")).to_be_enabled()
                checks(page)
                page.locator("#supportPanel summary").press("Enter")
                expect(page.locator("#refreshSupport")).to_be_visible()
                checks(page)
                page.locator("#supportPanel summary").press("Enter")
                press(page, "create")
                expect(page.locator("#copy")).to_be_visible()
                focused(page, "status")
                checks(page)
                page.keyboard.press("Escape")
                focused(page, "create")
                expect(page.locator("#digits")).to_be_empty()
        finally:
            page.context.close()
    print("KEYBOARD_INVITE_ESCAPE_AND_TARGET_SIZES_OK", flush=True)


def live(browser, url, errors):
    host, guest = [new_tab(browser, url, w, "dark", "active", errors) for w in (1120, 320)]
    press(host, "create")
    expect(host.locator("#copy")).to_be_visible()
    code = host.locator("#digits").inner_text()
    guest.locator("#code").fill(code)
    press(guest, "code")
    expect(host.locator("#accept")).to_be_visible()
    focused(host, "status")
    press(host, "accept")
    for page in (host, guest):
        expect(page.locator("#confirm")).to_be_visible()
        focused(page, "status")
        checks(page)
    assert host.locator("#digits").inner_text() == guest.locator("#digits").inner_text()
    press(host, "confirm")
    expect(host.locator("#confirm")).not_to_be_visible()
    focused(host, "status")
    press(guest, "confirm")
    for page in (host, guest):
        expect(page.locator("#live")).to_be_visible()
        focused(page, "liveBadge")
    press(host, "demo")
    expect(host.locator("#publish")).to_be_enabled()
    focused(host, "draftWarning")
    host.keyboard.press("Tab")
    focused(host, "publish")
    host.keyboard.press("Tab")
    focused(host, "discard")
    host.keyboard.press("Enter")
    expect(host.locator("#demo")).to_be_visible()
    focused(host, "liveBadge")
    guest.keyboard.press("Tab")
    focused(guest, "chat")
    guest.keyboard.type("synthetic unsent note")
    # Put the editor at the lower edge. Incoming controls must not push it
    # off screen while it is focused, or steal pending text.
    guest.locator("#chat").evaluate("e=>e.scrollIntoView({block:'end'})")
    focused(guest, "chat")
    press(host, "demo")
    expect(host.locator("#publish")).to_be_enabled()
    focused(host, "draftWarning")
    host.keyboard.press("Tab")
    focused(host, "publish")
    host.keyboard.press("Enter")
    frame_ready(guest)
    focused(host, "liveBadge")
    focused(guest, "chat")
    expect(guest.locator("#chat")).to_have_value("synthetic unsent note")
    assert guest.locator("#chat").evaluate("e=>e.getBoundingClientRect().bottom <= innerHeight + 1")
    # A user intentionally scrolling to the chart must not be pulled back.
    guest.evaluate("window.scrollTo(0,0)")
    guest.wait_for_timeout(1000)
    assert guest.evaluate("scrollY === 0 && document.activeElement.id === 'chat'")
    for page in (host, guest):
        checks(page)
    press(guest, "boxMode")
    focused(guest, "frame")
    guest.keyboard.press("Escape")
    focused(guest, "frame")
    press(host, "stop")
    expect(guest.locator("#screen")).not_to_be_visible()
    for page in (host, guest):
        focused(page, "liveBadge")
    press(guest, "end")
    for page in (host, guest):
        focused(page, "create")
        expect(page.locator("#chat")).to_have_value("")
    print("FOCUS_THROUGH_CONSENT_PREVIEW_CANCEL_SHARE_CHAT_AND_STOP_OK", flush=True)


def main():
    if not __debug__:
        raise RuntimeError("Keep test assertions enabled.")
    with local_server() as (url, _), sync_playwright() as p:
        browser = p.chromium.launch(headless=True, channel=os.getenv("BROWSER_CHANNEL"),
                                    executable_path=os.getenv("CHROMIUM_BIN") or None)
        errors = []
        try:
            landing(browser, url, errors)
            live(browser, url, errors)
            assert not errors, errors
        finally:
            browser.close()


if __name__ == "__main__":
    main()
