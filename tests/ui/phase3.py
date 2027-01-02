"""Isolated Chromium regression. Run against the Vite fixture on port 5186."""
from pathlib import Path
from playwright.sync_api import sync_playwright
import sys
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cache_paths import cache_dir

out = cache_dir() / "screenshots" / "island-ui" / "latest"
out.mkdir(exist_ok=True,parents=True)
url="http://127.0.0.1:5186/tests/ui/"
with sync_playwright() as p:
    b=p.chromium.launch(headless=True)
    page=b.new_page(viewport={"width":940,"height":720},device_scale_factor=1.5)
    page.set_default_timeout(7000)
    page.set_default_navigation_timeout(25000)
    errors=[]
    page.on("pageerror",lambda e: errors.append(str(e)))
    def boot(shift=0):
        page.goto(url+"overlay.html")
        page.wait_for_function("()=>!!window.overlayFixture")
        page.mouse.move(900,670)
        page.evaluate("""async shift=>{
            const now=Date.now.bind(Date);
            Date.now=()=>now()+shift;
            window.f=window.overlayFixture;
            await f.island(true,"top");
            await f.preferences({islandOptions:{theme:"light"}});
        }""",shift)
    def click(selector):
        page.locator(selector).first.evaluate("n=>n.click()")
    def inbox():
        page.evaluate("""()=>document.querySelector(".unread-inbox").dispatchEvent(new PointerEvent("pointerenter"))""")
        page.wait_for_selector(".inbox-group")
    boot()
    page.evaluate("""async()=>{
        await f.notify("项目同步","windows","日历","下午三点");
        await f.notify("项目变更","windows","日历","下午四点");
        await f.notify("项目变更","windows","日历","下午四点");
        await f.notify("设计评审","windows","邮件","请查收");
    }""")
    click(".island-dismiss")
    click(".island-dismiss")
    inbox()
    assert page.locator(".inbox-total").inner_text()=="3"
    assert page.locator(".inbox-group").count()==2
    group=".inbox-group:last-of-type "
    assert page.locator(group+".inbox-read").get_attribute("aria-label") == "将来自“日历”的消息标为已读"
    assert page.locator(group+".inbox-entry").evaluate("""entry=>{
        const time=entry.querySelector("time").getBoundingClientRect();
        const action=entry.nextElementSibling.getBoundingClientRect();
        const text=entry.querySelector("strong").getBoundingClientRect();
        return time.right < action.left && text.top >= action.bottom && text.right > action.left;
    }""")
    click(group+".inbox-entry")
    assert page.locator(group+".inbox-entry").count()==3
    page.wait_for_timeout(380)
    page.locator(".island-panel").first.screenshot(path=out/"groups.png")
    click(group+".inbox-entry")
    assert page.locator(group+".inbox-entry").count()==1
    click(group+".inbox-read")
    assert page.locator(".inbox-total").inner_text()=="1"
    click(".inbox-group .inbox-entry")
    click(".inbox-group .inbox-entry:nth-child(3)")
    assert page.locator(".ov-strip[data-shape]").get_attribute("data-unread")=="0"
    page.locator(".detailed .reminder-picker select").select_option("5")
    page.get_by_text("已设置",exact=True).first.wait_for()
    boot()
    page.evaluate('()=>f.input("toggle")')
    page.wait_for_selector(".reminders section")
    page.evaluate("""()=>{
        for(const type of ["pagehide","pageshow"])
            window.dispatchEvent(new PageTransitionEvent(type,{persisted:true}));
    }""")
    page.wait_for_selector(".reminders section")
    page.locator(".reminders select").select_option("custom")
    page.locator(".reminders input").fill("1")
    click(".reminders .reminder-picker button")
    page.wait_for_selector(".reminders input",state="detached")
    boot(62000)
    page.wait_for_selector(".notice-open")
    assert "邮件" in page.locator(".notice-open").inner_text()
    click(".notice-open")
    assert "稍后提醒" in page.locator(".recent-list").inner_text()
    click(".notice-details")
    page.locator(".detailed .reminder-picker select").select_option("60")
    page.get_by_text("已设置",exact=True).first.wait_for()
    click(".history-back")
    click(".reminders section>button")
    page.wait_for_selector(".reminders section",state="detached")
    boot(3700000)
    page.wait_for_timeout(450)
    assert page.locator(".notice-open").count()==0
    print("grouping, dedup, expand, read, reminder reload, reschedule, expiry, cancel OK",flush=True)
    boot()
    page.evaluate("""async()=>{
        await f.notify("本轮回复已完成","coding","Codex","只在详情展示的摘录");
        await f.notify("会话名称","windows","ChatGPT","系统通知内容");
    }""")
    click(".notice-open")
    page.wait_for_selector('.tools-card [aria-label="返回通知中心"]')
    click('.tools-card [aria-label="返回通知中心"]')
    page.locator(".detailed .reminder-picker select").select_option("5")
    page.get_by_text("已设置",exact=True).first.wait_for()
    boot(301000)
    page.wait_for_selector(".notice-open")
    page.evaluate("""()=>f.preferences({privatePreviews:true})""")
    assert "只在详情展示的摘录" not in page.locator(".notice-open").inner_text()
    click(".island-dismiss")
    page.evaluate('()=>f.input("toggle")')
    page.wait_for_selector(".recent-open")
    assert "只在详情展示的摘录" not in page.locator(".recent-list").inner_text()
    click(".recent-open")
    click('.tools-card [aria-label="返回通知中心"]')
    assert "只在详情展示的摘录" in page.locator(".recent-list").inner_text()
    assert "稍后提醒" in page.locator(".recent-list").inner_text()
    print("paired Codex reminder privacy OK",flush=True)
    boot()
    page.evaluate("""async()=>{
        await f.preferences({windowsNotifications:false});
        await f.codingNotice("仅保留在内存中的回复");
    }""")
    click(".island-dismiss")
    inbox()
    assert "仅保留在内存中的回复" in page.locator(".inbox-group").inner_text()
    page.evaluate("()=>f.preferences({privatePreviews:true})")
    assert "仅保留在内存中的回复" not in page.locator(".island-panel").inner_text()
    click(".inbox-group .inbox-entry")
    click('[aria-label="返回通知中心"]')
    assert "仅保留在内存中的回复" in page.locator(".detailed").inner_text()
    page.locator(".detailed .reminder-picker select").select_option("5")
    page.get_by_text("已设置",exact=True).first.wait_for()
    boot(301000)
    page.wait_for_selector(".notice-open")
    click(".notice-open")
    click('[aria-label="返回通知中心"]')
    assert "仅保留在内存中的回复" not in page.locator(".recent-list").inner_text()
    print("Codex Stop excerpt, hidden inbox and memory-only reminder OK",flush=True)
    boot()
    page.evaluate("""async()=>{
        f.playing=true;f.mediaCover="/app-icon.png";
        await f.island(false);await f.island(true,"top");
    }""")
    page.wait_for_selector(".soundtrack img")
    spin="()=>document.querySelector('.soundtrack img').getAnimations().find(a=>a.animationName==='vinyl-spin')?.playState"
    assert page.evaluate(spin)=="running"
    page.evaluate("()=>{f.playing=false}")
    page.wait_for_function("()=>document.querySelector('.soundtrack .record').dataset.spin==='false'")
    page.evaluate("()=>{f.playing=true}")
    page.wait_for_function("()=>document.querySelector('.soundtrack .record').dataset.spin==='true'")
    page.emulate_media(reduced_motion="reduce")
    assert not page.evaluate(spin)
    page.evaluate("""async()=>{
        await f.input("toggle");
        const emit=window.emitFixture;
        const now=Date.now(),d=new Date();
        await emit("island:tasks",[{source:"Codex",id:"test-123456",state:"running",elapsed:132000,updated:now,
        detail:"执行测试",quota:[],quotaAt:0,context:[47600,128000],round:[2210,864,6210],session:[20241,4941,13592],
        changes:[3,47,12],date:Math.floor(Date.UTC(d.getFullYear(),d.getMonth(),d.getDate())/86400000)+719163,
        day:[16490,3907,8302],build:{name:"Cargo",start:now-15000,end:null,success:null,server:false}}]);
    }""")
    click(".tool-coding")
    page.wait_for_selector(".has-ring")
    assert "128,000" in page.locator(".has-ring").inner_text()
    page.locator(".island-panel").first.screenshot(path=out/"coding.png")
    assert not errors,errors
    boot()
    page.evaluate("""async()=>{
        await f.preferences({islandStyle:"classic",quietIsland:true,quietUntil:4294967295,islandOptions:{smart:"1"}});
        await f.notify("普通消息","windows","日历","正常提醒");
    }""")
    page.wait_for_selector(".notice-open")
    # Compact Windows banners show the source and unread count. Check full previews in Recents.
    assert "日历" in page.locator(".notice-open").inner_text()
    assert "正常提醒" not in page.locator(".notice-open").inner_text()
    click(".island-dismiss")
    page.evaluate('()=>f.input("toggle")')
    page.wait_for_selector(".island-manage")
    assert "正常提醒" in page.locator(".recent-list").inner_text()
    page.evaluate("""()=>f.preferences({privatePreviews:true})""")
    assert "正常提醒" not in page.locator(".recent-list").inner_text()
    assert "收到新通知" in page.locator(".recent-list").inner_text()
    assert not page.locator(".island-quiet").count()
    assert not errors,errors
    print("legacy preferences ignored, preview privacy OK",flush=True)
    boot()
    page.evaluate("""async()=>{
        f.usb=[{key:"disk1",name:"测试移动盘",volumes:[
          {letter:"E",size:68719476736,free:21474836480},
          {letter:"F",size:34359738368,free:10737418240}]}];
        f.transfers=[{id:12,percent:61,extra:["速度 48 MB/s"]},{id:15,percent:null,extra:[]}];
        await f.preferences({islandOptions:{usb:"1",copy:"1",theme:"light"}});
        await f.input("toggle");
    }""")
    page.wait_for_selector(".system-list section")
    assert page.locator(".system-list section").count()==1
    assert page.locator(".system-list p").count()==2
    assert "进度不可用" in page.locator(".system-list").inner_text()
    click(".system-list section button")
    page.wait_for_function("()=>f.usbActions[0]==='E'")
    click(".system-list section button:last-of-type")
    page.wait_for_function("()=>document.querySelector('.system-list small').textContent.includes('占用')")
    page.evaluate("()=>{f.usb[0].volumes[0].free=1073741824;f.transfers[0].percent=73}")
    page.wait_for_function("()=>document.querySelector('.system-list p').textContent.includes('73%')")
    assert "占用" in page.locator(".system-list small").inner_text()
    assert "1.0 GiB" in page.locator(".system-list section").inner_text()
    page.locator(".island-panel").first.screenshot(path=out/"devices.png")
    page.evaluate("()=>{f.usb=null}")
    page.wait_for_function("()=>document.querySelector('.system-list').innerText.includes('USB 信息不可用')")
    assert not page.locator(".system-list section button").count()
    page.evaluate("async()=>{await f.input('dismiss');f.transfers=[];f.usb=[]}")
    page.wait_for_selector(".notice-open")
    assert "已移除" in page.locator(".notice-open").inner_text()
    click(".island-dismiss")
    assert not page.locator(".notice-open").count()
    page.evaluate("""()=>{f.transfers=[{id:19,percent:100,extra:[]}]}""")
    page.wait_for_selector(".notice-open")
    assert "100%" in page.locator(".notice-open").inner_text()
    click(".island-dismiss")
    page.wait_for_timeout(2590)
    assert not page.locator(".notice-open").count()
    assert not errors,errors
    print("USB partitions, busy device, progress, removal and single completion OK",flush=True)
    page.close()
    print("music state, reduced motion, coding detail OK",flush=True)
    if "--quick" in sys.argv:
        b.close()
        sys.exit()
    page=b.new_page()
    page.goto(url+"overlay.html?secondary")
    print(page.evaluate("async()=>await (await import('/tests/ui/overlay-layout-check.ts')).checkSecondary()"),flush=True)
    page.close()
    for scale in (1,1.25,1.5):
        page=b.new_page(viewport={"width":940,"height":720},device_scale_factor=scale)
        page.on("pageerror",lambda e: errors.append(str(e)))
        page.goto(url+"overlay.html")
        page.wait_for_function("()=>!!window.overlayFixture")
        page.evaluate("async()=>{window.f=window.overlayFixture}")
        page.mouse.move(900,670)
        for edge in ("top","left","right"):
            for theme in ("dark","light"):
                page.evaluate("""async([edge,theme])=>{
                    await f.island(false);
                    f.playing=true;f.mediaCover="/app-icon.png";
                    await f.island(true,edge,5000,["sysora.exe","dark.exe","light.exe"]);
                    await f.preferences({islandOptions:{theme,errors:"0"}});
                    await f.publish(153600,2879900,26);
                    await f.tasks("running","done");
                }""",[edge,theme])
                page.wait_for_selector('.ov-strip[data-activity=dual]')
                page.wait_for_timeout(410)
                assert page.evaluate("""()=>[...document.querySelectorAll(".zone")].every(z=>!z.hidden && z.offsetWidth && z.offsetHeight) && document.querySelector("#root").dataset.tone""")==theme
                strip=page.locator(".ov-strip[data-shape]")
                bounds=strip.bounding_box()
                assert bounds["width"]<=940 and bounds["height"]<=720
                if scale==1.5 and ((theme=="light" and edge=="left") or (theme=="dark" and edge!="left")):
                    strip.screenshot(path=out/f"adaptive-{edge}.png")
                page.evaluate("""async()=>{await f.notify("例会即将开始","windows","日历");}""")
                page.wait_for_selector(".notice-open")
                page.evaluate("""async()=>{await f.notify("等待确认","coding","Codex")}""")
                assert "Codex" in page.locator(".notice-open").inner_text()
                page.locator(".island-dismiss").evaluate("n=>n.click()")
                assert "日历" in page.locator(".notice-open").inner_text()
                page.locator(".island-dismiss").evaluate("n=>n.click()")
                page.wait_for_selector('.ov-strip[data-activity=dual]')
                if scale==1.5:
                    page.evaluate("""()=>document.querySelector(".ov-strip").dispatchEvent(new PointerEvent("pointerenter"))""")
                    page.wait_for_selector('[data-view=overview] .summary-open')
                    page.wait_for_timeout(560)
                    page.locator(".island-panel").first.screenshot(path=out/f"overview-{edge}-{theme}.png")
                print(scale,edge,theme,"OK",flush=True)
        page.close()
    page=b.new_page(viewport={"width":1000,"height":930},device_scale_factor=1.25)
    page.on("pageerror",lambda e: errors.append(str(e)))
    page.goto(url+"index.html?island-pins&overlay-order")
    page.wait_for_timeout(1300)
    if not page.locator(".island-settings").is_visible():
        page.get_by_text("通用",exact=True).first.click()
    page.wait_for_selector(".island-settings",timeout=5000)
    for width in (620,800,1000):
        page.set_viewport_size({"width":width,"height":930})
        for tab in ["general","apps","system","notifications"]:
            page.locator('.island-tabs [data-node-key="'+tab+'"] [role=tab]').click(timeout=2500)
            page.wait_for_timeout(300)
            assert page.locator(".island-settings").evaluate("(e)=>e.scrollWidth<=e.clientWidth+1"),(width,tab)
            if width==1000 and tab in ("apps","notifications","general"):
                page.locator(".island-settings").screenshot(path=out/f"settings-{tab}.png")
        print(width,"settings ok",flush=True)
    assert not errors,errors
    b.close()
