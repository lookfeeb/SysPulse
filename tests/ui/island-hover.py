"""Use real pointer movement to catch CSS :hover and panel state regressions."""
from pathlib import Path
import sys
from playwright.sync_api import sync_playwright

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cache_paths import cache_dir

out = cache_dir() / "screenshots" / "island-hover"
out.mkdir(exist_ok=True, parents=True)
with sync_playwright() as p:
    browser = p.chromium.launch()
    for scale in (1.25, 1, 1.5, 2):
        page = browser.new_page(viewport={"width": 960, "height": 820}, device_scale_factor=scale)
        page.set_default_timeout(5000)
        page.goto("http://127.0.0.1:5186/tests/ui/overlay.html")
        page.wait_for_function("()=>!!window.overlayFixture")
        page.evaluate("()=>{window.f=window.overlayFixture}")
        strip = page.locator(".ov-strip").first
        for edge in ("top", "left", "right"):
            page.mouse.move(480, 785)
            page.evaluate("""async edge=>{
                await f.island(false);
                f.playing=true;
                f.mediaCover="/app-icon.png";
                f.mediaTitle="2026年11月必听新歌";
                await f.island(true,edge);
                await f.preferences({islandStyle:"adaptive",musicSpectrum:true,islandOptions:{errors:"0"}});
                await f.publish(120000,4300000,21);
                await f.tasks("running","done");
            }""", edge)
            page.wait_for_selector(".ov-strip[data-activity=dual]")
            page.wait_for_timeout(450)
            bounds = strip.bounding_box()
            strip.hover()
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
            page.locator(".hover-player .player-text").hover()
            page.wait_for_timeout(400)
            assert strip.get_attribute("data-activity") == "dual"
            page.evaluate('()=>f.tasks("done","done")')
            page.wait_for_selector(".ov-strip[data-activity=music]")
            page.mouse.move(480,785)
            page.wait_for_function("()=>!document.body.classList.contains('expanded')")
            print(scale,edge,"OK",flush=True)
        page.close()
    browser.close()
