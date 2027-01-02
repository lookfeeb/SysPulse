import { overlayFixture as fixture } from "./overlay-fixture";

/** Run from tests/ui/overlay.html. Exercise the real markup and resize requests. */
export async function checkOverlayLayout() {
  const root = document.querySelector<HTMLElement>("#root")!;
  const bodyStyle = document.body.style.cssText;
  const rootStyle = root.style.cssText;
  const frame = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
  const results: string[] = [];
  const items = ["cpu", "mem", "net-down", "net-up", "disk-read", "disk-write", "cpu-temp", "fan-rpm"];

  const cpuAndTemp = ["net-down", "net-up", "cpu", "cpu-temp", "mem", "fan-rpm"];
  async function verify(keys: string[], edge?: "left" | "right" | "top") {
    const vertical = edge === "left" || edge === "right";
    const before = fixture.sizes.length;
    const previousRegions = fixture.regionCalls.length;
    await fixture.configure(keys, edge);
    await fixture.publish(1234000, 65400000, 36, 982);
    await frame();
    await frame();
    const regions = fixture.regionCalls.at(-1)?.regions;
    if (!regions || fixture.regionCalls.length === previousRegions ||
        (edge ? regions.length !== 0 : regions.length !== 1 || regions[0].key !== "__all__")) {
      throw new Error("Wrong hover target in " + (edge ?? "taskbar"));
    }
    if (fixture.sizes.length === before) throw new Error("Missing resize on layout change");
    const { width, height } = fixture.sizes.at(-1)!;
    document.body.style.width = width + "px";
    document.body.style.height = height + "px";
    root.style.height = edge ? "" : height + "px";
    await frame();
    if (vertical ? width >= height : width <= height) throw new Error("Wrong orientation");
    const cells = [...root.querySelectorAll<HTMLElement>(edge ? ".compact-strip [data-metric]" : ".ov-grid > *")];
    if (edge && (!document.body.classList.contains("compact") || cells.length !== 3 ||
        cells.some(cell => !cell.offsetWidth))) throw new Error("Missing adaptive icons");
    const bounds = root.getBoundingClientRect();
    let bottom = bounds.top;
    for (const cell of cells) {
      const r = cell.getBoundingClientRect();
      if (r.left < bounds.left || r.right > bounds.right || r.top < bounds.top || r.bottom > bounds.bottom) {
        throw new Error("Clipped metric " + cell.innerText);
      }
      if (vertical && r.top < bottom) throw new Error("Side metrics must stack vertically");
      bottom = r.bottom;
    }
    if (!edge && keys === cpuAndTemp) {
      const colors = new Set<string>();
      for (const [key, name] of [["cpu", "cpu"], ["cpu-temp", "temperature"], ["mem", "mem"], ["fan-rpm", "fan"]]) {
        const value = root.querySelector<HTMLElement>(".ov-grid [data-key='" + key + "'] .val")!;
        const icon = value.closest(".metric-group")!.querySelector<SVGElement>(".icon-" + name);
        if (!icon) throw new Error("Missing icon for " + key);
        const color = getComputedStyle(icon).color;
        if (color === getComputedStyle(value).color) throw new Error("Uncolored icon for " + key);
        colors.add(color);
        const a = icon.getBoundingClientRect();
        const b = value.getBoundingClientRect();
        if (!vertical && Math.abs((a.top + a.bottom - b.top - b.bottom) / 2) > 1) {
          throw new Error("Icon not centered on its reading for " + key);
        }
      }
      if (colors.size !== 4) throw new Error("Metric colors must be distinct");
      if (vertical && width > 58) throw new Error("Unexpectedly wide side dock");
      if (root.querySelectorAll(".ov-grid .metric-icon").length !== 6) throw new Error("Missing or duplicate icon");
    }
    const expected = edge ? 3 : keys === items ? 6 : keys === cpuAndTemp ? 5 : 1;
    if (cells.length !== expected) throw new Error("Lost or duplicated metrics");
    results.push((edge ?? "taskbar") + " " + width + "×" + height);
  }

  try {
    for (const edge of ["top", "left", "right", "top", "right", undefined] as const) {
      await verify(items, edge);
      await verify(cpuAndTemp, edge);
    }
    await verify(["cpu"], "left");
    await verify(["net-down", "net-up"], "right");
    const cpu = root.querySelector('[data-key="cpu"] .val')!;
    const fan = root.querySelector('[data-key="fan-rpm"] .val')!;
    const old = [cpu.textContent, fan.textContent];
    await fixture.publish(1, 2, 79, 1234);
    if (cpu.textContent !== old[0] || fan.textContent !== old[1] ||
        root.querySelector<HTMLElement>(".ov-item")!.offsetWidth) throw new Error("Hidden taskbar was painted");
    await fixture.configure(["cpu","fan-rpm"]);
    if (cpu.textContent !== "79%" || !fan.textContent?.includes("1234")) {
      throw new Error("Stale readings after returning to the taskbar");
    }
    return results;
  } finally {
    document.body.style.cssText = bodyStyle;
    root.style.cssText = rootStyle;
    await fixture.configure(fixture.items);
  }
}

/** Synthetic counters and clipboard only. Do not access the OS clipboard. */
/** Run on overlay.html?secondary without dispatching any native click actions. */
export async function checkSecondary() {
  const strip = document.querySelector<HTMLElement>(".ov-strip")!;
  const wait = (ms: number) => new Promise(resolve => setTimeout(resolve,ms));
  await fixture.island(true,"right");
  await fixture.preferences({monitorMode:"all",clipboardHistory:true});
  await wait(850);
  if (fixture.clipActions.length || fixture.regionCalls.length) throw new Error("duplicate background IPC");
  strip.click();
  await wait(100);
  if (!document.querySelector(".app-card")) throw new Error("secondary strip did not open");
  window.dispatchEvent(new Event("blur"));
  if (document.querySelector(".app-card")) throw new Error("secondary panel did not close");

  strip.dispatchEvent(new MouseEvent("dblclick", {bubbles:true}));
  await wait(100);
  if (fixture.showCalls) throw new Error("secondary double-click opened settings");
  strip.click();
  document.querySelector<HTMLButtonElement>(".island-heading .island-manage")!.click();
  if (fixture.showCalls !== 1) throw new Error("secondary settings button");
  await fixture.notify("同步测试");
  if (!document.querySelector(".notice-surface")) throw new Error("secondary notice");
  await fixture.island(false);
  return "secondary";
}

export async function checkScenes() {
  const root = document.querySelector<HTMLElement>("#root")!;
  const strip = root.querySelector<HTMLElement>(".ov-strip")!;
  const panel = root.querySelector<HTMLElement>(".island-panel")!;
  const wait = (ms = 70) => new Promise(resolve => setTimeout(resolve, ms));
  const pointer = (target: HTMLElement, type: string) =>
    target.dispatchEvent(new PointerEvent("pointer" + type, { bubbles:type === "down" }));
  const click = async (target: string) => { panel.querySelector<HTMLElement>(target)!.click(); await wait(); };
  const results = [];
  try {
    for (const edge of ["top", "left", "right"]) {
      const check = (ok: unknown, what: string) => { if (!ok) throw new Error(edge + " " + what); };
      await fixture.island(true, edge);
      await fixture.preferences({autoRetract:true});
      await wait(4200);
      const last = fixture.sizes.at(-1)!;
      check(root.classList.contains("retracted") && (edge === "top" ?
        last.width === 72 && last.height === 6 : last.width === 6 && last.height === 72), "hit region");
      pointer(root,"enter");
      pointer(strip,"enter");
      check(!root.classList.contains("retracted"), "wake");
      await wait(520);
      check(panel.querySelector(".app-grid") && panel.querySelector(".trend-card"), "adaptive hover");
      pointer(strip,"leave");
      pointer(panel,"enter");
      await wait(420);
      check(panel.querySelector(".app-grid"), "panel crossing");
      pointer(panel,"leave");
      await wait(420);
      check(!panel.childElementCount, "hover close");
      pointer(strip,"enter");
      await wait(520);
      pointer(strip,"down");
      strip.dispatchEvent(new PointerEvent("pointerup", { bubbles:true }));
      strip.click();
      pointer(strip,"leave");
      await wait(420);
      check(panel.querySelector(".app-card"), "pin panel");
      await fixture.notify("新消息","windows","Dark");
      check(panel.querySelector(".app-card"), "reading interrupted");
      await click(".recent-open");
      await click(".notice-details");
      fixture.failPreference = true;
      await click(".notice-duration");
      check(panel.querySelector(".action-error"), "failed save");
      fixture.failPreference = false;
      await click(".notice-duration");
      check(panel.querySelector(".detailed .notice-duration")?.textContent === "停留 3 秒", "duration lost");
      const list = panel.querySelector<HTMLElement>(".recent-list")!;
      check(list.scrollWidth === list.clientWidth, "actions overflow");
      await click(".island-dismiss");
      await fixture.notify("独立时间","windows","Dark");
      check(panel.querySelector<HTMLElement>(".notice-surface")?.style.getPropertyValue("--notice-duration") === "3000ms", "source");
      await click(".island-dismiss");
      await fixture.notify("全局时间","coding","Dark");
      check(panel.querySelector<HTMLElement>(".notice-surface")?.style.getPropertyValue("--notice-duration") === "4800ms", "feed isolation");
      await fixture.island(false);
      check(!root.classList.contains("retracted") && !panel.childElementCount,"taskbar reset");
      results.push(edge + " scenes");
    }
  } finally {
    fixture.failPreference = false;
    await fixture.island(false);
  }
  return results;
}

export async function checkEfficiency() {
  const wait = (ms = 50) => new Promise(resolve => setTimeout(resolve,ms));
  const find = (selector:string) => {
    const node = document.querySelector<HTMLElement>(selector);
    if (!node) throw new Error("Missing " + selector);
    return node;
  };
  const click = (selector:string) => find(selector).click();
  const result = [];
  const now = Date.now;
  try {
    for (const edge of ["top","left","right"]) {
      await fixture.island(true,edge,5000,[],fixture.items);
      await fixture.preferences({hardwareAlerts:true,windowsNotifications:false});
      for (let i=0;i<3;i++) await fixture.reading(95,40,6000);
      if (document.querySelector(".alert-value")) throw new Error("Expired temperature counted");
      await fixture.reading(93,92);
      await fixture.reading(93,92);
      if (document.querySelector(".alert-value")) throw new Error("Premature alert");
      await fixture.reading(93,92);
      if (document.querySelectorAll(".alert-value").length !== 2 || !document.querySelector(".notice-surface")) {
        throw new Error("Missing hardware alert");
      }
      await fixture.reading(74,56);
      if (document.querySelector(".alert-value")) throw new Error("Alert recovery failed");
      await fixture.island(false);
      await fixture.island(true,edge);
      fixture.clips = Array.from({length:15},(_,i) => i + 1);
      fixture.clipActions.length = 0;
      await fixture.input("toggle");
      click(".tool-efficiency");
      click("[data-tab=clipboard]");
      if (fixture.clipActions.length || !find(".efficiency-content").textContent?.includes("设置")) throw new Error("Opt-in violated");
      await fixture.preferences({clipboardHistory:true,bandwidthMonitor:true});
      await wait();
      const clips = find(".clip-list");
      const width = clips.clientWidth;
      clips.scrollTop = 48;
      await wait(100);
      if (!clips.scrollTop || !clips.classList.contains("scrolling") || clips.clientWidth !== width) {
        throw new Error("Clipboard scrollbar did not track scrolling");
      }
      // A delayed list failure must not overwrite the response to a newer user action.
      let failRead!: () => void;
      fixture.clipRead = new Promise<never>((_,reject) => {failRead=()=>reject(Error("late list"));});
      const readsBefore = fixture.clipActions.length;
      await wait(820);
      if (fixture.clipActions.length === readsBefore || fixture.clipActions.at(-1) !== "list") throw Error("Missing delayed list");
      fixture.clipRead = null;
      fixture.clips = [1,2];
      click(".clip-copy");
      await wait();
      failRead();
      await wait();
      if (find(".clipboard-pane .tool-note").textContent !== "已复制") throw Error("Stale list overrode copy");
      await wait();
      if (clips.scrollHeight > clips.clientHeight || clips.offsetWidth !== clips.clientWidth) {
        throw new Error("Short clipboard list retained scrollbar");
      }
      const channel = new BroadcastChannel("island.clipboard.change");
      let changes = 0;
      channel.onmessage = () => { changes++; };
      const store = Storage.prototype.setItem;
      try {
        Storage.prototype.setItem = () => { throw Error("storage unavailable"); };
        click(".clipboard-pane .clip-bar button");
        await wait();
        if (find(".clip-bar button").textContent !== "恢复记录" || changes !== 1) throw new Error("Pause lost on storage failure");
      } finally {
        Storage.prototype.setItem = store;
      }
      if (!fixture.clipPaused || !fixture.clipActions.includes("copy")) throw new Error("Clipboard actions failed");
      const count = fixture.clipActions.length;
      await wait(810);
      if (fixture.clipActions.length !== count) throw new Error("Polling while paused");
      if (clips.classList.contains("scrolling")) throw new Error("Clipboard thumb did not auto-hide");
      click(".clip-list .island-control");
      await wait();
      if (document.querySelectorAll(".clip-copy").length !== 1) throw new Error("Delete failed");
      click(".clipboard-pane .clip-bar button:last-child");
      await wait();
      if (document.querySelector(".clip-copy") || Number(changes) !== 3) throw new Error("Clear failed");
      fixture.clipPaused = false;
      channel.postMessage("changed");
      await wait(850);
      channel.close();
      if (find(".clip-bar button").textContent !== "暂停记录") throw Error("External resume did not refresh");
      click(".clipboard-pane .clip-bar button");
      await wait();
      // Switch away in the same tick, before the resume reply has arrived.
      click(".clipboard-pane .clip-bar button");
      fixture.trafficDenied = true;
      click("[data-tab=bandwidth]");
      await wait();
      if (!find(".efficiency-content").textContent?.includes("权限")) throw new Error("Missing permission error");
      fixture.trafficDenied = false;
      click(".efficiency-content .tool-link");
      await wait();
      if (!find(".bandwidth-row").textContent?.includes("下载.exe")) throw new Error("Download order");
      click(".traffic-switch button:last-child");
      if (!find(".bandwidth-row").textContent?.includes("上传.exe")) throw new Error("Upload order");
      if (find(".tools-card").scrollWidth > find(".tools-card").clientWidth) throw new Error("Overflow " + edge);
      const reads = fixture.trafficReads;
      await fixture.preferences({wheelVolume:true});
      click("[data-tab=bandwidth]");
      if (fixture.trafficReads !== reads || !find(".bandwidth-row").textContent?.includes("上传.exe")) {
        throw new Error("Unrelated settings reset the bandwidth tab");
      }
      await wait(1100);
      if (fixture.clipActions.at(-1) !== "poll") throw Error("Closing clipboard during resume stalled recording");
      if (fixture.trafficReads !== reads + 1 || !find(".bandwidth-row").textContent?.includes("上传.exe")) {
        throw new Error("Expected one-second refresh with upload selected");
      }
      click("[data-tab=timer]");
      const hiddenReads = fixture.trafficReads;
      await wait(1100);
      if (fixture.trafficReads !== hiddenReads) throw new Error("Traffic polling while hidden");
      click("[data-tab=bandwidth]");
      await wait();
      if (!find(".bandwidth-row").textContent?.includes("下载.exe")) throw new Error("Snapshot not shown on reopen");
      await fixture.preferences({bandwidthMonitor:false});
      await wait();
      if (document.querySelector(".bandwidth-row")) throw new Error("Traffic visible after disable");
      fixture.trafficWarming = true;
      await fixture.preferences({bandwidthMonitor:true});
      await wait();
      if (!find(".efficiency-content").textContent?.includes("首秒")) throw new Error("Missing cold start");
      fixture.trafficWarming = false;
      await wait(260);
      find(".bandwidth-row");
      click("[data-tab=timer]");
      const preset = find(".timer-preset") as HTMLSelectElement;
      preset.value = "1";
      preset.dispatchEvent(new Event("change"));
      click(".timer-start");
      click(".timer-start");
      if (find(".timer-start").textContent !== "继续") throw new Error("Pause failed");
      click(".timer-start");
      click(".timer-cancel");
      if (find(".timer-readout").textContent !== "01:00") throw new Error("Reset failed");
      click(".timer-start");
      await fixture.input("dismiss");
      Date.now = () => now()+61000;
      await wait(640);
      if (!find(".notice-surface").textContent?.includes("倒计时结束")) throw new Error("Background deadline");
      Date.now = now;
      await fixture.island(false);
      const after = fixture.clipActions.length;
      await wait(820);
      if (fixture.clipActions.length !== after) throw new Error("Polling after close");
      result.push(edge);
    }
  } finally {
    fixture.trafficDenied = false;
    fixture.trafficWarming = false;
    Date.now = now;
    await fixture.island(false);
  }
  return result;
}

