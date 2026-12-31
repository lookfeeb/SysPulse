"""Isolated rendering checks. Run against Vite on 5186, add --gif for previews."""
from io import BytesIO
from pathlib import Path
import sys
from playwright.sync_api import sync_playwright


def sample(page, target):
    return page.locator(target).evaluate("""node => {
        const icon = node.querySelector(".task-orbit");
        const ring = getComputedStyle(icon, "::before");
        const sweep = getComputedStyle(node, "::after");
        return [ring.animationName, ring.transform, sweep.animationName, sweep.transform,
                icon.offsetWidth, icon.offsetHeight, window.f.sizes.length];
    }""")


def record(page, target, name):
    from PIL import Image
    out = Path("docs/island-phase3")
    out.mkdir(exist_ok=True, parents=True)
    box = page.locator(target).bounding_box()
    frames = []
    for i in range(55):
        page.evaluate("""async t => {
            for (const a of document.getAnimations()) {
                if (!a.animationName?.startsWith("task-")) continue;
                a.pause();
                a.currentTime = t;
            }
            await new Promise(requestAnimationFrame);
        }""", i * 60)
        frames.append(Image.open(BytesIO(page.screenshot(clip=box))).convert("RGB"))
    frames[0].save(out / (name + ".gif"), save_all=True, append_images=frames[1:],
                   duration=60, loop=0, optimize=True)


def check(page, target):
    page.wait_for_timeout(480)
    a = sample(page, target)
    page.wait_for_timeout(270)
    b = sample(page, target)
    assert a[0] == "task-orbit" and a[2].startswith("task-sweep"), a
    assert a[1] != b[1] and a[3] != b[3] and a[4:] == b[4:], (a, b)
    page.emulate_media(reduced_motion="reduce")
    assert sample(page, target)[0:4:2] == ["none", "none"]
    page.emulate_media(reduced_motion="no-preference")
    page.evaluate('()=>f.preferences({islandOptions:{errors:"0",taskMotion:"0"}})')
    assert sample(page, target)[0:4:2] == ["none", "none"]
    page.evaluate('()=>f.preferences({islandOptions:{errors:"0"}})')
    assert sample(page, target)[0] == "task-orbit"


with sync_playwright() as p:
    browser = p.chromium.launch()
    page = browser.new_page(viewport={"width": 940, "height": 720}, device_scale_factor=1.5)
    page.set_default_timeout(5000)
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    for style in ("adaptive", "classic"):
        for edge in ("right", "left", "top"):
            page.goto("http://127.0.0.1:5186/tests/ui/overlay.html")
            page.wait_for_function("()=>!!window.overlayFixture")
            page.mouse.move(910, 690)
            page.evaluate("""async ([edge, islandStyle])=>{
                window.f=window.overlayFixture;
                await f.island(true,edge);
                await f.preferences({islandStyle,hoverApps:true,islandOptions:{theme:"light",errors:"0"}});
                await f.publish(46000,24000,11);
                window.task=(state,detail)=>window.emitFixture("island:tasks", [{
                    id:"test-id",source:"Codex",detail,updated:Date.now(),elapsed:null,
                    state,quota:[],quotaAt:0
                }]);
                await task("running","分析中");
            }""", [edge, style])
            page.wait_for_selector(".ov-strip[data-activity=coding]")
            check(page, ".compiler")
            gif = "--gif" in sys.argv and style == "adaptive" and edge == "right"
            if gif:
                page.evaluate('()=>f.preferences({islandOptions:{theme:"light",errors:"0"}})')
                record(page, ".ov-strip", "task-strip")
            page.evaluate('()=>task("waiting")')
            assert sample(page, ".compiler")[0] == "none"
            page.evaluate('()=>task("running","分析中")')
            page.locator(".ov-strip").hover()
            page.wait_for_selector(".summary-open")
            check(page, ".task-summary")
            if gif:
                page.evaluate('()=>f.preferences({islandOptions:{theme:"light",errors:"0"}})')
                record(page, ".island-panel", "task-hover")
            page.evaluate('()=>task("running","执行测试")')
            assert "执行测试" in page.locator(".summary-open").inner_text()
            page.evaluate('()=>task("waiting")')
            assert sample(page, ".task-summary")[0] == "none"
            page.evaluate('()=>task("done")')
            assert not page.locator(".task-summary").is_visible()
            assert not page.evaluate('()=>document.getAnimations().some(a=>a.animationName?.startsWith("task-"))')
            assert not errors, errors
            print(style, edge, "OK", flush=True)
    browser.close()
