"""Exercise sampling settings and sensor freshness using the isolated WebView."""
import json
import os
from pathlib import Path
from playwright.sync_api import sync_playwright, expect

with sync_playwright() as p:
    browser = p.chromium.launch()
    page = browser.new_page(viewport={"width": 1000, "height": 780})
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.goto("http://127.0.0.1:5186/tests/ui/index.html")
    menu = page.locator(".ant-menu-item")
    menu.nth(1).click()
    modes = page.locator(".ant-segmented").filter(has_text="节能")
    expect(modes.locator(".ant-segmented-item-selected")).to_have_text("智能")
    for mode in ["节能", "实时", "手动"]:
        modes.get_by_text(mode, exact=True).click()
        expect(modes.locator(".ant-segmented-item-selected")).to_have_text(mode)
    period = page.get_by_role("spinbutton", name="采样间隔")
    period.focus()
    period.press("ArrowUp")
    expect(period).to_have_value("1250")
    modes.get_by_text("智能", exact=True).click()
    expect(period).to_have_count(0)
    menu.nth(2).click()
    page.get_by_text("硬件概览", exact=True).wait_for()
    page.evaluate("""async () => {
      const {hardwareFixture} = await import("/tests/ui/fixtures.ts");
      await hardwareFixture.publishSystemPeriod(503);
      await hardwareFixture.publishSnapshot({
        timestampMs:Date.now(), sampleAgeMs:0, storageAgeMs:10000, storageIntervalMs:15000,
        cpu:null, motherboard:null, memory:null, fans:[], gpus:[], disks:[],
        health:{sensorMs:8,storageMs:2,portsMs:5,bridgeMs:0.3,anomalies:1,
          sensorIntervalMs:1000,frameBytes:2048,processCpu:0.25,workingSet:10485760}
      });
    }""")
    page.locator("summary").filter(has_text="采集诊断").click()
    expect(page.get_by_text("CPU 占用和网速实测间隔 503 ms")).to_be_visible()
    expect(page.get_by_text("Sysora 进程 CPU 0.25%")).to_be_visible()
    expect(page.get_by_text("硬盘周期 15 秒")).to_be_visible()
    expect(page.get_by_text("磁盘采集延迟")).to_have_count(0)
    if path := os.getenv("HW_NATIVE_JSON"):
        sample = json.loads(Path(path).read_text(encoding="utf-8"))
        assert sample["health"]["workingSet"] > 0 and sample["memory"]["totalBytes"] > 0
        await_snapshot = """async s => {
          const {hardwareFixture} = await import("/tests/ui/fixtures.ts");
          await hardwareFixture.publishSnapshot(s);
        }"""
        page.evaluate(await_snapshot, sample)
        expect(page.get_by_text("传感器周期 1 秒")).to_be_visible()
        expect(page.get_by_text("硬盘周期 3 秒")).to_be_visible()
        expect(page.get_by_text("硬盘周期 15 秒")).to_have_count(0)
        disks = sample.get("disks", [])
        if disks:
            page.get_by_text(f"硬盘 ({len(disks)})", exact=True).click()
            for disk in disks:
                expect(page.get_by_text(f"磁盘 {disk['index']} · ", exact=False)).to_be_visible()
            fallback = [d for d in disks if d["totalBytes"] and d["usedBytes"] is None]
            expect(page.get_by_text("总容量 ", exact=False)).to_have_count(len(fallback))
            expect(page.get_by_text("读取 ", exact=False).filter(has_text="/s")).to_have_count(
                sum(d["readBytesPerSec"] is not None for d in disks))
        if sample.get("cpu") and sample["cpu"]["packageTempC"] is None:
            expect(page.get_by_text("未读取到 CPU 温度。", exact=False)).to_be_visible()
        print(f"Real native hardware frame rendered with {len(disks)} disks")
        sample.pop("health")
        page.evaluate(await_snapshot, sample)
        missing = page.get_by_text("暂未收到采集诊断", exact=False)
        expect(missing).to_have_count(0)
        page.wait_for_timeout(3000)
        page.evaluate(await_snapshot, sample)
        expect(missing).to_be_visible(timeout=4000)
    menu.nth(1).click()
    modes.get_by_text("手动", exact=True).click()
    expect(period).to_have_value("1250")
    assert not errors, errors
    print("Sampling modes, interval persistence and sensor diagnostics passed")
    browser.close()
