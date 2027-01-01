"""Check job meters, priority and cancellation on all three edges against isolated fixtures."""
from pathlib import Path
import sys
from playwright.sync_api import sync_playwright

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cache_paths import cache_dir

out = cache_dir() / "screenshots" / "jobs"
out.mkdir(parents=True, exist_ok=True)
with sync_playwright() as p:
    browser=p.chromium.launch()
    page=browser.new_page(viewport={"width":940,"height":800},device_scale_factor=1.25)
    page.set_default_timeout(4600)
    errors=[]
    page.on("pageerror",lambda error:errors.append(str(error)))
    for edge in ("top","right","left"):
        page.goto("http://127.0.0.1:5186/tests/ui/overlay.html")
        page.wait_for_function("()=>!!window.overlayFixture")
        page.mouse.move(920,770)
        page.evaluate("""async edge=>{
            window.f=window.overlayFixture;
            await f.island(true,edge);
            await f.preferences({islandOptions:{theme:"light",errors:"0"}});
            await f.publish(6600,27136,6);
            window.job=(seq,kind="clean",state="active")=>emitFixture("island:job",{
                seq,kind,state,id:{scan:1,clean:2,update:3,large:4}[kind],count:kind==="scan"?12486:68,total:100,
                at:Date.now(),speed:0,phase:kind==="scan"?"正在检查缓存":"",bytes:1342177280});
            await job(1,"scan");
        }""",edge)
        strip=page.locator(".ov-strip")
        page.wait_for_selector(".job-rail.indefinite")
        page.wait_for_timeout(430)
        assert "12,486" in strip.locator(".system-activity").inner_text()
        strip.screenshot(path=out/f"{edge}-scan.png",omit_background=True)
        page.evaluate("()=>job(2)")
        page.wait_for_function('()=>document.querySelector(".system-activity").textContent.includes("68%")')
        page.evaluate("()=>job(1,'scan')")
        assert "68%" in strip.locator(".system-activity").inner_text()
        strip.hover()
        page.wait_for_selector(".job-open")
        page.wait_for_timeout(480)
        page.locator("#root").screenshot(path=out/f"{edge}-clean.png",omit_background=True)
        assert "1.25 GB" in page.locator(".job-open").inner_text()
        page.evaluate("()=>f.singleTask('压缩中', 1100)")
        page.wait_for_selector(".compiler[data-phase=compact]")
        assert strip.locator(".job-rail").is_visible()
        page.locator(".job-stop").click()
        assert page.locator(".job-stop").is_disabled()
        page.evaluate("()=>job(3,'clean','cancelled')")
        page.wait_for_selector(".job-rail",state="hidden")
        assert "已停止" in page.locator(".job-open").inner_text()
        page.evaluate("""async ()=>{
          await job(4,"large");
          await job(5,"update");
          await emitFixture("island:tasks",["running","waiting"].map((state,i)=>({
            state,id:"id"+i,source:i?"Claude Code":"Codex",updated:Date.now(),
            elapsed:0,detail:"分析中",quota:[],quotaAt:0
          })));
        }""")
        page.wait_for_function("()=>document.querySelectorAll('.job-open').length===2")
        assert "大文件" in page.locator(".job-list").inner_text()
        assert "下载更新" in page.locator(".job-list").inner_text()
        assert page.locator(".job-stop:visible").count()==1
        page.wait_for_function("()=>document.querySelector('.summary-header')?.textContent.includes('运行 1 · 待确认 1')")
        page.locator(".job-open").first.click()
        page.wait_for_function("()=>f.showCalls>0")
        page.evaluate("()=>f.preferences({islandOptions:{jobs:'0'}})")
        page.wait_for_selector(".job-open",state="hidden")
    assert not errors,errors
    browser.close()
