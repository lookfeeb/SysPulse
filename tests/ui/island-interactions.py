"""Run against the isolated Vite overlay on 5186 with real pointer events."""
from io import BytesIO
from pathlib import Path
import sys

from PIL import Image
from playwright.sync_api import sync_playwright

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cache_paths import cache_dir

out = cache_dir() / "screenshots" / "island-interactions"
out.mkdir(exist_ok=True, parents=True)


def exercise(page, edge):
    page.goto("http://127.0.0.1:5186/tests/ui/overlay.html")
    page.wait_for_function("()=>!!window.overlayFixture")
    page.mouse.move(925, 755)
    page.evaluate("""async edge=>{
        window.f=window.overlayFixture;
        await f.island(true,edge);
        await f.preferences({islandOptions:{theme:"light",errors:"0"}});
        await f.publish(6100,74320,8);
        f.gitResult=["Sysora","main",22,12,10,1];
        window.report=(detail="推理中",count=5)=>emitFixture("island:tasks",
          Array.from({length:count},(_,i)=>({id:"test-id-"+i,source:i?"Claude Code":"Codex",
            updated:Date.now()-i,elapsed:99500,detail:i?"思考中":detail,state:"running",
            project:i?"AnExtremelyLongProjectNameThatIsQuiteLong":"Sysora",
            quota:[],quotaAt:0,round:[85531,38937,5214],context:[88150,248000]})));
        await report();
    }""", edge)
    strip = page.locator(".ov-strip")
    page.wait_for_selector('.compiler[data-phase="reason"]')
    page.wait_for_timeout(460)
    if edge == "top":
        assert strip.locator(".phase-project").inner_text() == "Sysora"
    strip.click(button="right")
    page.wait_for_selector(".summary-open")
    page.wait_for_timeout(400)
    assert page.evaluate("""()=>!f.popupCalls && !f.menus.length &&
        !document.querySelector(".menu-open") &&
        getComputedStyle(document.querySelector(".strip-activity")).opacity==="1" &&
        getComputedStyle(document.querySelector(".compact-strip [data-metric]")).opacity==="0" """)
    pixels = Image.open(BytesIO(strip.screenshot(omit_background=True))).convert("RGBA")
    alpha = pixels.getchannel("A")
    w, h = pixels.size
    # Only inspect the outside corner, the edge against the monitor is flat.
    x = 0 if edge != "left" else w-12
    corner = alpha.crop((x, h-12, x+12, h))
    assert corner.getextrema()[0] == 0 and any(corner.histogram()[1:255])
    rows = page.locator(".summary-open")
    assert rows.first.locator(".task-project").inner_text() == "Sysora"
    assert rows.evaluate_all("rows=>rows.every(r=>r.scrollWidth<=r.clientWidth)")
    animations = """rows=>rows.slice(0,2).map(r=>
        getComputedStyle(r.querySelector(".task-orbit"),"::after").animationName)"""
    assert rows.evaluate_all(animations) == ["stage-reason", "stage-think"]
    page.locator("#root").screenshot(path=out / f"{edge}-hover.png", omit_background=True)
    page.emulate_media(reduced_motion="reduce")
    assert rows.evaluate_all(animations) == ["none", "none"]
    page.emulate_media(reduced_motion="no-preference")
    for text, phase in (("压缩中", "compact"), ("分析中", "analyze")):
        page.evaluate('text=>report(text)', text)
        page.wait_for_selector(f".compiler[data-phase={phase}]")
        assert strip.locator(".phase-text").text_content() == text
        assert rows.first.get_attribute("data-phase") == phase
        assert rows.first.locator(".summary-status").inner_text() == text
    page.evaluate('()=>report("思考中")')
    page.wait_for_selector(".compiler[data-phase=think]")
    assert rows.first.get_attribute("data-phase") == "think"
    strip.click()
    page.wait_for_selector('[data-view=apps] .app-pin')
    for selector in (".summary-open", ".trend-card", ".tool-music", ".tool-coding", ".tool-efficiency"):
        assert page.locator("[data-view=apps] " + selector).first.is_visible(), selector
    page.wait_for_timeout(400)
    page.locator("#root").screenshot(path=out / f"{edge}-apps.png", omit_background=True)
    page.locator(".tool-coding").click()
    page.locator(".coding-tabs button").nth(2).click()
    page.wait_for_timeout(400)
    page.evaluate("""()=>{
        window.list=document.querySelector(".coding-tasks");
        list.scrollTop=52;
        window.saved=[list.firstElementChild,list.scrollTop,f.sizes.length,
            document.querySelector(".island-panel").offsetHeight];
    }""")
    git = page.locator(".git-view")
    git.locator("summary").click()
    page.wait_for_function('()=>document.querySelector(".git-view p").innerText.includes("main")')
    page.wait_for_timeout(300)
    assert page.evaluate("""()=>list.isConnected && saved[0]===list.firstElementChild &&
        list.scrollTop===saved[1] && saved[1]>0 && f.sizes.length===saved[2] &&
        document.querySelector(".island-panel").offsetHeight===saved[3] &&
        document.querySelector(".coding-tabs [aria-pressed=true]").innerText.includes("运行中")""")
    page.locator("#root").screenshot(path=out / f"{edge}-git.png", omit_background=True)
    page.evaluate("()=>f.preferences({privatePreviews:true})")
    assert "Sysora" not in page.locator(".tool-body").text_content()
    assert "已隐藏仓库与分支" in git.inner_text()
    page.evaluate("()=>f.preferences({privatePreviews:false})")
    assert "Sysora · main" in git.inner_text()
    git.locator("summary").click()
    page.wait_for_function('()=>!document.querySelector(".git-view p").textContent')
    page.evaluate("()=>f.preferences({privatePreviews:true})")
    assert "Sysora" not in git.text_content()
    page.evaluate("()=>f.preferences({privatePreviews:false})")
    for setting in ("0", "1"):
        page.evaluate('git=>f.preferences({islandOptions:{git,errors:"0",theme:"light"}})',setting)
        assert page.evaluate("""()=>list.isConnected && saved[0]===list.firstElementChild &&
            list.scrollTop===saved[1] && document.querySelector(".coding-tabs [aria-pressed=true]").innerText.includes("运行中")""")
    page.evaluate('()=>report("推理中",1)')
    assert page.locator(".coding-task").get_attribute("data-phase") == "reason"
    page.wait_for_timeout(300)
    before = page.evaluate("()=>f.sizes.length")
    git.locator("summary").click()
    page.wait_for_timeout(400)
    assert page.evaluate("()=>f.sizes.length") <= before + 1
    page.locator('[aria-label="返回应用"]').click()
    page.wait_for_selector("[data-view=apps] .trend-card")
    assert page.locator(".summary-open .task-project").inner_text() == "Sysora"
    # The host reserves 400 by 640 CSS pixels. Even a full dashboard must
    # expose the tool buttons without scrolling when it first opens.
    page.set_viewport_size({"width":400,"height":640})
    page.evaluate("""async edge=>{
        await f.input("dismiss");
        f.playing=true;
        await f.island(true,edge,5000,Array.from({length:12},(_,i)=>i+".exe"));
        await f.preferences({islandOptions:{theme:"light",errors:"0"}});
        await report();
        await f.input("toggle");
        for(let i=0;i<4;i++) await f.notify("提醒"+i,"windows","日历");
    }""", edge)
    page.wait_for_selector(".recent-list")
    page.wait_for_timeout(450)
    assert page.evaluate("""()=>{
        const card=document.querySelector(".app-card");
        const nav=card.querySelector(".island-tools").getBoundingClientRect();
        return nav.top>=card.getBoundingClientRect().top && nav.bottom<=card.getBoundingClientRect().bottom
          && f.sizes.at(-1).height<=innerHeight && f.sizes.at(-1).width<=innerWidth;
    }""")
    page.set_viewport_size({"width":960,"height":800})
    print(edge, "OK", flush=True)


with sync_playwright() as p:
    browser = p.chromium.launch()
    page = browser.new_page(viewport={"width":960,"height":800}, device_scale_factor=1.25)
    page.set_default_timeout(6000)
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    for edge in ("top", "left", "right"):
        exercise(page, edge)
        assert not errors, errors
    browser.close()