export async function checkCodingTasks() {
  const wait = (ms:number) => new Promise(resolve => setTimeout(resolve,ms));
  const click = (selector:string) => document.querySelector<HTMLButtonElement>(selector)!.click();
  const result = [];
  try {
    for (const edge of ["top","left","right"]) {
      await fixture.island(true,edge);
      await fixture.preferences({islandOptions:{errors:"0"}});
      await fixture.input("toggle");
      click(".tool-coding");
      if (document.querySelector(".coding-task")) throw new Error("Stale coding tasks");
      await fixture.tasks();
      await wait(1100);
      if (document.querySelectorAll(".coding-task").length !== 2 ||
          document.querySelector(".coding-tabs button")?.textContent !== "当前 2") {
        throw new Error("History counted as active " + edge);
      }
      click(".coding-tabs button:last-child");
      const cards = document.querySelectorAll<HTMLElement>(".coding-task");
      if (cards.length !== 4 || !cards[0].textContent?.includes("已用 24%") ||
        !cards[1].textContent?.includes("等待确认") || cards[0].scrollWidth > cards[0].clientWidth) {
        throw new Error("Coding state or layout " + edge);
      }
      const list = cards[0].parentElement!;
      const width = cards[0].offsetWidth;
      const thumb = () => getComputedStyle(list).getPropertyValue("--tool-thumb");
      const idle = thumb();
      list.scrollTop = 48;
      await wait(100);
      if (!list.scrollTop || thumb() === idle || cards[0].offsetWidth !== width) {
        throw new Error("Coding scrollbar did not appear without shifting cards " + edge);
      }
      await wait(900);
      if (thumb() !== idle || cards[0].offsetWidth !== width || !list.scrollTop) {
        throw new Error("Coding scrollbar failed to hide in place " + edge);
      }
      const brands = ["codex", "claude", "antigravity", "geminicli"];
      for (const [index, card] of cards.entries()) {
        const img = card.querySelector<HTMLImageElement>(".coding-icon img");
        if (!img || img.getAttribute("src") !== "/brands/" + brands[index] + ".svg" || img.draggable) {
          throw new Error("Wrong task icon " + brands[index]);
        }
        await img.decode();
        if (img.width < 16 || card.scrollWidth > card.clientWidth) throw new Error("Task layout " + edge);
      }
      const icon = cards[0].querySelector(".coding-icon")!;
      icon.querySelector("img")!.dispatchEvent(new Event("error"));
      if (icon.children.length || getComputedStyle(icon, "::before").content === "none") {
        throw new Error("Missing task icon fallback");
      }
      click(".coding-task button");
      await wait(70);
      if (fixture.codingLinks.at(-1) !== "task-110001" || document.querySelector(".tools-card")) {
        throw new Error("Session link failed");
      }
      await fixture.input("toggle");
      const toast = () => fixture.notify("会话标题", "windows", "ChatGPT", "测试回复正文");
      if (edge === "left") await toast();
      await fixture.codingNotice();
      if (edge !== "left") await toast();
      await toast();
      click(".open-history");
      const notices = document.querySelectorAll(".recent-list .notice-row");
      if (notices.length !== 1 || !notices[0].querySelector(".notice-done") ||
          !notices[0].querySelector('.notice-mark img[src="/brands/codex.svg"]') ||
          !notices[0].textContent?.includes("测试回复正文")) throw new Error("Completion merge failed " + edge);
      click(".notice-details");
      click(".notice-launch");
      if (!document.querySelector(".coding-task:first-child.from-notice")?.textContent?.includes("AppKit")) {
        throw new Error("Missing linked task");
      }
      const linked = document.querySelector(".coding-task.from-notice")!;
      const arrival = () => document.querySelector(".coding-task.from-notice")?.getAnimations()
        .find(animation => animation.id === "coding-arrival");
      const cue = arrival();
      const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
      if (getComputedStyle(linked).boxShadow !== "none" ||
          (reduced ? !!cue : cue?.effect?.getTiming().duration !== 1500)) {
        throw new Error("Unexpected notification highlight " + edge);
      }
      for (const git of ["0","1"]) {
        await fixture.preferences({islandOptions:{git}});
        if (!linked.isConnected || !document.querySelector('[aria-label="返回通知中心"]') ||
            !!document.querySelector(".git-view") !== (git === "1")) {
          throw new Error("Git preference lost notification session or back navigation");
        }
      }
      await fixture.tasks();
      await wait(1100);
      if (arrival() && arrival() !== cue) throw new Error("Data refresh replayed the highlight");
      await wait(520);
      const peer = document.querySelector(".coding-task:not(.from-notice)")!;
      if (arrival() || getComputedStyle(linked).backgroundColor !== getComputedStyle(peer).backgroundColor) {
        throw new Error("Notification highlight did not fade " + edge);
      }
      click(".coding-tabs button:first-child");
      click(".coding-tabs button:last-child");
      if (arrival()) throw new Error("Changing tabs replayed the highlight");
      click(".coding-task.from-notice button");
      await wait(70);
      if (fixture.codingLinks.at(-1) !== "task-110003") throw new Error("Incorrect notification target");
      await fixture.input("toggle");
      click(".tool-coding");
      if (!document.querySelector(".tools-card")) throw new Error("Coding panel unavailable by default");
      await fixture.island(false);
      result.push(edge);
    }
  } finally {
    await fixture.island(false);
  }
  return result;
}

/** The playing strip should open transport controls even with unread messages. */
export async function checkMusicHover() {
  const wait = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));
  const strip = document.querySelector<HTMLElement>(".ov-strip")!;
  const panel = document.querySelector<HTMLElement>(".island-panel")!;
  const click = (key: string) => panel.querySelector<HTMLButtonElement>(key)!.click();
  const pointer = (node: Element, type: string) => node.dispatchEvent(new PointerEvent("pointer" + type, { bubbles: type === "over" }));
  const { playing, mediaAvailable, mediaTitle, mediaCover, canPrevious } = fixture;
  const results: string[] = [];
  try {
    for (const edge of ["top", "left", "right"]) {
      const check = (ok: unknown, why: string) => {
        if (!ok) throw new Error([edge, why].join(" "));
      };
      fixture.playing = fixture.mediaAvailable = fixture.canPrevious = true;
      fixture.mediaTitle = mediaTitle.repeat(20);
      fixture.mediaCover = "/brands/codex.svg";
      await fixture.island(true, edge);

      await fixture.notify("保持未读", "windows", "ChatGPT");
      click(".island-dismiss");
      await wait(90);
      check(strip.dataset.activity === "music", "missing activity");
      pointer(strip, "enter");
      await wait(250);
      const player = panel.querySelector<HTMLElement>(".hover-player")!;
      check(player?.querySelector(".player-cover img") && player.querySelector(".player-text strong")?.textContent === fixture.mediaTitle &&
        player.querySelector(".player-text span")?.textContent === "演示艺人" && player.querySelector("[data-icon=pause]") &&
        player.scrollWidth === player.clientWidth && panel.querySelector(".trend-card") &&
        panel.querySelectorAll(".app-grid .app-pin").length === 2 && panel.querySelectorAll(".hover-unread .inbox-entry").length === 1,
        "combined music preview");
      pointer(strip, "leave");
      await wait(100);
      pointer(panel, "enter");
      await wait(300);
      await fixture.notify("播放中收到消息", "windows", "日历");
      check(player.isConnected && panel.querySelectorAll(".hover-unread .inbox-entry").length === 2 && strip.dataset.unread === "2", "notification interruption");
      click(".player-toggle");
      await wait(320);
      check(!fixture.playing && !strip.dataset.activity && player.querySelector("[data-icon=play]"), "pause");
      click(".player-toggle");
      await wait(320);
      fixture.mediaTitle = "切换后的曲目";
      click("[data-icon=next]");
      await wait(320);
      check(fixture.playing && player.querySelector(".player-text strong")?.textContent === fixture.mediaTitle &&
        strip.querySelector(".soundtrack strong")?.textContent === fixture.mediaTitle, "track change");
      pointer(strip.querySelector(".unread-inbox")!, "enter");
      await wait(230);
      check(panel.querySelectorAll(".inbox-entry").length === 2 && !player.isConnected, "inbox");
      pointer(strip.querySelector("[data-metric]")!, "over");
      await wait(230);
      check(panel.querySelector(".hover-player strong")?.textContent === fixture.mediaTitle, "return to music");
      if (edge === "right") {
        await fixture.preferences({ trayPins: Array.from({length: 12}, (_, i) => i + ".exe") });
        await wait(60);
        for (let i = 0; i < 100; i++) await fixture.notify("消息 " + i);
        const grid = panel.querySelector<HTMLElement>(".app-grid")!;
        const list = panel.querySelector<HTMLElement>(".hover-unread-list")!;
        check(grid.childElementCount === 12 && grid.scrollHeight > grid.clientHeight &&
          list.childElementCount === 100 && list.scrollHeight > list.clientHeight &&
          panel.scrollWidth === panel.clientWidth && panel.offsetHeight < 480, "bounded lists");
        grid.scrollTop = grid.scrollHeight;
        check(grid.scrollTop && !list.scrollTop, "independent app scrolling");
        list.scrollTop = 300;
        const offset = list.children[5].getBoundingClientRect().top;
        await fixture.notify("最新消息", "windows", "日历");
        check(Math.abs(list.children[6].getBoundingClientRect().top - offset) <= 1 &&
          list.childElementCount === 100 && grid.scrollTop > 0, "reading position");
        await fixture.preferences({ trayPins: [], privatePreviews: true });
        check(!panel.querySelector(".app-grid") && panel.querySelector(".hover-player .player-toggle") &&
          !panel.textContent?.includes("最新消息"), "empty pins and privacy");
        click(".player-track");
        await wait(80);
        check(panel.querySelector(".tools-card .player-time"), "full player");
        await fixture.input("dismiss");
      } else if (edge === "left") {
        fixture.mediaAvailable = false;
        await wait(1250);
        check(!player.offsetHeight && panel.querySelector(".trend-card") && panel.querySelector(".app-pin"), "session ended");
        click(".hover-unread .inbox-read");
        check(!panel.querySelector(".hover-unread") && strip.dataset.unread === "0", "read in overview");
        click(".app-pin");
        await wait(60);
        check(!panel.childElementCount && fixture.opened.at(-1) === "sysora.exe", "launch from overview");
      } else {
        pointer(panel, "leave");
        await wait(450);
        check(!panel.childElementCount && strip.dataset.activity === "music", "leave");
        const reads = fixture.mediaActions.length;
        await wait(1150);
        check(fixture.mediaActions.length === reads, "hover timer leaked");
      }
      await fixture.island(false);
      results.push(edge);
    }
    await fixture.island(true, "right");
    await wait(90);
    pointer(strip, "enter");
    await wait(520);
    if (!panel.querySelector(".trend-card")) throw new Error("Default adaptive hover missing");
    await fixture.input("drag");
    if (panel.childElementCount) throw new Error("Drag failed to dismiss player");
    await fixture.input("drag-end");
    fixture.playing = false;
    await wait(1600);
    pointer(strip, "enter");
    await wait(520);
    if (!panel.querySelector(".trend-card")) throw new Error("No monitoring after playback");
    return results;
  } finally {
    Object.assign(fixture, { playing, mediaAvailable, mediaTitle, mediaCover, canPrevious });
    await fixture.island(false);
  }
}

