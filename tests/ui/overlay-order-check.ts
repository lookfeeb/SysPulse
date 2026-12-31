import { overlayOrderFixture as fixture, pinsFixture } from "./fixtures";
import { useConfigStore } from "../../src/stores/configStore";

/** Run on the General page of ?overlay-order. Events only touch the mock IPC. */
export async function checkOverlayOrder() {
  const original = structuredClone(useConfigStore.getState().config!);
  const results: string[] = [];
  const wait = (ms = 40) => new Promise((resolve) => setTimeout(resolve, ms));
  const order = () => [...document.querySelectorAll<HTMLElement>("[data-order-item]")].map((node) => node.dataset.orderItem!);
  const equal = (actual: unknown, expected: unknown, message: string) => {
    if (JSON.stringify(actual) !== JSON.stringify(expected)) throw new Error(`${message}: ${JSON.stringify(actual)}`);
  };
  const reset = async () => {
    fixture.writes.length = 0;
    fixture.failNext = false;
    fixture.delayMs = 80;
    useConfigStore.getState().set(structuredClone(original));
    await wait(180);
  };
  const point = (index: number) => {
    const rect = document.querySelectorAll("[data-order-item]")[index].getBoundingClientRect();
    return { clientX: rect.left + rect.width / 2, clientY: rect.top + rect.height / 2 };
  };
  const send = (type: string, position: { clientX: number; clientY: number }, target: EventTarget = window, pointerId = 91) => {
    target.dispatchEvent(new PointerEvent(type, { ...position, bubbles: true, cancelable: true, isPrimary: true, pointerType: "mouse", pointerId, button: 0, buttons: type === "pointerup" ? 0 : 1 }));
  };
  const start = (index = 0) => send("pointerdown", point(index), document.querySelectorAll("[data-order-item] button")[index]);
  const ghost = () => Boolean(document.querySelector(".overlay-order-ghost"));
  await reset();
  const initial = order();

  start();
  send("pointerup", { ...point(0), clientX: point(0).clientX + 2 });
  await wait();
  equal(fixture.writes.length, 0, "click/micro movement must not save");
  equal(ghost(), false, "click must not leave a preview");
  results.push("点击和轻微抖动不触发排序");

  start();
  const destination = point(4);
  send("pointermove", destination);
  await wait();
  const moved = [...initial.slice(1, 5), initial[0], ...initial.slice(5)];
  equal(order(), moved, "fast movement destination");
  equal(document.querySelector<HTMLElement>(".overlay-order-placeholder")?.dataset.orderItem, initial[0], "active item identity");
  equal(ghost(), true, "floating preview");
  send("pointermove", destination);
  await wait();
  equal(order(), moved, "stationary pointer must not oscillate");
  equal(fixture.writes.length, 0, "no writes while dragging");
  send("pointerup", destination, window, 92);
  await wait();
  equal(ghost(), true, "another pointer must not finish this drag");
  fixture.delayMs = 250;
  send("pointerup", destination);
  send("pointerup", destination);
  await wait();
  equal(order(), moved, "optimistic order must remain during saving");
  equal(fixture.writes.length, 1, "one write on release");
  equal([...document.querySelectorAll<HTMLButtonElement>("[data-order-item] button")].every((button) => button.getAttribute("aria-disabled") === "true"), true, "disable conflicting edits during saving");
  await wait(300);
  equal(order(), moved, "saved order");
  results.push("快速拖动、高亮、稳定落点、多指隔离、延迟保存和单次写入");

  for (const method of ["pointercancel", "Escape", "outside", "lostpointercapture", "blur"]) {
    await reset();
    start();
    send("pointermove", point(3));
    await wait();
    if (method === "Escape") window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    else if (method === "outside") send("pointerup", { clientX: 0, clientY: 0 });
    else if (method === "blur") window.dispatchEvent(new Event("blur"));
    else send(method, point(3), method === "lostpointercapture" ? document.querySelector("[data-order-container]")! : window);
    await wait();
    equal(order(), initial, `${method} rollback`);
    equal(fixture.writes.length, 0, `${method} must not save`);
    equal(ghost(), false, `${method} preview cleanup`);
  }
  results.push("Esc、拖出区域、指针取消、捕获丢失和失焦均恢复原顺序");

  await reset();
  fixture.failNext = true;
  start();
  const failedDestination = point(2);
  // Release before the next animation frame must still use the final position.
  send("pointerup", failedDestination);
  await wait(180);
  equal(fixture.writes.length, 1, "fast release commit");
  equal(order(), initial, "failed save rollback");
  equal(document.querySelector(".overlay-order-help")?.textContent, "保存失败，已恢复原顺序", "failure feedback");
  results.push("帧间快速松手不丢落点，保存失败提示并回退");

  await reset();
  start();
  send("pointermove", point(2));
  await wait();
  const replacement = structuredClone(original);
  replacement.overlay.items = ["cpu", "mem"];
  useConfigStore.getState().set(replacement);
  await wait();
  send("pointerup", { clientX: 400, clientY: 200 });
  await wait();
  equal(order(), ["cpu", "mem"], "external selection wins over stale drag");
  equal(fixture.writes.length, 0, "external update must cancel drag");
  equal(ghost(), false, "external update preview cleanup");
  results.push("外部配置变化取消旧拖动，不覆盖新配置");
  await reset();
  return results;
}

