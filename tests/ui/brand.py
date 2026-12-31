from playwright.sync_api import sync_playwright
url="http://127.0.0.1:5186/tests/ui/"
with sync_playwright() as p:
    browser=p.chromium.launch()
    for scale in (1,1.25,1.5,2):
        page=browser.new_page(viewport={"width":1000,"height":680},device_scale_factor=scale)
        page.set_default_timeout(12500)
        page.goto(url+"index.html?island-pins&overlay-order")
        page.locator(".ant-menu-item").last.click()
        page.wait_for_selector(".about-app-identity")
        page.wait_for_timeout(660)
        assert "星枢" in page.locator(".about-app-identity").inner_text()
        assert page.locator("img[src='/app-icon.png']").evaluate_all("imgs=>imgs.length>=2 && imgs.every(i=>i.naturalWidth==256)")
        if scale==1:
            page.screenshot(path="docs/brand/about.png")
            page.locator(".ant-menu-item").first.click()
            page.wait_for_timeout(800)
            page.screenshot(path="docs/brand/dashboard.png")
        print(scale,"OK",flush=True)
        page.close()
    page=browser.new_page(viewport={"width":1000,"height":780})
    page.goto(url+"index.html?island-pins&overlay-order")
    page.locator(".ant-menu-item").nth(1).click()
    page.wait_for_selector(".island-tabs")
    page.wait_for_timeout(500)
    page.evaluate("async()=>await(await import('/tests/ui/overlay-order-check.ts')).checkIslandPins()")
    print("pins ok",flush=True)
    page.goto(url+"overlay.html")
    page.wait_for_function("()=>!!window.overlayFixture")
    page.mouse.move(900,710)
    page.evaluate("async()=>{const f=window.overlayFixture; await f.island(true,'top'); await f.publish(100,200)}")
    page.wait_for_timeout(400)
    page.evaluate("()=>window.overlayFixture.notify('灵动岛通知预览','preview','Sysora','编程助手已完成本轮回复')")
    logo = page.locator('.notice-surface .notice-mark img[src="/app-icon.png"]')
    logo.wait_for()
    assert logo.evaluate("async img=>{await img.decode();return img.naturalWidth===256}")
    page.evaluate("""() => {
      const {width,height}=window.overlayFixture.sizes.at(-1);
      document.body.style.width=width+'px';
      document.body.style.height=height+'px';
    }""")
    page.wait_for_timeout(560)
    rect = page.locator(".notice-surface").bounding_box()
    assert rect and rect["x"] >= 0 and rect["y"] >= 0
    page.screenshot(path="docs/brand/notice.png", clip=rect, omit_background=True)
    print("notice icon OK", flush=True)
    for check in ["checkIslandPanel","checkIslandActivity","checkPinUpdates","checkNoticePreferences"]:
        page.goto(url+"overlay.html")
        page.wait_for_function("()=>!!window.overlayFixture")
        page.mouse.move(900,710)
        page.evaluate("async k=>await(await import('/tests/ui/overlay-layout-check.ts'))[k]()",check)
        print(check,"passed",flush=True)
    browser.close()