/** Exercise the app-card player with simulated Windows media sessions. */
export async function checkMiniPlayer() {
  const wait = (ms:number) => new Promise(resolve => setTimeout(resolve,ms));
  const click = (selector:string) => document.querySelector<HTMLButtonElement>(selector)!.click();
  const visible = () => document.querySelector<HTMLElement>(".mini-player:not([hidden])");
  const results = [];
  const title = fixture.mediaTitle;
  const cover = fixture.mediaCover;
  try {
    for (const edge of ["top","left","right"]) {
      fixture.playing = false;
      fixture.mediaAvailable = true;
      fixture.canPrevious = false;
      fixture.mediaTitle = title.repeat(10);
      fixture.mediaCover = "/brands/codex.svg";
      await fixture.island(true, edge);

      await fixture.input("toggle");
      await wait(80);
      const initial = document.querySelector<HTMLElement>(".app-card")!.offsetHeight;
      if (visible() || document.querySelector<HTMLElement>(".apps-music")!.offsetHeight) {
        throw new Error("Unplayed session occupied app space");
      }
      fixture.playing = true;
      await wait(1650);
      const mini = visible();
      if (!mini || mini.scrollWidth > mini.clientWidth || !mini.querySelector(".player-track") ||
          !mini.querySelector("button[data-icon=previous]:disabled") ||
          !mini.querySelector("button[data-icon=pause]") || mini.querySelector(".player-source")) {
        throw new Error("Mini player layout or capabilities " + edge);
      }
      if (!mini.querySelector(".player-cover img")) throw new Error("Missing track cover");
      fixture.failTransport = true;
      click(".mini-player .player-toggle");
      await wait(80);
      fixture.failTransport = false;
      if (mini.querySelector(".player-toggle:disabled") || !mini.querySelector("[data-icon=previous]:disabled")) {
        throw new Error("Transport controls not restored after failed action");
      }
      await fixture.notify("播放中收到通知");
      if (mini !== visible()) throw new Error("Notification restarted player");
      click(".mini-player .player-toggle"); // A second click during the request should be ignored.
      click(".mini-player .player-toggle");
      await wait(350);
      if (!visible()?.querySelector("button[data-icon=play]")) throw new Error("Cannot resume paused session");
      fixture.canPrevious = true;
      click(".mini-player .player-toggle");
      await wait(350);
      if (!fixture.playing) throw new Error("Resume failed");
      fixture.mediaCover = "";
      fixture.mediaTitle = "下一首";
      for (const icon of ["next","previous"]) {
        click(".mini-player [data-icon=" + icon + "]");
        if (fixture.mediaActions.at(-1) !== icon) throw new Error("Transport action " + icon);
        await wait(340);
      }
      if (mini.querySelector(".player-cover img") || mini.querySelector("strong")?.textContent !== "下一首") {
        throw new Error("Stale track metadata");
      }
      click(".mini-player .player-track");
      await wait(70);
      if (visible() || !document.querySelector(".tools-card .player-time")) throw new Error("Full player link");
      click(".tools-card header button");
      await wait(70);
      if (!visible()) throw new Error("No controls after returning");
      fixture.mediaAvailable = false;
      await wait(1230);
      if (visible() || document.querySelector<HTMLElement>(".app-card")!.offsetHeight !== initial) {
        throw new Error("Player did not collapse on session end");
      }
      click(".open-history");
      const calls = fixture.mediaActions.length;
      await wait(1600);
      if (fixture.mediaActions.length !== calls) throw new Error("Media polling in history");
      await fixture.island(false);
      results.push(edge);
    }
  } finally {
    fixture.playing = fixture.canPrevious = false;
    fixture.mediaAvailable = true;
    fixture.mediaTitle = title;
    fixture.mediaCover = cover;
    await fixture.island(false);
  }
  return results;
}

/** Simulated sessions, never launches local programs. */
export async function checkIslandTools() {
  const wait = (ms: number) => new Promise(resolve => setTimeout(resolve,ms));
  const find = (selector: string) => {
    const node = document.querySelector<HTMLElement>(selector);
    if (!node) throw new Error("Missing " + selector);
    return node;
  };
  const click = (selector: string) => find(selector).click();
  const results = [];
  try {
    for (const edge of ["top","left","right"]) {
      fixture.mediaActions.length = 0;
      fixture.playing = true;
      await fixture.island(true,edge);
      await fixture.input("toggle");
      click(".tool-music");
      await wait(80);
      if (!find(".transport button").matches(":disabled") || find(".player-time span").textContent !== "1:13") {
        throw new Error("Invalid media capabilities or time");
      }
      click(".player-toggle");
      await wait(320);
      if (find(".player-toggle").getAttribute("aria-label") !== "播放" ||
          document.querySelectorAll(".transport button svg").length !== 3 || find(".transport").textContent) {
        throw new Error("Play icon or state did not update");
      }
      const source = find(".player-source") as HTMLSelectElement;
      source.selectedIndex = 1;
      source.dispatchEvent(new Event("change"));
      await wait(80);
      if (find(".player-text strong").innerText !== "第二个音源") throw new Error("Wrong source");
      await fixture.notify("读入通知");
      find(".player-toggle");
      const transfer = new DataTransfer();
      transfer.items.add(new File(["sample"], "sample.txt"));
      transfer.dropEffect = "copy";
      for (const type of ["dragover", "drop"]) {
        const event = new DragEvent(type, { bubbles:true, cancelable:true, dataTransfer:transfer });
        if (find(".ov-strip").dispatchEvent(event) || event.dataTransfer?.dropEffect !== "none") {
          throw new Error("External drop was not rejected on " + edge);
        }
      }
      find(".player-toggle");
      click(".tools-card header button");
      const tools = [...find(".island-tools").querySelectorAll("button")].map(b => b.title);
      if (tools.join() !== "音乐,编程任务,监控与效率") throw new Error("Unexpected tools " + tools);
      await fixture.island(false);
      const calls = fixture.mediaActions.length;
      await wait(1150);
      if (calls !== fixture.mediaActions.length) throw new Error("Media polling continued after closing");
      results.push(edge);
    }
  } finally {
    await fixture.island(false);
  }
  return results;
}

/** Uses the fixture's mock volume command. Never writes to a real device. */
export async function checkIslandControls() {
  const strip = document.querySelector<HTMLElement>("#root .ov-strip")!;
  const wait = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));
  const enter = () => strip.dispatchEvent(new PointerEvent("pointerenter"));
  const scroll = (node: Element) => node.dispatchEvent(new WheelEvent("wheel", {
    bubbles: true, cancelable: true, deltaY: -100 / window.devicePixelRatio,
  }));
  const card = () => document.querySelector(".trend-card");
  const results = [];
  try {
    for (const edge of ["top", "left", "right"]) {
      await fixture.island(true, edge, 5000, ["dark.exe"], fixture.items);
      fixture.volumeSteps.length = 0;
      if (!scroll(strip)) throw new Error("Disabled volume captured wheel");
      await fixture.preferences({wheelVolume:true, islandIconSize:20, islandFontSize:18});
      await fixture.publish(2000, 3000, 47);
      enter();
      await wait(550);
      const trends = card();
      if (!trends || trends.querySelectorAll("[data-metric] path").length !== 4 || !trends.textContent?.includes("47%")) {
        throw new Error("Missing trend data on " + edge);
      }
      if (!scroll(trends) || scroll(strip)) throw new Error("Unexpected wheel target");
      strip.dispatchEvent(new MouseEvent("mousedown", {button:1, bubbles:true}));
      await wait(50);
      if (fixture.volumeSteps.join() !== "1,0") throw new Error("Unexpected wheel or mute command");
      strip.dispatchEvent(new PointerEvent("pointerleave"));
      trends.parentElement!.dispatchEvent(new PointerEvent("pointerenter"));
      await wait(425);
      if (!card()) throw new Error("Crossing the gap closed trends");
      trends.parentElement!.dispatchEvent(new PointerEvent("pointerleave"));
      await wait(425);
      if (card()) throw new Error("Trends did not close");
      enter();
      await wait(550);
      if (!card()) throw new Error("Trends did not reopen");
      await fixture.notify("抢占曲线 " + edge);
      await wait(100);
      if (!card() || !document.querySelector(".hover-unread .inbox-entry")) throw new Error("Missing inline hover notification");
      await fixture.island(false);
      if (!scroll(strip) || card()) throw new Error("Controls still active in taskbar");
      results.push(edge);
    }
  } finally {
    await fixture.island(false);
  }
  return results;
}

