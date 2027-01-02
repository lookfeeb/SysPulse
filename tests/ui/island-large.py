"""Exercise the large-file page and island navigation without using the filesystem."""
from playwright.sync_api import sync_playwright

with sync_playwright() as p:
    browser = p.chromium.launch()
    page = browser.new_page(viewport={"width": 800, "height": 650})
    page.set_default_timeout(6500)
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.goto("http://127.0.0.1:5186/tests/ui/index.html?cleanup-background")
    page.locator(".ant-menu-item").nth(4).click()
    page.get_by_text("大文件", exact=True).click()
    page.evaluate("""async () => {
        window.f=(await import('/tests/ui/fixtures.ts')).cleanupFixture;
        f.directoryChoices.push('C:/Synthetic/Fixture');
        window.send=(await import('/node_modules/@tauri-apps/api/event.js')).emit;
    }""")
    page.get_by_text("1 GB", exact=True).click()
    page.get_by_text("选择目录并扫描", exact=True).click()
    modal = page.locator(".ant-modal")
    modal.get_by_text("已检查 12,345 个文件", exact=True).wait_for()
    modal.locator(".ant-modal-close").click()
    page.locator(".ant-menu-item").first.click()
    page.evaluate("()=>send('island:open-job','large')")
    modal.get_by_text("已检查 12,345 个文件", exact=True).wait_for()
    assert page.get_by_role("spinbutton", name="文件大小下限").input_value() == "1024"
    page.evaluate("f.failNextStop=true")
    modal.locator("button").filter(has_text="停").click()
    modal.get_by_text("模拟停止失败", exact=False).wait_for()
    modal.locator("button").filter(has_text="停").click()
    modal.get_by_text("已停止", exact=False).wait_for()
    modal.get_by_text("结果不完整", exact=False).wait_for()
    modal.locator('[aria-label="在文件夹中显示"]').click()
    page.wait_for_function("()=>f.revealCalls.length===1")
    page.get_by_text("500 MB", exact=True).click()
    assert modal.locator('[aria-label="在文件夹中显示"]').count() == 0
    assert page.evaluate("()=>f.cleanCalls===0 && f.scanCalls===0")
    assert not errors, errors
    browser.close()
