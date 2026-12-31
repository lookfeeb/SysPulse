"""Run against the isolated Vite fixture on 5186. No desktop IPC."""
import sys
from pathlib import Path

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cache_paths import cache_dir

out = cache_dir() / "screenshots" / "phase4"
out.mkdir(exist_ok=True, parents=True)
url = "http://127.0.0.1:5186/tests/ui/"


def exercise(page, edge, dpi):
    page.goto(url + "overlay.html")
    page.wait_for_function("()=>!!window.overlayFixture")
    page.mouse.move(930, 750)
    page.evaluate("""async edge=>{
        const f=window.f=window.overlayFixture;
        f.playing=true;
        f.mediaCover="/app-icon.png";
        await f.island(true, edge, 5000, ["dark.exe","sysora.exe","solid.exe"]);
        await f.preferences({musicSpectrum:true,
          islandOptions:{theme:edge==="left"?"light":"dark",errors:"0"}});
        await f.publish(340000,2054000,26);
        await f.singleTask("读取文件",72000);
    }""", edge)
    page.wait_for_selector('.compiler[data-phase="read"]')
    page.wait_for_timeout(430)
    strip = page.locator(".ov-strip")
    panel = page.locator(".island-panel")
    if dpi == 1.5:
        strip.screenshot(path=out / f"strip-{edge}.png", omit_background=True)
    strip.dispatch_event("pointerenter")
    page.wait_for_selector('.task-summary[data-phase="read"]')
    page.wait_for_timeout(460)
    page.evaluate('()=>f.singleTask("修改代码",75000)')
    page.wait_for_selector('.task-summary[data-phase="edit"]')
    assert page.locator(".summary-status").inner_text() == "修改代码"
    assert page.evaluate("""()=>getComputedStyle(document.querySelector(
        ".hover-player .mini-player"),"::before").animationName==="cover-drift" """)
    # Reverse the spring before the 350 ms hover timeout expires.
    box = panel.bounding_box()
    cx, cy = box["x"] + box["width"]/2, box["y"] + box["height"]/2
    page.mouse.move(cx, cy)
    page.mouse.move(930, 750)
    page.wait_for_function("""()=>getComputedStyle(document.querySelector(
        ".island-panel")).maskSize.includes("%")""", timeout=1000)
    page.wait_for_timeout(70)
    page.mouse.move(cx, cy)
    page.wait_for_timeout(400)
    assert panel.is_visible() and panel.evaluate("n=>getComputedStyle(n).opacity") == "1"
    if edge == "top":
        # A native tray drag can arrive during the close animation.
        page.mouse.move(930, 750)
        page.wait_for_function("""()=>getComputedStyle(document.querySelector(
            ".island-panel")).maskSize.includes("%")""", timeout=1000)
        page.evaluate("()=>f.hover(true)")
        page.wait_for_timeout(430)
        assert panel.is_visible() and panel.evaluate("n=>getComputedStyle(n).opacity") == "1"
        page.mouse.move(cx, cy)
        page.evaluate("()=>f.hover(false)")
    count = page.evaluate("()=>f.sizes.length")
    pins = page.locator(".app-pin")
    assert pins.count() == 3
    for i in [0, 2, 1]:
        pin = pins.nth(i)
        pos = pin.bounding_box()
        pin.dispatch_event("pointermove", {"clientX": pos["x"] + pos["width"]/2,
                                           "clientY": pos["y"] + pos["height"]/2})
        page.wait_for_timeout(230)
        assert pin.bounding_box() == pos
        assert page.evaluate("""()=> {
          const grid=document.querySelector(".app-grid").getBoundingClientRect();
          const pins=[...document.querySelectorAll(".app-pin")];
          const arts=pins.map(pin=>pin.querySelector(".pin-art").getBoundingClientRect());
          if (!pins.every((pin,i)=>{
            const s=getComputedStyle(pin,"::before"), r=pin.getBoundingClientRect();
            const dot=r.bottom-parseFloat(s.bottom)+new DOMMatrix(s.transform).m42;
            return dot<=grid.bottom-5 && dot-parseFloat(s.height)>=arts[i].bottom+1.5;
          })) return false;
          return arts.every((r,i)=>r.top>=grid.top-.1 && r.bottom<=grid.bottom+.1 &&
            r.left>=grid.left-.1 && r.right<=grid.right+.1 && (!i||arts[i-1].right<=r.left));
        }""")
    assert pins.nth(1).locator(".pin-art").bounding_box()["width"] >= pos["width"] * 1.4
    assert page.evaluate("()=>f.sizes.length") == count
    if dpi == 1.5:
        panel.screenshot(path=out / f"dock-{edge}.png", omit_background=True)
    page.emulate_media(reduced_motion="reduce")
    page.wait_for_function("""()=>!document.querySelector('.activity-wave.live') &&
        getComputedStyle(document.querySelector(".hover-player .mini-player"),"::before").animationName==="none" """)
    samples = page.evaluate("()=>f.spectrumReads")
    page.wait_for_timeout(180)
    assert page.evaluate("()=>f.spectrumReads") == samples
    assert not pins.nth(1).evaluate('p=>p.style.getPropertyValue("--zoom")')
    page.emulate_media(reduced_motion="no-preference")
    if edge == "top":
        preview(page)
    await_glass = "on=>document.querySelector('#root').hasAttribute('data-glass')===on"
    for on in [False, True]:
        page.evaluate("async on=>{f.transparency=on; await f.preferences({islandOptions:{eco:on?'0':'1'}})}", on)
        page.wait_for_function(await_glass, arg=on)
        assert panel.evaluate("n=>getComputedStyle(n).backdropFilter!=='none'") == on
    page.emulate_media(forced_colors="active")
    page.wait_for_function(await_glass, arg=False)
    page.emulate_media(forced_colors="none")
    page.wait_for_function(await_glass, arg=True)
    print(dpi, edge, "OK", flush=True)


