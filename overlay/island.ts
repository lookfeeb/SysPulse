import { getCurrentWindow } from "@tauri-apps/api/window";
import { iconTile } from "./iconTile";
import { installRetraction } from "./retraction";
import { changeDuration, durations } from "../src/utils/islandSettings";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { IslandApp, OverlayConfig, TrayState } from "@/bindings";
import { isWechat, quietDuringTask, priority, levels, enqueue, noticeDuration, noticePin, showBanner, sourceKey, type Notice } from "./noticePreferences";
import { HISTORY_LIMIT, UNDO_MS, NoticeHistory, matchesFeed, codexCompletion, completionExcerpt, type Feed } from "./noticeHistory";
import "./island.css";
import "./compact.css";
import "./glass.css";
import "./overview.css";
import { createMetricStrip, createTrends, type Reading } from "./trends";
import { installTools, type MusicHover } from "./tools";
import { reminders,reminderPicker } from "./reminders";
import { systemActivity } from "./systemActivity";
import { alerts } from "./insights";
import { enabled, wechatEnabled } from "@/utils/islandOptions";
import { installJobs } from "./jobs";
import { installActivity } from "./activity";
import { installDock, installMotion } from "./motion";
import { overviewSections, type Section } from "@/utils/islandSections";
import { installDockPreview } from "./dockPreview";
import { installSpectrum } from "./music";
import { autoHideScrollbar, el as element, button as makeButton } from "./toolElements";
import { codingIcons, taskSummary, sessionPreview, visibleTasks, type CodingTask } from "./coding";
import { attention, projectPalette } from "./sessionInsights";

import "./material.css";
import "./dock.css";
import "./live.css";

const noticeTime = new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit" });

function sameSource(a: Notice, b: Notice) {
  return a.kind === b.kind && a.source === b.source;
}

function button(cls: string, text: string, action: () => void) {
  return makeButton(text, action, cls);
}

const paths = {
  back: "M15 4.5 7.5 12l7.5 7.5",
  close: "M6 6l12 12M18 6 6 18",
  settings: "M9.5 4 10 2h4l.5 2 2 1.2 2.1-.6 2 3.5-1.6 1.5v4.8l1.6 1.5-2 3.5-2.1-.6-2 1.2-.5 2h-4l-.5-2-2-1.2-2.1.6-2-3.5L5 14.4V9.6L3.4 8.1l2-3.5 2.1.6Z M15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 0 1 7 0Z",
  chat: "M20 11a8 8 0 0 1-8 7H9l-5 3 1.4-5A7 7 0 0 1 3 11a8.5 7.5 0 0 1 17 0ZM8 11h.2m3.8 0h.2m3.8 0h.2",
  bell: "M5.5 10a6.5 6.5 0 0 1 13 0v2c0 3 2 3 2 5H3.5c0-2 2-2 2-5z M10 20q2 2 4 0",
  terminal: "m4 6 6 6-6 6m9-1h7",
  check: "m5 12 5 5 9-10",
  checks: "m2 12 4.5 4.5L16 7m-5 7 2.5 2.5L23 7",
  down: "m6 9 6 6 6-6",
  arrow: "M4 12h16m-7-7 7 7-7 7",
  muted: "M3 3l18 18M6.3 6.3A8 8 0 0 0 5 11c0 3-2 4-2 6h14M10 20q2 2 4 0M9.5 3.5A7 7 0 0 1 19 10v2l1 2",
  clock: "M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0ZM12 6v6l4 2",
  flag: "M5 21V4c5-4 9 4 15 0v11c-6 4-10-4-15 0",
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
  node.title = label;
  node.append(symbol(icon));
  return node;
}