export async function checkIslandPanel() {
  const wait = (ms = 40) => new Promise(resolve => setTimeout(resolve, ms));
  const root = document.querySelector<HTMLElement>("#root")!;
  const panel = root.querySelector<HTMLElement>(".island-panel")!;
  const expanded = () => document.body.classList.contains("expanded");
  const latest = () => fixture.sizes.at(-1)!;
  const verify = (ok: boolean, reason: string) => { if (!ok) throw new Error(reason); };
  const click = (selector: string) => panel.querySelector<HTMLButtonElement>(selector)!.click();
  const result: string[] = [];
  function checkCard(selector: string) {
    const style = getComputedStyle(panel.querySelector(selector)!);
    verify(style.backgroundColor.startsWith("rgb(") && style.backgroundImage.includes("gradient") &&
      style.borderRadius !== "0px", selector + " missing opaque rounded surface");
    const shadows = style.boxShadow.replace(/rgba?\([^)]+\)/g, "").split(",");
    verify(style.boxShadow === "none" || shadows.every(shadow => shadow.includes("inset")),
      selector + " shadow leaks into transparent gaps");
  }
  await fixture.island(false);
  await fixture.input("toggle");
  await fixture.notify("任务栏忽略");
  verify(!expanded(), "Taskbar accepted island input");
  const bodyStyle = document.body.style.cssText;
  const rootStyle = root.style.cssText;
  async function fit(edge: string) {
    await wait(70);
    const {width, height} = latest();
    document.body.style.width = width + "px";
    document.body.style.height = height + "px";
    await wait(380);
    const grid = root.querySelector<HTMLElement>(".compact-strip")!;
    const g = grid.getBoundingClientRect();
    const p = panel.getBoundingClientRect();
    verify(expanded() && !!g.width && !!p.width && grid.querySelectorAll("[data-metric]").length === 3 &&
      Math.min(g.left, p.left, g.top, p.top) >= -0.5 && Math.max(g.right, p.right) <= width + .5 &&
      Math.max(g.bottom, p.bottom) <= height + .5, edge + " panel clipped");
    verify(edge === "top" ? g.bottom <= p.top :
      (edge === "left" ? g.right <= p.left : g.left >= p.right), edge + " covered readings");
    return width + "×" + height;
  }
  for (const edge of ["top","left","right"]) {
    await fixture.island(false);
    await fixture.island(true, edge);
    await fixture.publish(100,200);
    await wait();
    const collapsed = latest();
    await fixture.input("toggle");
    await wait();
    result.push(edge + " apps " + await fit(edge));
    verify(panel.querySelectorAll(".app-pin").length === 2 && !panel.querySelector('[data-pin="offline.exe"], .pin-letter'), "Offline placeholder visible");
    const controls = panel.querySelectorAll(".island-heading button[aria-label] svg[aria-hidden=true]");
    const pins = panel.querySelectorAll<HTMLButtonElement>(".app-pin");
    const viewport = panel.querySelector<HTMLElement>(".app-grid")!.getBoundingClientRect();
    const tile = pins[0].getBoundingClientRect();
    verify(tile.top - viewport.top >= 4 && viewport.bottom - tile.bottom >= 6,
      edge + " pin shadow clipped");
    const left = tile.left;
    const right = pins[1].getBoundingClientRect().right;
    const bounds = panel.getBoundingClientRect();
    verify(controls.length === 2 && !panel.querySelector(".island-quiet") && Math.abs(left + right - bounds.left - bounds.right) < 1,
      edge + " heading or centered pins");
    const appsSize = latest();
    checkCard(".app-card");
    const bezel = root.querySelector<HTMLElement>(".ov-strip")!.getBoundingClientRect();
    const distance = edge === "top" ? bounds.top - bezel.bottom :
      edge === "left" ? bounds.left - bezel.right : bezel.left - bounds.right;
    verify(appsSize.side?.[3] === 12 && Math.abs(distance - 12) < 1 &&
      getComputedStyle(panel).backgroundColor === "rgba(0, 0, 0, 0)" &&
      getComputedStyle(panel).backgroundImage === "none", edge + " attached app panel");
    const menuStart = fixture.menus.length;
    pins[0].dispatchEvent(new MouseEvent("contextmenu", {bubbles:true, cancelable:true, button:2}));
    await wait();
    verify(expanded() && panel.contains(pins[0]) && !pins[0].disabled && fixture.menus.length === menuStart + 1 &&
      latest().height === appsSize.height && latest().width === appsSize.width,
      edge + " context menu collapsed or resized the island");
    await fixture.publish(100,200);
    await wait();
    verify(latest().width === appsSize.width && latest().height === appsSize.height &&
      !fixture.regionCalls.at(-1)?.regions.length, "Stats resized open island or hover not suppressed");
    const returned = fixture.unpinned.length;
    await fixture.returnToTray(0, 0);
    verify(fixture.unpinned.length === returned, "Returned a non-icon");
    const r = pins[1].getBoundingClientRect();
    await fixture.returnToTray(r.x + r.width / 2, r.y + r.height / 2);
    verify(fixture.unpinned.length === returned, "Missing pointer-down removed a pin");
    pins[1].dispatchEvent(new PointerEvent("pointerdown", { bubbles:true, button:0 }));
    pins[1].dispatchEvent(new PointerEvent("pointerup", { bubbles:true, button:0 }));
    await fixture.returnToTray(r.x + r.width / 2, r.y + r.height / 2);
    await wait();
    verify(fixture.unpinned.length === returned + 1 && fixture.unpinned.at(-1) === "dark.exe", "Running pin return failed");
    await fixture.input("dismiss");
    await wait();
    verify(!expanded() && latest().width === collapsed.width && latest().height === collapsed.height, edge + " did not recover");
    root.dispatchEvent(new PointerEvent("pointerup"));
    root.dispatchEvent(new PointerEvent("pointerleave"));
    await wait();
    verify(fixture.regionCalls.at(-1)?.regions.length === 0, edge + " restored a hover card");
    await fixture.notify("编程完成");
    result.push(edge + " notice " + await fit(edge));
    const row = panel.querySelector<HTMLElement>(".notice-row")!;
    verify(getComputedStyle(row).flexDirection === "row", edge + " notice direction");
    checkCard(".notice-open");
    const surface = panel.querySelector<HTMLElement>(".notice-surface")!;
    const from = edge === "top" ? "translateY(-28px)" : edge === "left" ? "translateX(-28px)" : "translateX(28px)";
    const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
    verify(getComputedStyle(surface).getPropertyValue("--from").trim() === from &&
      getComputedStyle(surface).animationName === (reduced ? "none" : "notice-in, notice-out"),
      edge + " motion settings");
    verify(!!row.querySelector(".notice-done") && !row.querySelector(".notice-ring"), "Missing completion badge");
    const strip = root.querySelector<HTMLElement>(".ov-strip")!.getBoundingClientRect();
    const card = panel.getBoundingClientRect();
    const gap = edge === "top" ? card.top - strip.bottom :
      edge === "left" ? card.left - strip.right : strip.left - card.right;
    verify(Math.abs(gap - 12) <= 1 && latest().side?.[3] === 12, edge + " missing native gap");
    await fixture.notify("连续完成");
    const next = panel.querySelector<HTMLElement>(".notice-surface")!;
    verify(!!next && next !== surface && next.hasAttribute("data-replacing"), "Lost queued animation");
    verify(reduced ? !next.getAnimations({subtree: true}).length :
      next.getAnimations().some(a => a instanceof CSSAnimation && a.animationName === "notice-in"),
      edge + " queued notice motion");
    verify(next.querySelector(".notice-count")?.textContent === "2 条未读", edge + " missing stack");
    await fixture.notify("其他来源", "windows");
    click(".notice-open");
    verify(panel.dataset.view === "tools" && panel.textContent?.includes("编程任务"), "Missing task panel");
    click('[aria-label="返回通知中心"]');
    checkCard(".recent-heading");
    checkCard(".recent-list .notice-row");
    verify(panel.dataset.view === "history" && panel.querySelectorAll(".notice-row").length === 2 &&
      !panel.textContent?.includes("其他来源"), "Group leaked other sources");
    verify(!!panel.querySelector(".detailed"), "History did not expand");
    click(".notice-details");
    verify(!panel.querySelector(".detailed"), "History did not collapse");
    click(".notice-remove");
    verify(panel.querySelectorAll(".notice-row").length === 1, "Remove one failed");
    click(".recent-heading .island-manage");
    verify(panel.textContent?.includes("其他来源") === true, "Group clear lost other sources");
    click(".island-dismiss");
    await wait();
    const restored = root.querySelector<HTMLElement>(".compact-strip")!;
    verify(!expanded() && latest().width === restored.offsetWidth && latest().height === restored.offsetHeight,
      edge + " notice did not recover");
    result.push(edge + " restored");
  }
  await fixture.island(false);
  await fixture.island(true, "right", 5000, ["dark.exe", "light.exe", "small.exe"]);
  await fixture.input("toggle");
  await wait();
  const icons = [...panel.querySelectorAll<HTMLImageElement>(".app-pin img")];
  await Promise.all(icons.map(img => img.decode()));
  await wait();
  const tiles = icons.map(img => img.closest<HTMLElement>(".app-pin")!);
  verify(icons.length === 3 && icons.slice(0, 2).every(img => img.width >= 34 && !img.draggable) &&
    tiles.every(tile => !tile.title && !tile.textContent && !!tile.getAttribute("aria-label")), "Icon-only tray layout");
  verify(tiles.slice(0, 2).every(tile =>
    getComputedStyle(tile.querySelector(".pin-art")!).backgroundColor === "rgba(0, 0, 0, 0)"), "Dock tile background");
  verify(icons[2].getBoundingClientRect().width * devicePixelRatio <= 20.1 &&
    tiles[2].getBoundingClientRect().width === tiles[0].getBoundingClientRect().width, "Upscaled small icon or resized drag target");
  verify(tiles.every(tile => tile.offsetTop === tiles[0].offsetTop), "Three pins should fit on one row");
  const { popupCalls, opened: {length: openCount}, menus: {length: previousMenus} } = fixture;
  const rightClick = async (target: Element) => {
    verify(!target.dispatchEvent(new MouseEvent("contextmenu", {bubbles:true, cancelable:true, button:2})), "Default menu not blocked");
    await wait();
  };
  fixture.openError = "OTHER";
  await rightClick(icons[1]);
  verify(expanded() && !!panel.querySelector(".drop-result")?.textContent?.includes("托盘菜单"), "Missing menu failure feedback");
  fixture.openError = "";
  await rightClick(tiles[1]);
  verify(expanded() && panel.contains(tiles[1]) && fixture.menus.slice(previousMenus).join() === "light.exe,light.exe" &&
    fixture.opened.length === openCount && fixture.popupCalls === popupCalls, "Pin menu routed to left-click or island");
  await fixture.input("dismiss");
  verify(!expanded(), "Outside click failed to close panel after menu");
  await rightClick(root.querySelector(".ov-strip")!);
  verify(fixture.popupCalls === popupCalls, "Island body opened the taskbar menu");
  await fixture.island(false);
  await rightClick(root.querySelector(".ov-strip")!);
  verify(fixture.popupCalls === popupCalls + 1, "Taskbar menu lost");
  result.push("pin context menu and retry");
  for (const edge of ["right", "left"] as const) {
    await fixture.island(false);
    await fixture.island(true, edge, 5000, undefined, ["net-up", "net-down", "cpu", "cpu-temp", "mem", "fan-rpm"]);
    await fixture.preferences({overviewSections:["apps","unread"]});
    await fixture.publish(100, 200);
    await fixture.input("toggle");
    await wait();
    const sidePanel = panel.getBoundingClientRect();
    const strip = root.querySelector<HTMLElement>(".ov-strip")!.getBoundingClientRect();
    const centerX = sidePanel.x + sidePanel.width / 2;
    verify(latest().side?.[2] === panel.offsetHeight && latest().height === Math.max(strip.height, panel.offsetHeight) &&
      getComputedStyle(root).backgroundColor === "rgba(0, 0, 0, 0)", "Black side panel padding");
    for (const y of [sidePanel.top - 10, sidePanel.bottom + 10]) {
      verify(!root.contains(document.elementFromPoint(centerX, y)), "Invisible side area intercepts input");
    }
    await fixture.notify("完成");
    await wait();
    const preview = panel.querySelector<HTMLElement>(".recent-list .notice-row")!;
    checkCard(".recent-heading");
    checkCard(".recent-list .notice-row");
    verify(preview.querySelector(".notice-mark img")?.getBoundingClientRect().width! > 0,
      edge + " missing notification logo");
    verify(latest().height === Math.max(strip.height, panel.offsetHeight) && latest().side?.[2] === panel.offsetHeight &&
      panel.offsetHeight > sidePanel.height, "Panel-only height change missed");
    click(".recent-heading .island-manage");
    verify(latest().side?.[2] === panel.offsetHeight, "Panel did not shrink after clear");
    result.push(edge + " compact side hit area");
  }
  for (const edge of ["top", "left", "right"]) {
    await fixture.island(false);
    await fixture.island(true, edge, 5000, ["solid.exe"]);
    await fixture.input("toggle");
    await wait();
    const img = panel.querySelector<HTMLImageElement>(".app-pin img")!;
    await img.decode();
    await wait();
    const pin = img.parentElement!;
    verify(getComputedStyle(pin).backgroundColor === "rgba(0, 0, 0, 0)" &&
      img.offsetWidth === pin.clientWidth && img.offsetHeight === pin.clientHeight,
      edge + " opaque icon has an extra frame");
  }
  result.push("icon-only", "light and dark tiles", "native resolution fallback", "full-size opaque tiles");
  await fixture.input("dismiss");
  await fixture.island(true);
  await fixture.hover(true);
  verify(root.classList.contains("tray-hover"), "Missing tray drop target");
  await fixture.hover(false);
  verify(!root.classList.contains("tray-hover"), "Tray highlight stuck");
  await fixture.drop("已固定到灵动岛");
  await wait();
  verify(expanded() && !!panel.querySelector(".drop-result"), "No drag feedback");
  fixture.openError = "NOT_FOUND";
  click('[data-pin="dark.exe"]');
  await wait();
  verify(expanded() && !!panel.querySelector(".drop-result")?.textContent?.includes("已退出") &&
    !panel.querySelector('[data-pin="dark.exe"], .pin-letter'), "Exited pin still visible");
  fixture.openError = "";
  click('[data-pin="sysora.exe"]');
  await wait();
  verify(!expanded() && fixture.opened.at(-1) === "sysora.exe", "Activation failed");
  await fixture.notify("本轮回复已完成");
  await fixture.notify("<img src=x>", "windows");
  await fixture.notify("<img src=x>", "windows");
  verify(panel.querySelector(".notice-meta span")?.textContent === "Codex", "Queue overwritten");
  click(".island-dismiss");
  verify(panel.querySelector(".notice-meta span")?.textContent === "Windows" && !panel.querySelector("img"), "Notice not escaped");
  verify(!!panel.querySelector(".notice-surface[data-kind=windows] .notice-mark svg") &&
    !panel.querySelector(".notice-done"), "Wrong Windows notice badge");
  click(".notice-open");
  await wait();
  verify(panel.querySelectorAll(".notice-row").length === 2 && panel.textContent?.includes("<img src=x>") === true && !panel.querySelector(".notice-copy img"), "History count or escaping");
  click(".recent-heading .island-manage");
  verify(expanded() && !!panel.querySelector(".undo-bar") && !panel.querySelector(".notice-row"), "Clear failed");
  for (let i = 1; i <= 100; i++) await fixture.notify("通知 " + i,"windows","邮件");
  const list = panel.querySelector<HTMLElement>(".recent-list")!;
  list.focus();
  const hiddenScrollbar = () => getComputedStyle(list).scrollbarWidth === "none" ||
    getComputedStyle(list, "::-webkit-scrollbar").display === "none";
  verify(document.activeElement === list && hiddenScrollbar() && list.offsetWidth === list.clientWidth, "Visible scrollbar on focus");
  list.scrollTop = 400;
  const anchor = list.children[6];
  const before = anchor.getBoundingClientRect().top;
  await fixture.notify("通知 101","windows","邮件");
  const titles = [...list.querySelectorAll("strong")].map(node => node.textContent);
  verify(titles.length === 100 && titles.every((t, i) => t === "通知 " + (101 - i)), "History eviction order");
  verify(list.scrollTop > 400 && Math.abs(anchor.getBoundingClientRect().top - before) <= 1 &&
    hiddenScrollbar(), "New notice disturbed scrolling");
  click(".island-dismiss");
  await fixture.input("toggle");
  await wait();
  verify(panel.querySelectorAll(".recent-list .notice-row").length === 100, "History limit after reopen");
  for (const edge of ["left", "right", "top"]) {
    await fixture.island(true, edge, 5000, Array.from({ length: 12 }, (_, i) => i + ".exe"));
    await wait();
    const grid = panel.querySelector<HTMLElement>(".app-grid")!;
    const history = panel.querySelector<HTMLElement>(".recent-list")!;
    const viewport = grid.getBoundingClientRect();
    const first = grid.firstElementChild!.getBoundingClientRect();
    const rowsHeight = grid.clientHeight - parseFloat(getComputedStyle(grid).paddingTop)
      - parseFloat(getComputedStyle(grid).paddingBottom);
    verify(first.left - viewport.left >= 6 && first.top - viewport.top >= 4 &&
      grid.childElementCount === 12 && rowsHeight <= 88 &&
      grid.scrollWidth === grid.clientWidth && history.scrollHeight > history.clientHeight,
      "Unbounded panel on " + edge);
    if (edge !== "top") {
      verify(!!panel.querySelector(".trend-card") && panel.offsetHeight <= Math.min(640, innerHeight),
        "Oversize side panel");
      if (grid.scrollHeight > grid.clientHeight) {
        grid.scrollTop = grid.scrollHeight;
        verify(grid.scrollTop > 0 && history.scrollTop === 0, "Pin scroll affected history");
      }
    }
    const last = grid.lastElementChild!.getBoundingClientRect();
    verify(viewport.bottom - last.bottom >= 6 && viewport.right - last.right >= 6,
      edge + " last pin shadow clipped");
    history.scrollTop = 300;
    const pinOffset = grid.scrollTop;
    const noticeOffset = history.scrollTop;
    for (const entry of [".open-history", ".recent-open"]) {
      click(entry);
      const back = panel.querySelector<HTMLButtonElement>(".history-back");
      verify(panel.dataset.view === "history" && !!back?.querySelector("svg") &&
        back.getAttribute("aria-label") === "返回应用面板", edge + " missing history back button");
      click(".history-back");
      await wait();
      verify(expanded() && panel.dataset.view === "apps" &&
        panel.querySelectorAll(".app-pin").length === 12 &&
        panel.querySelectorAll(".notice-row").length === 100 &&
        panel.querySelector(".app-grid")!.scrollTop === pinOffset &&
        panel.querySelector(".recent-list")!.scrollTop === noticeOffset,
        edge + " back lost apps, notifications or scroll position");
    }
    result.push(edge + " history and group back");
    const beforeDrop = panel.offsetHeight;
    await fixture.drop("已固定，原图标仅设置为折叠到「∧」");
    verify(panel.offsetHeight === beforeDrop, "Drop feedback grew the panel");
    result.push(edge + " 12 pins + 100 notices " + panel.offsetHeight);
  }
  click(".recent-heading .island-manage");
  verify(!panel.querySelector(".recent-list"), "History not cleared");
  result.push("hidden scrollbar", "scroll position", "100 newest");
  click(".island-dismiss");
  await fixture.notify("计时测试","windows","计时器");
  await wait(5000);
  verify(!expanded() && root.classList.contains("has-unread"), "Missing unread marker on timeout");
  await fixture.input("toggle");
  verify(!root.classList.contains("has-unread"), "Unread marker survived opening");
  click(".recent-open");
  verify(panel.querySelector(".recent-heading strong")?.textContent === "计时器", "Recent card did not open group");
  click(".recent-heading .history-action");
  verify(panel.querySelector(".recent-heading strong")?.textContent === "通知中心", "Missing all notifications");
  click(".history-back");
  verify(expanded() && !!panel.querySelector(".open-history"), "All notifications did not return to apps");
  click(".open-history");
  verify(!panel.querySelector(".notice-count"), "List index rendered as stack count");
  const center = panel.querySelector<HTMLElement>(".recent-list")!;
  for (let i = 0; i < 100; i++) await fixture.notify("日程 " + i, "windows", "日历", "长消息".repeat(60));
  verify(center.childElementCount === 100 && center.scrollHeight > center.clientHeight &&
    center.clientHeight <= 252 && !!center.querySelector(".calendar"), "Unbounded notification center");
  click(".notice-details");
  verify(center.scrollWidth === center.clientWidth, "Long notice overflow");
  await fixture.input("dismiss");
  verify(!expanded(), "Notification center ignored outside click");
  await fixture.notify("切换模式");
  await fixture.island(false);
  await wait();
  verify(!expanded() && !panel.textContent, "Taskbar retained panel");
  verify(fixture.regionCalls.at(-1)?.regions[0]?.key === "__all__", "Missing taskbar hover after mode change");
  await fixture.island(true);
  await fixture.input("toggle");
  verify(!panel.querySelector(".notice-row"), "History survived disable");
  await fixture.input("dismiss");
  await fixture.configure(fixture.items);
  document.body.style.cssText = bodyStyle;
  root.style.cssText = rootStyle;
  return [...result, "drag return", "drop", "activation", "queue", "escaped text", "dedup", "clear", "timeout", "taskbar"];
}

