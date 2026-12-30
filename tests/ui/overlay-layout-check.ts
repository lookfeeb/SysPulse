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
    const cells = [...root.querySelectorAll<HTMLElement>(".ov-grid > *")];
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
    if (keys === cpuAndTemp) {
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
    const expected = keys === items ? 6 : keys === cpuAndTemp ? 5 : 1;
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
    return results;
  } finally {
    document.body.style.cssText = bodyStyle;
    root.style.cssText = rootStyle;
    await fixture.configure(fixture.items);
  }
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
    const grid = root.querySelector<HTMLElement>(".ov-grid")!;
    const g = grid.getBoundingClientRect();
    const p = panel.getBoundingClientRect();
    verify(expanded() && !!g.width && !!p.width && !!grid.querySelector(".val") &&
      Math.min(g.left, p.left, g.top, p.top) >= -0.5 && Math.max(g.right, p.right) <= width + .5 &&
      Math.max(g.bottom, p.bottom) <= height + .5, edge + " panel clipped");
    verify(edge === "top" ? width > height && g.bottom <= p.top :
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
    verify(controls.length === 3 && !!panel.querySelector(".island-quiet") && Math.abs(left + right - bounds.left - bounds.right) < 1,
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
    verify(getComputedStyle(row).flexDirection === (edge === "top" ? "row" : "column"), edge + " notice direction");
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
    verify(!!next && next !== surface && next.textContent!.includes("连续完成"), "Lost queued animation");
    verify(reduced ? !next.getAnimations({subtree: true}).length :
      next.getAnimations().some(a => a instanceof CSSAnimation && a.animationName === "notice-in"),
      edge + " queued notice motion");
    verify(next.querySelector(".notice-count")?.textContent === "2 条", edge + " missing stack");
    await fixture.notify("其他来源", "windows");
    click(".notice-open");
    checkCard(".recent-heading");
    checkCard(".recent-list .notice-row");
    verify(panel.dataset.view === "history" && panel.querySelectorAll(".notice-row").length === 2 &&
      !panel.textContent?.includes("其他来源"), "Group leaked other sources");
    click(".notice-details");
    verify(!!panel.querySelector(".detailed"), "History did not expand");
    click(".notice-remove");
    verify(panel.querySelectorAll(".notice-row").length === 1, "Remove one failed");
    click(".recent-heading .island-manage");
    verify(panel.textContent?.includes("其他来源") === true, "Group clear lost other sources");
    click(".island-dismiss");
    await wait();
    verify(!expanded() && latest().width === collapsed.width && latest().height === collapsed.height, edge + " notice did not recover");
    result.push(edge + " restored");
  }
  await fixture.island(false);
  await fixture.island(true, "right", 5000, ["dark.exe", "light.exe", "small.exe"]);
  await fixture.input("toggle");
  await wait();
  const icons = [...panel.querySelectorAll<HTMLImageElement>(".app-pin img")];
  await Promise.all(icons.map(img => img.decode()));
  await wait();
  const tiles = icons.map(img => img.parentElement!);
  verify(icons.length === 3 && icons.slice(0, 2).every(img => img.width >= 34 && !img.draggable) &&
    tiles.every(tile => !tile.title && !tile.textContent && !!tile.getAttribute("aria-label")), "Icon-only tray layout");
  verify(tiles[0].classList.contains("light-tile") && !tiles[1].classList.contains("light-tile") &&
    getComputedStyle(tiles[0]).backgroundColor !== getComputedStyle(tiles[1]).backgroundColor, "Tray contrast");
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
  verify(fixture.popupCalls === popupCalls + 1, "Island body menu lost");
  result.push("pin context menu and retry");
  for (const edge of ["right", "left"] as const) {
    await fixture.island(false);
    await fixture.island(true, edge, 5000, undefined, ["net-up", "net-down", "cpu", "cpu-temp", "mem", "fan-rpm"]);
    await fixture.publish(100, 200);
    await fixture.input("toggle");
    await wait();
    const sidePanel = panel.getBoundingClientRect();
    const strip = root.querySelector<HTMLElement>(".ov-strip")!.getBoundingClientRect();
    const centerX = sidePanel.x + sidePanel.width / 2;
    verify(latest().side?.[2] === panel.offsetHeight && sidePanel.height < strip.height &&
      getComputedStyle(root).backgroundColor === "rgba(0, 0, 0, 0)", "Black side panel padding");
    for (const y of [sidePanel.top - 10, sidePanel.bottom + 10]) {
      verify(!root.contains(document.elementFromPoint(centerX, y)), "Invisible side area intercepts input");
    }
    const originalHeight = latest().height;
    await fixture.notify("完成");
    await wait();
    const preview = panel.querySelector<HTMLElement>(".recent-list .notice-row")!;
    checkCard(".recent-heading");
    checkCard(".recent-list .notice-row");
    verify(preview.querySelector(".notice-mark img")?.getBoundingClientRect().width! > 0,
      edge + " missing notification logo");
    verify(latest().height === originalHeight && latest().side?.[2] === panel.offsetHeight &&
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
  click('[data-pin="syspulse.exe"]');
  await wait();
  verify(!expanded() && fixture.opened.at(-1) === "syspulse.exe", "Activation failed");
  await fixture.notify("本轮回复已完成");
  await fixture.notify("<img src=x>", "windows");
  await fixture.notify("<img src=x>", "windows");
  verify(panel.textContent!.includes("本轮回复已完成"), "Queue overwritten");
  click(".island-dismiss");
  verify(panel.textContent!.includes("<img src=x>") && !panel.querySelector("img"), "Notice not escaped");
  verify(!!panel.querySelector(".notice-surface[data-kind=windows] .notice-mark svg") &&
    !panel.querySelector(".notice-done"), "Wrong Windows notice badge");
  click(".notice-open");
  await wait();
  verify(panel.querySelectorAll(".notice-row").length === 2, "Duplicate or missing history");
  click(".recent-heading .island-manage");
  verify(expanded() && !!panel.querySelector(".undo-bar") && !panel.querySelector(".notice-row"), "Clear failed");
  for (let i = 1; i <= 100; i++) await fixture.notify("通知 " + i);
  const list = panel.querySelector<HTMLElement>(".recent-list")!;
  list.focus();
  const hiddenScrollbar = () => getComputedStyle(list).scrollbarWidth === "none" ||
    getComputedStyle(list, "::-webkit-scrollbar").display === "none";
  verify(document.activeElement === list && hiddenScrollbar() && list.offsetWidth === list.clientWidth, "Visible scrollbar on focus");
  list.scrollTop = 400;
  const anchor = list.children[6];
  const before = anchor.getBoundingClientRect().top;
  await fixture.notify("通知 101");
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
      grid.childElementCount === 12 && rowsHeight <= 82 &&
      grid.scrollWidth === grid.clientWidth && history.scrollHeight > history.clientHeight,
      "Unbounded panel on " + edge);
    if (edge !== "top") {
      verify(panel.offsetHeight <= 288 && grid.scrollHeight > grid.clientHeight, "Oversize side panel");
      grid.scrollTop = grid.scrollHeight;
      verify(grid.scrollTop > 0 && history.scrollTop === 0, "Pin scroll affected history");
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
  await fixture.notify("计时测试");
  await wait(5000);
  verify(!expanded() && root.classList.contains("has-unread"), "Missing unread marker on timeout");
  await fixture.input("toggle");
  verify(!root.classList.contains("has-unread"), "Unread marker survived opening");
  click(".recent-open");
  verify(panel.querySelector(".recent-heading strong")?.textContent === "Codex", "Recent card did not open group");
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
  const grid = root.querySelector<HTMLElement>(".ov-grid")!;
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
          return [r.left, r.top, s.left, s.top, s.width, s.height];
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
    verify(find(".notice-mark img") && panel.textContent?.includes("秘密正文"), "Missing app icon or message");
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
    await fixture.preferences({quietIsland:true});
    verify(!panel.children.length, "Pending queue not dropped");
    await fixture.notify("勿扰消息", "coding");
    verify(!panel.children.length, "Quiet mode banner shown");
    await fixture.notify("通知预览", "preview", "SysPulse");
    verify(find(".notice-open")?.textContent?.includes("通知预览"), "Manual preview suppressed");
    await click(".island-dismiss");
    await fixture.input("toggle");
    await wait();
    verify(find(".island-quiet")?.getAttribute("aria-pressed") === "true", "Wrong moon");
    await click(".island-quiet");
    verify(find(".island-quiet")?.getAttribute("aria-pressed") === "false", "Quiet toggle failed");
    await click(".open-history");
    verify(panel.textContent?.includes("静音消息") && panel.textContent.includes("勿扰消息"), "Silent records missing");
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
  const choose = () => find(".island-quiet").dispatchEvent(
    new MouseEvent("contextmenu", {button:2, bubbles:true, cancelable:true}));
  for (const edge of ["top", "left", "right"]) {
    await fixture.island(false);
    await fixture.island(true, edge);
    await fixture.publish(100, 200);
    await fixture.input("toggle");
    await wait(230);
    const {popupCalls} = fixture;
    const height = panel.offsetHeight;
    verify(find(".island-quiet").title.includes("开启勿扰"), "Missing moon help");
    choose();
    verify(find(".quiet-picker").scrollWidth <= find(".quiet-picker").clientWidth &&
      panel.offsetHeight === height && fixture.popupCalls === popupCalls, edge + " duration menu overflow");
    find(".quiet-back").click();
    verify(!!find(".island-quiet"), "Missing back");
    choose();
    find(".quiet-choice").click();
    await wait();
    verify(find(".island-quiet").title.includes("自动恢复"), edge + " missing deadline");
    find(".island-quiet").click();
    await wait();
    verify(find(".island-quiet").getAttribute("aria-pressed") === "false", "Cancel timer");
  }
  const end = Math.ceil(Date.now() / 1000) + 1;
  await fixture.preferences({quietUntil:end, noticeDurationMs:3000});
  verify(find(".island-quiet").getAttribute("aria-pressed") === "true", "Start timer");
  await fixture.notify("静默期间");
  await wait(end * 1000 - Date.now() + 120);
  verify(find(".island-quiet").getAttribute("aria-pressed") === "false", "Timer did not expire");
  await fixture.input("dismiss");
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
  verify(panel.textContent?.includes("同来源下一条"), "Lost queue or restarted countdown");
  find(".island-dismiss").click();
  verify(panel.textContent?.includes("其他来源"), "Wrong queue order");
  find(".island-dismiss").click();
  verify(!panel.children.length, "Muted messages replayed");
  await fixture.island(false);
  return "timer, expiry, early cancel, pause, resume, queue";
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
