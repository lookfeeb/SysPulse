import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { IslandApp, OverlayConfig } from "@/bindings";
import "./island.css";

const HISTORY_LIMIT = 100;
const NOTICE_MS = 4800;
const noticeTime = new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit" });

interface Notice {
  kind: "windows" | "coding" | "preview";
  source: string;
  title: string;
  body: string;
  at: number;
}

function sameSource(a: Notice, b: Notice) {
  return a.kind === b.kind && a.source === b.source;
}

function element<K extends keyof HTMLElementTagNameMap>(tag: K, cls: string, text = "") {
  const node = document.createElement(tag);
  node.className = cls;
  node.textContent = text;
  return node;
}

function button(cls: string, text: string, action: () => void) {
  const node = element("button", cls, text);
  node.type = "button";
  node.onclick = action;
  return node;
}

const paths = {
  back: "M15 4.5 7.5 12l7.5 7.5",
  close: "M6 6l12 12M18 6 6 18",
  settings: "M9.5 4 10 2h4l.5 2 2 1.2 2.1-.6 2 3.5-1.6 1.5v4.8l1.6 1.5-2 3.5-2.1-.6-2 1.2-.5 2h-4l-.5-2-2-1.2-2.1.6-2-3.5L5 14.4V9.6L3.4 8.1l2-3.5 2.1.6Z M15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 0 1 7 0Z",
  bell: "M5.5 10a6.5 6.5 0 0 1 13 0v2c0 3 2 3 2 5H3.5c0-2 2-2 2-5z M10 20q2 2 4 0",
  terminal: "m4 6 6 6-6 6m9-1h7",
  check: "m5 12 5 5 9-10",
};

function symbol(name: keyof typeof paths) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  const path = document.createElementNS(svg.namespaceURI, "path");
  path.setAttribute("d", paths[name]);
  svg.append(path);
  return svg;
}

function iconButton(cls: string, label: string, icon: "back" | "close" | "settings", action: () => void) {
  const node = button(cls + " island-control", "", action);
  node.setAttribute("aria-label", label);
  node.append(symbol(icon));
  return node;
}

// Explorer snapshots can be monochrome in either Windows theme. Ignore
// transparent padding and pick a contrasting tile without tinting the logo.
function needsLightTile(img: HTMLImageElement) {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 20;
  const ctx = canvas.getContext("2d");
  if (!ctx) return true;
  ctx.drawImage(img, 0, 0, 20, 20);
  const pixels = ctx.getImageData(0, 0, 20, 20).data;
  let weight = 0;
  let brightness = 0;
  for (let i = 0; i < pixels.length; i += 4) {
    const alpha = pixels[i + 3];
    weight += alpha;
    brightness += alpha * (pixels[i] * .213 + pixels[i + 1] * .715 + pixels[i + 2] * .072);
  }
  return brightness < 145 * weight;
}

