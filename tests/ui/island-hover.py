"""Use real pointer movement to catch CSS :hover and panel state regressions."""
from pathlib import Path
import sys
from playwright.sync_api import sync_playwright

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cache_paths import cache_dir

out = cache_dir() / "screenshots" / "island-hover"
out.mkdir(exist_ok=True, parents=True)


def check_hover_transitions(page, strip, edge):
    page.evaluate("""async edge=>{
        await f.island(false);
        f.playing=false;
        await f.island(true,edge);
        await f.preferences({islandOptions:{errors:"0"}});
        await f.tasks("running","running");
    }""", edge)
    page.wait_for_selector(".ov-strip[data-activity=coding]")
    strip.evaluate("s=>Promise.all(s.getAnimations().map(a=>a.finished))")
    bounds = strip.bounding_box()
    strip.hover()
    # Cross the rotation deadline before the preview's dwell timer fires.
    page.clock.set_system_time(page.evaluate("Date.now() / 1000") + 4.6)
    page.evaluate('()=>f.tasks("running","running")')
    assert "Codex" in strip.locator(".compiler").inner_text(), edge
    page.wait_for_selector('[data-view="overview"] .summary-open')
    assert strip.bounding_box() == bounds, (edge, bounds, strip.bounding_box())
    page.evaluate('()=>f.tasks("done","done")')
    page.wait_for_selector(".ov-strip:not([data-activity])")
    assert strip.bounding_box() == bounds, (edge, bounds, strip.bounding_box())
    page.mouse.move(480, 785)
    page.wait_for_function("()=>!document.body.classList.contains('expanded')")

    # Old settings must now use the same adaptive preview with or without tasks.
    page.evaluate('()=>f.preferences({islandStyle:"classic",hoverTrends:true})')
    strip.hover()
    page.wait_for_selector('[data-view="overview"] .trend-card')
    page.evaluate('()=>f.tasks("running","running")')
    page.wait_for_selector('[data-view="overview"] .summary-open')
    page.evaluate('()=>f.tasks("done","done")')
    page.wait_for_selector('.summary-open', state="hidden")
    page.wait_for_selector('[data-view="overview"] .trend-card')
    page.mouse.move(480, 785)
    page.wait_for_function("()=>!document.body.classList.contains('expanded')")


def check_coding_collapse(page, strip, edge, scale):
    page.evaluate("""async edge=>{
        await f.island(false);
        f.playing=false;
        await f.island(true,edge);
        await f.preferences({islandOptions:{errors:"0"}});
        await f.singleTask("运行命令",null);
    }""", edge)
    page.wait_for_selector(".ov-strip[data-activity=coding]")
    strip.evaluate("s=>Promise.all(s.getAnimations().map(a=>a.finished))")
    bounds = strip.bounding_box()
    strip.hover()
    page.wait_for_selector(".island-panel[data-view=overview]")
    if scale == 1.25:
        # Stay longer than a 4.5 s source rotation, including the dismissal.
        page.evaluate('()=>f.tasks("running","running")')
        page.wait_for_selector(".summary-open:nth-child(2)")
        page.wait_for_timeout(350)
        bounds = strip.bounding_box()
        page.wait_for_timeout(4800)
        assert "Codex" in strip.locator(".compiler").inner_text()
        assert strip.bounding_box() == bounds, (edge, bounds, strip.bounding_box())
    else:
        page.wait_for_timeout(450)
    page.mouse.move(480, 785)
    page.wait_for_function("()=>!document.body.classList.contains('expanded')")
    # Clipping and fading can shake the visible edge without changing its DOM bounds.
    paint = strip.evaluate("s=>[getComputedStyle(s).clipPath,getComputedStyle(s).opacity]")
    assert paint == ["none", "1"], (scale, edge, paint)
    assert strip.bounding_box() == bounds, (scale, edge, bounds, strip.bounding_box())
    if scale == 1.25 and edge == "top":
        page.wait_for_function("""()=>document.querySelector(".compiler").innerText.includes("Claude")""", timeout=6500)