/** Simulate the reserved WebView2 viewport, checking the strip before and after paint. */
export async function checkIslandStability() {
  const root = document.querySelector<HTMLElement>("#root")!;
  const panel = root.querySelector<HTMLElement>(".island-panel")!;
  const grid = root.querySelector<HTMLElement>(".compact-strip")!;
  const bodyStyle = document.body.style.cssText;
  const frame = () => new Promise<void>(resolve => requestAnimationFrame(() => resolve()));
  const latest = () => fixture.sizes.at(-1)!;
  const strip = root.querySelector<HTMLElement>(".ov-strip")!;
  const pointer = (type: string) => grid.dispatchEvent(new PointerEvent(type, { bubbles: true, button: 0 }));
  const results: string[] = [];
  try {
    for (const edge of ["right", "left", "top"]) {
      for (const offset of [1500, 5000, 8500]) {
        await fixture.island(false);
        const initialCalls = fixture.trayCalls;
        const noPins = offset === 5000;
        await fixture.island(true, edge, offset, noPins ? [] : undefined);
        await fixture.publish(100, 200);
        await frame();
        document.body.style.width = "320px";
        document.body.style.height = "640px";
        const x = edge === "top" ? offset / 10000 : Number(edge === "right");
        const y = edge === "top" ? 0 : offset / 10000;
        const screenPosition = () => {
          const r = grid.getBoundingClientRect();
          const s = strip.getBoundingClientRect();
          if (Math.abs(s.left - (320 - s.width) * x) > 1 || Math.abs(s.top - (640 - s.height) * y) > 1) {
            throw new Error(edge + " strip not on expected anchor");
          }
          // The adaptive bell extends the strip. Compare the anchored point,
          // and still check that each state uses its precise intrinsic size.
          if (s.width !== r.width || s.height !== r.height) throw new Error(edge + " clipped strip");
          return [Math.round(s.left + s.width*x), Math.round(s.top + s.height*y)];
        };
        const origin = screenPosition();
        let drift = 0;
        const check = (expanded: boolean) => {
          const pos = screenPosition();
          drift = Math.max(drift, ...pos.map((v, i) => Math.abs(v - origin[i])));
          if (drift !== 0 || latest().expanded !== expanded || document.body.classList.contains("expanded") !== expanded) {
            throw new Error([edge, offset, expanded, "strip moved or resize delayed", origin, pos].join(" "));
          }
        };
        const transition = async (expanded: boolean) => {
          check(expanded);
          await frame();
          check(expanded);
          await frame();
          check(expanded);
        };
        await fixture.notify("完成");
        await transition(true);
        panel.querySelector<HTMLButtonElement>(".island-dismiss")!.click();
        await transition(false);
        for (const close of ["strip", "outside", "button"]) {
          const before = fixture.sizes.length;
          pointer("pointerdown");
          await fixture.input("toggle");
          pointer("pointerup");
          grid.click();
          if ([root, panel].some(el => getComputedStyle(el).animationName !== "none")) {
            throw new Error("Manual open is animated");
          }
          await transition(true);
          if (close === "outside") await fixture.input("dismiss");
          else if (close === "button") panel.querySelector<HTMLButtonElement>(".island-dismiss")!.click();
          else {
            pointer("pointerdown");
            pointer("pointerup");
            grid.click();
          }
          await transition(false);
          if (fixture.sizes.length !== before + 2) throw new Error("Redundant resize on " + close);
        }
        if (noPins && fixture.trayCalls !== initialCalls) throw new Error("Unnecessary tray scan");
        results.push(edge + " " + offset / 100 + "% drift " + drift + "px");
      }
    }
    return results;
  } finally {
    document.body.style.cssText = bodyStyle;
    await fixture.configure(fixture.items);
  }
}

export async function checkPinUpdates() {
  const wait = (ms = 100) => new Promise(resolve => setTimeout(resolve, ms));
  const assert = (ok: boolean, reason: string) => { if (!ok) throw new Error(reason); };
  const grid = () => document.querySelector<HTMLElement>(".app-grid")!;
  const status = fixture.statuses[0];
  const pins = ["dark.exe", "light.exe", "small.exe"];
  const opens = fixture.opened.length;
  const moves = fixture.moves.length;
  const returns = fixture.unpinned.length;
  const drag = (from: number, to: number, cancel = false) => {
    const a = grid().children[from];
    const b = grid().children[to];
    const send = (type: string, item: Element) => {
      const r = item.getBoundingClientRect();
      a.dispatchEvent(new PointerEvent(type, {bubbles:true, pointerId:2, button:0,
        buttons:type === "pointerup" ? 0 : 1, screenX:r.x, screenY:r.y,
        clientX:r.x + r.width/2, clientY:r.y + r.height/2}));
    };
    send("pointerdown",a);
    send("pointermove",b);
    assert(b.classList.contains("pin-target"), "Missing move target");
    send(cancel ? "pointercancel" : "pointerup",b);
    if (!cancel) (a as HTMLElement).click();
  };
  try {
    await fixture.island(false);
    status.unread = 135;
    status.syncing = true;
    status.snapshot = "/app-icon.png";
    await fixture.island(true, "right", 5000, pins);
    await fixture.input("toggle");
    await wait(400);
    const first = grid().firstElementChild as HTMLElement;
    assert(first.dataset.unread === "99+" && first.classList.contains("syncing"), "Missing badges");
    assert(!first.querySelector(".pin-live"), "Initial thumbnail replaced HD icon");
    status.unread = null;
    status.syncing = false;
    status.snapshot = "/app-icon.png?v=2";
    await wait(3200);
    assert(first === grid().firstElementChild && !first.dataset.unread &&
      !first.classList.contains("syncing") && !!first.querySelector(".pin-live"), "Status update failed");
    drag(0, 1, true);
    assert(fixture.moves.length === moves, "Cancelled reorder persisted");
    drag(0, 2);
    await wait();
    assert(fixture.moves.length === moves+1 && fixture.moves.at(-1)?.target === "small.exe" &&
      fixture.moves.at(-1)?.id === "dark.exe", "Wrong order write");
    await fixture.island(true, "right", 5000, [pins[1],pins[2],pins[0]]);
    await wait(380);
    assert((grid().lastElementChild as HTMLElement).dataset.pin === pins[0], "Saved order ignored");
    fixture.failMove = true;
    drag(1,0);
    await wait();
    assert(!!document.querySelector(".drop-result") && (grid().firstElementChild as HTMLElement).dataset.pin === pins[1],
      "Failed save changed order");
    const running = fixture.statuses;
    try {
      fixture.statuses = running.filter(s => s.id === "light.exe");
      await wait(3200);
      assert(grid().childElementCount === 1 && !!grid().querySelector('[data-pin="light.exe"]'),
        "Exited pins left gaps");
      fixture.statuses = [];
      await wait(3200);
      assert(!grid().querySelector(".app-pin") && !!grid().querySelector(".pins-empty"), "Offline grid not empty");
      fixture.statuses = running;
      await wait(3200);
      assert([...grid().children].map(n => (n as HTMLElement).dataset.pin).join() === "light.exe,small.exe,dark.exe",
        "Relaunch did not restore pinned order");
      await fixture.input("dismiss");
      fixture.statuses = [];
      await fixture.input("toggle");
      await wait();
      assert(!grid().querySelector(".app-pin, .pin-letter"), "Reopening restored stale icons");
    } finally {
      fixture.statuses = running;
    }
    assert(fixture.opened.length === opens && fixture.unpinned.length === returns, "Drag or exit activated or removed a pin");
    await fixture.input("dismiss");
    const calls = fixture.stateCalls;
    await wait(3200);
    assert(calls === fixture.stateCalls, "Closed panel still polling");
    return "reorder, cancel, rollback, live icon, badges, stop polling";
  } finally {
    fixture.failMove = false;
    Object.assign(status,{unread:null,syncing:false,snapshot:""});
    await fixture.island(false);
  }
}

export async function checkNoticePreferences() {
  const panel = document.querySelector<HTMLElement>(".island-panel")!;
  const find = (selector: string) => panel.querySelector<HTMLElement>(selector);
  const verify = (ok: unknown, name: string) => { if (!ok) throw new Error(name); };
  const wait = () => new Promise(resolve => setTimeout(resolve, 70));
  const click = async (selector: string) => { find(selector)!.click(); await wait(); };
  const results: string[] = [];
  for (const edge of ["top", "left", "right"]) {
    await fixture.island(false);
    await fixture.island(true, edge, 5000, ["dark.exe"]);
    await fixture.notify("秘密标题", "windows", "Dark", "秘密正文");
    await wait();
    verify(find(".notice-mark img") && panel.textContent?.includes("Dark") && !panel.textContent.includes("秘密正文"), "Missing app icon or unexpected message");
    await fixture.preferences({privatePreviews:true});
    verify(!panel.textContent?.includes("秘密") && find(".notice-open"), "Live banner privacy");
    await click(".island-dismiss");
    await fixture.input("toggle");
    await wait();
    verify(!panel.textContent?.includes("秘密") && find(".recent-open"), "Recent preview privacy");
    await click(".recent-open");
    await click(".notice-details");
    verify(panel.textContent?.includes("秘密正文") && !!find(".notice-launch"), "History details");
    fixture.failPreference = true;
    await click(".notice-mute");
    verify(find(".action-error") && !find(".notice-mute")!.hasAttribute("disabled"), "Mute failure retry");
    fixture.failPreference = false;
    await click(".notice-mute");
    verify(find(".detailed .notice-mute")?.textContent === "取消静音", "Mute failed");
    fixture.openError = "NOT_FOUND";
    await click(".notice-launch");
    verify(find(".action-error") && find(".notice-details"), "Missing launch retry");
    fixture.openError = "";
    await click(".notice-launch");
    verify(!panel.children.length && fixture.opened.at(-1) === "dark.exe", "Launch routing");
    await fixture.notify("静音消息", "windows", "Dark");
    verify(!panel.children.length, "Muted banner shown");
    await fixture.notify("编程完成", "coding", "Dark");
    verify(!!find(".notice-open"), "Wrong feed muted");
    await fixture.notify("新排队", "windows", "Else");
    await click(".island-dismiss");
    verify(find(".notice-open")?.textContent?.includes("Else"), "Pending banner missing");
    await click(".island-dismiss");
    await fixture.notify("通知预览", "preview", "Sysora");
    verify(find(".notice-open")?.textContent?.includes("Sysora"), "Manual preview suppressed");
    await click(".island-dismiss");
    await fixture.input("toggle");
    await wait();
    await click(".open-history");
    verify(panel.textContent?.includes("静音消息") && panel.textContent.includes("新排队"), "Silent records missing");
    const mutedRow = [...panel.querySelectorAll<HTMLElement>(".notice-row")].find(e => e.textContent?.includes("静音消息"))!;
    mutedRow.querySelector<HTMLElement>(".notice-details")!.click();
    const list = find(".recent-list")!;
    verify(list.scrollWidth === list.clientWidth, edge + " overflow");
    mutedRow.querySelector<HTMLElement>(".notice-mute")!.click();
    await wait();
    await click(".island-dismiss");
    await fixture.notify("恢复消息", "windows", "Dark");
    verify(!!find(".notice-open") && !panel.textContent?.includes("恢复消息"), "Unmute or privacy failed");
    results.push(edge + " preferences");
  }
  await fixture.island(false);
  return results;
}

export async function checkIslandTiming() {
  const panel = document.querySelector<HTMLElement>(".island-panel")!;
  const find = (s: string) => panel.querySelector<HTMLElement>(s)!;
  const wait = (ms = 60) => new Promise(resolve => setTimeout(resolve, ms));
  const verify = (ok: unknown, message: string) => { if (!ok) throw new Error(message); };
  await fixture.island(false);
  await fixture.island(true, "top");
  await fixture.publish(100, 200);
  await fixture.preferences({noticeDurationMs:3000});
  await fixture.notify("阅读中");
  const surface = find(".notice-surface");
  verify(surface.style.getPropertyValue("--notice-duration") === "3000ms", "Duration");
  await wait(1100);
  surface.dispatchEvent(new PointerEvent("pointermove", {pointerType:"mouse"}));
  await fixture.notify("同来源下一条");
  await fixture.notify("其他来源", "windows");
  await wait(2400);
  verify(find(".notice-surface") === surface && surface.classList.contains("reading") &&
    getComputedStyle(surface).opacity === "1", "Reading interrupted");
  surface.dispatchEvent(new PointerEvent("pointerleave"));
  await wait(800);
  verify(find(".notice-surface") === surface, "Early exit");
  await wait(1550);
  verify(find(".notice-surface") !== surface && find(".notice-meta span")?.textContent === "Codex", "Lost queue or restarted countdown");
  find(".island-dismiss").click();
  verify(find(".notice-meta span")?.textContent === "Windows", "Wrong queue order");
  find(".island-dismiss").click();
  verify(!panel.children.length, "Unexpected banner after queue drained");
  await fixture.island(false);
  return "timer, pause, resume, queue";
}