def preview(page):
    page.evaluate("""async()=>{
        f.previewWindows.push([103,"其他",false],[104,"第四个窗口",true]);
        await f.preferences({dockPreview:true,trayPins:["small.exe","sysora.exe","solid.exe"]});
    }""")
    pin = page.locator(".small-snapshot")
    pin.hover()
    page.wait_for_selector(".peek-next")
    page.wait_for_timeout(230)
    assert pin.locator(".pin-art").bounding_box()["width"] == pin.bounding_box()["width"]
    assert page.evaluate("""()=>{
        const r=document.querySelector(".dock-peek div").getBoundingClientRect();
        return [r.left,r.top,r.right,r.bottom].every((x,i)=>
          Math.round(x*devicePixelRatio)===f.previewBounds.at(-1)[i]);
    }""")
    page.locator(".peek-next").click()
    page.wait_for_selector('button[aria-label="第四个窗口"]')
    page.locator('[data-pin="sysora.exe"]').hover()
    page.wait_for_function('()=>f.previews.at(-1)==="sysora.exe"')
    assert page.evaluate("()=>f.previews") == ["small.exe", "small.exe", "", "sysora.exe"]
    page.evaluate("()=>f.preferences({privatePreviews:true})")
    page.wait_for_function('()=>f.previews.at(-1)===""')
    page.locator('[data-pin="solid.exe"]').hover()
    page.wait_for_selector(".dock-peek.label-only")
    assert page.evaluate("()=>f.previews.length") == 5
    assert not page.locator(".dock-peek div").is_visible()


with sync_playwright() as playwright:
    browser = playwright.chromium.launch()
    errors = []
    for scale in [1, 1.25, 1.5, 2]:
        page = browser.new_page(viewport={"width": 960, "height": 800}, device_scale_factor=scale)
        page.set_default_timeout(6500)
        page.on("pageerror", lambda e: errors.append(str(e)))
        for edge in ["top", "left", "right"]:
            exercise(page, edge, scale)
        page.close()
    page = browser.new_page(viewport={"width": 1100, "height": 800})
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.goto(url + "index.html?island-pins&overlay-order")
    page.wait_for_selector(".dashboard-card")
    page.wait_for_timeout(450)
    page.screenshot(path=out / "dashboard.png")
    page.locator(".ant-menu-item").nth(1).click()
    page.wait_for_selector(".island-settings")
    page.wait_for_timeout(380)
    page.locator(".island-settings").screenshot(path=out / "settings.png")
    browser.close()
    assert not errors, errors
