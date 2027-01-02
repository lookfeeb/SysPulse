"""Exercise the real island animations with isolated ambient and client events."""
from playwright.sync_api import sync_playwright


def check(page, edge):
    page.goto("http://127.0.0.1:5186/tests/ui/overlay.html")
    page.wait_for_function("()=>!!window.overlayFixture")
    page.mouse.move(910, 760)
    page.evaluate("""async edge=>{
        window.f=overlayFixture;
        window.light=x=>emitFixture("island:ambient",x);
        window.s=document.querySelector(".ov-strip");
        window.rootNode=document.getElementById("root");
        window.rim=s.querySelector(".edge-light");
        window.effect=id=>s.getAnimations({subtree:true}).find(a=>a.id===id);
        window.tone=()=>rootNode.dataset.tone;
        await f.island(true, edge);
        await f.preferences({islandOptions:{theme:"auto",errors:"0"}});
        await light(228);
        await f.singleTask("请求模型",10000);
    }""", edge)
    page.wait_for_timeout(540)
    assert page.evaluate("""async ()=>{
        if (tone()!=="light" || getComputedStyle(rim).animationName!=="island-breathe") return false;
        const alpha=rootNode.style.getPropertyValue("--surface-alpha");
        const color=getComputedStyle(s.querySelector(".strip-activity")).color;
        const initial=f.sizes.length;
        await light(130);
        if (tone()!=="light" || rootNode.style.getPropertyValue("--surface-alpha")===alpha) return false;
        await light(15);
        if(tone()!=="dark" || getComputedStyle(s.querySelector(".strip-activity")).color===color) return false;
        await light(140);
        if(tone()!=="dark") return false;
        await f.singleTask("修改代码",12000);
        return s.dataset.signal==="edit" && !effect("island-fusion") && initial===f.sizes.length;
    }"""), edge
    assert page.evaluate("""async ()=>{
        await f.tasks("running","running");
        const path = s.querySelector(".strip-fusion path");
        const a = effect("island-contour");
        if (!a || a.effect.getTiming().direction!=="normal") return false;
        const count=f.sizes.length;
        a.pause();
        a.currentTime=80;
        const early=getComputedStyle(path).d;
        a.currentTime=350;
        if (early==="none" || getComputedStyle(path).d===early) return false;
        await f.tasks("running","waiting");
        if(s.dataset.signal!=="wait" || effect("island-contour")!==a || f.sizes.length!==count) return false;
        await f.tasks("running","done");
        const out=effect("island-contour");
        if(!out || out.effect.getTiming().direction!=="reverse" || a.playState!=="idle") return false;
        await f.input("drag");
        const clean=!effect("island-contour") && getComputedStyle(s).clipPath==="none" &&
            getComputedStyle(rim).display==="none";
        await f.input("drag-end");
        return clean;
    }"""), edge
    page.evaluate("""async ()=>{
        await f.preferences({islandOptions:{theme:"light",errors:"0"}});
        await light(10);
        await f.tasks("running","running");
        f.playing=true;
        await f.mediaChanged(true);
    }""")
    page.wait_for_selector('[data-activity="dual"]')
    assert page.evaluate('()=>tone()==="light" && s.dataset.signal==="dual"')
    page.emulate_media(reduced_motion="reduce")
    assert page.evaluate("""async ()=>{
        await f.tasks("running","done");
        return !effect("island-contour") && !effect("strip-reveal") &&
          getComputedStyle(rim).animationName==="none" && getComputedStyle(rim).display!=="none";
    }""")
    page.emulate_media(reduced_motion="no-preference")
    page.emulate_media(forced_colors="active")
    # matchMedia change handlers run on the next rendering update.
    page.wait_for_function("""()=>!rootNode.hasAttribute("data-glass") &&
        getComputedStyle(rim).display==="none" """)
    page.emulate_media(forced_colors="none")
    assert page.evaluate("""async ()=>{
        await light(null);
        return !rootNode.dataset.ambient && !rootNode.style.getPropertyValue("--surface-alpha") &&
            tone()==="light";
    }""")
    page.evaluate('()=>f.notify("消息","windows","微信")')
    page.wait_for_selector('.notice-surface[data-signal="wechat"]')
    assert page.evaluate('()=>getComputedStyle(rim).display!=="none" && getComputedStyle(s).getPropertyValue("--signal").trim()==="#16cf64"')
    page.evaluate("""async ()=>{
        document.querySelector(".island-dismiss").click();
        await f.preferences({islandOptions:{fusion:"0",edgeGlow:"0",adaptive:"0",theme:"light",errors:"0"}});
        await light(10);
        await f.tasks("running","running");
    }""")
    assert page.evaluate("""()=>!effect("island-contour") && !rootNode.dataset.ambient &&
        getComputedStyle(rim).display==="none" && tone()==="light" """)
    print(edge, "OK", flush=True)


with sync_playwright() as p:
    browser = p.chromium.launch()
    page = browser.new_page(viewport={"width": 960, "height": 820}, device_scale_factor=1.5)
    page.set_default_timeout(5000)
    errors = []
    page.on("pageerror",lambda error:errors.append(str(error)))
    for edge in ("top","left","right"):
        check(page,edge)
        assert not errors, errors
    browser.close()
