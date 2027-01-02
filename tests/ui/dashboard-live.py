"""Exercise staggered system and hardware updates in the isolated dashboard."""
from playwright.sync_api import sync_playwright

with sync_playwright() as p:
    browser = p.chromium.launch()
    page = browser.new_page(viewport={"width": 1000, "height": 680},device_scale_factor=1.25)
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.goto("http://127.0.0.1:5186/tests/ui/index.html")
    page.wait_for_selector(".dashboard-history-chart svg")
    page.wait_for_timeout(350)
    page.evaluate("""async () => {
        const {emit} = await import('/node_modules/@tauri-apps/api/event.js');
        const start = Math.ceil(Date.now()/1000)*1000 + 100110;
        window.frame = () => new Promise(resolve => requestAnimationFrame(resolve));
        window.sample = async (i, hardware) => {
            const big = i % 2;
            const speed = big ? 944.52*1024**2 : 0;
            const timestampMs = start+i*500+(hardware ? 220 : (i%3)*19);
            if (hardware) await emit('hw:update', { timestampMs, cpu: {packageTempC: big ? 100 : 9, frequencyMhz: 3800 + i*5},
                memory:{frequencyMhz:4800}, gpus:[{name:'NVIDIA GeForce GTX 750 Ti', usagePercent:big ? 99 : 7,
                  tempC:big ? 100 : 9, memUsedMb: 1234+i, memTotalMb:2048}],
                disks:[{model:'ST1000LM024 HN-M101MBB',tempC:34,readBytesPerSec:speed,writeBytesPerSec:speed,
                  totalBytes:1e12,usedBytes:5e11+i*50000000}]});
            else await emit('stats:update', {timestampMs, cpu:{model:'13th Gen Intel(R) Core(TM) i5-13400',usagePercent:big ? 100 : 7.9,physicalCores:10},
              memory:{totalBytes:32*1024**3,usedBytes:14*1024**3+i*80000000,usedPercent:big ? 100 : 9},
              network:{total:{bytesRecvPerSec:speed,bytesSentPerSec:speed,bytesRecvTotal:1e9+i*9e7,bytesSentTotal:2e8+i*2e7}}});
        };
        for(let i=0;i<60;i++) { await sample(i,false); if(i%2===0) await sample(i,true); }
        window.subPrecisionUpdate = async () => {
            const {useLiveStore} = await import('/src/stores/liveStore.ts');
            const {useHwStore} = await import('/src/stores/hwStore.ts');
            const live = structuredClone(useLiveStore.getState().current);
            const hw = structuredClone(useHwStore.getState().current);
            live.timestampMs += 500;
            live.memory.usedBytes += 1;
            live.network.total.bytesRecvTotal += 1;
            hw.timestampMs += 500;
            hw.cpu.frequencyMhz += .01;
            hw.gpus[0].memUsedMb += .001;
            await emit("stats:update",live);
            await emit("hw:update",hw);
            await frame();
        };
        await frame(); await frame();
    }""")
    for n, w in enumerate([1000, 985, 1100, 800, 620]):
        page.set_viewport_size({"width": w, "height": 750})
        page.wait_for_timeout(150)
        report = page.evaluate("""async start => {
            const metric=document.querySelector('.dashboard-metric-grid');
            const charts=[...document.querySelectorAll('.dashboard-history-panel')];
            const elements=[...document.querySelectorAll('.dashboard-card, .dashboard-percent, .dashboard-metric-title, .dashboard-card-lines, .dashboard-speed-value, .dashboard-history-panel, .dashboard-history-legend-item, .dashboard-history-chart svg')];
            const positions=new Set(), heights=new Set(), offsets=new Set();
            const digits=[...metric.querySelectorAll('.dashboard-percent')];
            const textNodes=digits.map(n=>n.firstChild);
            const temp=()=>charts[1].querySelector('path')?.getAttribute('d');
            const path=()=>charts[0].querySelector('path')?.getAttribute('d');
            let replaced=0, hwRedraws=0, overflows=0, tempRedraws=0;
            const observer = new MutationObserver(records=>{for (const r of records) replaced += [...r.removedNodes].filter(n=>n.nodeType===1).length;});
            observer.observe(metric,{childList:true,subtree:true});
            for(let i=start;i<start+8;i++){
                for (const hw of [false, true]) {
                    const before=path(), oldTemp=temp();
                    await sample(i,hw); await frame();
                    if(hw && path()!==before) hwRedraws++;
                    if(!hw && temp()!==oldTemp) tempRedraws++;
                    for(const digit of digits){
                        const range=document.createRange();
                        range.selectNodeContents(digit);
                        offsets.add(range.getBoundingClientRect().left - digit.previousElementSibling.getBoundingClientRect().left);
                    }
                    positions.add(JSON.stringify(elements.map(e=>{const r=e.getBoundingClientRect();return [r.x,r.y,r.width,r.height]})));
                    heights.add(charts[0].getBoundingClientRect().height);
                    if([...document.querySelectorAll('.dashboard-speed-number,.dashboard-history-legend-item')].some(el=>el.scrollWidth > el.clientWidth+1)) overflows++;
                }
            }
            observer.disconnect();
            return {positions:positions.size, heights:[...heights],replaced,hwRedraws,tempRedraws,overflows,
                offsets:[...offsets],sameText:digits.length===3 && digits.every((d,i)=>d.firstChild===textNodes[i]),
                points:path().match(/[ML]/g).length,
                legends:charts.map(c=>c.querySelector('.dashboard-history-legend').clientWidth),
                connected:elements.every(el=>el.isConnected)};
        }""", 60 + n*8)
        print(w,report,flush=True)
        assert report["connected"] and report["positions"] == 1, report
        assert report["offsets"] == [0] and report["sameText"], report
        assert report["points"] == 68 + n*8 and not report["tempRedraws"], report
        assert not report["replaced"] and not report["hwRedraws"] and not report["overflows"], report
    page.set_viewport_size({"width": 1000, "height": 750})
    page.locator(".dashboard-card").first.hover()
    tooltip = page.locator(".ant-tooltip:not(.ant-tooltip-hidden)")
    tooltip.wait_for()
    assert "100.0%" in tooltip.inner_text()
    page.evaluate("async () => { await sample(100, false); await frame(); }")
    assert "7.9%" in tooltip.inner_text()
    page.mouse.move(0, 0)
    tooltip.wait_for(state="hidden")
    page.locator(".dashboard-card").nth(3).hover()
    tooltip.wait_for()
    page.wait_for_timeout(350)
    bounds = tooltip.bounding_box()
    for i in range(101, 105):
        page.evaluate("i=>sample(i,false)", i)
        page.wait_for_timeout(160)
        assert tooltip.bounding_box() == bounds, (bounds, tooltip.bounding_box())
        assert ("944.52 MB/s" if i % 2 else "0 B/s") in tooltip.inner_text()
    print("Network tooltip stays fixed across speed changes", flush=True)
    page.mouse.move(0, 0)
    chart = page.locator(".dashboard-history-panel").first
    legend = chart.locator("button")
    before = chart.bounding_box()
    for button in legend.all():
        button.click()
    assert chart.locator(".dashboard-history-empty").is_visible()
    assert chart.bounding_box() == before
    page.evaluate("() => sample(106, false)")
    assert chart.locator("svg path").count() == 0
    legend.first.click()
    assert chart.locator("svg path").count() == 1
    chart.locator("svg").hover()
    tip = chart.locator(".dashboard-history-tooltip")
    tip.wait_for()
    left = tip.bounding_box()["x"]
    page.evaluate("async () => {await sample(107, false); await sample(107, true); await frame()}")
    assert tip.bounding_box()["x"] == left
    assert chart.bounding_box() == before
    assert "944.52 MB/s" in legend.first.inner_text()
    page.mouse.move(1, 1)
    grid = page.locator(".dashboard-metric-grid")
    # Start away from the GHz rounding boundary (4335 MHz + 0.01 crosses it).
    page.evaluate("async () => { await sample(108, true); await frame() }")
    baseline = grid.screenshot()
    displayed = grid.inner_text()
    for _ in range(4):
        page.evaluate("() => subPrecisionUpdate()")
        assert grid.inner_text() == displayed, "Test input crossed a display rounding boundary"
        assert grid.screenshot() == baseline, "Visible card change below display precision"
    print("Four sub-precision updates: identical card pixels", flush=True)
    assert not errors, errors
    browser.close()