export async function checkHistoryManagement() {
  const panel = document.querySelector<HTMLElement>(".island-panel")!;
  const find = (selector: string) => panel.querySelector<HTMLElement>(selector);
  const click = (selector: string) => find(selector)!.click();
  const verify = (ok: unknown, what: string) => { if (!ok) throw new Error(what); };
  const titles = () => [...panel.querySelectorAll(".recent-list strong")].map(e => e.textContent).join("|");
  const clear = ".recent-heading .island-manage";
  for (const edge of ["top","left","right"]) {
    await fixture.island(false);
    await fixture.island(true, edge);
    await fixture.input("toggle");
    await fixture.notify("编程", "coding", "Codex");
    await fixture.notify("系统一", "windows", "Codex");
    await fixture.notify("系统二", "windows", "日历");
    await fixture.notify("系统三", "windows", "Codex");
    click(".open-history");
    click("[data-feed=windows]");
    verify(titles() === "系统三|系统二|系统一", "Mixed feeds");
    click(".notice-details");
    click(".notice-source");
    verify(titles() === "系统三|系统一", "Mixed sources");
    click(".notice-remove");
    verify(titles() === "系统一", "Single removal");
    click(".undo-clear");
    verify(titles() === "系统三|系统一", "Single undo");
    click(clear);
    verify(titles() === "系统二", "Group clear");
    click(".undo-clear");
    verify(titles() === "系统三|系统二|系统一", "Group undo");
    click(clear);
    verify(titles() === "编程", "Feed clear");
    await fixture.notify("新到", "coding", "Claude Code");
    click(".undo-clear");
    verify(titles() === "新到|系统三|系统二|系统一|编程", "Undo lost incoming message");
    click("[data-feed=coding]");
    await fixture.notify("系统四", "windows", "Mail");
    verify(titles() === "新到|编程" && find("[data-feed=windows]")?.textContent === "系统 4", "Live filter");
    verify(panel.offsetHeight <= 290 && panel.scrollWidth === panel.clientWidth, edge + " oversized panel");
    click("[data-feed=all]");
    click(clear);
    verify(!!find(".undo-bar") && !find(".notice-row"), "Clear all");
    await fixture.preferences({privatePreviews:true});
    click(".undo-clear");
    verify(!panel.textContent?.includes("系统四") && !!find(".recent-list"), "Undo leaked private preview");
    click(clear);
    await fixture.preferences({windowsNotifications:false});
    click(".undo-clear");
    verify(titles() === "新到|编程", "Disabled feed restored");
    click(clear);
    await fixture.island(false);
    await fixture.island(true, edge);
    await fixture.input("toggle");
    verify(!find(".undo-clear") && !find(".notice-row"), "Undo crossed mode change");
  }
  await fixture.notify("到期");
  click(clear);
  await new Promise(resolve => setTimeout(resolve, 5200));
  verify(!find(".undo-clear") && !find(".undo-bar"), "Undo did not expire");
  await fixture.island(false);
  return "filters, counts, source, undo, expiry, privacy, reset";
}

/** Native drag and Chromium click events can arrive in either order. */
export async function checkStripDrag() {
  const strip = document.querySelector<HTMLElement>(".ov-strip")!;
  const panel = document.querySelector<HTMLElement>(".island-panel")!;
  const pointer = (type: string, x = 100) => strip.dispatchEvent(new PointerEvent("pointer" + type, {
    bubbles:type !== "enter", pointerId:1, button:0, buttons:type === "down" || type === "move" ? 1 : 0,
    screenX:x, screenY:100,
  }));
  const hover = async () => {
    pointer("enter");
    await new Promise(resolve => setTimeout(resolve, 360));
    if (!panel.querySelector(".trend-card")) throw new Error("Hover did not open");
  };
  const calls = () => fixture.opened.length + fixture.moves.length + fixture.unpinned.length;
  const before = calls();
  try {
    for (const edge of ["top", "left", "right"]) {
      await fixture.island(true, edge, 5000, ["dark.exe"]);
      await fixture.preferences({autoRetract:true});
      const grabbed = () => {
        const { x, y, width, height } = strip.getBoundingClientRect();
        return [x, y, width, height, getComputedStyle(strip).borderRadius, strip.dataset.activity].join();
      };
      const drag = async (late = false) => {
        const original = grabbed();
        pointer("down");
        if (!late) {
          pointer("move", 140);
          await fixture.input("drag");
        }
        pointer("up", 140);
        strip.click();
        if (late) {
          if (!panel.querySelector(".trend-card")) throw new Error("Release triggered a click");
          await fixture.input("drag");
        }
        const size = fixture.sizes.at(-1)!;
        if (panel.childElementCount || size.expanded || size.side || calls() !== before || grabbed() !== original) {
          throw new Error(edge + " strip drag failed");
        }
        await fixture.input("drag-end");
      };
      await hover();
      await drag(true);
      await hover();
      pointer("down");
      pointer("up", 101);
      strip.click();
      if (!panel.querySelector(".app-card")) throw new Error("Small movement blocked a click");
      await drag();
      await fixture.notify(edge);
      if (!panel.querySelector(".notice-surface")) throw new Error("Notice blocked after drag");
      await drag();
      pointer("down");
      pointer("cancel");
      await fixture.input("toggle");
      await drag();
      await fixture.island(false);

      // A click replaces the wide Codex row with the metric handle. Windows
      // retains that exact region during motion, even after DOM pointer-up.
      await fixture.island(true, edge, 5000, [], ["cpu", "mem", "net-down"]);
      await fixture.singleTask("请求模型", 200000);
      await fixture.input("toggle");
      const handle = grabbed();
      const clip = fixture.sizes.at(-1)!.side!;
      if (strip.dataset.activity || !clip || getComputedStyle(strip).clipPath !== "none") {
        throw new Error(edge + " expected unclipped metric handle");
      }
      pointer("down");
      pointer("move", 140);
      await fixture.input("drag");
      pointer("up", 140);
      await fixture.singleTask("编辑代码", 211000, "LongProjectNameForDrag", "Claude Code");
      await fixture.reading(52, 23);
      await new Promise(resolve => requestAnimationFrame(resolve));
      const held = fixture.sizes.at(-1)!;
      if (grabbed() !== handle || held.expanded || held.width !== clip[0] || held.height !== clip[1]) {
        throw new Error(edge + " activity escaped native clip");
      }
      await fixture.input("drag-end");
      if (strip.dataset.activity !== "coding" || !strip.textContent?.includes("编辑代码")) {
        throw new Error(edge + " latest activity missing on release");
      }

      const wide = grabbed();
      pointer("down");
      await fixture.input("drag");
      pointer("cancel");
      await fixture.tasks("done", "done");
      if (grabbed() !== wide) throw new Error(edge + " direct drag shrank");
      await fixture.input("drag-end");
      if (strip.dataset.activity) throw new Error(edge + " ended task stuck");
      await fixture.input("toggle");
      if (!panel.querySelector(".app-card")) throw new Error(edge + " click lost after drag");
      await fixture.input("drag");
      await fixture.notify("拖动中收到通知 " + edge);
      if (panel.childElementCount || strip.querySelector(".unread-inbox")) {
        throw new Error(edge + " notice interrupted drag");
      }
      await fixture.input("drag-end");
      if (!strip.querySelector(".unread-inbox")) throw new Error(edge + " unread lost after drag");
      await fixture.island(false);
    }
  } finally {
    await fixture.island(false);
  }
  return "top/left/right, hover, apps, notice, early release, click, cancel, activity clip and restore";
}

async function checkUnreadInbox(edge: string) {
  const strip = document.querySelector<HTMLElement>(".ov-strip")!;
  const panel = document.querySelector<HTMLElement>(".island-panel")!;
  const bell = () => strip.querySelector<HTMLButtonElement>(".unread-inbox")!;
  const check = (ok: unknown, why: string) => { if (!ok) throw new Error(edge + " inbox " + why); };
  const wait = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));
  const pointer = (target: HTMLElement, type: string, x = 50) =>
    target.dispatchEvent(new PointerEvent("pointer" + type, { bubbles: type !== "enter", screenX: x, button: 0 }));
  const dismiss = () => panel.querySelector<HTMLButtonElement>(".island-dismiss")!.click();
  await fixture.island(true, edge);
  await fixture.preferences({privatePreviews:true,islandOptions:{groups:"0"}});
  const empty = strip.querySelector<HTMLElement>(".compact-strip")!;
  const original = [empty.offsetWidth, empty.offsetHeight].join();
  await fixture.notify("机密标题", "windows", "测试", "机密正文");
  dismiss();
  const size = [empty.offsetWidth, empty.offsetHeight].join();
  check(bell().innerText === "1" && size !== original, "first badge");
  pointer(bell(), "enter");
  await wait(230);
  check(panel.dataset.view === "inbox" && !panel.innerText.includes("机密") &&
    !panel.querySelector(".trend-card"), "private preview");
  const total = edge === "top" ? 5 : 100;
  for (let i = 1; i < total; i++) await fixture.notify("第" + i + "条", "windows", "测试", "内容");
  check(bell().innerText === (total === 100 ? "99+" : "5") &&
    [empty.offsetWidth, empty.offsetHeight].join() === size && bell().scrollWidth <= bell().clientWidth &&
    empty.offsetWidth === strip.offsetWidth && empty.offsetHeight === strip.offsetHeight, "growing or clipped badge");
  check(panel.querySelectorAll(".inbox-entry").length === 3 && !panel.innerText.includes("内容") &&
    panel.querySelector(".inbox-total")?.textContent === String(total), "preview marked read");
  await fixture.preferences({privatePreviews:false});
  const rows = panel.querySelectorAll<HTMLButtonElement>(".inbox-entry");
  const title = "第" + (total - 2) + "条";
  check(rows[1].innerText.includes(title), "latest order");
  rows[1].click();
  check(panel.querySelector(".detailed")?.textContent?.includes(title) && !bell(), "open specific message");
  await fixture.input("dismiss");
  for (const early of [true, false]) {
    await fixture.notify("点击" + early);
    dismiss();
    pointer(bell(), "down");
    pointer(strip, "up");
    if (early) await fixture.input("toggle");
    strip.click();
    if (!early) await fixture.input("toggle");
    check(panel.dataset.view === "history" && !bell(), "native click opened apps");
    await fixture.input("dismiss");
  }
  await fixture.notify("保留这条历史记录");
  dismiss();
  pointer(bell(), "down");
  pointer(strip, "move", 80);
  pointer(strip, "up", 80);
  strip.click();
  await fixture.input("drag");
  check(!panel.childElementCount && bell(), "drag opened history");
  await fixture.input("drag-end");
  pointer(bell(), "enter");
  await wait(230);
  panel.querySelector<HTMLButtonElement>(".inbox-read")!.click();
  check(!panel.childElementCount && !bell() && [empty.offsetWidth, empty.offsetHeight].join() === original,
    "mark read failed to restore size");
  await fixture.input("toggle");
  check(panel.innerText.includes("保留这条历史记录"), "mark read cleared history");
  await fixture.island(false);
}