export async function installIsland(root: HTMLElement, refit: () => void) {
  const panel = element("section", "island-panel");
  panel.setAttribute("aria-live", "polite");
  root.append(panel);
  let config: OverlayConfig | undefined;
  let mode: "closed" | "apps" | "notice" | "history" = "closed";
  let group: Notice | undefined;
  let appScroll = { pins: 0, notices: 0 };
  let timer = 0;
  let opening: string | undefined;
  let pressing = false;
  let pressedOpenStrip = false;
  let recent: Notice[] = [];
  let queue: Notice[] = [];
  let current: Notice | undefined;
  let apps: IslandApp[] | undefined;
  let pinPress: { id: string; x: number; y: number; moved: boolean } | undefined;
  let appsDirty = false;
  let trayRequest = 0;
  let feedbackTimer = 0;
  let pressReleaseTimer = 0;

  function feedback(text: string) {
    if (!config?.desktop) return;
    if (mode !== "apps") showApps();
    window.clearTimeout(feedbackTimer);
    panel.querySelector(".drop-result")?.remove();
    panel.querySelector(".app-error")?.remove();
    panel.prepend(element("div", "drop-result", text));
    refit();
    feedbackTimer = window.setTimeout(() => {
      panel.querySelector(".drop-result")?.remove();
      if (mode === "apps") refit();
    }, 2200);
  }

  function collapse() {
    window.clearTimeout(timer);
    mode = "closed";
    group = undefined;
    current = undefined;
    pinPress = undefined;
    window.clearTimeout(pressReleaseTimer);
    root.classList.remove("returning");
    panel.replaceChildren();
    document.body.classList.remove("expanded");
    refit();
  }

  function close() {
    if (mode === "notice" && queue.length) {
      display(queue.shift()!);
    } else collapse();
  }

  const dismiss = () => iconButton("island-dismiss", "收起", "close", close);

  function row(n: Notice, count = 1) {
    const node = element("div", "notice-row");
    node.dataset.kind = n.kind;
    const badge = element("span", "notice-mark");
    if (n.kind === "windows") {
      if (/^(calendar|日历)$/i.test(n.source)) {
        const date = new Date(n.at);
        badge.classList.add("calendar");
        badge.append(element("small", "", date.toLocaleDateString("zh-CN", { weekday: "short" })), String(date.getDate()));
      } else {
        badge.append(symbol("bell"));
      }
    } else {
      const done = element("span", "notice-done");
      done.append(symbol("check"));
      const brand = n.kind === "preview" ? "/app-icon.png"
        : n.source === "Codex" ? "/brands/openai.svg"
        : n.source === "Claude Code" ? "/brands/claude.svg" : undefined;
      if (brand) {
        const img = element("img", "");
        img.alt = "";
        img.src = brand;
        badge.classList.add("branded");
        badge.append(img);
      } else {
        badge.append(symbol("terminal"));
      }
      badge.append(done);
    }
    const copy = element("div", "notice-copy");
    const meta = element("div", "notice-meta");
    const time = element("time", "", mode === "notice" && Date.now() - n.at < 60000
      ? "刚刚" : noticeTime.format(n.at));
    time.dateTime = new Date(n.at).toISOString();
    meta.append(element("span", "", n.source));
    if (count > 1) meta.append(element("span", "notice-count", count + " 条"));
    meta.append(time);
    copy.append(meta, element("strong", "", n.title));
    if (n.body && (n.kind !== "coding" || n.body !== "可返回查看结果")) {
      copy.append(element("small", "", n.body));
    }
    node.append(badge, copy);
    return node;
  }

  function display(n: Notice) {
    window.clearTimeout(timer);
    mode = "notice";
    current = n;
    document.body.classList.add("expanded");
    panel.dataset.view = mode;
    const count = recent.filter(item => sameSource(item, n)).length;
    const card = row(n, count);
    const open = button("notice-open", "", () => showHistory(count > 1 ? n : undefined));
    open.append(card);
    // A new surface restarts the entrance even for consecutive notices of the same kind.
    const surface = element("div", "notice-surface");
    surface.dataset.kind = n.kind;
    surface.style.setProperty("--notice-duration", NOTICE_MS + "ms");
    if (count > 1) {
      surface.classList.add("stacked");
      if (count > 2) surface.append(element("div", "notice-sheet deep"));
      surface.append(element("div", "notice-sheet"));
    }
    surface.append(open, dismiss());
    panel.replaceChildren(surface);
    refit();
    if (!matchMedia("(prefers-reduced-motion: reduce)").matches) {
      root.querySelector(".ov-strip")?.animate([
        { boxShadow: "inset 0 0 0 1px #ffffff20" },
        { boxShadow: "inset 0 0 0 1px #aaf9ff, inset 0 0 15px #84e7ff67", offset: .28 },
        { boxShadow: "inset 0 0 0 1px #ffffff20" },
      ], 820);
    }
    timer = window.setTimeout(close, NOTICE_MS);
  }

  function historyItem(n: Notice) {
    const item = row(n);
    const remove = iconButton("notice-remove", "清除该通知", "close", () => {
      recent = recent.filter(entry => entry !== n);
      item.remove();
      if (!recent.length) collapse();
      else if (!panel.querySelector(".notice-row")) showHistory();
      else refit();
    });
    const copy = item.querySelector<HTMLElement>(".notice-copy")!;
    const details = button("notice-details", "", () => {
      const expanded = item.classList.toggle("detailed");
      details.setAttribute("aria-expanded", String(expanded));
      refit();
      if (expanded) item.scrollIntoView({ block: "nearest" });
    });
    details.setAttribute("aria-expanded", "false");
    details.append(copy);
    item.append(details, remove);
    return item;
  }

  function backToApps() {
    showApps();
    const pins = panel.querySelector<HTMLElement>(".app-grid");
    const notices = panel.querySelector<HTMLElement>(".recent-list");
    if (pins) pins.scrollTop = appScroll.pins;
    if (notices) notices.scrollTop = appScroll.notices;
  }

  function showHistory(source?: Notice) {
    // Switching from a group to all notifications stays in the same view.
    if (mode === "apps") {
      appScroll = {
        pins: panel.querySelector<HTMLElement>(".app-grid")?.scrollTop ?? 0,
        notices: panel.querySelector<HTMLElement>(".recent-list")?.scrollTop ?? 0,
      };
    } else if (mode !== "history") {
      appScroll = { pins: 0, notices: 0 };
    }
    window.clearTimeout(timer);
    mode = "history";
    root.classList.remove("has-unread");
    group = source && recent.some(n => sameSource(n, source)) ? source : undefined;
    current = undefined;
    queue = [];
    document.body.classList.add("expanded");
    panel.dataset.view = mode;
    const header = element("header", "recent-heading");
    header.append(
      iconButton("history-back", "返回应用面板", "back", backToApps),
      element("strong", "", group?.source ?? "通知中心"),
    );
    if (group) header.append(button("history-action", "全部", () => showHistory()));
    header.append(button("island-manage history-action", group ? "清除本组" : "清空", () => {
      const selected = group;
      recent = selected ? recent.filter(n => !sameSource(n, selected)) : [];
      if (recent.length) showHistory();
      else collapse();
    }), dismiss());
    const list = element("div", "recent-list");
    list.tabIndex = 0;
    list.setAttribute("role", "region");
    list.setAttribute("aria-label", "最近通知");
    list.append(...recent.filter(n => !group || sameSource(n, group)).map(historyItem));
    panel.replaceChildren(header, list);
    refit();
  }

  async function activate(id: string, node: HTMLButtonElement, menu = false) {
    if (opening) return;
    const session = trayRequest;
    opening = id;
    node.disabled = true;
    try {
      await invoke(menu ? "island_app_menu" : "island_open_app", { id });
      if (!menu && mode === "apps" && session === trayRequest) collapse();
    } catch (error) {
      if (mode !== "apps" || session !== trayRequest) return;
      const code = (error as {code?: string} | null)?.code;
      feedback(code === "NOT_FOUND" ? "应用已退出，请先启动"
        : menu ? "无法调出该应用的托盘菜单" : "暂时无法打开，点击重试");
    } finally {
      opening = undefined;
      node.disabled = false;
    }
  }

  function renderPins(grid: HTMLElement, pins: string[]) {
    grid.replaceChildren();
    for (const id of pins) {
      const app = apps?.find(a => a.id === id);
      const name = app?.name ?? id.replace(/\.exe$/i, "");
      const node = button("app-pin", "", () => {
        if (pinPress?.moved) return;
        if (apps && !app) feedback("应用未运行，请先启动");
        else void activate(id, node);
      });
      node.dataset.pin = id;
      node.addEventListener("contextmenu", e => {
        // Consume even unavailable pins so the overlay menu never takes over.
        e.preventDefault();
        e.stopPropagation();
        if (apps && !app) feedback("应用未运行，请先启动");
        else void activate(id, node, true);
      });
      node.addEventListener("pointerdown", e => {
        if (e.button !== 0) return;
        pinPress = { id, x: e.screenX, y: e.screenY, moved: false };
        if (e.isTrusted) node.setPointerCapture(e.pointerId);
      });
      node.setAttribute("aria-label", app || !apps ? name : name + " · 未运行或不可用");
      // Offline pins must still be draggable back to the notification area.
      node.setAttribute("aria-disabled", String(!!apps && !app));
      const fallback = () => node.replaceChildren(element("span", "pin-letter", name.slice(0, 1).toUpperCase()));
      if (app?.icon) {
        const img = element("img", "");
        img.alt = "";
        img.draggable = false;
        img.onload = () => {
          node.classList.toggle("light-tile", needsLightTile(img));
          // A small tray bitmap should stay at native resolution on high-DPI displays.
          const side = Math.min(img.naturalWidth, img.naturalHeight) / window.devicePixelRatio;
          img.style.maxWidth = img.style.maxHeight = side + "px";
        };
        img.onerror = fallback;
        img.src = app.icon;
        node.append(img);
      } else fallback();
      grid.append(node);
    }
  }

  function recentItem(n: Notice) {
    const item = row(n);
    const open = button("recent-open", "", () => showHistory(n));
    open.append(...item.childNodes);
    item.append(open);
    return item;
  }

  function renderApps() {
    appsDirty = false;
    const heading = element("header", "island-heading");
    const manage = iconButton("island-manage", "设置", "settings", () => {
      collapse();
      void invoke("show_config_window");
    });
    heading.append(element("strong", "", "应用"), manage, dismiss());
    const result = panel.querySelector(".drop-result");
    const card = element("div", "app-card");
    card.append(heading);
    panel.replaceChildren(card);
    if (result) panel.prepend(result);
    const pins = config?.trayPins ?? [];
    if (pins.length === 0) {
      const empty = element("div", "island-empty");
      empty.append(element("span", "drop-plus", "+"), element("span", "", "把托盘图标拖到这里"));
      card.append(empty);
    } else {
      const grid = element("div", "app-grid");
      grid.setAttribute("role", "group");
      grid.setAttribute("aria-label", "固定应用，拖回托盘即可移除");
      renderPins(grid, pins);
      card.append(grid, element("div", "return-hint", "拖回托盘即可移除"));
    }
    if (recent.length) {
      const header = element("header", "recent-heading");
      const center = button("open-history", "最近通知 ›", () => showHistory());
      center.setAttribute("aria-label", "打开通知中心");
      header.append(center);
      header.append(button("island-manage", "清空", () => { recent = []; renderApps(); }));
      const list = element("div", "recent-list");
      list.tabIndex = 0;
      list.setAttribute("role", "region");
      list.setAttribute("aria-label", "最近通知");
      list.append(...recent.map(recentItem));
      panel.append(header, list);
    }
    refit();
  }

  // Keep the pressed DOM node stable until native and DOM releases settle.
  function refreshApps() {
    if (mode !== "apps") return;
    if (pinPress) appsDirty = true;
    else renderApps();
  }

  function showApps() {
    window.clearTimeout(timer);
    mode = "apps";
    root.classList.remove("has-unread");
    group = undefined;
    current = undefined;
    queue = [];
    document.body.classList.add("expanded");
    panel.dataset.view = mode;
    renderApps();
    const request = ++trayRequest;
    const pins = config?.trayPins;
    if (!pins?.length) return;
    void invoke<IslandApp[]>("island_tray_apps").then(data => {
      if (request !== trayRequest || mode !== "apps") return;
      const grid = panel.querySelector<HTMLElement>(".app-grid");
      if (!grid) return;
      apps = data;
      if (pinPress) appsDirty = true;
      else renderPins(grid, pins);
    }).catch(() => {
      if (request !== trayRequest || mode !== "apps") return;
      feedback("无法读取托盘应用");
    });
  }

  function allowed(n: Notice) {
    return config?.desktop && (n.kind === "preview" || (n.kind === "coding" ? config.codingNotifications : config.windowsNotifications));
  }

  function drain() {
    if (!pressing && mode === "closed" && queue.length) display(queue.shift()!);
  }

  await listen<boolean>("island:tray-hover", ({payload}) => {
    root.classList.toggle("tray-hover", !!config?.desktop && payload);
  });
  // The native input hook confirms the release was inside Explorer's tray.
  // Hit-test the original press in CSS pixels, not the final pointer position.
  await listen<[number, number]>("island:return", async ({payload: [x, y]}) => {
    if (!config?.desktop || mode !== "apps") return;
    const target = document.elementFromPoint(x, y)?.closest<HTMLElement>(".app-pin");
    const id = target?.dataset.pin;
    if (!id || !config.trayPins.includes(id) || pinPress?.id !== id) return;
    pinPress.moved = true;
    root.classList.remove("returning");
    try {
      if (await invoke<boolean>("island_unpin_app", { id })) feedback("已取消固定");
    } catch { feedback("移除失败，请重试"); }
  });
  await listen<string>("island:drop", ({payload}) => feedback(payload));
  root.addEventListener("pointermove", e => {
    if (!pinPress || !(e.buttons & 1)) return;
    if (Math.hypot(e.screenX - pinPress.x, e.screenY - pinPress.y) >= 4) {
      pinPress.moved = true;
      root.classList.add("returning");
    }
  });
  root.addEventListener("click", e => {
    // Native release can open the panel before Chromium dispatches this click.
    if (pressedOpenStrip && mode !== "closed" && (e.target as Element).closest(".ov-strip")) close();
    pressedOpenStrip = false;
  });
  root.addEventListener("pointerdown", (e) => {
    pressedOpenStrip = mode !== "closed" && e.button === 0 && !!(e.target as Element).closest(".ov-strip");
    if (mode === "closed" && config?.desktop && e.button === 0) {
      pressing = true;
      if (e.isTrusted) root.setPointerCapture(e.pointerId);
    }
  });
  const release = () => {
    if (pinPress) {
      const ended = pinPress;
      root.classList.remove("returning");
      // Native mouse-up and WebView pointer-up can arrive in either order.
      window.clearTimeout(pressReleaseTimer);
      pressReleaseTimer = window.setTimeout(() => {
        if (pinPress === ended) {
          pinPress = undefined;
          if (appsDirty) refreshApps();
        }
      }, 500);
    }
    if (!pressing) return;
    pressing = false;
    window.setTimeout(drain, 600);
  };
  window.addEventListener("pointerup", release);
  window.addEventListener("pointercancel", release);
  root.addEventListener("lostpointercapture", release);
  root.addEventListener("pointerleave", e => { if (!e.buttons) release(); });
  window.addEventListener("keydown", e => { if (e.key === "Escape" && mode !== "closed") close(); });
  await listen<string>("island:input", ({ payload }) => {
    if (!config?.desktop) return;
    pressing = false;
    if (payload === "toggle") showApps();
    if (payload === "dismiss" && (mode === "apps" || mode === "history")) collapse();
  });
  await listen<Notice>("island:notice", ({ payload }) => {
    const n = { ...payload, at: Date.now() };
    if (!allowed(n)) return;
    if (n.kind === "windows" && recent.some(r => n.at - r.at < 2000 && r.kind === n.kind &&
      r.source === n.source && r.title === n.title && r.body === n.body)) return;
    recent.unshift(n);
    const evicted = recent.length > HISTORY_LIMIT ? recent.pop() : undefined;
    if (mode === "history") {
      const list = panel.querySelector<HTMLElement>(".recent-list")!;
      const offset = list.scrollTop;
      if (!group || sameSource(group, n)) {
        const newest = historyItem(n);
        list.prepend(newest);
        if (offset > 0) list.scrollTop = offset + (newest.nextElementSibling instanceof HTMLElement
          ? newest.nextElementSibling.offsetTop - newest.offsetTop : newest.offsetHeight);
      }
      if (evicted && (!group || sameSource(group, evicted))) list.lastElementChild?.remove();
      if (!list.childElementCount) showHistory();
      else refit();
      return;
    }
    if (mode === "apps") {
      const list = panel.querySelector<HTMLElement>(".recent-list");
      if (!list || pinPress) {
        refreshApps();
        return;
      }
      // Keep the current reading position when browsing older notifications.
      const offset = list.scrollTop;
      const newest = recentItem(n);
      list.prepend(newest);
      if (list.childElementCount > HISTORY_LIMIT) list.lastElementChild?.remove();
      if (offset > 0 && newest.nextElementSibling instanceof HTMLElement) {
        list.scrollTop = offset + newest.nextElementSibling.offsetTop - newest.offsetTop;
      }
      refit();
      return;
    }
    root.classList.add("has-unread");
    // Keep one pending banner per source. An active burst stacks in place
    // without resetting the deadline for other apps waiting their turn.
    if (current && sameSource(current, n) && !queue.length) {
      display(n);
      return;
    }
    const pending = queue.findIndex(item => sameSource(item, n));
    if (pending >= 0) queue[pending] = n;
    else queue = [...queue, n].slice(-5);
    drain();
  });

  return (cfg: OverlayConfig) => {
    config = cfg;
    if (pinPress && !cfg.trayPins?.includes(pinPress.id)) pinPress = undefined;
    recent = recent.filter(allowed);
    if (!recent.length) root.classList.remove("has-unread");
    queue = queue.filter(allowed);
    if (!cfg.desktop) {
      pressing = false;
      root.classList.remove("tray-hover");
    }
    if (!cfg.desktop || (current && !allowed(current))) {
      if (mode !== "closed") collapse();
      drain();
    } else if (mode === "apps") showApps();
    else if (mode === "history") {
      if (recent.length) showHistory(group);
      else collapse();
    } else if (mode === "notice") refit();
  };
}