with sync_playwright() as p:
    browser = p.chromium.launch()
    for scale in (1.25, 1, 1.5, 2):
        page = browser.new_page(viewport={"width": 960, "height": 820}, device_scale_factor=scale)
        page.set_default_timeout(5000)
        if scale == 1.25:
            page.clock.install()
        page.goto("http://127.0.0.1:5186/tests/ui/overlay.html")
        page.wait_for_function("()=>!!window.overlayFixture")
        page.evaluate("()=>{window.f=window.overlayFixture}")
        strip = page.locator(".ov-strip").first
        for edge in ("top", "left", "right"):
            page.mouse.move(480, 785)
            if scale == 1.25:
                check_hover_transitions(page, strip, edge)
            check_coding_collapse(page, strip, edge, scale)
            page.evaluate("""async edge=>{
                await f.island(false);
                f.playing=true;
                f.mediaCover="/app-icon.png";
                f.mediaTitle="2026年11月必听新歌";
                await f.island(true,edge);
                await f.preferences({musicSpectrum:true,islandOptions:{errors:"0"}});
                await f.publish(120000,4300000,21);
                await f.tasks("running","done");
            }""", edge)
            page.wait_for_selector(".ov-strip[data-activity=dual]")
            page.wait_for_timeout(450)
            bounds = strip.bounding_box()
            def point(zone):
                box = strip.locator(zone).bounding_box()
                page.mouse.move(box["x"]+box["width"]/2, box["y"]+box["height"]/2)
            point(".soundtrack")
            for delay in (50, 560):
                page.wait_for_timeout(delay)
                assert strip.evaluate("""s=>s.matches(":hover") && s.dataset.activity==="dual" &&
                    getComputedStyle(s.querySelector(".strip-activity")).opacity==="1" &&
                    getComputedStyle(s.querySelector("[data-metric]")).opacity==="0" &&
                    s.querySelector(".compiler").innerText.includes("Codex") &&
                    s.querySelector(".soundtrack").innerText.includes("2026")"""), (scale, edge, delay)
                assert strip.bounding_box() == bounds, (bounds, strip.bounding_box())
            page.wait_for_selector(".hover-player .mini-player")
            assert page.locator(".activity-wave.live, .player-spectrum.live").count() == 2
            if scale == 1.25:
                page.locator("#root").screenshot(path=out / f"{edge}.png")
            assert page.locator("[data-section]").count() == 1
            point(".compiler")
            page.wait_for_selector('[data-focus="coding"] .summary-open')
            assert page.locator("[data-section]").count() == 1
            assert page.locator(".hover-player").count() == 0
            assert strip.bounding_box() == bounds
            page.evaluate('()=>f.tasks("running","running")')
            page.wait_for_selector(".summary-open:nth-child(2)")
            assert page.locator(".summary-open .task-project").all_text_contents() == ["Sysora","控制台"]
            if scale == 1.25:
                page.locator("#root").screenshot(path=out / f"{edge}-tasks.png")
            # The pointer remains on the former coding half as a task finishes and restarts.
            page.evaluate('()=>f.tasks("done","done")')
            page.wait_for_selector('[data-focus="overview"] .hover-player .mini-player')
            page.evaluate('()=>f.tasks("running","running")')
            page.wait_for_selector('[data-focus="coding"] .summary-open')
            point(".soundtrack")
            page.wait_for_selector('[data-focus="music"] .hover-player .mini-player')
            assert page.locator(".task-summary").count() == 0
            page.locator(".hover-player .player-text").hover()
            page.wait_for_timeout(400)
            assert strip.get_attribute("data-activity") == "dual"
            page.evaluate('()=>f.tasks("done","done")')
            page.wait_for_selector(".ov-strip[data-activity=music]")
            page.wait_for_timeout(200)
            assert page.locator('[data-focus="music"] .hover-player').count() == 1
            page.mouse.move(480,785)
            page.wait_for_function("()=>!document.body.classList.contains('expanded')")
            print(scale,edge,"OK",flush=True)
        page.close()
    browser.close()
