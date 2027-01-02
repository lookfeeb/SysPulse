"""Check notification icons with a padded white glyph or an optional Windows logo PNG."""
import base64
from pathlib import Path
import sys
from playwright.sync_api import sync_playwright

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cache_paths import cache_dir

out = cache_dir() / "screenshots" / "island-notice-icons"
out.mkdir(exist_ok=True, parents=True)
logo = None
if len(sys.argv) > 1:
    logo = "data:image/png;base64," + base64.b64encode(Path(sys.argv[1]).read_bytes()).decode()

with sync_playwright() as p:
    browser = p.chromium.launch()
    page = browser.new_page(viewport={"width": 960, "height": 850}, device_scale_factor=1.25)
    page.set_default_timeout(6000)
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.goto("http://127.0.0.1:5186/tests/ui/overlay.html")
    page.wait_for_function("()=>!!window.overlayFixture")
    page.mouse.move(930, 810)
    page.evaluate("""async logo => {
      const f = window.overlayFixture;
      await f.island(true, "top");
      await f.preferences({islandOptions:{theme:"light",errors:"0"}});
      window.png = (color, padding=0) => {
        const canvas = document.createElement("canvas");
        canvas.width = canvas.height = 300;
        const ctx = canvas.getContext("2d");
        ctx.fillStyle = color;
        ctx.fillRect(padding, padding, 300 - 2*padding, 300 - 2*padding);
        return canvas.toDataURL();
      };
      window.send = (source,icon,title=source) =>
        emitFixture("island:notice",{kind:"windows",title,source,icon,body:"通知内容"});
      await send("ChatGPT",logo || png("white",100),"本轮回复已完成");
    }""", logo)
    badge = page.locator(".notice-surface .notice-mark.dark-tile img")
    badge.wait_for()
    assert badge.evaluate("n=>Number(getComputedStyle(n).scale) > 2")
    page.locator(".island-dismiss").first.evaluate("n=>n.click()")
    page.locator(".unread-inbox").hover()
    page.wait_for_selector(".inbox-group .notice-mark.dark-tile img")
    page.locator(".inbox-all").click()
    page.wait_for_selector("[data-view=history] .notice-mark.dark-tile img")
    page.evaluate('()=>overlayFixture.notify("正在分析代码","coding","Codex")')
    page.wait_for_selector(".recent-list .notice-done")
    page.wait_for_timeout(380)
    page.locator(".island-panel").screenshot(path=out / ("windows.png" if logo else "history.png"))
    page.evaluate("""async () => {
      await send("Offline",png("black",40));
      await send("Solid",png("#05aa66"));
    }""")
    def mark(title):
        return page.locator(".recent-list .notice-row").filter(
            has=page.get_by_text(title, exact=True)).locator(".notice-mark")

    mark("Offline").locator("img").wait_for()
    mark("Solid").locator("img").wait_for()
    assert "light-tile" in mark("Offline").get_attribute("class")
    assert "full-tile" in mark("Solid").get_attribute("class")
    assert mark("Codex").locator(".notice-done").count() == 1
    page.evaluate("""async () => {
      await send("ChatGPT",png("transparent"),"透明图标");
      await send("ChatGPT","data:image/png;base64,bad","损坏图标");
      await send("ChatGPT",null,"缺失图标");
      await send("空白",png("white"));
      await send("邮件","data:image/png;base64,bad");
      await send("日历",null);
      await send("Dark",png("white",80));
    }""")
    for title in ("透明图标","损坏图标","缺失图标"):
        mark(title).locator('img[src="/brands/openai.svg"]').wait_for(state="attached")
    mark("Dark").locator('img[src^="data:image/svg+xml"]').wait_for(state="attached")
    for title in ("空白","邮件"):
        assert mark(title).locator("svg").count() == 1
        assert "branded" not in mark(title).get_attribute("class")
    assert "calendar" in mark("日历").get_attribute("class")

    # Confirm the shared icon classifier still handles the pinned dock.
    page.reload()
    page.wait_for_function("()=>!!window.overlayFixture")
    page.evaluate("""async () => {
      const f = window.overlayFixture;
      await f.island(true, "top", 5000, ["dark.exe","light.exe","solid.exe","small.exe"]);
      await f.input("toggle");
    }""")
    for app, style in (("dark","light-tile"), ("light","dark-tile"),
                       ("solid","full-tile"), ("small","small-snapshot")):
        page.wait_for_selector(f'[data-pin="{app}.exe"].{style} img')
    assert not errors, errors
    browser.close()
    print("Notification banner, history, pinned app, blank and invalid icons OK", flush=True)
