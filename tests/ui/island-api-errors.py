"""Exercise retries, recovery and a final API failure against Vite on 5186."""
from pathlib import Path
import sys
from playwright.sync_api import sync_playwright

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cache_paths import cache_dir

out = cache_dir() / "screenshots" / "api"
out.mkdir(exist_ok=True, parents=True)
with sync_playwright() as p:
    browser=p.chromium.launch()
    page=browser.new_page(viewport={"width":940,"height":720},device_scale_factor=1.25)
    page.set_default_timeout(6500)
    errors=[]
    page.on("pageerror",lambda error:errors.append(str(error)))
    for edge in ("top","right","left"):
        page.goto("http://127.0.0.1:5186/tests/ui/overlay.html")
        page.wait_for_function("()=>!!window.overlayFixture")
        page.mouse.move(916,690)
        page.evaluate("""async edge=>{
          window.f=window.overlayFixture;
          await f.island(true,edge,5000,["dark.exe","light.exe"],["cpu","mem","net-down"]);
          await f.preferences({noticeDurationMs:12000,islandOptions:{theme:"light",errors:"1",dynamic:"1"}});
          await f.publish(6600,27136,6);
          window.api=(source,status,attempt,limit)=>window.emitFixture("island:tasks",[{
            id:source,source,project:"Sysora",updated:Date.now(),elapsed:10000,
            state:attempt||!status?"running":"failed",detail:"分析中",quotaAt:0,quota:[],
            issue:status?{status,retrying:!!attempt,attempt,limit}:undefined
          }]);
        }""",edge)
        strip=page.locator(".ov-strip")
        for src,code,attempt,limit in [("Gemini CLI", 502, 1, None), ("Claude Code", 429, 2, 9),
                                       ("Antigravity", 503, 3, None)]:
            page.evaluate("args=>api(...args)",[src,code,attempt,limit])
            page.wait_for_selector(".compiler[data-phase=retry]")
            page.wait_for_timeout(510)
            assert not page.locator(".unread-inbox").is_visible()
            assert str(code) in strip.locator(".phase-text").text_content()
            assert strip.locator(".phase-text").evaluate("e=>e.parentElement.scrollWidth<=e.parentElement.clientWidth+1")
            strip.screenshot(path=out/f"{edge}-{code}.png",omit_background=True)
        strip.hover()
        page.wait_for_selector(".summary-open[data-phase=retry]")
        page.wait_for_timeout(420)
        assert "503" in page.locator(".summary-status").inner_text()
        page.locator(".island-panel").screenshot(path=out/f"{edge}-summary.png",omit_background=True)
        page.evaluate('()=>api("Antigravity")')
        page.wait_for_selector(".summary-open[data-phase=analyze]")
        page.mouse.move(916,690)
        page.evaluate('()=>f.input("dismiss")')
        page.wait_for_timeout(400)
        page.evaluate('()=>api("Codex",403)')
        page.wait_for_selector(".notice-copy")
        assert "权限不足 403" in page.locator(".notice-copy").first.inner_text()
        page.wait_for_timeout(500)
        page.locator(".island-panel").screenshot(path=out/f"{edge}-failed.png",omit_background=True)
        page.locator(".island-dismiss").evaluate("n=>n.click()")
        page.wait_for_selector(".compiler[data-phase=failure]")
        page.wait_for_timeout(550)
        assert strip.locator(".phase-text").evaluate("e=>e.textContent.includes('403') && e.parentElement.scrollWidth<=e.parentElement.clientWidth+1")
        strip.screenshot(path=out/f"{edge}-403.png",omit_background=True)
        page.evaluate('()=>api("Codex",403)')
        assert not page.locator(".notice-surface").is_visible()
        page.evaluate('()=>f.input("toggle")')
        page.locator(".tool-coding").click()
        page.wait_for_selector('.coding-task[data-phase=failure]')
        page.evaluate('()=>api("Claude Code",429,2,9)')
        page.wait_for_selector('.coding-task[data-phase=retry]')
        page.wait_for_timeout(320)
        assert "重试 2/9" in page.locator(".coding-task").inner_text()
        assert page.locator(".coding-task").evaluate("e=>e.scrollWidth<=e.clientWidth")
        page.locator(".coding-task").screenshot(path=out/f"{edge}-task.png",omit_background=True)
        assert not errors, errors
        print(edge,"OK",flush=True)
    browser.close()
