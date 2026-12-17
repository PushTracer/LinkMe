"""Application-only highlights on a synthetic test chart. No desktop capture."""
import os

from e2e import expect, frame_ready, local_server, no_overflow, pair, snap, sync_playwright


def inspect_outline(page):
    """Inspect only the transparent annotation overlay, never the video track."""
    return page.locator("#marks").evaluate("""c=>{
      const ctx=c.getContext('2d'),w=c.width,h=c.height;
      const pixels=ctx.getImageData(0,0,w,h).data;
      let left=w,top=h,right=0,bottom=0;
      for(let y=0;y<h;y++)for(let x=0;x<w;x++)if(pixels[4*(y*w+x)+3]){
        left=Math.min(left,x);top=Math.min(top,y);right=Math.max(right,x);bottom=Math.max(bottom,y);
      }
      const center=pixels[(Math.floor(h/2)*w+Math.floor(w/2))*4+3];
      return [left/w,top/h,right/w,bottom/h,center];
    }""")


def tap(viewer, x, y):
    # Convert image-relative positions to CSS coordinates without selecting a
    # letterbox. Two taps also work on a touch device that cannot hover.
    position = viewer.locator("#screen").evaluate("""(el,point)=>{
      const {width:w,height:h}=el.getBoundingClientRect();
      const ratio=Math.min(w/el.videoWidth,h/el.videoHeight);
      return {x:w/2+(point.x-.5)*el.videoWidth*ratio,
              y:h/2+(point.y-.5)*el.videoHeight*ratio};
    }""", {"x": x, "y": y})
    viewer.locator("#frame").tap(position=position)


def main():
    if not __debug__:
        raise RuntimeError("Leave test assertions on.")
    with local_server() as (url, _), sync_playwright() as p:
        browser = p.chromium.launch(headless=True, channel=os.getenv("BROWSER_CHANNEL"),
                                    executable_path=os.getenv("CHROMIUM_BIN") or None)
        errors = []
        try:
            host = browser.new_context(locale="zh-CN", viewport={"width": 1240, "height": 860}).new_page()
            viewer = browser.new_context(locale="zh-CN", viewport={"width": 370, "height": 820},
                                         has_touch=True, color_scheme="dark").new_page()
            for page in (host, viewer):
                page.on("pageerror", lambda _: errors.append("page error"))
                page.on("request", lambda req: errors.append("external") if not req.url.startswith(url + "/") else None)
                page.goto(url)
            pair(host, viewer)
            button, frame = viewer.locator("#boxMode"), viewer.locator("#frame")
            sender, receiver = host.locator("#marks"), viewer.locator("#marks")
            host.locator("#demo").click()
            expect(button).not_to_be_visible()
            host.locator("#publish").click()
            frame_ready(viewer)
            expect(host.locator("#boxMode")).not_to_be_visible()

            button.click()
            tap(viewer, .22, .24)
            expect(receiver).to_have_attribute("data-kind", "draft")
            expect(sender).not_to_be_visible()
            tap(viewer, .223, .245)
            expect(viewer.locator("#tip")).to_contain_text("范围太小")
            expect(sender).not_to_be_visible()
            frame.press("Escape")
            expect(receiver).not_to_be_visible()
            expect(button).to_have_attribute("aria-pressed", "false")
            print("DRAFT_PRIVATE_TINY_AND_ESCAPE_OK", flush=True)

            button.click()
            tap(viewer, .82, .76)
            expect(sender).not_to_be_visible()
            tap(viewer, .18, .24)
            for page in (host, viewer):
                expect(page.locator("#marks")).to_have_attribute("data-kind", "region")
                outline = inspect_outline(page)
                assert all(abs(a-b)<.025 for a,b in zip(outline, (.18, .24, .82, .76))), outline
                assert outline[-1] == 0, "do not cover the chart with a fill"
                no_overflow(page)
            snap(host, "06-region-desktop")
            snap(viewer, "06-region-touch")
            for marks in (sender, receiver):
                expect(marks).not_to_be_visible(timeout=5500)
                assert marks.evaluate("c=>c.width===1&&c.height===1")
            print("TOUCH_REGION_ALIGNED_AUTO_CLEARED_OK", flush=True)

            viewer.locator("#lang").click()
            expect(button).to_have_text("Highlight area")
            button.click()
            frame.press("Control+Enter")
            expect(receiver).to_have_attribute("data-kind", "draft")
            expect(viewer.locator("#tip")).to_contain_text("Select a corner")
            viewer.keyboard.down("Enter")
            viewer.keyboard.down("Enter")  # key repeat is not another selection
            viewer.keyboard.up("Enter")
            expect(viewer.locator("#tip")).to_contain_text("Choose the opposite corner")
            expect(sender).not_to_be_visible()
            frame.press("ArrowLeft")
            frame.press("ArrowUp")
            frame.press("Space")
            expect(sender).to_have_attribute("data-kind", "region")
            print("KEYBOARD_LOCAL_REGION_OK", flush=True)

            host.locator("#stop").click()
            for page in (host, viewer):
                expect(page.locator("#marks")).not_to_be_visible()
                expect(page.locator("#boxMode")).not_to_be_visible()
            host.locator("#demo").click()
            host.locator("#publish").click()
            frame_ready(viewer)
            expect(button).to_have_attribute("aria-pressed", "false")
            button.click()
            tap(viewer, .33, .33)
            expect(sender).not_to_be_visible()
            expect(receiver).to_have_attribute("data-kind", "draft")
            host.locator("#stop").click()
            expect(receiver).not_to_be_visible()
            expect(button).to_have_attribute("aria-pressed", "false")
            host.locator("#demo").click()
            host.locator("#publish").click()
            frame_ready(viewer)
            tap(viewer, .68, .68)
            expect(sender).to_have_attribute("data-kind", "pointer")
            viewer.locator("#end").click()
            for page in (host, viewer):
                expect(page.locator("#landing")).to_be_visible()
                assert page.locator("#marks").evaluate("c=>c.hidden&&c.width===1&&!c.dataset.kind")
                assert page.locator("#screen").evaluate("v=>!v.srcObject")
            assert not errors, errors
            print("ANNOTATION_RESTART_AND_REVOKE_OK", flush=True)
        finally:
            browser.close()


if __name__ == "__main__":
    main()
