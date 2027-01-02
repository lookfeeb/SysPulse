"""Measure live phase changes in the isolated WebView, including native resize requests."""
from playwright.sync_api import sync_playwright


def check(page, edge):
    page.goto("http://127.0.0.1:5186/tests/ui/overlay.html")
    page.wait_for_function("()=>!!window.overlayFixture")
    page.mouse.move(915, 680)
    page.evaluate("""async edge => {
        window.f = window.overlayFixture;
        f.playing = false;
        await f.island(true, edge);
        await f.preferences({islandOptions:{errors:"0"}});
        await f.publish(6000, 74000, 8);
        await f.notify("提醒", "windows", "日历");
        document.querySelector(".island-dismiss").click();
        await f.singleTask("分析中", 599000);
    }""", edge)
    page.wait_for_selector(".compiler[data-phase=analyze]")
    page.wait_for_timeout(550)
    assert page.locator(".unread-inbox").is_visible()
    report = page.evaluate("""async () => {
        const $ = sel => document.querySelector(sel);
        const initial = f.sizes.length;
        const positions = new Set(), effects = new Set(), phases = new Set();
        const name = $(".phase-source");
        const details = ["请求模型", "修改代码", "压缩中", "分析中"];
        let stable = true;
        for(let i = 0; i < 16; i++){
            await f.singleTask(details[i%4], 599000 + i * 1000);
            await new Promise(requestAnimationFrame);
            const key = [".ov-strip", ".compiler .task-orbit", ".compiler .phase-text",
                         ".compiler time", ".unread-inbox"].map(sel=>{
                const {x,y,width,height} = $(sel).getBoundingClientRect();
                return [x,y,width,height];
            });
            positions.add(JSON.stringify(key));
            phases.add($(".compiler").dataset.phase);
            stable &&= name === $(".phase-source");
            effects.add(getComputedStyle($(".compiler"),"::after").animationName);
        }
        return {positions:[...positions], phases:[...phases], effects:[...effects], stable,
                resizes:f.sizes.length-initial};
    }""")
    print(edge, len(report["positions"]), report["effects"], report["resizes"], flush=True)
    assert report["resizes"] == 0 and len(report["positions"]) == 1, report
    assert report["stable"] and report["phases"] == ["model", "edit", "compact", "analyze"]
    assert len(report["effects"]) == 4
    assert page.evaluate("""async () => {
        const source = () => document.querySelector(".compiler .phase-source").textContent;
        const tasks = ["Codex","Claude Code"].map((source,i) => ({
            source, id:"task-"+(110001+i), updated:Date.now()+i, state:"running",
            project:"Sysora", detail:"分析中", elapsed:600000, quotaAt:0, quota:[]
        }));
        await window.emitFixture("island:tasks",tasks);
        if (source() !== "Codex") return false;
        tasks[1].state = "waiting";
        await window.emitFixture("island:tasks",tasks);
        return source() === "Claude Code";
    }""")
    assert page.evaluate("""async () => {
        const old = {source:"Codex", id:"old", state:"waiting", updated:Date.now(),
                     elapsed:null, restored:true, quotaAt:0, quota:[]};
        await window.emitFixture("island:tasks", [old]);
        const strip = document.querySelector(".compiler");
        if (!strip.textContent.includes("等待更新") || strip.textContent.includes("待确认")) return false;
        const live = {...old, id:"live", source:"Claude Code", state:"running", restored:false, detail:"分析中"};
        await window.emitFixture("island:tasks", [old, live]);
        return strip.querySelector(".phase-source").textContent === live.source;
    }""")
    page.evaluate('()=>f.singleTask("压缩中", 610000)')
    page.emulate_media(reduced_motion="reduce")
    assert page.locator(".compiler").evaluate('n=>getComputedStyle(n,"::after").animationName') == "none"
    page.emulate_media(reduced_motion="no-preference")


with sync_playwright() as p:
    browser = p.chromium.launch()
    for scale in (1, 1.25, 1.5, 2):
        page = browser.new_page(viewport={"width": 940, "height": 720}, device_scale_factor=scale)
        for edge in ("top", "left", "right"):
            check(page, edge)
        page.close()
    browser.close()
