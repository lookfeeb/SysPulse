"""Reproduce a live Codex turn alongside one failed and one interrupted record."""
from pathlib import Path
import sys
from playwright.sync_api import sync_playwright

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cache_paths import cache_dir

out = cache_dir() / "screenshots" / "island-sessions"
out.mkdir(parents=True, exist_ok=True)


def check_request_motion(page, edge):
    badge = page.locator(".coding-task > span")
    page.evaluate("""async () => {
        batch[0].detail = "请求模型";
        await emitFixture("island:tasks", batch);
    }""")
    page.wait_for_selector(".coding-task[data-phase=model]")
    assert badge.inner_text() == "请求模型"
    assert badge.evaluate("""async badge => {
        const animations = () => badge.getAnimations({subtree:true});
        const initial = animations();
        if (initial.length !== 2) return false;
        await Promise.all(initial.map(a => a.ready));
        const sizes = overlayFixture.sizes.length;
        const bounds = () => JSON.stringify([badge, badge.parentElement].map(n => n.getBoundingClientRect()));
        const before = bounds();
        const times = initial.map(a => a.currentTime);
        await emitFixture("island:tasks", [{...batch[0], elapsed:11000}, ...batch.slice(1)]);
        await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
        return initial.every((a,i) => animations().includes(a) && a.currentTime > times[i])
            && before === bounds() && sizes === overlayFixture.sizes.length;
    }"""), edge
    page.locator(".coding-task").screenshot(path=out / f"{edge}-request.png")
    active = "n => n.getAnimations({subtree:true}).length"
    rect = badge.bounding_box()
    page.emulate_media(reduced_motion="reduce")
    assert badge.evaluate(active) == 0 and badge.bounding_box() == rect
    page.emulate_media(reduced_motion="no-preference")
    assert badge.evaluate(active) == 2
    page.evaluate("""async () => {
        batch[0].detail = "分析中";
        await emitFixture("island:tasks", batch);
    }""")
    assert badge.evaluate(active) == 0


with sync_playwright() as p:
    browser = p.chromium.launch()
    page = browser.new_page(viewport={"width": 960, "height": 850}, device_scale_factor=1.25)
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    for edge in ("top", "left", "right"):
        page.goto("http://127.0.0.1:5186/tests/ui/overlay.html")
        page.wait_for_function("()=>!!window.overlayFixture")
        page.mouse.move(920, 825)
        page.evaluate("""async edge => {
          const f = window.overlayFixture;
          await f.island(true, edge);
          await f.preferences({islandOptions:{theme:"light",errors:"0"}});
          await f.publish(6100,74320,8);
          const d = new Date();
          const date = Math.floor(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate())/86400000)+719163;
          const base = {source:"Codex", project:"Sysora",updated:Date.now(),quotaAt:0,quota:[],elapsed:10000};
          const usage = [140811,7062,3967105];
          window.batch = [
            {...base,id:"live",state:"running",detail:"分析中",round:usage,session:usage,day:usage,date,roundRequests:32},
            {...base,id:"failed",state:"failed",updated:Date.now()-1200000,issue:{status:429,retrying:false}},
            {...base,id:"stopped",state:"stopped",updated:Date.now()-2400000}
          ];
          await emitFixture("island:tasks", batch);
          await f.input("toggle");
        }""",edge)
        page.locator(".tool-coding").click()
        tabs = page.locator(".coding-tabs button")
        cards = page.locator(".coding-task")
        page.wait_for_selector(".usage-table")
        assert tabs.all_text_contents() == ["当前 1","待确认","运行中 1","异常 1","近24h"]
        assert cards.count() == 1 and "147,873" in cards.inner_text()
        assert "32 次请求" in cards.inner_text()
        scope = cards.locator(".usage-scope")
        assert "147,873 Token" in scope.inner_text()
        assert scope.evaluate("""s=>{
            const [note, net] = [...s.children].map(n=>n.getBoundingClientRect());
            return Math.abs(note.top+note.height/2-net.top-net.height/2)<1 &&
                note.right<=net.left && [s,...s.children].every(n=>n.scrollWidth<=n.clientWidth+1);
        }""")
        assert page.locator(".usage-total").inner_text() == "4,114,978"
        assert page.evaluate("""()=>[...document.querySelectorAll('.coding-tabs,.coding-task,.usage-table,.coding-daily')]
           .every(n=>n.scrollWidth <= n.clientWidth+1)""")
        page.wait_for_timeout(350)
        page.locator(".island-panel").screenshot(path=out / f"{edge}.png")
        check_request_motion(page, edge)
        tabs.nth(3).click()
        assert cards.count()==1 and cards.get_attribute("data-state")=="failed"
        tabs.last.click()
        assert cards.count()==3 and "已中止" in cards.last.inner_text()
        tabs.first.click()
        page.evaluate("""()=>emitFixture("island:tasks",[...batch,batch[0],{...batch[0],id:"second",state:"waiting"}])""")
        assert cards.count()==2 and tabs.first.text_content()=="当前 2"
        page.evaluate("""()=>emitFixture("island:tasks",batch.slice(1))""")
        assert cards.count()==0 and tabs.first.text_content()=="当前 0"
        print(edge,"OK",flush=True)
    browser.close()
    assert not errors, errors