export async function installIsland(root: HTMLElement, refit: () => void) {
  const panel = element("section", "island-panel");
  panel.setAttribute("aria-live", "polite");
  root.append(panel);
  let config: OverlayConfig | undefined;
  let mode: "closed" | "apps" | "notice" | "history" | "hover" | "tools" = "closed";
  const strip = root.querySelector<HTMLElement>(".ov-strip")!;
  const trends = createTrends(iconButton("island-dismiss", "收起", "close", close));
  const metrics = createMetricStrip(trends.card);
  strip.append(metrics);
  const activity = installActivity(root, strip, panel, refit);
  const motion = installMotion(panel);
  const spectrum = installSpectrum(root);
  const clearPreview = installDockPreview(panel, () => !!config?.dockPreview && !config.privatePreviews && config.scene !== "game", collapse);
  const jobs = await installJobs(strip,refit,activity.job,collapse);
  const system = systemActivity(root, refit, activity.system, notify);
  let tasks: CodingTask[] = [];
  const assignColors = projectPalette();
  const summary = taskSummary(() => tasks, collapse, refit, () => tools.showCoding(), () => config);
  type HoverTarget = "music" | "coding" | "inbox" | "overview";
  let pendingHover: string | undefined;
  let preview: ReturnType<typeof sessionPreview> | undefined;
  function refreshSession() {
    if (!preview) return;
    const before = preview.card.offsetHeight;
    preview.refresh(tasks.find(t => t.id === preview?.id),config);
    if (preview.card.offsetHeight !== before) refit();
  }
  const sections = (): Section[] => {
    const focus = panel.dataset.focus;
    return focus === "music" || focus === "coding" ? [focus] : overviewSections(config?.overviewSections);
  };
  function insertSection(key: Section, node: HTMLElement) {
    const order = sections();
    if (!order.includes(key)) return;
    node.dataset.section = key;
    const after = [...panel.children].find(sibling => {
      const item = (sibling as HTMLElement).dataset.section as Section;
      return item && order.indexOf(item) > order.indexOf(key);
    });
    panel.insertBefore(node, after ?? null);
  }
  const inbox = element("button", "unread-inbox");
  inbox.type = "button";
  const countLabel = element("b", "unread-number");
  inbox.append(symbol("bell"), countLabel);
  const secondary = getCurrentWindow().label.startsWith("overlay-screen-");
  const later=reminders(n=>receive({...n,paired:undefined,reminder:true,title:"稍后提醒 · "+n.title.replace(/^稍后提醒 · /,"")}),refit,!secondary);
  let hoverMusic: MusicHover | undefined;
  let hoverTimer = 0;
  let leaveTimer = 0;
  let staleTimer = 0;
  const isOverview = () => mode === "hover" && panel.dataset.view === "overview";
  const pinsVisible = () => mode === "apps" || isOverview();
  function cancelLeave() {
    motion.stay();
    window.clearTimeout(leaveTimer);
  }
  function clearPendingHover() {
    window.clearTimeout(hoverTimer);
    pendingHover = undefined;
  }
  function cancelHover() {
    preview = undefined;
    activity.clearPoint();
    delete panel.dataset.focus;
    clearPendingHover();
    cancelLeave();
    window.clearInterval(staleTimer);
    hoverMusic = undefined;
  }
  function requestHover(e: PointerEvent, messages = false) {
    cancelLeave();
    if (e.buttons || !config?.desktop || (mode !== "closed" && mode !== "hover")) return;
    const zone = messages ? undefined : activity.zoneAt(e);
    const session = messages || e.button === 2 || zone === "music" ? undefined : activity.sessionAt(e);
    if (messages || zone === "music") activity.clearPoint();
    const target: HoverTarget = messages ? "inbox" : session ? "coding" : zone ?? "overview";
    const key = session ? "session:" + session : target;
    if (pendingHover === key) return;
    clearPendingHover();
    if (mode === "hover" && target === panel.dataset.focus && session === preview?.id) return;
    pendingHover = key;
    hoverTimer = window.setTimeout(() => {
      pendingHover = undefined;
      if (!config?.desktop || (mode !== "closed" && mode !== "hover") || stripBusy() ||
          root.matches(".tray-hover, .menu-open")) return;
      if (messages && !unread.size) return;
      hoverMusic ??= { track: activity.nowPlaying(), onTrack: activity.fromPlayer };
      mode = "hover";
      window.clearInterval(staleTimer);
      const split = strip.dataset.activity === "dual";
      const task = session ? tasks.find(t => t.id === session) : undefined;
      preview = undefined;
      panel.dataset.focus = messages || split || task ? target : "overview";
      if (!messages && !sections().includes("music")) tools.reset();
      panel.dataset.view = messages ? "inbox" : "overview";
      if (messages) {
        tools.reset();
        stopTray();
      } else if (task) {
        stopTray();
        preview = sessionPreview(task,collapse,refit,() => tools.showCoding(task.id));
        panel.replaceChildren();
        insertSection("coding",preview.card);
        refreshSession();
        watchOverview();
      } else {
        panel.replaceChildren(element("div","overview-empty",panel.dataset.focus === "coding" ? "暂无进行中的任务" : "暂无动态"));
        if (sections().includes("music")) {
          hoverMusic.track = activity.nowPlaying() ?? hoverMusic.track;
          const player = element("section", "hover-player");
          player.append(tools.musicPreview(hoverMusic), dismiss());
          insertSection("music",player);
        }
        panel.prepend(jobs.card);
        insertSection("metrics",trends.card);
        summary.refresh();
        insertSection("coding",summary.card);
        loadOverviewPins();
        trends.paint();
        watchOverview();
      }
      updateHoverNotice();
      document.body.classList.add("expanded");
      refit();
    }, mode === "hover" ? 95 : messages || hoverMusic?.track || activity.nowPlaying() ? 160 : 260);
  }
  function watchOverview() {
    window.clearInterval(staleTimer);
    staleTimer = window.setInterval(() => {
      if (trends.card.isConnected) trends.paint();
      if (summary.card.isConnected) summary.refresh();
      refreshSession();
    }, 1000);
  }
  // A split can appear or disappear under a stationary pointer. Re-evaluate
  // only while it is over the strip, never while operating the preview itself.
  let stripPointer: PointerEvent | undefined;
  strip.addEventListener("pointerenter", e => {
    stripPointer = e;
    requestHover(e, inbox.matches(":hover"));
  });
  strip.addEventListener("pointermove", e => {
    stripPointer = e;
    if (preview || strip.dataset.activity === "coding" || strip.dataset.activity === "dual" || panel.dataset.view === "inbox")
      requestHover(e, inbox.contains(e.target as Node));
  });
  inbox.addEventListener("pointerenter", e => requestHover(e, true));
  metrics.addEventListener("pointerover", e => {
    if ((e.target as Element).matches("[data-metric]")) requestHover(e);
  });
  function leaveHover() {
    clearPendingHover();
    if (mode !== "hover") return;
    if (isOverview() && ((pinPress && !pinPress.ended) || panel.matches(":has(.player-time input:active)"))) return;
    cancelLeave();
    motion.leave();
    leaveTimer = window.setTimeout(() => {
      if (mode !== "hover") return;
      if (root.matches(".menu-open, .tray-hover")) motion.stay();
      else collapse();
    }, 350);
  }
  strip.addEventListener("pointerleave", () => {
    stripPointer = undefined;
    activity.clearPoint();
    leaveHover();
  });
  new MutationObserver(() => {
    if (!stripPointer || (!pendingHover && (mode !== "hover" || panel.dataset.view === "inbox"))) return;
    requestHover(stripPointer, inbox.matches(":hover"));
  }).observe(strip, { attributes: true, attributeFilter: ["data-activity"] });
  panel.addEventListener("pointerenter", cancelLeave);
  panel.addEventListener("pointerleave", leaveHover);
  panel.addEventListener("lostpointercapture", e => {
    if ((e.target as Element).matches(".player-time input") && !root.matches(":hover")) leaveHover();
  });
  strip.addEventListener("pointerdown", e => {
    activity.clearPoint();
    if (e.button === 0) clearPendingHover();
  });
  // Right-click still previews the whole group, even when the centre of
  // a vertical strip happens to coincide with one of its session icons.
  strip.addEventListener("pointerup", e => {
    if (e.button === 2) requestHover(e,inbox.contains(e.target as Node));
  });
  panel.addEventListener("pointerdown", cancelLeave);
  panel.addEventListener("contextmenu", cancelLeave);
  panel.addEventListener("focusin", cancelLeave);
  let group: Notice | undefined;
  let appScroll = { pins: 0, notices: 0 };
  function readAppScroll() {
    return {
      pins: panel.querySelector<HTMLElement>(".app-grid")?.scrollTop ?? 0,
      notices: panel.querySelector<HTMLElement>(".recent-list")?.scrollTop ?? 0,
    };
  }
  let timer = 0;
  let opening: string | undefined;
  let pressing = false;
  const dragging = () => root.hasAttribute("data-strip-drag");
  const stripBusy = () => pressing || dragging();
  const retraction = installRetraction(root, refit, () => stripBusy() || mode !== "closed");
  let pressedOpenStrip: { x: number; y: number; inbox: boolean } | undefined;
  const history = new NoticeHistory();
  const historyRows = new WeakMap<Element, Notice>();
  const unread = new Set<Notice>();
  function updateUnread() {
    if (dragging()) return;
    root.classList.toggle("has-unread", unread.size > 0);
    strip.dataset.unread = unread.size > 99 ? "99+" : String(unread.size);
    if (config?.desktop && unread.size) {
      countLabel.textContent = strip.dataset.unread;
      inbox.setAttribute("aria-label", "打开通知中心，" + unread.size + " 条未读");
      if (!inbox.isConnected) metrics.append(inbox);
    } else inbox.remove();
  }
  function markRead() {
    unread.clear();
    updateUnread();
  }
  function bannerCount(n: Notice) {
    return [...unread].filter(item => sameSource(item, n)).length;
  }
  let feed: Feed = "all";
  let undoTimer = 0;
  let queue: Notice[] = [];
  let current: Notice | undefined;
  let apps: IslandApp[] | undefined;
  let pinPress: { id: string; x: number; y: number; moved: boolean; pointer: number;
    ended: boolean; returning: boolean; origin: DOMRect } | undefined;
  let scrollTimer = 0;
  let trayTimer = 0;
  let moving = false;
  const jumps=new Map<string,number>();
  const snapshots = new Map<string, string>();
  let states = new Map<string, TrayState>();
  let appsDirty = false;
  let trayRequest = 0;
  let feedbackTimer = 0;
  let pressReleaseTimer = 0;
  const tools = await installTools(panel, refit, {
    desktop: () => !!config?.desktop,
    config: () => config,
    notify,
    onTasks(next) {
      assignColors(next);
      const previous = tasks;
      tasks = next;
      for(const task of next) {
        const old=previous.find(t=>t.id===task.id);
        const before=old?alerts(old,config):[];
        const fresh=alerts(task,config).filter(text=>!before.includes(text));
        if(fresh.length && Date.now()-task.updated<90000)
          receive({kind:"coding",source:task.source,session:task.id,title:fresh.join(" · "),body:"查看会话",at:Date.now()});
      }
      activity.setTasks(tasks);
      summary.refresh();
      refreshSession();
      if (stripPointer && (preview || pendingHover?.startsWith("session:"))) {
        requestHover(stripPointer,inbox.matches(":hover"));
      }
    },
    back: showApps,
    close,
    enter() {
      cancelHover();
      stopTray();
      window.clearTimeout(timer);
      current = group = undefined;
      queue = [];
      mode = "tools";
      panel.dataset.view = mode;
      document.body.classList.add("expanded");
    },
  });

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
    tools.reset();
    cancelHover();
    window.clearTimeout(timer);
    stopTray();
    mode = "closed";
    // A pinned process may exit while the panel is closed and polling is paused.
    apps = undefined;
    group = undefined;
    current = undefined;
    window.clearTimeout(pressReleaseTimer);
    panel.replaceChildren();
    document.body.classList.remove("expanded");
    refit();
  }

  function quiet(n: Notice) {
    return n.kind === "windows" && !!config && quietDuringTask(n,config,
      visibleTasks(tasks,Date.now(),config).some(t => attention(t,config) >= 4));
  }

  function nextBanner() {
    // An urgent task can arrive after a banner was queued. Keep such messages
    // in the inbox, without replaying them over the action that now needs input.
    while (queue.length && quiet(queue[0])) queue.shift();
    return queue.shift();
  }

  function close() {
    const next = mode === "notice" && nextBanner();
    if (next) display(next);
    else collapse();
  }

  const dismiss = () => iconButton("island-dismiss", "收起", "close", close);

  let writing = false;
  async function savePreference(patch: Partial<OverlayConfig>, control: HTMLButtonElement) {
    if (writing) return;
    writing = control.disabled = true;
    try {
      // The config event updates both the settings window and this panel.
      await invoke("set_config", { args: { patch: { overlay: patch } } });
    } catch {
      if (control.isConnected) {
        if (mode === "apps") {
          feedback("设置保存失败，请重试");
        }
        else actionError(control, "保存失败，请重试");
      }
    } finally {
      writing = control.disabled = false;
    }
  }

  function actionError(control: HTMLButtonElement, text: string) {
    const bar = control.parentElement!;
    bar.querySelector(".action-error")?.remove();
    const error = element("span", "action-error", text);
    error.setAttribute("role", "status");
    bar.append(error);
    refit();
  }

  // Reuse the same in-flight icon query for a burst of notifications.
  let iconQuery: Promise<IslandApp[]> | undefined;
  async function noticeIcon(badge: HTMLElement, n: Notice) {
    const id = noticePin(n, config?.trayPins ?? []);
    const paint = async (src: string, pinned = false) => {
      const img = element("img", "");
      img.alt = "";
      img.draggable = false;
      img.src = src;
      try { await img.decode(); } catch { return false; }
      if (!badge.isConnected) return true;
      if (pinned && (!id || !config?.trayPins.includes(id))) return false;
      const side = Math.min(img.naturalWidth, img.naturalHeight) / devicePixelRatio;
      const tile = iconTile(img, side >= badge.clientWidth && img.naturalWidth === img.naturalHeight);
      if (!tile) return false;
      if (pinned) img.style.maxWidth = img.style.maxHeight = side + "px";
      if (tile.scale > 1) img.style.scale = String(tile.scale);
      badge.classList.remove("calendar");
      badge.classList.add(tile.background);
      badge.replaceChildren(img);
      return true;
    };
    if (id) {
      let app = apps?.find(app => app.id === id);
      if (!app?.icon) {
        iconQuery ??= invoke<IslandApp[]>("island_tray_apps").finally(() => { iconQuery = undefined; });
        app = (await iconQuery.catch(() => [] as IslandApp[])).find(app => app.id === id);
      }
      if (app?.icon && await paint(app.icon, true)) return;
    }
    if (n.icon?.startsWith("data:image/png;base64,") && await paint(n.icon)) return;
    const source = n.source.trim();
    const brand = /^chatgpt$/i.test(source) ? "/brands/openai.svg" : codingIcons.get(source)?.src;
    if (brand) await paint(brand);
  }

  function openNotice(n: Notice, source?: Notice, focus?: Notice) {
    if (n.kind !== "coding" || !config?.desktop) {
      showHistory(source, "all", focus);
      return;
    }
    unread.delete(n);
    updateUnread();
    const category = mode === "history" ? feed : "all";
    const previous = mode === "history" ? group : source;
    const offset = mode === "history"
      ? [...panel.querySelectorAll(".detailed")].find(item => historyRows.get(item) === n)
          ?.querySelector(".notice-copy")?.scrollTop
      : undefined;
    tools.showCoding(n.session, () => {
      showHistory(previous, category, n, true);
      const copy = panel.querySelector(".detailed .notice-copy");
      if (copy && offset) copy.scrollTop = offset;
    });
  }

  function inboxEntry(n: Notice) {
    const entry = button("inbox-entry", "", () => openNotice(n, undefined, n));
    entry.append(row(n));
    return entry;
  }

  function renderInbox() {
    if (!unread.size) {
      collapse();
      return;
    }
    const head = element("header", "inbox-heading");
    const read = button("inbox-read", "全部标为已读", () => {
      markRead();
      collapse();
    });
    read.prepend(symbol("checks"));
    head.append(symbol("bell"), element("strong", "", "未读消息"), element("span", "inbox-total", String(unread.size)), read);
    const items=history.items.filter(n=>unread.has(n));
    const groups=new Map<string,Notice[]>();
    for(const item of items) {
      const key=sourceKey(item);
      const list=groups.get(key)??[];
      list.push(item);groups.set(key,list);
    }
    const entries=enabled(config,"groups")?[...groups.values()].map(group=>{
      const wrap=element("section","inbox-group");
      wrap.dataset.depth = String(Math.min(3,group.length));
      const direct = group.length === 1 && group[0].kind === "coding";
      const toggle = button("inbox-entry", "", () => {
        if (direct) return openNotice(group[0]);
        const expanded=wrap.classList.toggle("open");
        toggle.ariaExpanded=String(expanded);
        if(expanded)wrap.append(...group.map(inboxEntry));
        else wrap.querySelectorAll(".inbox-entry:not(:first-child)").forEach(n=>n.remove());
        refit();
      });
      if (!direct) toggle.ariaExpanded = "false";
      const preview = row(group[0], group.length);
      const meta = preview.querySelector(".notice-meta")!;
      if (!direct) meta.querySelector("time")!.before(symbol("down"));
      toggle.append(preview);
      const markGroup = button("inbox-read", "", () => {
        group.forEach(item => unread.delete(item));
        updateUnread();
        renderInbox();
        refit();
      });
      markGroup.title = "将本组标为已读";
      markGroup.setAttribute("aria-label", "将来自“" + group[0].source + "”的消息标为已读");
      markGroup.append(symbol("check"));
      wrap.append(toggle, markGroup);
      return wrap;
    }):items.slice(0,3).map(inboxEntry);
    const all = button("inbox-all", "查看全部通知", () => showHistory());
    all.append(symbol("back"));
    panel.replaceChildren(head, ...entries, all);
  }

  function updateHoverNotice(incoming?: Notice) {
    if (panel.dataset.view === "inbox") return renderInbox();
    if (!isOverview()) return;
    let section = panel.querySelector<HTMLElement>(".hover-unread");
    if (!unread.size || !sections().includes("unread")) {
      section?.remove();
      return;
    }
    if (!section) {
      section = element("section", "hover-unread");
      const heading = element("header", "inbox-heading");
      const all = button("open-history", "", () => showHistory());
      all.setAttribute("aria-label", "查看全部通知");
      const read = button("inbox-read", "全部标为已读", () => {
        markRead();
        updateHoverNotice();
        refit();
      });
      const list = element("div", "hover-unread-list");
      list.setAttribute("aria-label", "未读消息");
      list.setAttribute("role", "region");
      heading.append(all, read);
      section.append(heading, list);
      insertSection("unread",section);
    }
    section.querySelector(".open-history")!.textContent = unread.size + " 条未读 ›";
    const list = section.querySelector<HTMLElement>(".hover-unread-list")!;
    const offset = list.scrollTop;
    if (incoming && list.childElementCount) {
      const first = inboxEntry(incoming);
      list.prepend(first);
      if (list.childElementCount > unread.size) list.lastElementChild?.remove();
      // Scroll snap would otherwise follow the old first row and hide new arrivals.
      list.scrollTop = offset > 0 ? offset + first.offsetHeight : 0;
    } else {
      list.replaceChildren(...history.items.filter(n => unread.has(n)).map(inboxEntry));
      list.scrollTop = offset;
    }
  }

  function row(n: Notice, count = 1) {
    const node = element("div", "notice-row");
    node.dataset.kind = n.kind;
    const badge = element("span", "notice-mark");
    const wechat = isWechat(n);
    if (wechat) node.dataset.wechat = "";
    if (n.kind === "windows" || n.kind === "local") {
      if (wechat) {
        badge.append(symbol("chat"));
      } else if (/^(calendar|日历)$/i.test(n.source)) {
        const date = new Date(n.at);
        badge.classList.add("calendar");
        badge.append(element("small", "", date.toLocaleDateString("zh-CN", { weekday: "short" })), String(date.getDate()));
      } else {
        badge.append(symbol("bell"));
      }
      void noticeIcon(badge, n);
    } else {
      const done = element("span", "notice-done");
      done.append(symbol("check"));
      const brand = n.kind === "preview" ? { src: "/app-icon.png", fullTile: false } : codingIcons.get(n.source);
      if (brand) {
        const img = element("img", "");
        img.alt = "";
        img.draggable = false;
        img.onerror = () => {
          badge.classList.remove("branded", "full-tile");
          img.replaceWith(symbol("terminal"));
        };
        img.src = brand.src;
        badge.classList.add(brand.fullTile ? "full-tile" : "branded");
        badge.append(img);
      } else {
        badge.append(symbol("terminal"));
      }
      if(n.kind==="preview" || !/等待确认|失败|异常|不足|耗尽/.test(n.title))badge.append(done);
    }
    const copy = element("div", "notice-copy");
    const meta = element("div", "notice-meta");
    const time = element("time", "", mode === "notice" && Date.now() - n.at < 60000
      ? "刚刚" : noticeTime.format(n.at));
    time.dateTime = new Date(n.at).toISOString();
    meta.append(element("span", "", n.source));
    node.dataset.priority=String(priority(n,config));
    const compactBanner = mode === "notice" && n.kind !== "local";
    if (compactBanner) meta.append(element("span", "notice-count", count + " 条未读"));
    else if (count > 1) meta.append(element("span", "notice-count", count + " 条"));
    meta.append(time);
    copy.append(meta);
    node.append(badge, copy);
    const codex = codexCompletion(n);
    const hidden = config?.privatePreviews && (n.kind === "windows" || n.kind==="local" || codex || n.reminder) && mode !== "history";
    if (compactBanner && wechat) {
      if (!hidden) {
        copy.append(element("strong", "", n.title || "收到新消息"));
        if (n.body && n.body !== n.title) copy.append(element("small", "", n.body));
      }
      return node;
    }
    if (compactBanner && !n.reminder && (!codex || hidden) && (n.kind!=="coding" || priority(n,config)<2)) return node;
    if (codex && !hidden) {
      const excerpt = completionExcerpt(n);
      if (n.paired && mode === "history") copy.append(element("strong", "", n.title));
      // Flatten Markdown lists in the two-line inbox preview only.
      const preview = panel.dataset.view === "inbox"
        ? excerpt.replace(/\n\s*[-*+]\s+/g, " ").replace(/^[-*+]\s+/, "")
        : excerpt;
      if (preview) copy.append(element("strong", "reply-excerpt", preview));
      else copy.append(element("strong", "", n.title), element("small", "", "未提供回复正文"));
      return node;
    }
    copy.append(element("strong", "", hidden ? "收到新通知" : n.title));
    if (!hidden && n.body && (n.kind !== "coding" || n.body !== "可返回查看结果")) {
      copy.append(element("small", "", n.body));
    }
    return node;
  }

  function stack(surface: HTMLElement, count: number) {
    const depth = enabled(config,"groups") ? Math.min(2, Math.max(0,count - 1)) : 0;
    if (surface.querySelectorAll(".notice-sheet").length === depth) return;
    surface.querySelectorAll(".notice-sheet").forEach(sheet => sheet.remove());
    surface.classList.toggle("stacked", depth > 0);
    if (depth) surface.prepend(element("div","notice-sheet"));
    if (depth === 2) surface.prepend(element("div","notice-sheet deep"));
  }

  function display(n: Notice) {
    const replacing = mode === "notice";
    window.clearTimeout(timer);
    mode = "notice";
    current = n;
    document.body.classList.add("expanded");
    panel.dataset.view = mode;
    const count = bannerCount(n);
    const card = row(n, count);
    const open = button("notice-open", "", () =>
      openNotice(n, bannerCount(n) > 1 ? n : undefined, codexCompletion(n) ? n : undefined));
    open.append(card);
    // A new surface restarts the entrance even for consecutive notices of the same kind.
    const surface = element("div", "notice-surface");
    surface.dataset.kind = n.kind;
    surface.dataset.signal = isWechat(n) ? "wechat" : n.kind === "coding"
      ? /失败|异常/.test(n.title) ? "error" : /等待确认|不足|耗尽|未收到新活动/.test(n.title) ? "wait" : "done"
      : n.kind === "local" ? "system" : "message";
    const duration = noticeDuration(n, config);
    surface.style.setProperty("--notice-duration", duration + "ms");
    surface.toggleAttribute("data-replacing", replacing);
    stack(surface,count);
    surface.append(open, dismiss());
    panel.replaceChildren(surface);
    refit();
    if (!matchMedia("(prefers-reduced-motion: reduce)").matches) {
      const bell = inbox.querySelector("svg");
      bell?.getAnimations().find(a => a.id === "notice-bell")?.cancel();
      bell?.animate([0, -14, 11, -6, 3, 0].map(angle => ({ transform: "rotate(" + angle + "deg)" })),
        { id:"notice-bell", duration:420, easing:"ease-out" });
    }
    // Pause only the exit animation. The entrance should always finish.
    let remaining = duration;
    let started = performance.now();
    let hovering = false;
    let focused = false;
    const updatePause = () => {
      if (!surface.isConnected || current !== n) return;
      const paused = hovering || focused;
      if (paused === surface.classList.contains("reading")) return;
      if (paused) {
        const left = remaining - (performance.now() - started);
        if (left <= 220) return; // Already fading out.
        remaining = left;
        window.clearTimeout(timer);
      } else {
        started = performance.now();
        timer = window.setTimeout(close, remaining);
      }
      surface.classList.toggle("reading", paused);
    };
    // A banner appearing under a stationary cursor must still time out.
    surface.addEventListener("pointermove", e => {
      if (e.pointerType === "touch" || hovering) return;
      hovering = true;
      updatePause();
    });
    const leave = () => { hovering = false; updatePause(); };
    surface.addEventListener("pointerleave", leave);
    surface.addEventListener("pointercancel", leave);
    surface.addEventListener("focusin", e => {
      focused = (e.target as Element).matches(":focus-visible");
      updatePause();
    });
    surface.addEventListener("focusout", () => { focused = false; updatePause(); });
    timer = window.setTimeout(close, duration);
  }

  function noticeChoice(select: HTMLSelectElement, icon: "flag" | "bell") {
    const label = element("label", "notice-choice");
    label.append(symbol(icon), select, symbol("down"));
    return label;
  }

  function historyItem(n: Notice) {
    const item = row(n);
    historyRows.set(item, n);
    const remove = iconButton("notice-remove", "清除该通知", "close", () => {
      clearHistory(entry => entry === n, item);
    });
    const copy = item.querySelector<HTMLElement>(".notice-copy")!;
    const meta = copy.querySelector<HTMLElement>(".notice-meta")!;
    const coding = n.kind === "coding" && config?.desktop;
    const details = button("notice-details island-control", "", toggle);
    details.title = details.ariaLabel = "消息详情";
    details.setAttribute("aria-expanded", "false");
    details.append(symbol("down"));
    function toggle() {
      const expanded = item.classList.toggle("detailed");
      details.setAttribute("aria-expanded", String(expanded));
      refit();
      if (expanded) item.scrollIntoView({ block: "start" });
    }
    const primary = button("notice-primary", "", coding ? () => openNotice(n) : toggle);
    primary.title = coding ? "查看编程任务" : "消息详情";
    primary.append(item.querySelector(".notice-mark")!, meta);
    item.append(primary,details,remove,copy);
    autoHideScrollbar(copy);
    item.addEventListener("click", event => {
      if ((event.target as Element).closest("button,select,input,.notice-actions")) return;
      if (item.classList.contains("detailed") && copy.contains(event.target as Node) &&
          (!coding || event.detail > 1 || !window.getSelection()?.isCollapsed)) return;
      primary.click();
    });
    const content = element("div", "notice-content");
    const actions = element("div", "notice-actions");
    const options = element("div", "notice-options");
    if (n.kind !== "preview" && n.kind !== "local") {
      const pin = noticePin(n, config?.trayPins ?? []);
      if (coding) {
        actions.append(button("notice-launch", "查看会话", () => openNotice(n)));
      } else if (pin && enabled(config,"launch")) {
        const launch = button("notice-launch", "打开应用", async () => {
          if (opening || !config?.trayPins.includes(pin)) return;
          opening = pin;
          launch.disabled = true;
          try {
            await invoke("island_open_app", { id: pin });
            if (launch.isConnected) collapse();
          } catch {
            if (launch.isConnected) actionError(launch, "无法打开，请确认应用正在运行");
          } finally {
            opening = undefined;
            launch.disabled = false;
          }
        });
        actions.append(launch);
      } else if(n.kind==="windows" && n.toast && enabled(config,"launch")) {
        const launch=button("notice-launch","打开应用",async()=>{
          launch.disabled=true;
          const ok=await invoke<boolean>("island_open_notice",{key:n.toast}).catch(()=>false);
          launch.disabled=false;
          if(!launch.isConnected)return;
          if(ok)collapse();
          else actionError(launch,"来源已失效或不支持打开");
        });
        actions.append(launch);
      }
      actions.querySelector(".notice-launch")?.append(symbol("arrow"));
      const key = sourceKey(n);
      const muted = config?.mutedSources ?? [];
      const silent = muted.includes(key);
      const mute = button("notice-mute", silent ? "取消静音" : "静音此来源", () => {
        if (!silent && muted.length >= 100) {
          actionError(mute, "已静音 100 个来源，请先在设置中移除");
          return;
        }
        void savePreference({ mutedSources: silent ? muted.filter(s => s !== key) : [...muted, key] }, mute);
      });
      const rules = config?.noticeRules ?? [];
      const ms = rules.find(rule => rule.source === key)?.durationMs ?? 0;
      const timing = button("notice-duration", ms ? "停留 " + ms / 1000 + " 秒" : "跟随全局", () => {
        if (!ms && rules.length >= 100) {
          actionError(timing, "已设置 100 个来源，请先在设置中移除");
          return;
        }
        const next = durations[durations.indexOf(ms) + 1] ?? 0;
        void savePreference({noticeRules:changeDuration(rules, key, next)}, timing);
      });
      mute.prepend(symbol(silent ? "bell" : "muted"));
      timing.prepend(symbol("clock"));
      timing.title = "单击切换此来源的横幅停留时间";
      timing.ariaLabel = "横幅停留时间，" + timing.textContent;
      actions.append(mute, timing);
      if(enabled(config,"priority")){
        const select=element("select","notice-priority");
        select.ariaLabel="来源优先级";
        select.add(new Option("自动优先级",""));
        levels.forEach((l,i)=>select.add(new Option(l,String(i))));
        const option="priority."+key;
        select.value=config?.islandOptions?.[option]??"";
        select.onchange=()=>void savePreference({islandOptions:{...config?.islandOptions,[option]:select.value}},timing);
        options.append(noticeChoice(select, "flag"));
      }
      if (!group) options.append(button("notice-source", "同来源", () => showHistory(n, feed)));
    }
    if (enabled(config, "snooze") && n.kind !== "preview") {
      const result = element("small", "notice-result");
      result.setAttribute("role", "status");
      const picker = reminderPicker(minutes => {
        void later.schedule(n, minutes).then(() => {
          result.textContent = "已设置";
          refit();
        }, () => {
          result.textContent = "保存失败";
          refit();
        });
      }, refit);
      picker.prepend(noticeChoice(picker.querySelector("select")!, "bell"));
      options.append(picker, result);
    }
    if (options.childElementCount) actions.append(options);
    if (actions.childElementCount) content.append(actions);
    item.append(content);
    return item;
  }

  function backToApps() {
    showApps();
    const pins = panel.querySelector<HTMLElement>(".app-grid");
    const notices = panel.querySelector<HTMLElement>(".recent-list");
    if (pins) pins.scrollTop = appScroll.pins;
    if (notices) notices.scrollTop = appScroll.notices;
  }

  function inView(n: Notice) {
    return matchesFeed(n, feed, group);
  }

  function updateUndo() {
    panel.querySelector(".undo-clear")?.remove();
    panel.querySelector(".undo-bar")?.remove();
    if (!history.canUndo || (mode !== "apps" && mode !== "history")) return;
    const undo = button("undo-clear", "撤销", () => {
      window.clearTimeout(undoTimer);
      history.undo();
      if (mode === "apps") renderApps();
      else showHistory(group, feed);
    });
    undo.title = "撤销上次清除";
    undo.setAttribute("aria-label", undo.title);
    if (mode === "apps" && !history.items.length) {
      const bar = element("div", "recent-heading undo-bar");
      bar.append(element("span", "", "通知已清空"), undo);
      panel.append(bar);
    } else {
      panel.querySelector(".recent-heading .island-manage")?.before(undo);
    }
  }

  function clearHistory(matches: (n: Notice) => boolean, item?: HTMLElement) {
    history.clear(matches);
    for(const n of unread)if(matches(n))unread.delete(n);
    updateUnread();
    window.clearTimeout(undoTimer);
    undoTimer = window.setTimeout(() => {
      history.forget();
      updateUndo();
      if (mode === "apps" || mode === "history") refit();
    }, UNDO_MS);
    if (mode === "apps") {
      const grid = panel.querySelector<HTMLElement>(".app-grid");
      const offset = grid?.scrollTop ?? 0;
      renderApps();
      const next = panel.querySelector<HTMLElement>(".app-grid");
      if (next) next.scrollTop = offset;
    } else if (!history.items.length) backToApps();
    else if (item && history.items.some(inView)) {
      item.remove();
      updateCounts();
      updateUndo();
      refit();
    } else showHistory(undefined, feed);
  }

  const feeds = { all: "全部", windows: "系统", coding: "编程" } as const;

  function updateCounts() {
    for (const control of panel.querySelectorAll<HTMLButtonElement>(".feed-choice")) {
      const key = control.dataset.feed as Feed;
      const count = history.items.filter(n => matchesFeed(n, key)).length;
      control.textContent = feeds[key] + " " + count;
      control.disabled = !count;
    }
  }

  // A late system notification can change the source and feed of a row.
  // Keep the open replies by identity, not by their old list positions.
  function refreshHistory() {
    const list = panel.querySelector<HTMLElement>(".recent-list")!;
    const offset = list.scrollTop;
    const expanded = new Map([...list.querySelectorAll(".detailed")].map(node =>
      [historyRows.get(node), node.querySelector(".notice-copy")!.scrollTop]));
    showHistory(group, feed, undefined, true);
    const updated = panel.querySelector<HTMLElement>(".recent-list")!;
    for (const node of updated.children) {
      if (!expanded.has(historyRows.get(node))) continue;
      node.classList.add("detailed");
      node.querySelector(".notice-copy")!.scrollTop = expanded.get(historyRows.get(node)) ?? 0;
      node.querySelector(".notice-details")?.setAttribute("aria-expanded", "true");
    }
    updated.scrollTop = offset;
    refit();
  }

  function showHistory(source?: Notice, category: Feed = "all", focus?: Notice, preserveUnread=false) {
    if (mode === "tools" || mode === "apps" || hoverMusic) tools.reset();
    cancelHover();
    // Switching from a group to all notifications stays in the same view.
    if (mode === "apps") {
      appScroll = readAppScroll();
    } else if (mode !== "history") {
      appScroll = { pins: 0, notices: 0 };
    }
    window.clearTimeout(timer);
    stopTray();
    mode = "history";
    if(!preserveUnread && enabled(config,"groups") && (source||focus)){
      for(const item of unread) if(focus?item===focus:source && sameSource(item,source)) unread.delete(item);
      updateUnread();
    }else if(!preserveUnread)markRead();
    group = source && history.items.some(n => sameSource(n, source)) ? source : undefined;
    feed = history.items.some(n => matchesFeed(n, category)) ? category : "all";
    current = undefined;
    queue = [];
    document.body.classList.add("expanded");
    panel.dataset.view = mode;
    const header = element("header", "recent-heading");
    header.append(
      iconButton("history-back", "返回应用面板", "back", backToApps),
      element("strong", "", group?.source ?? "通知中心"),
    );
    if (group) header.append(button("history-action", feeds[feed], () => showHistory(undefined, feed)));
    const clearLabel = group ? "清除本组" : feed === "all" ? "清空" : "清除此类";
    header.append(button("island-manage history-action", clearLabel, () => clearHistory(inView)), dismiss());
    const list = element("div", "recent-list");
    list.tabIndex = 0;
    list.setAttribute("role", "region");
    list.setAttribute("aria-label", "最近通知");
    list.append(...history.items.filter(inView).map(historyItem));
    panel.replaceChildren(header);
    if (!group) {
      const tabs = element("div", "history-feeds");
      tabs.setAttribute("role", "group");
      tabs.setAttribute("aria-label", "按通知类型筛选");
      for (const key of Object.keys(feeds) as Feed[]) {
        const choice = button("feed-choice", "", () => {
          if (key !== feed) showHistory(undefined, key);
        });
        choice.dataset.feed = key;
        choice.setAttribute("aria-pressed", String(feed === key));
        tabs.append(choice);
      }
      panel.append(tabs);
      updateCounts();
    }
    panel.append(list);
    updateUndo();
    refit();
    if (focus) {
      const index = history.items.filter(inView).indexOf(focus);
      list.children[index]?.querySelector<HTMLButtonElement>(".notice-details")?.click();
    }
  }

  async function activate(id: string, node: HTMLButtonElement, menu = false) {
    if (opening || moving) return;
    const session = trayRequest;
    opening = id;
    node.disabled = true;
    try {
      await invoke(menu ? "island_app_menu" : "island_open_app", { id });
      if (!menu && pinsVisible() && session === trayRequest) collapse();
    } catch (error) {
      if (!pinsVisible() || session !== trayRequest) return;
      const code = (error as {code?: string} | null)?.code;
      if (code === "NOT_FOUND") {
        apps = apps?.filter(app => app.id !== id);
        states.delete(id);
        snapshots.delete(id);
        refreshApps();
      }
      feedback(code === "NOT_FOUND" ? "应用已退出，请先启动"
        : menu ? "无法调出该应用的托盘菜单" : "暂时无法打开，点击重试");
    } finally {
      opening = undefined;
      node.disabled = false;
    }
  }

  function renderPins(grid: HTMLElement, pins: string[]) {
    grid.replaceChildren();
    // Pins persist across restarts. Only running applications belong in the grid.
    for (const id of pins) {
      const app = apps?.find(a => a.id === id);
      if (!app) continue;
      const node = button("app-pin", "", () => {
        if (pinPress?.moved) return;
        void activate(id, node);
      });
      node.dataset.pin = id;
      node.addEventListener("contextmenu", e => {
        e.preventDefault();
        e.stopPropagation();
        void activate(id, node, true);
      });
      node.addEventListener("pointerdown", e => {
        if (e.button !== 0 || moving || opening || (pinPress && !pinPress.ended)) return;
        window.clearTimeout(pressReleaseTimer);
        pinPress = { id, x: e.screenX, y: e.screenY, moved: false, pointer: e.pointerId,
          ended: false, returning: false, origin: node.getBoundingClientRect() };
        if (e.isTrusted) node.setPointerCapture(e.pointerId);
      });
      const art = element("span", "pin-art");
      node.append(art);
      const fallback = () => art.prepend(element("span", "pin-letter", app.name.slice(0, 1).toUpperCase()));
      if (app.icon) {
        const img = element("img", "");
        img.alt = "";
        img.draggable = false;
        img.onload = () => {
          // A small tray bitmap should stay at native resolution on high-DPI displays.
          const side = Math.min(img.naturalWidth, img.naturalHeight) / window.devicePixelRatio;
          img.style.maxWidth = img.style.maxHeight = side + "px";
          const tile = iconTile(img, side >= node.clientWidth && img.naturalWidth === img.naturalHeight);
          if (!tile) { img.remove(); fallback(); return; }
          node.classList.toggle("small-snapshot", side < 34);
          node.classList.add(tile.background);
        };
        img.onerror = () => { img.remove(); fallback(); };
        img.src = app.icon;
        art.append(img);
      } else fallback();
      grid.append(node);
      updatePin(node, app, states.get(id));
    }
    if (!grid.childElementCount) {
      grid.append(element("span", "pins-empty", apps ? "暂无运行中的固定应用" : ""));
    }
  }

  function bounce(node:HTMLElement,id:string) {
    if(!enabled(config,"bounce")||matchMedia("(prefers-reduced-motion:reduce)").matches||Date.now()-(jumps.get(id)??0)<5000)return;
    jumps.set(id,Date.now());
    const art = node.querySelector<HTMLElement>(".pin-art");
    if (!art || node.matches(":hover,:active")) return;
    const lift = Math.min(6, art.getBoundingClientRect().top - node.parentElement!.getBoundingClientRect().top);
    if (lift < 1) return;
    art.animate([0,1,0,.43,0,.13,0].map((height,i) => ({
      translate: "0 " + -lift * height + "px",
      offset: [0,.245,.48,.65,.81,.91,1][i],
      easing: i % 2 ? "ease-in" : "ease-out",
    })), 600);
  }
  function updatePin(node: HTMLElement, app: IslandApp, state?: TrayState) {
    const count = state?.unread;
    const badge = count ? (count > 99 ? "99+" : String(count)) : "";
    const label = app.name + (badge ? " · " + badge + " 条未读" : "") + (state?.syncing ? " · 正在同步" : "");
    if (node.getAttribute("aria-label") !== label) node.setAttribute("aria-label", label);
    const previous=node.dataset.unread;
    if(previous!==undefined && count && count>Number(previous||0)) bounce(node,app.id);
    node.dataset.unread = badge;
    node.dataset.run=state?.foreground?"front":"background";
    node.classList.toggle("syncing", !!state?.syncing);

    // Keep the high-resolution artwork. Explorer snapshots are often 16–25 px;
    // show a changed snapshot as a small live inset, without stretching it.
    const snapshot = state?.snapshot;
    if (snapshot && !snapshots.has(app.id)) snapshots.set(app.id, snapshot);
    const changed = snapshot && snapshot !== snapshots.get(app.id) && snapshot !== app.icon;
    const old = node.querySelector<HTMLImageElement>(".pin-live");
    if (!changed) { old?.remove(); return; }
    if (old?.getAttribute("src") === snapshot) return;
    const live = element("img", "pin-live");
    live.alt = "";
    live.draggable = false;
    live.onload = () => {
      live.style.maxWidth = live.style.maxHeight =
        Math.min(live.naturalWidth, live.naturalHeight) / devicePixelRatio + "px";
    };
    live.onerror = () => live.remove();
    live.src = snapshot;
    old?.remove();
    node.append(live);
  }

  function stopTray() {
    clearPreview();
    ++trayRequest;
    window.clearTimeout(trayTimer);
    clearDropTarget();
    pinPress = undefined;
    root.classList.remove("returning");
  }

  async function refreshTray(request: number) {
    const active = () => request === trayRequest && pinsVisible();
    if (!active()) return;
    try {
      if (pinPress || opening || moving) return;
      const data = await invoke<TrayState[]>("island_tray_state");
      if (!active() || pinPress || opening || moving) return;
      const next = new Map(data.map(state => [state.id, state]));
      const pins = config?.trayPins ?? [];
      const changed = pins.some(id => id !== "sysora.exe" &&
        next.has(id) !== !!apps?.some(a => a.id === id));
      if (changed) {
        const fresh = await invoke<IslandApp[]>("island_tray_apps");
        if (!active() || pinPress || moving || opening) return;
        apps = fresh;
      }
      states = next;
      for (const id of snapshots.keys()) if (!states.has(id)) snapshots.delete(id);
      const grid = panel.querySelector<HTMLElement>(".app-grid");
      if (!grid) return;
      if (changed) {
        const offset = grid.scrollTop;
        renderPins(grid, pins);
        grid.scrollTop = offset;
        refit();
      } else {
        for (const node of grid.querySelectorAll<HTMLElement>(".app-pin")) {
          const app = apps?.find(a => a.id === node.dataset.pin);
          if (app) updatePin(node, app, states.get(app.id));
        }
      }
    } catch {
      // A transient Explorer failure must not remove pins or interrupt a drag.
    } finally {
      if (active()) trayTimer = window.setTimeout(() => void refreshTray(request), 3000);
    }
  }

  function recentItem(n: Notice) {
    const item = row(n);
    const open = button("recent-open", "", () => openNotice(n, n, codexCompletion(n) ? n : undefined));
    open.append(...item.childNodes);
    item.append(open);
    return item;
  }

  function pinGrid(pins: string[]) {
    const grid = element("div", "app-grid");
    installDock(grid);
    grid.setAttribute("role", "group");
    grid.setAttribute("aria-label", "固定应用，拖到其他图标上排序，拖回托盘移除");
    renderPins(grid, pins);
    return grid;
  }

  function loadOverviewPins() {
    stopTray();
    panel.querySelector(".app-grid")?.remove();
    const pins = config?.trayPins;
    if (!pins?.length || !sections().includes("apps")) return;
    insertSection("apps",pinGrid(pins));
    loadTray(pins);
  }

  function renderApps() {
    appsDirty = false;
    const heading = element("header", "island-heading");
    const manage = iconButton("island-manage", "设置", "settings", () => {
      collapse();
      void invoke("show_config_window");
    });
    heading.append(element("strong", "", "概览"), manage, dismiss());
    const result = panel.querySelector(".drop-result");
    const card = element("div", "app-card");
    // Keep all entry points above the fold even with music and recent notices.
    card.append(heading, tools.nav());
    panel.replaceChildren(card);
    if (result) panel.prepend(result);
    // Keep the live sections when a click pins the preview. A split-strip
    // hover only filters the transient preview, never the pinned dashboard.
    const visible = overviewSections(config?.overviewSections);
    if (visible.includes("coding")) {
      summary.refresh();
      card.append(summary.card);
    }
    if (visible.includes("metrics")) {
      trends.paint();
      card.append(trends.card);
    }
    const pins = config?.trayPins ?? [];
    if (pins.length === 0) {
      const empty = element("div", "island-empty");
      empty.append(element("span", "drop-plus", "+"), element("span", "", "把托盘图标拖到这里"));
      card.append(empty);
    } else {
      card.append(pinGrid(pins), element("div", "return-hint", "拖动排序或拖回托盘"));
    }
    card.append(jobs.card,tools.musicPreview(),system.box,later.box);
    if (history.items.length) {
      const header = element("header", "recent-heading");
      const center = button("open-history", "最近通知 ›", () => showHistory());
      center.setAttribute("aria-label", "打开通知中心");
      header.append(center);
      header.append(button("island-manage", "清空", () => clearHistory(() => true)));
      const list = element("div", "recent-list");
      list.tabIndex = 0;
      list.setAttribute("role", "region");
      list.setAttribute("aria-label", "最近通知");
      list.append(...history.items.map(recentItem));
      panel.append(header, list);
    }
    updateUndo();
    refit();
  }

  // Keep the pressed DOM node stable until native and DOM releases settle.
  function refreshApps() {
    if (mode !== "apps") return;
    if (pinPress) appsDirty = true;
    else renderApps();
  }

  function showApps() {
    tools.reset();
    cancelHover();
    stopTray();
    window.clearTimeout(timer);
    mode = "apps";
    markRead();
    group = undefined;
    current = undefined;
    queue = [];
    document.body.classList.add("expanded");
    panel.dataset.view = mode;
    renderApps();
    watchOverview();
    const pins = config?.trayPins;
    if (pins?.length) loadTray(pins);
  }

  function loadTray(pins: string[]) {
    const request = trayRequest;
    void invoke<IslandApp[]>("island_tray_apps").then(data => {
      if (request !== trayRequest || !pinsVisible()) return;
      const grid = panel.querySelector<HTMLElement>(".app-grid");
      if (!grid) return;
      apps = data;
      if (pinPress) appsDirty = true;
      else {
        const offset = grid.scrollTop;
        renderPins(grid, pins);
        grid.scrollTop = offset;
        refit();
      }
    }).catch(() => {
      if (request !== trayRequest || mode !== "apps") return;
      feedback("无法读取托盘应用");
    }).finally(() => {
      if (pins.some(id => id !== "sysora.exe")) void refreshTray(request);
    });
  }

  function allowed(n: Notice) {
    if (!config?.desktop) return false;
    if (isWechat(n)) return wechatEnabled(config);
    return n.kind === "preview" || n.kind === "local" || n.kind === "coding" || config.windowsNotifications;
  }

  function drain() {
    if (stripBusy() || mode !== "closed") return;
    const next = nextBanner();
    if (next) display(next);
  }

  await listen<boolean>("island:tray-hover", ({payload}) => {
    root.classList.toggle("tray-hover", !!config?.desktop && payload);
    if (payload) cancelLeave();
    else if (!root.matches(":hover")) leaveHover();
  });
  // The native input hook confirms the release was inside Explorer's tray.
  // Hit-test the original press in CSS pixels, not the final pointer position.
  await listen<[number, number]>("island:return", async ({payload: [x, y]}) => {
    if (!config?.desktop || !pinsVisible()) return;
    if (!pinPress || pinPress.returning) return;
    const { id, origin } = pinPress;
    if (!config.trayPins.includes(id) || x < origin.left || x >= origin.right ||
        y < origin.top || y >= origin.bottom) return;
    pinPress.moved = pinPress.returning = true;
    clearDropTarget();
    root.classList.remove("returning");
    try {
      if (await invoke<boolean>("island_unpin_app", { id })) feedback("已取消固定");
    } catch { feedback("移除失败，请重试"); }
  });
  await listen<string>("island:drop", ({payload}) => feedback(payload));

  function clearDropTarget() {
    window.clearTimeout(scrollTimer);
    panel.querySelector(".pin-target")?.classList.remove("pin-target");
  }

  function targetAt(x: number, y: number) {
    const target = document.elementFromPoint(x, y)?.closest<HTMLElement>(".app-pin");
    return target && panel.contains(target) && target.dataset.pin !== pinPress?.id ? target : undefined;
  }

  function highlightTarget(x: number, y: number) {
    clearDropTarget();
    targetAt(x, y)?.classList.add("pin-target");
    const grid = panel.querySelector<HTMLElement>(".app-grid");
    if (!grid || grid.scrollHeight <= grid.clientHeight) return;
    const r = grid.getBoundingClientRect();
    if (x < r.left || x > r.right || y < r.top || y > r.bottom) return;
    const step = y < r.top + 10 ? -1 : y > r.bottom - 10 ? 1 : 0;
    if (step) scrollTimer = window.setTimeout(() => {
      const old = grid.scrollTop;
      grid.scrollTop += step * (grid.firstElementChild!.clientHeight + 6);
      if (grid.scrollTop !== old) highlightTarget(x, y);
    }, 320);
  }

  root.addEventListener("pointermove", e => {
    if (!pinPress || pinPress.ended || pinPress.returning || e.pointerId !== pinPress.pointer || !(e.buttons & 1)) return;
    if (pinPress.moved || Math.hypot(e.screenX - pinPress.x, e.screenY - pinPress.y) >= 4) {
      pinPress.moved = true;
      root.classList.add("returning");
      highlightTarget(e.clientX, e.clientY);
    }
  });

  async function movePin(id: string, target: string) {
    const request = trayRequest;
    moving = true;
    try {
      if (!await invoke<boolean>("island_move_pin", { id, target })) throw new Error();
      // The config event carries the authoritative order, including concurrent edits.
    } catch {
      if (request === trayRequest && pinsVisible()) feedback("排序未保存，请重试");
    } finally { moving = false; }
  }

  if (secondary) {
    window.addEventListener("blur", () => {
      if (mode !== "closed" && mode !== "notice" && !opening && !root.matches(".menu-open")) collapse();
    });
  }
  function checkStripMotion(e: PointerEvent) {
    // A captured click may arrive before the native drag event. The window
    // follows the pointer, so client coordinates cannot distinguish a drag.
    if (pressedOpenStrip && Math.max(Math.abs(e.screenX - pressedOpenStrip.x),
      Math.abs(e.screenY - pressedOpenStrip.y)) >= 4) pressedOpenStrip = undefined;
  }
  strip.addEventListener("pointermove", checkStripMotion);
  root.addEventListener("click", e => {
    // Native release can open the panel before Chromium dispatches this click.
    if ((pressedOpenStrip?.inbox && strip.contains(e.target as Node)) ||
        (e.detail === 0 && inbox.contains(e.target as Node))) {
      if (config?.desktop && unread.size) showHistory();
    } else if (secondary && activity.showingJob() && strip.contains(e.target as Node)) {
      void jobs.open();
    } else if (pressedOpenStrip && mode !== "closed" && (e.target as Element).closest(".ov-strip")) {
      if (mode === "hover") showApps();
      else close();
    } else if (secondary && config?.desktop && mode === "closed" && strip.contains(e.target as Node)) {
      showApps();
    }
    pressedOpenStrip = undefined;
  });
  strip.addEventListener("pointerdown", e => {
    if (!config?.desktop || e.button !== 0) return;
    const onInbox = inbox.contains(e.target as Node);
    pressedOpenStrip = mode === "closed" && !onInbox ? undefined : { x: e.screenX, y: e.screenY, inbox: onInbox };
    pressing = true;
    if (!secondary && e.isTrusted) strip.setPointerCapture(e.pointerId);
  });
  function resumeStrip() {
    retraction.schedule();
    window.setTimeout(drain, 600);
  }
  const release = (e: PointerEvent) => {
    if (pinPress && !pinPress.ended && pinPress.pointer === e.pointerId && e.button !== 2) {
      const ended = pinPress;
      ended.ended = true;
      clearDropTarget();
      if (e.type === "pointercancel") pinPress = undefined;
      if (e.type === "pointerup" && ended.moved && !ended.returning) {
        const target = targetAt(e.clientX, e.clientY)?.dataset.pin;
        if (target) {
          ended.returning = true;
          void movePin(ended.id, target);
        }
      }
      root.classList.remove("returning");
      if (isOverview() && !root.matches(":hover")) leaveHover();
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
    if (e.type === "pointerup") checkStripMotion(e);
    else pressedOpenStrip = undefined;
    pressing = false;
    if (!dragging()) resumeStrip();
  };
  window.addEventListener("pointerup", release);
  window.addEventListener("pointercancel", release);
  root.addEventListener("lostpointercapture", release);
  root.addEventListener("pointerleave", e => { if (!e.buttons) release(e); });
  window.addEventListener("keydown", e => { if (e.key === "Escape" && mode !== "closed") close(); });
  await listen<number|null>("island:ambient", ({payload}) => system.ambient(payload));
  await listen<boolean>("island:overlap", ({ payload }) => retraction.overlap(payload));
  await listen<string>("island:input", ({ payload }) => {
    if (!config?.desktop) return;
    if (payload === "drag") {
      pressedOpenStrip = undefined;
      activity.dragging(true);
      if (mode !== "closed") collapse();
      else refit();
      return;
    }
    // WebView pointer-up and capture loss can precede the native drag.
    // Only the native end guarantees the window can resize again.
    if (dragging()) {
      if (payload !== "drag-end" && payload !== "toggle") return;
      pressing = false;
      activity.dragging(false);
      updateUnread();
      refit();
      resumeStrip();
    }
    if (payload === "drag-end") return;
    pressing = false;
    // The native click can arrive on either side of the WebView click.
    if (payload === "toggle" && !pressedOpenStrip?.inbox && mode !== "history") {
      if(activity.showingJob()) void jobs.open(); else showApps();
    }
    if (payload === "dismiss" && (mode === "apps" || mode === "history" || mode === "hover" || mode === "tools")) collapse();
  });
  function notify(source: string, title: string, body: string) {
    receive({ kind:"local", source, title, body, at:Date.now() });
  }
  await listen<Notice>("island:notice", ({ payload }) => receive(payload));
  function receive(payload: Notice) {
    const n = { ...payload, at: Date.now() };
    if (!allowed(n) || history.isDuplicate(n)) return;
    const cfg = config;
    const merged = cfg && history.mergeCompletion(n, item => showBanner(item, cfg));
    if (merged) {
      if (mode === "notice" && current === merged) refreshBanner(merged);
      else if (mode === "hover") {
        updateHoverNotice();
        refit();
      } else if (mode === "history") refreshHistory();
      else if (mode === "apps") {
        const list = panel.querySelector<HTMLElement>(".recent-list");
        if (list) {
          const index = history.items.indexOf(merged);
          list.children[index]?.replaceWith(recentItem(merged));
        }
        refit();
      }
      return;
    }
    const appId=noticePin(n,config?.trayPins??[]);
    if(appId && cfg && showBanner(n,cfg))
      for(const pin of panel.querySelectorAll<HTMLElement>(".app-pin"))if(pin.dataset.pin===appId)bounce(pin,appId);
    const hadUndo = history.canUndo;
    const evicted = history.push(n);
    if (evicted && unread.delete(evicted)) {
      updateUnread();
      if (isOverview() && config && !showBanner(n, config)) updateHoverNotice();
    }
    if (hadUndo && !history.canUndo) updateUndo();
    if (mode === "history") {
      const list = panel.querySelector<HTMLElement>(".recent-list")!;
      const offset = list.scrollTop;
      if (inView(n)) {
        const newest = historyItem(n);
        list.prepend(newest);
        if (offset > 0) list.scrollTop = offset + (newest.nextElementSibling instanceof HTMLElement
          ? newest.nextElementSibling.offsetTop - newest.offsetTop : newest.offsetHeight);
      }
      if (evicted && inView(evicted)) list.lastElementChild?.remove();
      if (!list.childElementCount) showHistory(undefined, feed);
      else {
        updateCounts();
        refit();
      }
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
    if (!config || !showBanner(n, config)) return;
    unread.add(n);
    updateUnread();
    if (mode === "tools") {
      refit();
      return;
    }
    if (mode === "hover" && (isOverview() || !pressing)) {
      updateHoverNotice(n);
      refit();
      return;
    }
    if (quiet(n)) {
      refit();
      return;
    }
    if (mode === "hover") collapse();
    clearPendingHover();
    // Keep one pending banner per source. An active burst stacks in place
    // without resetting the deadline for other apps waiting their turn.
    if(current && priority(n,config)>priority(current,config) && !panel.querySelector(".notice-surface.reading")){
      queue=enqueue(queue,current,config);
      display(n);
      return;
    }
    if (current && sameSource(current, n) && priority(n,config)===priority(current,config) && !queue.length && !panel.querySelector(".notice-surface.reading")) {
      display(n);
      return;
    }
    queue=enqueue(queue,n,config);
    drain();
  }

  function configure(cfg: OverlayConfig) {
    const previous = config;
    config = cfg;
    root.toggleAttribute("data-dots",enabled(cfg,"dots"));
    root.toggleAttribute("data-edge-glow",cfg.desktop && enabled(cfg,"edgeGlow"));
    root.toggleAttribute("data-fusion",cfg.desktop && enabled(cfg,"fusion"));
    root.dataset.theme=cfg.islandOptions?.theme??"auto";
    root.dataset.dynamic=enabled(cfg,"dynamic")?"on":"off";
    root.toggleAttribute("data-spin",enabled(cfg,"spin"));
    root.toggleAttribute("data-vinyl",enabled(cfg,"vinyl"));
    if (!cfg.desktop) root.removeAttribute("data-strip-drag");
    activity.configure(cfg);
    summary.refresh();
    refreshSession();
    jobs.configure(cfg.desktop && enabled(cfg,"jobs"));
    system.configure(cfg);
    later.configure(cfg.desktop && enabled(cfg,"snooze"));
    clearPreview();
    spectrum(!!cfg.desktop && !!cfg.musicSpectrum, cfg.islandOptions?.spectrumSource === "player");
    if (isOverview() && previous?.overviewSections?.join() !== cfg.overviewSections?.join()) collapse();
    tools.configure();
    retraction.configure(!!(cfg.desktop && cfg.autoRetract), !!cfg.desktop && cfg.islandOptions?.smartHide === "1");
    const changed = previous?.anchor?.edge !== cfg.anchor?.edge;
    if (!config?.desktop || changed) cancelHover();
    if (!cfg.desktop) trends.clear();
    if (mode === "hover" && (changed || !cfg.desktop)) collapse();
    for (const id of jumps.keys()) if (!cfg.trayPins?.includes(id)) jumps.delete(id);
    for (const id of snapshots.keys()) if (!cfg.trayPins?.includes(id)) snapshots.delete(id);
    for (const id of states.keys()) if (!cfg.trayPins?.includes(id)) states.delete(id);
    history.retain(allowed);
    if (!history.canUndo) window.clearTimeout(undoTimer);
    queue = queue.filter(n => allowed(n) && showBanner(n, cfg)).sort((a,b)=>priority(b,cfg)-priority(a,cfg));
    for (const n of unread) if (!history.items.includes(n) || !showBanner(n, cfg)) unread.delete(n);
    updateUnread();
    if (!cfg.desktop) {
      pressing = false;
      pressedOpenStrip = undefined;
      root.classList.remove("tray-hover");
    }
    if (!cfg.desktop || (current && (!allowed(current) || !showBanner(current, cfg)))) {
      if (mode !== "closed") collapse();
      drain();
    } else if (mode === "hover") {
      if (isOverview() && previous?.trayPins?.join() !== cfg.trayPins?.join()) loadOverviewPins();
      updateHoverNotice();
      refit();
    } else if (mode === "apps") {
      if (previous?.anchor?.edge === cfg.anchor?.edge) {
        appScroll = readAppScroll();
        backToApps();
      } else showApps();
    } else if (mode === "history") {
      if (history.items.length) refreshHistory();
      else collapse();
    } else if (mode === "notice" && current) {
      refreshBanner(current);
    }
  }

  // Update content without restarting the entrance or the dismissal timer.
  function refreshBanner(n: Notice) {
    const surface = panel.querySelector<HTMLElement>(".notice-surface");
    if (surface) {
      surface.dataset.kind = n.kind;
      stack(surface,bannerCount(n));
    }
    panel.querySelector(".notice-open")?.replaceChildren(row(n, bannerCount(n)));
    refit();
  }
  return { configure, notify, sample(reading: Reading) { if (config?.desktop) trends.push(reading); } };
}