/** The same adaptive preference follows the anchor across all three edges. */
export async function checkCompactStyles() {
  const root = document.querySelector<HTMLElement>("#root")!;
  const strip = root.querySelector<HTMLElement>(".ov-strip")!;
  const panel = root.querySelector<HTMLElement>(".island-panel")!;
  const check = (ok: unknown, why: string) => { if (!ok) throw new Error(why); };
  const click = (selector: string) => panel.querySelector<HTMLElement>(selector)!.click();
  const wait = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));
  const icons = strip.querySelector<HTMLElement>(".compact-strip")!;
  try {
    for (const edge of ["top","left","right"]) {
      const top = edge === "top";
      await checkUnreadInbox(edge);
      await fixture.island(true, edge, 5000, ["dark.exe","light.exe"]);
      await fixture.preferences({privatePreviews:true});
      await fixture.publish(51000, 1048576, 27);
      await wait(60);
      check(icons.children.length === 3 && icons.offsetWidth === strip.offsetWidth &&
        icons.offsetHeight === strip.offsetHeight && (strip.offsetWidth > strip.offsetHeight) === top, edge + " sizing");
      strip.dispatchEvent(new PointerEvent("pointerenter"));
      icons.children[1].dispatchEvent(new PointerEvent("pointerenter"));
      await wait(350);
      const rows = [...panel.querySelectorAll<HTMLElement>(".trend-card div")].filter(row => row.offsetWidth);
      check(rows.map(r => r.dataset.metric).join() === "cpu,mem,down" && rows[1].classList.contains("active") &&
        rows[0].innerText.includes("27%"), "Incorrect readings");
      const down = rows[2].querySelector<HTMLElement>("strong[data-direction=down]")!;
      const up = rows[2].querySelector<HTMLElement>("strong[data-direction=up]")!;
      const lines = rows[2].querySelectorAll<SVGPathElement>("svg path[data-direction]");
      check(down.textContent === "1.00 MB/s" && up.textContent === "49.8 KB/s" &&
        down.offsetHeight && up.offsetHeight && down.getBoundingClientRect().bottom <= up.getBoundingClientRect().top,
        edge + " combined speeds missing or overlapping");
      check(lines.length === 2 && lines[0].ownerSVGElement === lines[1].ownerSVGElement &&
        lines[0].ownerSVGElement!.getBoundingClientRect().width && lines[0].getAttribute("d") && lines[1].getAttribute("d") &&
        lines[0].getAttribute("d") !== lines[1].getAttribute("d") && getComputedStyle(lines[0]).stroke !== getComputedStyle(lines[1]).stroke,
        edge + " speed traces not distinguishable");
      await fixture.publish(0, 1073741823);
      check(up.textContent === "0 B/s" && down.textContent === "1024.00 MB/s" &&
        [up, down].every(el => el.scrollWidth <= el.clientWidth + 1), edge + " speed update or overflow");
      check(fixture.sizes.at(-1)?.side?.[3] === (top ? 6 : 12) && panel.clientWidth === panel.scrollWidth, "Panel geometry");
      check(panel.querySelectorAll(".app-pin").length === 2 && !panel.querySelector(".hover-unread"), "overview apps");
      if (top) check(rows.every(r => r.offsetTop === rows[0].offsetTop) && panel.offsetHeight <= 150, "Oversized notch");
      check(panel.querySelector(".island-dismiss svg")!.getBoundingClientRect().height <= 16, "Oversized close glyph");
      window.dispatchEvent(new KeyboardEvent("keydown", {key:"Escape"}));
      await fixture.notify("隐藏标题", "windows", "日历", "隐藏正文");
      await fixture.notify("第二条", "windows", "日历", "隐藏正文");
      check(strip.dataset.unread === "2" && panel.textContent?.includes("2 条未读") &&
        !panel.textContent.includes("隐藏") && !panel.textContent.includes("第二条"), "Banner privacy or count");
      click(".island-dismiss");
      const hover = async () => {
        strip.dispatchEvent(new PointerEvent("pointerenter"));
        await wait(350);
      };
      await hover();
      check(panel.querySelector(".hover-unread")?.textContent?.includes("2 条未读") &&
        !panel.textContent?.includes("隐藏") && !panel.textContent?.includes("第二条"), "Hover privacy");
      await fixture.preferences({privatePreviews:false});
      const unread = panel.querySelectorAll(".hover-unread .inbox-entry");
      check(unread[0]?.textContent?.includes("第二条") && unread[0]?.textContent?.includes("隐藏正文") &&
        unread[1]?.textContent?.includes("隐藏标题"), "Unread list order");
      strip.dispatchEvent(new PointerEvent("pointerleave"));
      await wait(410);
      check(!panel.childElementCount && strip.dataset.unread === "2", "Hover marked read");
      await hover();
      await fixture.notify("更新预览", "windows", "邮件", "新消息");
      check(panel.querySelector(".hover-unread")?.textContent?.includes("更新预览") &&
        panel.querySelector(".trend-card") && strip.dataset.unread === "3", "Live hover notice missing");
      await fixture.preferences({mutedSources:["windows:邮件"]});
      check(!panel.textContent?.includes("更新预览") && panel.textContent?.includes("第二条") &&
        strip.dataset.unread === "2", "Muted source stayed visible");
      click(".hover-unread .inbox-entry");
      check(strip.dataset.unread === "1" && panel.textContent?.includes("隐藏正文"), "History or single read missing");
      click(".history-back");
      click(".open-history");
      check(strip.dataset.unread === "0", "All history did not mark read");
      await fixture.input("dismiss");
      await fixture.preferences({privatePreviews:true});
      await fixture.notify("第三条", "windows", "日历");
      check(panel.textContent?.includes("1 条未读") && !panel.querySelector(".stacked"), "Read entries counted");
      click(".island-dismiss");
      check(root.classList.contains("has-unread"), "Dismissal lost unread count");
      await fixture.preferences({mutedSources:["windows:日历"]});
      check(!root.classList.contains("has-unread"), "Muted badge remained");
      await fixture.input("toggle");
      await wait(120);
      check(!panel.textContent?.includes("隐藏正文") && panel.querySelectorAll(".app-pin").length === 2, "Recent privacy or pins");
      check(panel.querySelectorAll(".island-tools button[aria-label][title] svg").length === 3 &&
        panel.querySelectorAll(".island-tools button span").length === 3, "Tool icons or labels missing");
      const pin = panel.querySelector<HTMLElement>(".app-pin")!;
      if (!top) check([...panel.querySelectorAll(".app-pin .pin-art")].every(el =>
        getComputedStyle(el).backgroundColor === "rgba(0, 0, 0, 0)" && getComputedStyle(el).boxShadow === "none"),
        "Dock added a second tile behind an app");
      pin.dispatchEvent(new MouseEvent("contextmenu", {bubbles:true, cancelable:true}));
      await wait(40);
      check(fixture.menus.at(-1) === "dark.exe", "App menu");
      pin.click();
      await wait(60);
      check(fixture.opened.at(-1) === "dark.exe" && !panel.childElementCount, "App activation");
      await fixture.preferences({islandStyle:"classic", hoverApps:false, hoverTrends:true});
      await wait(50);
      check(icons.offsetWidth && !strip.querySelector<HTMLElement>(".ov-grid")!.offsetWidth &&
        document.body.dataset.islandStyle === (top ? "notch" : "dock"), "Legacy preference restored classic layout");
      await fixture.publish(1024, 2048);
      strip.dispatchEvent(new PointerEvent("pointerenter"));
      await wait(520);
      const speed = panel.querySelector<HTMLElement>(".trend-card [data-metric=down]")!;
      check(speed.querySelector('[data-direction=up]')?.textContent === "1.0 KB/s" &&
        speed.querySelector('[data-direction=down]')?.textContent === "2.0 KB/s" &&
        speed.querySelectorAll("svg path").length === 2, edge + " legacy config lost combined speeds");
      window.dispatchEvent(new KeyboardEvent("keydown", {key:"Escape"}));
      await fixture.preferences({desktop:false});
      await wait(50);
      check(!icons.offsetWidth && !document.body.classList.contains("compact"), "Taskbar reset");
    }
  } finally {
    await fixture.island(false);
  }
  return "top/left/right, combined speeds, unread, privacy, pins, migrated settings, taskbar";
}

export async function checkSmartIsland() {
  const strip = document.querySelector<HTMLElement>(".ov-strip")!;
  const root = document.querySelector<HTMLElement>("#root")!;
  const panel = document.querySelector<HTMLElement>(".island-panel")!;
  const wait = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));
  const check = (ok: unknown, reason: string) => { if (!ok) throw new Error(reason); };
  const retracted = () => root.classList.contains("retracted");
  const dismiss = () => panel.querySelector<HTMLButtonElement>(".island-dismiss")!.click();
  try {
    await fixture.island(true, "top", 1800);
    await fixture.singleTask("请求模型", 10000);
    const normal = strip.offsetWidth;
    const animated = !matchMedia("(prefers-reduced-motion: reduce)").matches;
    check(strip.getAnimations().some(a => a.id === "strip-reveal") === animated, "motion policy");
    const requests = fixture.sizes.length;
    for (const phase of ["编辑代码","压缩","分析代码","请求模型"]) await fixture.singleTask(phase, 11000);
    check(strip.offsetWidth === normal && fixture.sizes.length === requests, "phase jitter");
    await fixture.singleTask("正在执行测试", 12000);
    const peak = strip.offsetWidth;
    check(peak > normal, "long phase clipped");
    await fixture.singleTask("分析代码", 15000);
    await wait(330);
    check(strip.offsetWidth === peak, "early shrink");
    await fixture.singleTask("正在执行测试", 15500);
    await fixture.singleTask("编辑代码", 16000);
    await wait(2100);
    check(strip.offsetWidth === normal, "width did not settle");
    await fixture.tasks("done", "done");
    await fixture.island(false);
    for (const edge of ["top", "left", "right"]) {
      await fixture.island(true, edge);
      await fixture.preferences({windowsNotifications:false, islandOptions:{smartHide:"1",wechat:"1"}});
      await fixture.overlap(true);
      await fixture.overlap(false);
      await wait(300);
      check(!retracted(), edge + " transient overlap");
      await fixture.overlap(true);
      await wait(310);
      check(retracted() && Math.min(strip.offsetWidth,strip.offsetHeight) === 6, edge + " overlap");
      root.dispatchEvent(new PointerEvent("pointerenter"));
      check(!retracted(), edge + " pointer wake");
      root.dispatchEvent(new PointerEvent("pointerleave"));
      await wait(300);
      check(retracted(), edge + " leave");
      await fixture.notify("不应显示", "windows", "企业微信", "不相关消息");
      check(retracted() && !panel.childElementCount, edge + " wrong source");
      await fixture.notify("小林", "windows", "Weixin", "文件发给你了");
      await wait(50);
      check(!retracted() && panel.querySelector("[data-wechat]") &&
        panel.innerText.includes("小林") && panel.innerText.includes("文件发给你了"), edge + " WeChat");
      await fixture.notify("小林", "windows", "Weixin", "第二条消息");
      check(panel.innerText.includes("2 条未读") && panel.innerText.includes("第二条消息"), edge + " group");
      await fixture.preferences({privatePreviews:true});
      check(!panel.innerText.includes("小林") && !panel.innerText.includes("第二条消息"), edge + " privacy");
      dismiss();
      await wait(310);
      check(retracted(), edge + " after banner");
      await fixture.overlap(false);
      check(!retracted(), edge + " move away");
      await fixture.preferences({islandOptions:{smartHide:"0",wechat:"0"},windowsNotifications:true});
      await fixture.overlap(true);
      await fixture.notify("静音", "windows", "微信");
      await wait(310);
      check(!retracted() && !panel.childElementCount, edge + " disabled");
      await fixture.island(false);
    }
    return "phase stability, shrink, top/left/right caption avoidance, WeChat grouping/privacy";
  } finally {
    await fixture.island(false);
  }
}

export async function checkTopNotch() {
  const strip = document.querySelector<HTMLElement>(".ov-strip")!;
  const panel = document.querySelector<HTMLElement>(".island-panel")!;
  const label = strip.querySelector<HTMLElement>(".compiler strong")!;
  const orbit = strip.querySelector<HTMLElement>(".compiler .task-orbit")!;
  const timer = strip.querySelector<HTMLElement>(".compiler time")!;
  const wait = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));
  const rect = () => strip.getBoundingClientRect();
  const latest = () => fixture.sizes.at(-1)!;
  const results = [];
  const { playing } = fixture;
  try {
    fixture.playing = false;
    const check = (ok: unknown, why: string) => {
      if (!ok) throw new Error("top strip " + why);
    };
    await fixture.island(true, "top", 5000, [], ["cpu","mem","net-up","net-down","fan-rpm","cpu-temp"]);
    await fixture.preferences({islandOptions:{errors:"0"}});
    await fixture.publish(1048576, 12345678, 26);
    await wait(80);
    const idle = rect().width;
    await fixture.singleTask("分析中", 414000);
    await wait(420);
    const s = rect();
    const style = getComputedStyle(strip);
    const lowerRadius = "19px";
    check(style.borderTopLeftRadius === "0px" && style.borderTopRightRadius === "0px" &&
      style.borderBottomLeftRadius === lowerRadius && style.borderBottomRightRadius === lowerRadius,
      "flat top and rounded lower corners");
    const left = orbit.getBoundingClientRect().left - s.left - 3;
    const right = s.right - timer.getBoundingClientRect().right;
    check(label.querySelector(".phase-project")?.textContent === "Sysora" &&
      label.scrollWidth === label.clientWidth && label.clientWidth > 0 && s.width < 280 &&
      Math.min(left,right) >= 10 && Math.max(left,right) <= 12 && Math.abs(left-right) <= 1 &&
      latest().width === s.width, "spacing");
    const count = fixture.sizes.length;
    await fixture.singleTask("分析中", 425000);
    await wait(80);
    check(fixture.sizes.length === count, "timer resize");
    strip.dispatchEvent(new PointerEvent("pointerenter"));
    await wait(600);
    check(panel.dataset.view === "overview" && latest().side?.[0] === s.width &&
      rect().left === s.left && strip.dataset.activity === "coding", "hover");
    await fixture.singleTask("执行测试", 7410000, "VeryLongProjectNameForTesting", "Claude Code");
    await wait(80);
    const project = label.querySelector<HTMLElement>(".phase-project")!;
    check(project.scrollWidth > project.clientWidth && project.clientWidth > 0 &&
      label.clientWidth === label.scrollWidth && timer.clientWidth === timer.scrollWidth &&
      rect().width > s.width, "long project should give way to phase and timer");
    await fixture.singleTask("分析中", null, "");
    await wait(80);
    const short = rect();
    const start = orbit.getBoundingClientRect().left - short.left - 3;
    const end = short.right - timer.getBoundingClientRect().right;
    check(short.width < s.width && Math.min(start,end) >= 10 && Math.max(start,end) <= 12 &&
      Math.abs(start-end) <= 1 && latest().side?.[0] === short.width, "stale hover padding");
    await fixture.input("dismiss");
    await wait(80);
    check(rect().width === short.width && rect().left === short.left &&
      latest().width === short.width, "width jumped on dismissal");
    await fixture.singleTask("分析中", 425000);
    strip.dispatchEvent(new PointerEvent("pointerenter"));
    await wait(600);
    await fixture.notify("消息", "windows", "日历");
    await wait(80);
    const bell = strip.querySelector<HTMLElement>(".unread-inbox");
    check(label.clientWidth === label.scrollWidth && latest().side?.[0] === rect().width &&
      (!bell || timer.getBoundingClientRect().right + 6 < bell.getBoundingClientRect().left), "badge");
    await fixture.input("dismiss");
    await wait(100);
    const normal = rect().width;
    await fixture.singleTask("正在执行测试", 7849000);
    await wait(420);
    check(rect().width > normal && label.clientWidth === label.scrollWidth &&
      timer.clientWidth === timer.scrollWidth, "new phase and long timer");
    await fixture.input("toggle");
    await wait(100);
    check(!strip.dataset.activity && rect().width >= idle, "restore metrics");
    await fixture.input("dismiss");
    await fixture.tasks("done", "done");
    await wait(120);
    check(rect().width === idle && !strip.dataset.activity, "idle");
    await fixture.preferences({islandOptions:{dynamic:"0",errors:"0"}});
    await fixture.singleTask("分析中", 414000);
    await wait(80);
    check(rect().width === idle, "fixed width");
    results.push({width:s.width, left, right});
    await fixture.island(false);
    return results;
  } finally {
    fixture.playing = playing;
    await fixture.island(false);
  }
}

