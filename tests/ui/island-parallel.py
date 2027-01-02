"""Parallel session icons in the isolated overlay, with simulated client events."""
from playwright.sync_api import sync_playwright


def setup(page, edge, music=False, fixed=False, unread=False):
    page.evaluate("""async ([edge, music, fixed, unread]) => {
        window.f = overlayFixture;
        await f.island(false);
        f.playing = music;
        await f.island(true, edge);
        await f.preferences({islandOptions:{errors:"0",dynamic:fixed?"0":"1"}});
        if (unread) {
            await f.notify("提醒", "windows", "日历");
            document.querySelector(".island-dismiss").click();
        }
        window.send = tasks => emitFixture("island:tasks",tasks);
        window.batch = Array.from({length:8}, (_,i)=>({
            id:"session-"+i, state:"running", updated:Date.now()-i*10, elapsed:90000,
            source:["Codex","Claude Code","Gemini CLI","Antigravity","VS Code Copilot"][i%5],
            detail:["请求模型","编辑代码","分析代码","压缩","正在构建"][i%5],
            project:"Sysora", quota:[], quotaAt:0,
        }));
        await send(batch);
    }""", [edge, music, fixed, unread])
    page.wait_for_selector(".compiler[data-parallel] .session-icon")
    page.wait_for_function("""()=> [...document.querySelectorAll('.session-icon')].every(
        n=>n.querySelector('img')?.naturalWidth>0)""")


def check_motion(page, edge):
    setup(page, edge)
    page.wait_for_timeout(330)
    assert page.evaluate("""async () => {
        const icons = () => [...document.querySelectorAll(".session-icon")];
        const initial = icons();
        const ring = n => n.getAnimations({subtree:true}).find(a=>a.animationName==="task-orbit");
        const animations = initial.map(ring);
        const badges = initial.map(n=>getComputedStyle(n.firstChild,"::after").animationName);
        if (badges.join()!=="stage-send,stage-write,stage-pulse,stage-compact,stage-turn"
            || !animations.every(Boolean)) return false;
        const positions = () => JSON.stringify(icons().map(n=>n.getBoundingClientRect()));
        const start = positions(), count = f.sizes.length;
        batch[2].updated = Date.now();
        batch[2].detail = "编辑代码";
        await send([...batch].reverse());
        await new Promise(requestAnimationFrame);
        if (!icons().every((n,i)=>initial[i]===n && animations[i]===ring(n)) ||
            start!==positions() || count!==f.sizes.length || initial[2].dataset.phase!=="edit") return false;
        batch[1].state = "waiting";
        await send(batch);
        return initial[1].hasAttribute("data-current") && initial[1].dataset.phase==="waiting" &&
            !ring(initial[1]) && ring(initial[0])===animations[0] && start===positions();
    }"""), edge
    page.emulate_media(reduced_motion="reduce")
    assert page.locator(".session-icons").evaluate("n=>!n.getAnimations({subtree:true}).length")
    page.emulate_media(reduced_motion="no-preference")
    page.evaluate('()=>f.input("drag")')
    page.evaluate("()=>send([batch[0],batch[5]])")
    assert page.locator(".session-icon").count() == 5
    page.evaluate('()=>f.input("drag-end")')
    page.wait_for_function("()=>document.querySelectorAll('.session-icon').length===2")
    assert page.locator('.session-icon [data-source="Codex"]').count() == 2
    page.evaluate("()=>send([batch[0]])")
    assert page.locator(".session-icon").count() == 1
    assert page.locator(".session-more").is_hidden()
    page.evaluate("()=>send([])")
    page.wait_for_selector(".ov-strip:not([data-activity])")
    assert page.locator(".session-icon").count() == 0


def check_layout(page, edge, music, fixed):
    setup(page, edge, music, fixed, True)
    limit = (2 if music else 3) if fixed else 5
    assert page.locator(".session-more").inner_text() == "+" + str(8-limit)
    assert page.locator(".session-icon").count() == limit
    assert page.locator(".unread-inbox").is_visible()
    assert page.locator(".soundtrack").is_visible() == music
    assert page.evaluate("""() => {
        const bounds = document.querySelector(".strip-activity").getBoundingClientRect();
        const items = document.querySelectorAll(".session-icon,.session-more,.soundtrack:not([hidden]) .activity-art");
        return [...items].every(n=>{
            const r = n.getBoundingClientRect();
            return r.width>0 && r.height>0 && r.left>=bounds.left && r.right<=bounds.right &&
                r.top>=bounds.top && r.bottom<=bounds.bottom;
        });
    }"""), (edge, music, fixed)


with sync_playwright() as p:
    browser = p.chromium.launch()
    page = browser.new_page(viewport={"width": 1000, "height": 820}, device_scale_factor=1.5)
    page.set_default_timeout(5000)
    page.mouse.move(970, 790)
    page.goto("http://127.0.0.1:5186/tests/ui/overlay.html")
    page.wait_for_function("()=>!!window.overlayFixture")
    for edge in ("top", "left", "right"):
        check_motion(page, edge)
        for music in (True, False):
            for fixed in (True, False):
                check_layout(page, edge, music, fixed)
        print(edge, "OK", flush=True)
    browser.close()
