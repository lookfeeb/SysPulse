"""Run with the isolated Vite fixture. No native IPC or user database."""
from playwright.sync_api import sync_playwright, expect

with sync_playwright() as pw:
    browser = pw.chromium.launch()
    page = browser.new_page(viewport={"width": 1170, "height": 840})
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.clock.set_fixed_time("2027-01-18T12:00:00Z")
    page.goto("http://127.0.0.1:5186/tests/ui/index.html")
    menu = page.locator(".ant-menu-item")
    menu.nth(3).click()
    page.locator(".traffic-history").wait_for()
    page.evaluate("""async () => {
        window.f = (await import('/tests/ui/fixtures.ts')).trafficFixture;
        const {useHistoryStore} = await import('/src/stores/historyStore.ts');
        window.rowChanges = 0;
        useHistoryStore.subscribe((next, previous) => {
            if(next.rows !== previous.rows) window.rowChanges++;
        });
        window.toggleHidden = (value) => {
            Object.defineProperty(document, 'hidden', {configurable:true, value});
            document.dispatchEvent(new Event('visibilitychange'));
        };
    }""")
    page.wait_for_function("!!f.channel")
    first = page.locator(".traffic-history tbody tr[data-row-key]").first
    expect(first).to_contain_text("1.00 GB")
    page.wait_for_timeout(2450)
    assert page.evaluate("f.calls.length") == 1
    page.evaluate("""() => {
        window.old = f.channel;
        window.rowChanges = 0;
        // Exercise the Tauri channel's real ordering callback, including a late index.
        for(const index of [0, 2, 1]) {
            const row = {...f.rows[0], bytesRecv:(7+index)*1024**3};
            window.__TAURI_INTERNALS__.runCallback(old.id, {index, message:{event:'Row', row}});
        }
        f.rows[0].bytesRecv = 9 * 1024 ** 3;
    }""")
    expect(first).to_contain_text("9.00 GB")
    expect(page.locator(".traffic-history-summary")).to_contain_text("504.00 GB")
    assert page.evaluate("f.calls.length") == 1
    assert page.evaluate("rowChanges") == 1
    page.evaluate("toggleHidden(true)")
    page.wait_for_function("!f.channel")
    page.evaluate("""() => {
        f.rows[0].bytesRecv = 15 * 1024 ** 3;
        old.onmessage({event:'Row', row:{...f.rows[0]}});
    }""")
    expect(first).to_contain_text("9.00 GB")
    page.clock.set_fixed_time("2027-01-19T12:00:00Z")
    page.evaluate("toggleHidden(false)")
    expect(first).to_contain_text("15.00 GB")
    assert page.evaluate("f.calls.length") == 2
    assert page.evaluate("f.calls[1].to") == "2027-01-19"
    inputs = page.locator(".traffic-history .ant-picker input")
    before = inputs.evaluate_all("els=>els.map(el=>el.value)")
    page.get_by_text("按月", exact=True).click()
    page.get_by_text("按日", exact=True).click()
    assert inputs.evaluate_all("els=>els.map(el=>el.value)") == before == ["2026-12-20", "2027-01-19"]
    page.get_by_text("按月", exact=True).click()
    page.locator(".traffic-history button.ant-btn-primary").click()
    page.wait_for_function("f.calls.length===3 && !!f.channel && f.calls[2].granularity==='month'")
    page.evaluate("""() => f.channel.onmessage({event:'Row', row:{
        ...f.rows[0], date:f.rows[0].date.slice(0,7), bytesRecv:777*1024**3
    }})""")
    expect(first).to_contain_text("777.00 GB")
    page.get_by_text("导出 CSV", exact=True).click()
    page.wait_for_function("f.exports.length===1")
    assert page.evaluate("f.exports[0].granularity==='month' && f.calls.length===3")
    page.clock.set_fixed_time("2027-02-20T12:00:00Z")
    menu.first.click()
    page.wait_for_function("!f.channel")
    menu.nth(3).click()
    page.wait_for_function("f.calls.length===4 && !!f.channel")
    assert page.evaluate("f.calls[3].to===f.calls[2].to")
    expect(first).not_to_contain_text("777.00 GB")
    page.evaluate("f.channel.onmessage({event:'Pruned'})")
    page.wait_for_function("f.calls.length===5 && !!f.channel")
    page.wait_for_timeout(1200)
    assert page.evaluate("f.calls.length") == 5
    # A hidden page must not retain a slow in-flight subscription.
    page.evaluate("f.delayMs = 500")
    page.locator(".traffic-history button.ant-btn-primary").click()
    page.wait_for_function("f.calls.length===6")
    page.evaluate("toggleHidden(true)")
    page.wait_for_timeout(800)
    assert page.evaluate("!f.channel && f.calls.length===6")
    page.evaluate("f.delayMs=0; toggleHidden(false)")
    page.wait_for_function("f.calls.length===7 && !!f.channel")
    page.evaluate("f.fail=true")
    page.locator(".traffic-history button.ant-btn-primary").click()
    expect(page.locator(".traffic-history .ant-alert")).to_contain_text("模拟流量读取失败")
    assert page.evaluate("!f.channel && f.calls.length===8")
    expect(first).to_be_visible()
    page.evaluate("f.fail=false")
    page.locator(".traffic-history button.ant-btn-primary").click()
    page.wait_for_function("f.calls.length===9 && !!f.channel")
    expect(page.locator(".traffic-history .ant-alert")).to_have_count(0)
    assert not errors, errors
    print("Passed: 1 initial read, 0 idle or row reads, 1 read each for resume/filter/remount/prune. 3 channel notifications merged into 1 change. CSV, slow hide and retry passed.")
    browser.close()
