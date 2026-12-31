"""Regression for activity text overlapping the real unread button on the idle strip."""
import sys
from pathlib import Path
from playwright.sync_api import sync_playwright

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cache_paths import cache_dir

out = cache_dir() / "screenshots" / "island-unread"
out.mkdir(exist_ok=True, parents=True)
with sync_playwright() as p:
    browser = p.chromium.launch()
    for scale in (1.25, 1, 1.5, 2):
        page = browser.new_page(viewport={"width": 920, "height": 640}, device_scale_factor=scale)
        page.set_default_timeout(6000)
        page.goto("http://127.0.0.1:5186/tests/ui/overlay.html")
        page.wait_for_function("()=>!!window.overlayFixture")
        page.mouse.move(890, 590)
        page.evaluate("""async()=>{
            window.f=window.overlayFixture;
            f.playing=true;
            f.mediaCover="/app-icon.png";
            f.mediaTitle="2026年11月必听 · 新歌推荐";
            await f.island(true,"top");
            await f.preferences({islandOptions:{errors:"0"}});
            await f.tasks("running","done");
            await f.notify("日程","windows","日历");
            await f.notify("收件箱","windows","邮件");
        }""")
        for _ in range(2):
            page.locator(".island-dismiss").first.evaluate("n=>n.click()")
        for edge in ("top", "left", "right"):
            for dynamic in ("1", "0"):
                page.evaluate("""async ([edge,dynamic])=>{
                    await f.preferences({anchor:{edge,offset:5000},islandOptions:{dynamic,errors:"0"}});
                }""", [edge, dynamic])
                strip = page.locator('.ov-strip[data-activity=dual][data-unread="2"]')
                strip.wait_for()
                page.wait_for_timeout(460)
                if scale == 1.25 and dynamic == "1":
                    strip.screenshot(path=out / f"{edge}.png")
                result = strip.evaluate("""s=>{
                    const rect=k=>s.querySelector(k).getBoundingClientRect();
                    const u=rect(".unread-inbox"), a=rect(".strip-activity"), b=s.getBoundingClientRect();
                    const vertical=document.body.classList.contains("vertical");
                    const el=document.elementFromPoint(u.x+u.width/2,u.y+u.height/2);
                    const nodes=[...s.querySelectorAll(".zone:not([hidden]) > *")]
                        .map(n=>n.getBoundingClientRect()).filter(n=>n.width&&n.height);
                    return {gap:vertical?u.top-a.bottom:u.left-a.right,
                        hit:!!el?.closest(".unread-inbox"),
                        end:vertical?b.bottom-u.bottom:b.right-u.right,
                        ordered:nodes.every((r,i)=>vertical?
                          r.top >= (i?nodes[i-1].bottom:a.top)-1 && r.bottom <= a.bottom+1 :
                          r.left >= (i?nodes[i-1].right:a.left)-1 && r.right <= a.right+1)};
                }""")
                assert result["gap"] >= 4 and result["hit"] and result["ordered"], (scale,edge,dynamic,result)
                assert 5 <= result["end"] <= 11, result
                strip.locator(".unread-inbox").hover()
                page.wait_for_selector('[data-view="inbox"] .inbox-group')
                for zone, focus in [(".compiler","coding"),(".soundtrack","music")]:
                    box = strip.locator(zone).bounding_box()
                    page.mouse.move(box["x"]+box["width"]/2, box["y"]+box["height"]/2)
                    page.wait_for_selector(f'[data-focus="{focus}"] [data-section="{focus}"]')
                    assert page.locator('[data-section]').count() == 1
                assert strip.get_attribute("data-unread") == "2"
                page.mouse.move(890,590)
                page.wait_for_function("()=>!document.body.classList.contains('expanded')")
        print(scale, "three edges, fixed and dynamic OK", flush=True)
        page.close()
    page = browser.new_page()
    page.goto("http://127.0.0.1:5186/tests/ui/overlay.html")
    page.wait_for_function("()=>!!window.overlayFixture")
    page.mouse.move(900, 600)
    page.evaluate("""async()=>{
        window.f=window.overlayFixture;
        await f.island(true,"top");
        await f.preferences({bandwidthMonitor:true});
        f.trafficExhausted=true;
        await f.input("toggle");
        document.querySelector(".tool-efficiency").click();
        document.querySelector("[data-tab=bandwidth]").click();
    }""")
    page.get_by_text("5 秒后重试", exact=False).wait_for()
    page.evaluate("()=>{f.trafficExhausted=false}")
    page.locator(".bandwidth-row").first.wait_for(timeout=8000)
    page.evaluate("()=>{f.trafficExhausted=true}")
    page.get_by_text("5 秒后重试", exact=False).wait_for()
    page.locator("[data-tab=timer]").evaluate("n=>n.click()")
    reads = page.evaluate("()=>f.trafficReads")
    page.wait_for_timeout(5300)
    assert page.evaluate("()=>f.trafficReads")==reads
    print("Resource cooldown, recovery and timer cancellation OK", flush=True)
    browser.close()