/** Run once on a fresh General page of ?island-pins&overlay-order. */
export async function checkIslandSettings() {
  const panel = document.querySelector<HTMLElement>(".island-settings")!;
  const config = () => useConfigStore.getState().config!.overlay;
  const check = (ok: unknown, reason: string) => { if (!ok) throw new Error(reason); };
  const click = async (selector: string) => {
    panel.querySelector<HTMLElement>(selector)!.click();
    await new Promise(resolve => setTimeout(resolve, 320));
  };
  const tab = (key: string) => click('[data-node-key="' + key + '"] [role=tab]');
  const toggle = (label: string) => click('[role=switch][aria-label="' + label + '"]');
  const hover = async (key: string) => {
    const name = { off: "不展开", trends: "性能曲线", apps: "应用面板" }[key];
    const choices = panel.querySelectorAll<HTMLElement>(".island-timing label");
    [...choices].find(el => el.textContent === name)!.click();
    await new Promise(resolve => setTimeout(resolve, 320));
  };
  const before = pinsFixture.checks;
  await toggle("双活动分区");
  check(config().islandOptions?.dual === "0", "Dual activity toggle was not persisted");
  await toggle("动态伸缩");
  await click('[aria-label="恢复默认 · 双活动分区"]');
  check(config().islandOptions?.dual === "1" && config().islandOptions?.dynamic === "0",
    "Restoring dual activity changed another preference");
  await click('[aria-label="恢复默认 · 动态伸缩"]');
  await toggle("滚轮调节音量");
  await toggle("边缘自动收纳");
  await hover("trends");
  check(config().hoverTrends && !config().hoverApps, "Expected trends only");
  fixture.failNext = true;
  await hover("apps");
  check(config().hoverTrends && !config().hoverApps, "Failed hover save did not roll back");
  await hover("apps");
  check(!config().hoverTrends && config().hoverApps, "Expected apps only");
  await hover("off");
  check(!config().hoverApps && !config().hoverTrends, "Hover not disabled");
  await tab("system");
  await toggle("硬件异常提醒");
  check(config().hardwareAlerts && panel.querySelector(".alert-thresholds"), "Thresholds missing");
  await tab("appearance");
  check(panel.querySelector(".sample-strip") && panel.querySelector("[data-order-item]"), "Appearance missing");
  const chooseStyle = async (name: string) => {
    [...panel.querySelectorAll<HTMLElement>(".island-look label")].find(el => el.textContent === name)!.click();
    await new Promise(resolve => setTimeout(resolve, 320));
  };
  const items = config().items.join();
  check(panel.querySelectorAll(".island-look .ant-segmented-item").length === 2, "Expected two styles");
  fixture.failNext = true;
  await chooseStyle("自适应");
  check(config().islandStyle === "classic" && panel.querySelector(".sample-strip"), "Style rollback failed");
  await chooseStyle("自适应");
  check(config().islandStyle === "adaptive" && config().anchor === null &&
    panel.querySelector(".sample-icons.notch") && !panel.querySelector(".island-metrics"), "Default notch missing");
  for (const edge of ["left", "top", "right"] as const) {
    await useConfigStore.getState().patch({overlay:{anchor:{edge, monitorX:-1200, monitorY:300, offset:3700}}});
    await new Promise(resolve => setTimeout(resolve, 100));
    const preview = edge === "top" ? "notch" : "dock";
    check(panel.querySelector(".island-look .ant-segmented-item-selected")?.textContent === "自适应" &&
      panel.querySelectorAll(`.appearance-preview[data-edge="${edge}"] .sample-icons.${preview} svg`).length === 3,
      edge + " adaptive preview missing");
  }
  const anchor = JSON.stringify(config().anchor);
  await chooseStyle("经典");
  await chooseStyle("自适应");
  check(JSON.stringify(config().anchor) === anchor && panel.querySelector(".sample-icons.dock"), "Style moved island");
  await chooseStyle("经典");
  check(config().islandStyle === "classic" && config().items.join() === items &&
    panel.querySelector("[data-order-item]"), "Classic settings lost");
  check(pinsFixture.checks === before && !pinsFixture.permissions, "Unexpected takeover check");
  await tab("apps");
  const groups = panel.querySelectorAll(".ant-tabs-tabpane-active .island-group");
  check(groups.length >= 1 && groups[0].querySelector(".island-symbol.apps") && panel.querySelector('[aria-label="运行指示点"]'), "Expected tray management and Dock indicators");
  check(pinsFixture.checks > before && !pinsFixture.scans, "Collapsed pins scanned");
  await click(".island-pins summary");
  check(pinsFixture.scans > 0, "Expanded pins not scanned");
  const scans = pinsFixture.scans;
  await tab("notifications");
  await toggle("同步 Windows 通知");
  check(config().windowsNotifications && pinsFixture.permissions, "Permission was skipped");
  await toggle("接管通知横幅");
  check(panel.textContent?.includes("已关闭 2 项系统横幅"), "Missing takeover result");
  await tab("general");
  const checks = pinsFixture.checks;
  const permissions = pinsFixture.permissions;
  await new Promise(resolve => setTimeout(resolve, 8300));
  check(scans === pinsFixture.scans && checks === pinsFixture.checks && permissions === pinsFixture.permissions,
    "Inactive tab still polling");
  return "hover modes, rollback, thresholds, preview, ordering, tray scan, permissions, idle polling";
}