/** With a simulated player, verify priority, stable hit areas and reduced motion. */
export async function checkIslandActivity() {
  const wait = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));
  const strip = document.querySelector<HTMLElement>(".ov-strip")!;
  const activity = strip.querySelector<HTMLElement>(".strip-activity")!;
  const panel = document.querySelector<HTMLElement>(".island-panel")!;
  const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const { mediaTitle, mediaCover, playing } = fixture;
  const results = [];
  try {
    for (const edge of ["top", "left", "right"]) {
      const check = (ok: unknown, why: string) => {
        if (!ok) throw new Error([edge, why].join(" "));
      };
      fixture.playing = true;
      fixture.mediaTitle = mediaTitle.repeat(20);
      fixture.mediaCover = "/brands/codex.svg";
      await fixture.island(true, edge, 5000, ["dark.exe", "light.exe", "solid.exe"]);

      await wait(240);
      check(strip.dataset.activity === "music" && activity.querySelector("strong")?.textContent === fixture.mediaTitle &&
        activity.querySelector("img") && activity.scrollWidth <= activity.clientWidth + 1 &&
        activity.scrollHeight <= activity.clientHeight + 1, "music layout");
      const size = fixture.sizes.at(-1);
      await fixture.preferences({islandOptions:{errors:"0"}});
      await fixture.tasks();
      await wait(80);
      check(activity.hasAttribute("data-waiting") && strip.dataset.activity==="dual" && activity.querySelector(".compiler strong")?.textContent === "Claude Code" &&
        activity.querySelector("time")?.textContent === "待确认", "waiting priority");
      await fixture.tasks("running","done");
      await wait(80);
      check(strip.dataset.activity === "dual" && activity.querySelector(".compiler strong")?.textContent === "Codex · 运行中" &&
        activity.querySelector("time")?.textContent?.startsWith("1:3"), "coding priority");
      await fixture.tasks("done","done");
      await wait(80);
      check(strip.dataset.activity === "music" && fixture.sizes.at(-1)?.width===size?.width && fixture.sizes.at(-1)?.height===size?.height, "restore dimensions");
      await fixture.input("toggle");
      await wait(50);
      check(!strip.dataset.activity && (panel.getAnimations().length > 0) === !reduced, "panel motion");
      await wait(340);
      const pins = [...panel.querySelectorAll<HTMLElement>(".app-pin")];
      const rect = pins[1].getBoundingClientRect();
      const grid = panel.querySelector<HTMLElement>(".app-grid")!;
      pins[1].dispatchEvent(new PointerEvent("pointermove", {
        clientX: rect.x + rect.width / 2, clientY: rect.y + rect.height / 2, bubbles: true,
      }));
      await wait(240);
      const width = (pin: HTMLElement) => pin.querySelector(".pin-art")!.getBoundingClientRect().width;
      check(reduced ? width(pins[1]) === rect.width :
        width(pins[1]) > width(pins[0]) && width(pins[0]) > rect.width, "distance zoom");
      check(pins[1].getBoundingClientRect().width === rect.width &&
        grid.getBoundingClientRect().top <= pins[1].querySelector(".pin-art")!.getBoundingClientRect().top,
        "fixed hit area and unclipped artwork");
      grid.dispatchEvent(new PointerEvent("pointerleave"));
      await wait(200);
      check(width(pins[1]) === rect.width, "zoom reset");
      await fixture.island(false);
      check(!strip.dataset.activity && !activity.textContent, "taskbar cleanup");
      results.push(edge);
    }
    await fixture.island(true, "top");
    await fixture.preferences({islandOptions:{errors:"0"}});
    await fixture.tasks();
    await fixture.tasks("done", "done");
    await wait(80);
    if (strip.dataset.activity !== "music") throw new Error("Completed tasks still visible");
    fixture.playing = false;
    await wait(1550);
    if (strip.dataset.activity) throw new Error("Paused session masked metrics");
    return results;
  } finally {
    Object.assign(fixture, { playing, mediaTitle, mediaCover });
    await fixture.island(false);
  }
}

export async function checkCodexReplies() {
  const panel = document.querySelector<HTMLElement>(".island-panel")!;
  const click = (key: string) => panel.querySelector<HTMLButtonElement>(key)!.click();
  const wait = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));
  const results: string[] = [];
  try {
    for (const edge of ["top", "left", "right"]) {
      await fixture.island(true, edge);
      await fixture.preferences({ windowsNotifications: false });
      await fixture.codingNotice("**第一轮回复**，已完成检查。");
      await fixture.codingNotice("第二轮回复，修复了 [通知列表](C:/demo/project)。\n" + "长消息".repeat(200) + "结尾");
      if (!panel.querySelector(".notice-open .reply-excerpt")?.textContent?.startsWith("第二轮回复") ||
          !panel.querySelector(".notice-count")?.textContent?.startsWith("2 条")) throw new Error("Missing banner excerpt");
      click(".island-dismiss");
      document.querySelector(".ov-strip")!.dispatchEvent(new PointerEvent("pointerenter"));
      await wait(340);
      if (!panel.querySelector(".hover-unread .reply-excerpt")?.textContent?.startsWith("第二轮回复")) throw new Error("Hover excerpt");
      await fixture.preferences({ privatePreviews: true });
      if (panel.textContent?.includes("第二轮回复")) throw new Error("Private hover");
      await fixture.preferences({ privatePreviews: false });
      click(".hover-unread .inbox-entry");
      if (!panel.querySelector(".tools-card")) throw new Error("Coding notification did not open tasks");
      click('[aria-label="返回通知中心"]');
      if (!panel.querySelector(".detailed .reply-excerpt")?.textContent?.endsWith("结尾")) throw new Error("Hover detail");
      await fixture.input("dismiss");
      await fixture.input("toggle");
      await wait(390);
      const recent = panel.querySelectorAll<HTMLElement>(".recent-open .reply-excerpt");
      if (recent.length !== 2 || !recent[0].innerText.startsWith("第二轮回复，修复了 通知列表") ||
          !recent[1].innerText.startsWith("第一轮回复") || panel.innerText.includes("本轮回复已完成") ||
          recent[0].clientHeight > 31 || recent[0].clientHeight < 14) throw new Error("Missing excerpts " + edge);
      click(".recent-open");
      if (!panel.querySelector(".tools-card")) throw new Error("Coding notification did not open tasks");
      click('[aria-label="返回通知中心"]');
      const list = panel.querySelector<HTMLElement>(".recent-list")!;
      if (!panel.querySelector(".detailed .reply-excerpt")?.textContent?.endsWith("结尾") ||
          !panel.querySelector(".detailed .notice-launch") || list.scrollWidth > list.clientWidth) {
        throw new Error("Reply detail or link missing " + edge);
      }
      const detail = list.querySelector<HTMLElement>(".detailed")!;
      const copy = detail.querySelector<HTMLElement>(".notice-copy")!;
      if (detail.offsetHeight > list.clientHeight || copy.scrollHeight <= copy.clientHeight)
        throw new Error("Reply layout " + [edge, detail.offsetHeight, list.clientHeight, copy.scrollHeight, copy.clientHeight]);
      copy.scrollTop = copy.scrollHeight;
      const readingAt = copy.scrollTop;
      click(".detailed .notice-primary");
      if (!panel.querySelector(".tools-card")) throw new Error("History card did not open tasks");
      click('[aria-label="返回通知中心"]');
      if (!readingAt || panel.querySelector(".detailed .notice-copy")?.scrollTop !== readingAt)
        throw new Error("Reply reading position lost " + edge);
      const restored = panel.querySelector<HTMLElement>(".detailed")!;
      const reminder = restored.querySelector<HTMLSelectElement>(".reminder-picker select")!;
      reminder.value = "custom";
      reminder.dispatchEvent(new Event("change"));
      const bounds = restored.getBoundingClientRect();
      const controls = restored.querySelector<HTMLElement>(".notice-actions")!.getBoundingClientRect();
      const body = restored.querySelector<HTMLElement>(".notice-copy")!.getBoundingClientRect();
      if (!restored.querySelector(".reminder-picker input") || body.bottom > controls.top ||
          controls.bottom > bounds.bottom || restored.scrollWidth > restored.clientWidth) {
        throw new Error("Custom reminder clipped or overlapping reply " + edge);
      }
      click(".history-back");
      await fixture.preferences({ privatePreviews: true });
      if (panel.textContent?.includes("回复，") || panel.querySelector(".reply-excerpt")) throw new Error("Private recent");
      click(".open-history");
      if (panel.querySelectorAll(".reply-excerpt").length !== 2) throw new Error("Missing private history");
      await fixture.input("dismiss");
      await fixture.codingNotice("私密摘录");
      if (panel.textContent?.includes("私密摘录")) throw new Error("Private banner");
      click(".island-dismiss");
      await fixture.input("toggle");
      await fixture.preferences({ privatePreviews: false });
      await fixture.codingNotice();
      if (!panel.querySelector(".recent-open")?.textContent?.includes("未提供回复正文")) throw new Error("Missing fallback");
      await fixture.island(false);
      await fixture.island(true, edge);

      const toast = () => fixture.notify("会话标题", "windows", "ChatGPT", "系统简讯");
      if (edge === "left") await toast();
      await fixture.codingNotice("**配对后的正文**");
      if (edge === "top") await toast();
      if (!panel.querySelector(".notice-open .reply-excerpt")?.textContent?.includes("配对后的正文")) throw new Error("Merged banner");
      click(".notice-open");
      if (!panel.querySelector(".tools-card")) throw new Error("Coding notification did not open tasks");
      click('[aria-label="返回通知中心"]');
      if (edge === "right") await toast();
      if (panel.querySelectorAll(".notice-row").length !== 1 ||
          !panel.querySelector(".detailed")?.textContent?.includes("会话标题") ||
          !panel.querySelector(".detailed .reply-excerpt")?.textContent?.includes("配对后的正文")) throw new Error("Merged detail");
      click(".history-back");
      await fixture.preferences({ privatePreviews: true });
      if (/会话标题|配对后的正文|系统简讯/.test(panel.textContent ?? "")) throw new Error("Merged privacy");
      await fixture.preferences({ privatePreviews: false });
      // The programming feed stays enabled, so the merged preview returns with privacy off.
      if (!panel.querySelector(".recent-open")?.textContent?.includes("配对后的正文")) {
        throw new Error("Missing merged coding preview after privacy reset " + edge + " " + panel.textContent);
      }
      await fixture.island(false);
      results.push(edge);
    }
    return results;
  } finally {
    await fixture.island(false);
  }
}

export async function checkIslandEnhancements() {
  const wait = (ms:number) => new Promise(resolve=>setTimeout(resolve,ms));
  const strip = document.querySelector<HTMLElement>(".ov-strip")!;
  const panel = document.querySelector<HTMLElement>(".island-panel")!;
  const enter = () => strip.dispatchEvent(new PointerEvent("pointerenter"));
  const click = (key:string) => panel.querySelector<HTMLButtonElement>(key)!.click();
  const {playing, mediaCover, canSeek} = fixture;
  try {
    for (const edge of ["top","left","right"]) {
      const check = (condition:unknown, message:string) => {
        if (!condition) throw new Error(edge + " " + message);
      };
      fixture.playing = fixture.canSeek = true;
      fixture.mediaCover = "/app-icon.png";
      fixture.previews.length = fixture.seeks.length = 0;
      await fixture.island(true,edge);
      const order = ["coding","music","apps","unread"];
      await fixture.preferences({musicSpectrum:true,dockPreview:true,overviewSections:order,islandOptions:{errors:"0"}});
      await fixture.tasks();
      enter();
      await wait(590);
      await fixture.notify("未读提醒","windows","系统");
      const sections = [...panel.querySelectorAll<HTMLElement>("[data-section]")].map(node=>node.dataset.section);
      check(order.join()===sections.join() && !panel.querySelector(".trend-card"),"order");
      check(panel.scrollWidth===panel.clientWidth && panel.querySelector(".summary-open")?.textContent?.includes("等待确认"),"summary");
      const player = panel.querySelector<HTMLElement>(".mini-player")!;
      check(player.style.getPropertyValue("--art-color"),"cover tint");
      check(!!player.querySelector(".player-spectrum.live")!==matchMedia("(prefers-reduced-motion: reduce)").matches,"spectrum");
      const seek = player.querySelector<HTMLInputElement>(".player-time input")!;
      seek.value = "110.5";
      seek.dispatchEvent(new Event("input"));
      await wait(1150);
      check(seek.value==="110.5" && fixture.seeks.length===0,"drag without commit");
      fixture.canSeek=false;
      seek.dispatchEvent(new Event("change"));
      await wait(350);
      check(fixture.seeks.join()==="110.5" && seek.disabled,"seek and read only");
      const pin = panel.querySelector<HTMLElement>('[data-pin="dark.exe"]')!;
      const hover = () => pin.dispatchEvent(new PointerEvent("pointerover",{bubbles:true}));
      hover();
      await wait(500);
      check(fixture.previews.at(-1)==="dark.exe" && panel.querySelectorAll(".dock-peek div button").length===2
        && panel.querySelector(".dock-peek")?.textContent?.includes("文档窗口"),"multiple previews");
      pin.dispatchEvent(new PointerEvent("pointerout",{bubbles:true}));
      await wait(50);
      check(fixture.previews.at(-1)==="" && !panel.querySelector(".dock-peek"),"preview release");
      await fixture.preferences({privatePreviews:true});
      hover();
      await wait(500);
      check(fixture.previews.length===2 && panel.querySelector<HTMLDivElement>(".dock-peek div")?.hidden,"privacy");
      check(panel.querySelectorAll(".summary-open").length===2 &&
        panel.querySelector(".summary-open:nth-child(2) .task-project")?.textContent==="已隐藏项目","private project names");
      click(".summary-open:nth-child(2)");
      await wait(80);
      check(fixture.codingLinks.at(-1)==="task-110001","jump to session");
      await fixture.input("toggle");
      click(".tool-coding");
      click(".coding-tabs button:nth-child(2)");
      check(panel.querySelectorAll(".coding-task[data-state=waiting]").length===1 && panel.querySelectorAll(".coding-task").length===1,"waiting filter");
      await fixture.island(false);
    }
  } finally {
    Object.assign(fixture,{playing,mediaCover,canSeek});
    await fixture.island(false);
  }
}
