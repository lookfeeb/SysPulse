"""Event-driven media updates and player-only spectrum, using the overlay fixture."""
from playwright.sync_api import sync_playwright

with sync_playwright() as p:
    browser = p.chromium.launch()
    page = browser.new_page(viewport={"width": 960, "height": 820})
    page.set_default_timeout(5000)
    page.goto("http://127.0.0.1:5186/tests/ui/overlay.html")
    page.wait_for_function("()=>!!window.overlayFixture")
    page.mouse.move(490, 790)
    page.evaluate("""async () => {
        window.f = window.overlayFixture;
        f.subscribed = true;
        await f.island(true, "top");
        await f.preferences({musicSpectrum:true, islandOptions:{spectrumSource:"player"}});
    }""")
    page.wait_for_function("()=>f.mediaActions.includes('nowPlaying')")
    page.evaluate("()=>{ f.playing=true; f.playbackRate=2; return f.mediaChanged(true) }")
    page.wait_for_selector(".activity-wave.live",timeout=1200)
    assert page.evaluate("f.spectrumSource") == "播放器 A"
    page.evaluate("async ()=>{await f.input('toggle');document.querySelector('.tool-music').click()}")
    page.wait_for_selector(".island-player .player-spectrum.live")
    page.evaluate("()=>{window.seek=document.querySelector('.player-time input')}")
    before = page.evaluate("f.mediaActions.length")
    page.wait_for_timeout(1500)
    assert page.evaluate("f.mediaActions.length") == before
    assert page.evaluate("seek.valueAsNumber") >= 75.5
    covers = page.evaluate("f.artworkReads")
    page.evaluate("()=>{f.playing=false; f.elapsed=81; return f.mediaChanged()}")
    page.wait_for_function("()=>seek.valueAsNumber===81")
    samples = page.evaluate("f.spectrumReads")
    page.wait_for_timeout(400)
    assert page.evaluate("seek.valueAsNumber") == 81
    assert page.evaluate("f.spectrumReads") == samples
    assert page.evaluate("f.artworkReads") == covers
    page.evaluate("()=>{f.mediaCover='/app-icon.png'; return f.mediaChanged(true)}")
    page.wait_for_selector(".player-cover img")
    assert page.evaluate("f.artworkReads") == covers + 1
    page.evaluate("()=>{f.playing=true; f.mediaTitle='换曲'; f.elapsed=4; return f.mediaChanged(true)}")
    page.get_by_text("换曲", exact=True).first.wait_for()
    page.wait_for_function("()=>seek.valueAsNumber < 10")
    page.evaluate("""()=>{seek.value='101';seek.dispatchEvent(new Event('input'));
        seek.dispatchEvent(new Event('change'))}""")
    page.wait_for_function("()=>f.seeks.includes(101)")
    page.locator(".player-source").select_option(label="播放器 B")
    page.wait_for_function("()=>f.spectrumSource==='播放器 B'")
    page.evaluate("()=>{f.unavailable=true}")
    page.wait_for_selector(".player-spectrum.unavailable")
    assert page.locator(".player-spectrum.live").count() == 0
    page.evaluate("()=>{f.unavailable=false;return f.preferences({islandOptions:{spectrumSource:'system'}})}")
    page.wait_for_function("()=>f.spectrumSource===null")
    page.wait_for_selector(".player-spectrum.live")
    page.evaluate("()=>f.island(false)")
    stopped = page.evaluate("[f.spectrumReads, f.mediaActions.length]")
    page.evaluate("()=>f.mediaChanged(true)")
    page.wait_for_timeout(500)
    assert stopped == page.evaluate("[f.spectrumReads, f.mediaActions.length]")
    browser.close()
    print("Music events, local clock, artwork, audio source changes and teardown OK")