/** Run on the General page of ?island-pins with simulated tray data. */
export async function checkIslandPins() {
  const wait = (ms = 170) => new Promise(resolve => setTimeout(resolve, ms));
  const check = (ok: unknown, reason: string) => { if (!ok) throw new Error(reason); };
  const order = () => [...document.querySelectorAll<HTMLElement>("[data-pin-id]")].map(e => e.dataset.pinId);
  const click = (selector: string) => document.querySelector<HTMLElement>(selector)!.click();
  const original = ["sysora.exe", "example.exe", "music.exe", "offline.exe"];
  await pinsFixture.replace(original);
  await wait();
  click('.island-tabs [data-node-key="apps"] .ant-tabs-tab-btn');
  await wait();
  const scans = pinsFixture.scans;
  click(".island-pins summary");
  await wait();
  check(pinsFixture.scans > scans && order().join() === original.join(), "Missing pin scan");
  const text = document.querySelector(".island-pin-list")!.textContent!;
  for (const state of ["自身图标", "已隐藏", "仅折叠到 ∧", "未确认隐藏", "未检测到应用"]) {
    check(text.includes(state), "Missing " + state);
  }
  check(document.querySelector('[aria-label="上移 Sysora"]')!.hasAttribute("disabled"), "Up boundary");
  check(document.querySelector('[aria-label="下移 offline"]')!.hasAttribute("disabled"), "Down boundary");
  const keep = (id: string) => document.querySelector<HTMLInputElement>(
    '[data-pin-id="' + id + '.exe"] input[type=checkbox]');
  const state = (id: string) => document.querySelector<HTMLElement>(
    '[data-pin-id="' + id + '.exe"] .island-pin-status')?.dataset.state;
  check(!keep("sysora"), "Own icon must not offer exceptions");
  fixture.failNext = true;
  keep("example")!.click();
  await wait(290);
  check(!keep("example")!.checked && state("example") === "hidden", "Save failure rollback");
  keep("example")!.click();
  await wait(290);
  check(keep("example")!.checked && state("example") === "kept" && state("music") === "folded",
    "Only the selected app should be restored");
  check(!document.querySelector(".island-symbol.apps + .island-row .island-result"), "Stale hidden count");
  click(".island-footer button");
  await wait(290);
  check(keep("example")!.checked && state("music") === "normal", "Global pause lost exception");
  const resume = [...document.querySelectorAll("button")].find(b => b.textContent === "恢复隐藏");
  check(resume, "Missing resume control");
  resume!.click();
  await wait(290);
  check(keep("example")!.checked && state("music") === "folded", "Resume ignored exception");
  keep("example")!.click();
  await wait(290);
  check(state("example") === "hidden", "Hide after removing exception");
  keep("offline")!.click();
  await wait(290);
  check(state("offline") === "kept", "Offline preference");
  const before = pinsFixture.edits;
  click('[aria-label="下移 Sysora"]');
  await wait(25);
  click('[aria-label="取消固定 offline"]');
  await wait();
  check(pinsFixture.edits === before + 1 && order()[1] === "sysora.exe", "Concurrent edits");
  click('[aria-label="上移 Sysora"]');
  await wait();
  check(order().join() === original.join(), "Wrong order");
  pinsFixture.failEdit = true;
  click('[aria-label="取消固定 offline"]');
  await wait();
  check(order().includes("offline.exe"), "Removed on error");
  pinsFixture.failEdit = false;
  click('[aria-label="取消固定 offline"]');
  await wait();
  check(!order().includes("offline.exe"), "Did not remove offline pin");
  check(!useConfigStore.getState().config!.overlay.keepTrayIcons.length, "Unpin left a stale preference");
  pinsFixture.failScan = true;
  click(".island-pins .island-row button");
  await wait();
  check(!!document.querySelector(".island-pins .island-warning") && order().length === 3, "Scan failure");
  pinsFixture.failScan = false;
  click(".island-pins .island-row button");
  await wait();
  check(!document.querySelector(".island-pins .island-warning"), "Scan retry");
  await pinsFixture.replace([...original, ...Array.from({length:8}, (_,i) => "LongName".repeat(20) + i + ".exe")]);
  await wait();
  const list = document.querySelector<HTMLElement>(".island-pin-list")!;
  check(order().length === 12 && list.clientWidth === list.scrollWidth &&
    list.clientHeight <= 272 && list.scrollHeight > list.clientHeight, "Pin list overflow");
  await pinsFixture.replace(["offline.exe"]);
  await wait();
  click('[aria-label="取消固定 offline"]');
  await wait();
  check(!document.querySelector(".island-pins"), "Empty list");
  const closed = pinsFixture.scans;
  await pinsFixture.replace(original);
  await wait();
  check(pinsFixture.scans === closed && !document.querySelector(".island-pin-list"), "Unexpected background scan");
  return "individual tray preference, pause, resume, order, boundaries, duplicate guard, retry, offline, long names, 12 pins, empty";
}
