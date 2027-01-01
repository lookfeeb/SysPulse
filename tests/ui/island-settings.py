"""Visual and interaction checks for the island settings on the isolated Vite fixture."""
from pathlib import Path
import sys

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cache_paths import cache_dir

out = cache_dir() / "screenshots" / "island-settings"
out.mkdir(parents=True, exist_ok=True)
url = "http://127.0.0.1:5186/tests/ui/index.html?island-pins&overlay-order"
tabs = ("general", "apps", "system", "notifications")


def open_settings(page):
    page.goto(url)
    page.locator(".ant-menu-item").nth(1).click()
    page.wait_for_selector(".island-settings")
    page.wait_for_timeout(450)


def select_tab(page, key):
    page.locator(f'.island-tabs [data-node-key="{key}"] [role=tab]').click()
    page.wait_for_selector(f'.island-settings[data-section="{key}"]')
    page.wait_for_timeout(260)


with sync_playwright() as p:
    browser = p.chromium.launch()
    errors = []
    page = browser.new_page(viewport={"width": 1040, "height": 1080}, device_scale_factor=1.25)
    page.set_default_timeout(9000)
    page.set_default_navigation_timeout(30000)
    page.on("pageerror", lambda e: errors.append(str(e)))
    open_settings(page)
    panel = page.locator(".island-settings")
    assert panel.locator('.island-scenes, [aria-label="使用场景"]').count() == 0
    assert not panel.locator('[aria-label="显示位置"],[aria-label="所在屏幕"]').count()
    assert panel.locator('[role=tab]').count() == 4
    assert "自动跟随鼠标所在屏幕" in panel.inner_text()
    select_tab(page, "general")
    assert not panel.locator('.island-look, .appearance-preview, .island-metrics, [aria-label="灵动岛样式"]').count()
    assert "经典" not in panel.inner_text() and "拖到顶部显示刘海条" not in panel.inner_text()
    assert panel.locator('[aria-label="面板主题"]').is_visible()
    for width in (1040, 800, 620):
        page.set_viewport_size({"width": width, "height": 1080})
        for key in tabs:
            select_tab(page, key)
            if key == "notifications":
                assert "勿扰" not in panel.inner_text() and "横幅停留时间" in panel.inner_text()
            if width == 1040 or key in ("general", "apps", "notifications"):
                panel.screenshot(path=out / f"{key}-{width}.png")
            clipped = panel.evaluate("""root => {
                const els = root.querySelectorAll(
                    '[role=tab], .ant-tabs-nav-wrap, .island-row, .island-group, .ant-segmented-item-label, .island-choices');
                return [root, ...els].filter(el => el.clientWidth && el.scrollWidth > el.clientWidth + 1)
                    .map(el => [el.className, el.scrollWidth, el.clientWidth]);
            }""")
            assert not clipped, (width, key, clipped)
        print(width, "all tabs OK", flush=True)
        select_tab(page, "general")
        panel.locator(".island-appearance summary").click()
        panel.locator(".island-appearance[open] [role=switch]").first.wait_for()
        assert panel.evaluate("root => root.scrollWidth <= root.clientWidth + 1")
        panel.locator(".island-appearance summary").click()
    select_tab(page,"apps")
    panel.get_by_role("switch", name="实时频谱").click()
    panel.locator('[aria-label="频谱来源"]').click(force=True)
    page.locator(".ant-select-item-option").filter(has_text="当前播放器").click()
    panel.get_by_text("仅分析播放器进程", exact=False).wait_for()
    assert panel.evaluate("root => root.scrollWidth <= root.clientWidth + 1")
    panel.locator('[aria-label="编程完成提醒"]').click()
    panel.locator(".hook-plan summary").click()
    panel.get_by_text("StopFailure",exact=False).wait_for()
    panel.locator('[aria-label="官方事件回调"]').click()
    panel.locator(".hook-diagnostics").wait_for()
    panel.get_by_text("等待授权 14 项").wait_for()
    panel.get_by_role("button", name="审核并信任").click()
    panel.get_by_text("已信任 · 等待新事件").wait_for()
    copilot = panel.get_by_role("switch", name="VS Code Copilot 回调")
    assert copilot.get_attribute("aria-checked") == "false"
    copilot.click()
    # The fixture has no native receiver. Verify that enabling a client
    # does not report a live connection before the receiver responds.
    rows = panel.locator(".hook-client")
    rows.filter(has_text="VS Code Copilot").get_by_text("等待接收端").wait_for()
    page.evaluate("""async () => {
        const {emit}=await import('/node_modules/@tauri-apps/api/event.js');
        await emit('island:monitor',{ready:true,last:[0,0,0,0,0],failures:0,limits:0,retries:0});
    }""")
    for name in ("Claude Code", "Gemini CLI", "Antigravity", "VS Code Copilot"):
        rows.filter(has_text=name).get_by_text("等待新事件").wait_for()
    assert panel.evaluate("root => root.scrollWidth <= root.clientWidth + 1")
    page.evaluate("""async () => {
        const {emit}=await import('/node_modules/@tauri-apps/api/event.js');
        await emit('island:monitor',{ready:true,last:[0,Date.now(),0,0,Date.now()],failures:1,limits:2,retries:3});
    }""")
    for name in ("Claude Code", "VS Code Copilot"):
        rows.filter(has_text=name).get_by_text("已连接 · 最近", exact=False).wait_for()
    assert "今日失败 1 · 限流 2 · 重试 3" in panel.inner_text()
    panel.locator(".hook-diagnostics").screenshot(path=out/"diagnostics.png")
    vs = rows.filter(has_text="VS Code Copilot")
    for ready, label in ((False, "连接异常，重试中"), (True, "已连接 · 最近")):
        page.evaluate("""async ready => {
            const {emit}=await import('/node_modules/@tauri-apps/api/event.js');
            await emit('island:monitor',{ready,last:[0,Date.now(),0,0,Date.now()],failures:1,limits:2,retries:3});
        }""", ready)
        vs.get_by_text(label, exact=False).wait_for()
    copilot.click()
    vs.get_by_text("已关闭").wait_for()
    rows.filter(has_text="Claude Code").get_by_text("已连接 · 最近", exact=False).wait_for()
    page.goto("http://127.0.0.1:5186/tests/ui/overlay.html")
    page.wait_for_function("() => !!window.overlayFixture")
    page.mouse.move(600, 940)
    page.evaluate("""async () => {
        const f = window.overlayFixture;
        await f.island(true, "top");
        await f.preferences({ scene: "game", items: ["cpu", "mem", "gpu-usage"] });
        await f.notify("游戏期间", "windows", "邮件");
    }""")
    page.wait_for_selector('.compact-strip [data-metric="cpu"]')
    page.wait_for_selector(".notice-open")
    assert "邮件" in page.locator(".notice-open").inner_text()
    page.locator(".island-dismiss").click()
    page.evaluate("""async () => {
        const f = window.overlayFixture;
        await f.preferences({ scene: "custom", items: ["cpu", "mem"] });
        await f.notify("恢复提醒", "windows", "日历");
    }""")
    page.wait_for_selector(".notice-open")
    assert "日历" in page.locator(".notice-open").inner_text()
    assert page.locator('.ov-item[data-key="gpu-usage"].hidden').count() == 1
    print("scene changes OK", flush=True)
    for check in ("checkIslandSettings", "checkIslandPins"):
        open_settings(page)
        print(page.evaluate(f"async () => (await import('/tests/ui/overlay-order-check.ts')).{check}()"), flush=True)
    assert not errors, errors
    browser.close()
