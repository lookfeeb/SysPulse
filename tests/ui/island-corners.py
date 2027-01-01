"""Vite on 5186. Verify transparent card corners and the task ring with an unread badge."""
from io import BytesIO
from pathlib import Path
from PIL import Image
from playwright.sync_api import sync_playwright

import sys
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cache_paths import cache_dir

out = cache_dir() / "screenshots" / "island-corners" / "latest"
out.mkdir(exist_ok=True, parents=True)


def render(page, edge, theme):
    page.goto("http://127.0.0.1:5186/tests/ui/overlay.html")
    page.wait_for_function("()=>!!window.overlayFixture")
    page.mouse.move(916, 690)
    page.evaluate("""async ([edge,theme])=>{
        window.f=window.overlayFixture;
        await f.island(true,edge,5000,["dark.exe","light.exe"],["cpu","mem","net-down"]);
        await f.preferences({islandOptions:{theme,errors:"0"}});
        await f.publish(6600,27136,6);
        await f.notify("提醒","windows","日历");
        document.querySelector(".island-dismiss").click();
        await window.emitFixture("island:tasks", [{
            id:"corner-test",source:"Codex",detail:"分析中",updated:Date.now(),
            elapsed:null,state:"running",quota:[],quotaAt:0
        }]);
    }""", [edge, theme])
    page.wait_for_selector(".ov-strip[data-activity=coding]")
    page.wait_for_timeout(460)
    assert page.locator(".unread-inbox").is_visible()
    margins = page.locator(".compiler .task-orbit").evaluate("""node=>{
        const r=node.getBoundingClientRect();
        const b=node.closest(".strip-activity").getBoundingClientRect();
        const pad=parseFloat(getComputedStyle(node,"::before").top);
        return [r.left-b.left+pad,r.top-b.top+pad,b.right-r.right+pad,b.bottom-r.bottom+pad];
    }""")
    assert min(margins)>=0, (edge,margins)
    save = theme=="light" and scale==1.25
    if save and edge=="right":
        page.locator(".ov-strip").screenshot(path=out/"strip.png",omit_background=True)
    page.locator(".ov-strip").hover()
    panel=page.locator(".island-panel[data-view=overview]")
    panel.wait_for()
    if theme == "light":
        page.locator(".hover-unread .inbox-read").first.evaluate("node=>node.click()")
        page.wait_for_selector(".hover-unread", state="hidden")
    page.wait_for_timeout(490)
    image=Image.open(BytesIO(panel.screenshot(omit_background=True))).convert("RGBA")
    if save:
        image.save(out/f"{edge}.png")
    w,h=image.size
    alpha=image.getchannel("A")
    assert alpha.getpixel((w//2,h//2))>180
    # Ignore a physical pixel at the boundary to allow for fractional CSS positions.
    d=round(4*scale)
    corners=[alpha.crop((x,y,x+d,y+d)).getextrema()[1]
             for x in (1,w-d-1) for y in (1,h-d-1)]
    assert not any(corners), (edge,theme,scale,corners)


def settings_corners(page, scale):
    page.goto("http://127.0.0.1:5186/tests/ui/overlay.html")
    page.wait_for_function("()=>!!window.overlayFixture")
    page.evaluate("()=>overlayFixture.island(true,'top')")
    strip = page.locator(".ov-strip")
    before = Image.open(BytesIO(strip.screenshot(omit_background=True))).convert("RGBA")
    page.evaluate("()=>overlayFixture.input('toggle')")
    page.locator(".island-heading .island-manage").click()
    page.wait_for_function("()=>overlayFixture.showCalls===1 && overlayFixture.sizes.at(-1)?.expanded===false")
    assert not page.locator(".island-panel").is_visible()
    image = Image.open(BytesIO(strip.screenshot(omit_background=True))).convert("RGBA")
    w, h = image.size
    assert image.size == before.size
    # Include the outermost column and the partially transparent arc.
    radius = round(19 * scale)
    for left in (0, w - radius):
        box = (left, h - radius, left + radius, h)
        assert image.crop(box).tobytes() == before.crop(box).tobytes(), (scale, left)
    alpha = image.getchannel("A")
    for x in (1, w - 2):
        assert alpha.getpixel((x, 1)) == 255, (scale, x)
        # Sample inside the Windows caption band, not just the last row.
        assert alpha.getpixel((x, round(29 * scale))) == 0, (scale, x)
    assert alpha.getpixel((w // 2, h - 2)) == 255


with sync_playwright() as p:
    browser=p.chromium.launch()
    for scale in (1, 1.25, 1.5, 2):
        page=browser.new_page(viewport={"width":940,"height":720},device_scale_factor=scale)
        page.set_default_timeout(5000)
        settings_corners(page, scale)
        for edge in ("right","top","left"):
            for theme in ("light", "dark"):
                render(page,edge,theme)
        page.close()
        print(scale,"done",flush=True)
    browser.close()
