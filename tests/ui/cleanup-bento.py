"""Bento cleanup interaction checks. Tauri commands and all scan results are synthetic."""
import os
from playwright.sync_api import sync_playwright, expect

with sync_playwright() as pw:
    browser = pw.chromium.launch()
    page = browser.new_page(viewport={"width": 1170, "height": 830})
    page.set_default_timeout(5000)
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    # A saved preference from older builds must not affect the page or its portals.
    page.emulate_media(color_scheme="dark")
    page.add_init_script("localStorage.setItem('sysora.cleanup.theme', 'dark')")
    page.goto("http://127.0.0.1:5186/tests/ui/index.html?cleanup-background")
    menu = page.locator(".ant-menu-item")
    menu.nth(4).click()
    def click(name):
        page.get_by_text(name, exact=True).first.click()
    def shot(name):
        page.mouse.move(1, 1)
        page.wait_for_timeout(350)
        if root := os.getenv("BENTO_SHOTS"):
            page.screenshot(path=os.path.join(root, name + ".png"), animations="disabled")
    page.evaluate("""async () => {
        window.f=(await import('/tests/ui/fixtures.ts')).cleanupFixture;
        window.store=(await import('/src/stores/cleanupStore.ts')).useCleanupStore;
    }""")
    def expect_light(selector):
        expect(page.locator(selector).first).to_have_css("background-color", "rgb(255, 255, 255)")
    expect(page.locator(".cl-top nav button")).to_have_count(2)
    expect_light(".cl-card")
    shot("ready")
    click("项目目录")
    expect_light(".project-scope")
    field = page.get_by_role("textbox", name="项目目录路径")
    field.fill("D:/Projects/work")
    click("添加目录")
    expect(page.locator(".project-scope-root")).to_have_count(1)
    if os.getenv("BENTO_SHOTS"):
        page.locator(".ant-message-notice").first.wait_for(state="hidden", timeout=7000)
    shot("projects")
    page.locator(".project-scope-footer button").last.click()
    click("大文件")
    click("1 GB")
    expect(page.get_by_role("spinbutton", name="文件大小下限")).to_have_value("1024")
    expect_light(".cl-large .ant-modal-container")
    shot("large")
    page.keyboard.press("Escape")
    click("开始扫描")
    page.wait_for_function("f.scanCalls === 1")
    page.evaluate("f.progress(123456)")
    menu.first.click()
    menu.nth(4).click()
    expect(page.locator(".cl-telemetry")).to_contain_text("123,456")
    page.evaluate("f.finishScan()")
    page.wait_for_function("store.getState().phase==='idle'")
    page.evaluate(r"""() => {
        const s=store.getState().scan;
        const rows=[
            ["win-temp","Windows 临时文件","临时目录和应用程序运行缓存",172,"safe"],
            ["browser-cache","浏览器缓存","Chrome、Edge 和 Firefox 浏览器缓存",412,"caution"],
            ["thumbnails","缩略图缓存","Windows 资源管理器缩略图",140,"caution"],
            ["app-cache","应用缓存","常用软件产生的临时缓存文件",326,"caution"],
            ["shader-cache","着色器缓存","显卡驱动和 DirectX 缓存",269,"caution"],
            ["installer-cache","安装包缓存","已下载的软件安装文件",440,"advanced"],
            ["node-cache","Node.js 缓存","依赖与编译产物",18000,"advanced"],
            ["rust-target","Rust 编译缓存","本地构建产物",13600,"advanced"]
        ];
        const categories=rows.map(([id,name,description,mb,riskLevel])=>({
            ...s.categories[0], id,name,description,riskLevel,defaultSelected:riskLevel==='safe',
            minAgeDays:riskLevel==='safe'?7:null,sizeBytes:mb*1048576,fileCount:348,
            paths:[1,2].map(i=>({...s.categories[0].paths[0],path:'D:/Synthetic/'+id+'/cache-'+i,
            sizeBytes:mb*524288,fileCount:174,matchedRule:'缓存目录'}))
        }));
        store.setState({scan:{...s,scannedPaths:1038364,skippedPaths:2268,durationMs:82900,categories,
          totalSizeBytes:categories.reduce((sum,c)=>sum+c.sizeBytes,0),
          warnings:Array.from({length:80},(_,i)=>(i%2?'D:\\Projects':'E:\\Documents')+'\\cache\\'+i+': 已达到项目发现深度边界，可将此目录加入扫描根继续检查')
        }});
    }""")
    expect(page.locator(".cl-row")).to_have_count(7)
    if os.getenv("BENTO_SHOTS"):
        page.locator(".ant-message-notice").first.wait_for(state="hidden", timeout=7000)
    shot("bento")
    expect_light(".cl-card")
    page.locator(".cl-skipped").click()
    text = page.get_by_placeholder("搜索跳过的路径或原因")
    text.fill("Documents")
    expect(page.locator(".cl-warning-list article")).to_have_count(40)
    assert page.locator(".cl-groups").evaluate("n=>n.clientHeight >= 24")
    page.locator(".cl-groups button").filter(has_text="Projects").click()
    expect(page.locator(".cl-warning-list article")).to_have_count(0)
    page.locator(".cl-groups button").first.click()
    expect_light(".cl-drawer")
    shot("warnings")
    page.evaluate("window.originalScan = store.getState().scan")
    for _ in range(2):
        page.get_by_text("加入扫描根", exact=True).first.click()
    expect(page.get_by_text("已加入", exact=True)).to_have_count(2)
    expect(page.locator(".cl-action")).to_have_count(0)
    click("按新目录重新扫描")
    page.wait_for_function("f.scanCalls===2")
    roots = [p.replace("\\", "/") for p in page.evaluate("f.scanRoots")]
    assert sorted(roots) == ["D:/Projects/work", "E:/Documents/cache/0", "E:/Documents/cache/2"], roots
    page.evaluate("f.finishScan()")
    page.wait_for_function("store.getState().phase==='idle'")
    page.evaluate("store.setState({scan:{...originalScan,scanId:'fixture-scan-2'}})")
    expect(page.locator(".cl-row")).to_have_count(7)
    page.locator(".cl-tools button").last.click()
    expect(page.locator(".cl-row")).to_have_count(2)
    page.get_by_role("button",name="定位Windows 临时文件").click()
    expect(page.locator(".cl-row")).to_have_count(7)
    page.locator(".cl-paths button").nth(1).click()
    page.wait_for_function("f.revealCalls.length===1")
    page.locator(".cl-paths input").first.uncheck()
    expect(page.locator(".cl-action")).to_contain_text("86.00 MB")
    click("全选")
    expect(page.locator(".cl-action")).to_contain_text("16 条路径")
    click("日常缓存（不含编程）")
    expect(page.locator(".cl-action")).to_contain_text("12 条路径")
    click("仅选安全项")
    expect(page.locator(".cl-action")).to_contain_text("2 条路径")
    if os.getenv("BENTO_SHOTS"):
        page.locator(".ant-message-notice").first.wait_for(state="hidden", timeout=7000)
    for width in [900,760,640]:
        page.set_viewport_size({"width":width,"height":640})
        shot("bento-"+str(width))
        assert page.locator(".app-content-scroll").evaluate("n=>n.scrollWidth<=n.clientWidth+1"), width
    page.locator(".cl-action .ant-btn-primary").click()
    expect(page.locator(".cl-confirm")).to_be_visible()
    expect_light(".cl-confirm .ant-modal-container")
    shot("confirm")
    assert page.evaluate("f.cleanCalls===0")
    page.locator(".cl-confirm .ant-btn-primary").click()
    page.wait_for_function("f.cleanCalls===1")
    page.evaluate("""async () => {
        const {emit}=await import('/node_modules/@tauri-apps/api/event.js');
        await emit("cleanup:progress", {percent:45,processedItems:9,totalItems:20,
          currentCategory:"临时文件",currentPath:"D:/Synthetic/temp",freedBytes:1048576,deletedFiles:9,done:false});
    }""")
    expect(page.locator(".cl-cleaning")).to_contain_text("45%")
    expect(page.locator(".cl-cleaning")).to_contain_text("1.00 MB")
    expect_light(".cl-cleaning .ant-modal-container")
    shot("progress")
    click("转到后台")
    expect(page.locator(".cl-cleaning")).not_to_be_visible()
    expect(page.locator(".cl-job")).to_contain_text("45%")
    page.evaluate("f.finishClean()")
    expect(page.locator(".cleanup-report")).to_be_visible()
    expect_light(".cleanup-report")
    click("重新扫描")
    page.wait_for_function("f.scanCalls===3")
    page.evaluate("f.finishScan()")
    page.wait_for_function("store.getState().phase==='idle'")
    page.evaluate("store.setState({scan:{...originalScan,scanId:'fixture-scan-3'}})")
    click("仅选安全项")
    page.locator(".cl-action .ant-btn-primary").click()
    page.locator(".cl-confirm .ant-btn-primary").click()
    page.wait_for_function("f.cleanCalls===2")
    page.locator(".cl-cleaning").get_by_text("停止清理", exact=True).click()
    page.wait_for_function("store.getState().lastCleanResult?.cancelled")
    expect(page.locator(".cleanup-report")).to_contain_text("清理已停止")
    expect(page.locator(".cl-cleaning")).not_to_be_visible()
    assert not errors, errors
    print("Bento cleanup, scan continuity, dialogs, filters, presets, paths and confirmation passed")
    browser.close()
