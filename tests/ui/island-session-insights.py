"""Per-session hit targets, project identity, history and smart priority on all edges."""
from pathlib import Path
import sys
from playwright.sync_api import sync_playwright

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cache_paths import cache_dir

out = cache_dir() / "screenshots" / "session-insights"
out.mkdir(exist_ok=True, parents=True)


def check(page, edge):
    page.mouse.move(960, 785)
    page.goto("http://127.0.0.1:5186/tests/ui/overlay.html")
    page.wait_for_function("()=>!!window.overlayFixture")
    page.evaluate("""async edge=>{
        window.f=overlayFixture;
        await f.island(true,edge);
        await f.preferences({islandOptions:{theme:"light",errors:"1"}});
        const start = Date.now() - 89000;
        window.tasks = ["Codex","Claude Code","Gemini CLI","Codex"].map((source,i)=>({
            id:"s"+i,source,updated:Date.now()-i,elapsed:89000,quota:[],quotaAt:0,state:"running",
            project:["Sysora","Aster","CloudDesk","Demo"][i],
            detail:["请求模型","修改代码","执行测试","分析中"][i],
            timeline:[["分析中",start],["读取文件",start+12000],["修改代码",start+41000],
                [["请求模型","修改代码","执行测试","分析中"][i],start+83000]]
        }));
        window.update=()=>emitFixture("island:tasks",structuredClone(tasks));
        await update();
    }""", edge)
    page.wait_for_selector(".session-icon[data-project]")
    page.wait_for_timeout(400)
    icons = page.locator(".session-icon")
    # Native drag capture belongs to the strip. Move the real pointer to
    # the displayed icon even though its artwork is pointer-events:none.
    def hover_icon(index):
        box = icons.nth(index).bounding_box()
        page.mouse.move(box['x'] + box['width']/2, box['y'] + box['height']/2)

    before = icons.evaluate_all("icons=>icons.map(i=>i.getBoundingClientRect().toJSON())")
    colors = icons.evaluate_all('icons=>icons.map(i=>i.style.getPropertyValue("--project-color"))')
    assert len(set(colors)) == 4
    preview = page.locator(".session-preview")
    for i, name in [(3,"Demo"), (1,"Aster"), (0,"Sysora")]:
        hover_icon(i)
        page.wait_for_function("name=>document.querySelector('.session-preview .task-project')?.textContent===name",arg=name)
        assert preview.locator(".phase-list li").count() == 3
        assert preview.locator(".phase-list time").first.inner_text() == "29秒"
        assert preview.locator("strong").evaluate('e=>e.style.getPropertyValue("--project-color")') == colors[i]
    page.wait_for_timeout(300)
    assert before == icons.evaluate_all("icons=>icons.map(i=>i.getBoundingClientRect().toJSON())")
    scale = 'n=>getComputedStyle(n.firstChild).scale'
    assert float(icons.first.evaluate(scale)) > 1.08
    page.locator("#root").screenshot(path=out/(edge+".png"),omit_background=True)
    page.emulate_media(reduced_motion="reduce")
    assert icons.first.evaluate(scale) in ("none","1")
    page.emulate_media(reduced_motion="no-preference")
    page.evaluate("""async ()=>{
        tasks[1].updated=Date.now();
        tasks[1].issue={status:503,attempt:3,retrying:true,limit:8};
        await update();
    }""")
    assert page.locator(".session-icon[data-current] [data-source]").get_attribute("data-source") == "Claude Code"
    assert "Sysora" in preview.inner_text()
    hover_icon(1)
    page.wait_for_selector(".session-warning")
    assert "连续重试" in preview.inner_text() and "503" in preview.inner_text()
    page.evaluate('()=>f.preferences({privatePreviews:true})')
    assert "已隐藏项目" in preview.inner_text()
    assert page.locator(".session-icon[data-project]").count() == 0
    page.evaluate('()=>f.preferences({privatePreviews:false})')
    preview.locator("button").first.click()
    page.wait_for_selector(".coding-task.from-notice")
    row = page.locator(".coding-task.from-notice")
    assert "Claude Code" in row.inner_text()
    assert row.locator(".phase-list li").count() == 4
    page.evaluate('()=>f.input("dismiss")')
    page.mouse.move(960,785)
    page.wait_for_function("()=>!document.body.classList.contains('expanded')")
    page.evaluate("""async ()=>{
        tasks[2].state="waiting";
        await update();
        await f.notify("普通消息","windows","Mail");
    }""")
    assert "等待确认" in page.locator(".notice-copy").first.inner_text()
    page.locator(".island-dismiss").click()
    page.wait_for_selector(".session-icon[data-current][data-state=waiting]")
    assert page.locator(".unread-inbox").is_visible()
    assert not page.locator(".notice-surface").is_visible()
    page.evaluate("""async ()=>{
        tasks[2].state="running";
        tasks[1].issue=null;
        tasks[1].detail="读取文件";
        tasks[3].idle=true;
        await update();
    }""")
    page.wait_for_selector(".session-icon[data-current][data-phase=idle]")
    hover_icon(3)
    page.wait_for_selector(".session-preview .session-warning")
    assert "3 分钟无新活动" in preview.inner_text()
    preview.locator("button").last.click()
    assert page.evaluate('()=>f.codingLinks.at(-1)') == "s3"


with sync_playwright() as p:
    browser = p.chromium.launch()
    page = browser.new_page(viewport={"width": 1000, "height": 820},device_scale_factor=1.75)
    page.set_default_timeout(5000)
    errors = []
    page.on("pageerror",lambda error:errors.append(str(error)))
    for edge in ("top","left","right"):
        check(page,edge)
        assert not errors, errors
        print(edge,"OK",flush=True)
    browser.close()
