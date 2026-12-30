import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";

const monochrome = (color: string) => "data:image/svg+xml," + encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 20 20"><circle cx="10" cy="10" r="6" fill="' + color + '"/></svg>'
);

let settings: Record<string, unknown> = {};
export const overlayFixture = {
  failPreference: false,
  preferences: (patch: Record<string, unknown>) => {
    settings = { ...settings, ...patch };
    return emit("overlay:config-changed", structuredClone(settings));
  },
  showCalls: 0,
  popupCalls: 0,
  trayCalls: 0,
  stateCalls: 0,
  moves: [] as {id:string;target:string}[],
  failMove: false,
  statuses: ["dark.exe","light.exe","small.exe","solid.exe",
    ...Array.from({length:12}, (_, i) => i + ".exe")].map(id =>
    ({id, unread:null as number | null, syncing:false, snapshot:""})),
  openError: "",
  opened: [] as string[],
  menus: [] as string[],
  unpinned: [] as string[],
  hover: (over: boolean) => emit("island:tray-hover", over),
  drop: (message: string) => emit("island:drop", message),
  returnToTray: (x: number, y: number) => emit("island:return", [x, y]),
  island: (desktop = true, edge = "left", offset = 5000, trayPins = ["syspulse.exe","dark.exe","offline.exe"], items = ["cpu", "mem"]) => emit("overlay:config-changed", settings = {
    desktop, items, trayPins, quietIsland: false, quietUntil: 0, noticeDurationMs: 4800, privatePreviews: false, mutedSources: [],
    windowsNotifications: true, codingNotifications: true, anchor: {edge, offset}
  }),
  input: (action: string) => emit("island:input", action),
  notify: (title: string, kind = "coding", source = kind === "coding" ? "Codex" : "Windows",
    body = "可返回查看结果") => emit("island:notice", {kind, title, body, source}),
  sizes: [] as { width: number; height: number; expanded: boolean; side?: number[] | null }[],
  regionCalls: [] as {regions:{key:string;left:number;top:number;right:number;bottom:number}[]}[],
  items: ["net-down", "cpu", "cpu-temp", "mem", "fan-rpm"],
  configure: (items: string[], edge?: "left" | "right" | "top") =>
    emit("overlay:config-changed", { items, desktop: !!edge, anchor: edge ? {edge} : null }),
  publish: (up: number, down: number, cpu = 100, rpm = 1403) => Promise.all([
    emit("stats:update", {cpu:{usagePercent:cpu},memory:{usedPercent:81},network:{total:{bytesSentPerSec:up,bytesRecvPerSec:down}}}),
    emit("hw:update", {cpu:{packageTempC:60,frequencyMhz:4200},fans:[{rpm}],disks:[{readBytesPerSec:down,writeBytesPerSec:up,tempC:42}]}),
  ]),
};

mockWindows("overlay");
mockIPC((command, payload) => {
  switch (command) {
    case "plugin:menu|new": return [1, "fixture-menu"];
    case "plugin:menu|popup": overlayFixture.popupCalls++; return null;
    case "set_config": {
      if (overlayFixture.failPreference) throw new Error("模拟写入失败");
      const {args} = payload as {args:{patch:{overlay:Record<string, unknown>}}};
      return overlayFixture.preferences(args.patch.overlay);
    }
    case "island_tray_apps": overlayFixture.trayCalls++; return [
      {id:"syspulse.exe",name:"SysPulse",icon:"/app-icon.png"},
      {id:"dark.exe",name:"Dark",icon:monochrome("gray")},
      {id:"light.exe",name:"Light",icon:monochrome("white")},
      {id:"small.exe",name:"Small",icon:monochrome("black").replaceAll("128", "20")},
      {id:"solid.exe",name:"Solid",icon:"data:image/svg+xml," + encodeURIComponent(
        '<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128"><rect width="128" height="128" rx="32" fill="#04d268"/></svg>'
      )},
      ...Array.from({length:12}, (_, i) => ({id:i + ".exe",name:"App " + i,icon:"/app-icon.png"})),
    ].filter(app => app.id === "syspulse.exe" || overlayFixture.statuses.some(s => s.id === app.id));
    case "island_tray_state": overlayFixture.stateCalls++; return structuredClone(overlayFixture.statuses);
    case "island_move_pin":
      overlayFixture.moves.push(payload as {id:string;target:string});
      return !overlayFixture.failMove;
    case "island_unpin_app": overlayFixture.unpinned.push((payload as {id:string}).id); return true;
    case "island_app_menu":
      overlayFixture.menus.push((payload as {id:string}).id);
      if (overlayFixture.openError) throw {code: overlayFixture.openError};
      return null;
    case "island_open_app":
      overlayFixture.opened.push((payload as {id:string}).id);
      if (overlayFixture.openError) throw {code: overlayFixture.openError};
      return null;
    case "show_config_window": overlayFixture.showCalls++; return null;
    case "get_overlay_config": return {items:overlayFixture.items,desktop:false,anchor:null};
    case "resize_overlay": overlayFixture.sizes.push((payload as {args:typeof overlayFixture.sizes[number]}).args); return null;
    case "register_overlay_tooltip_regions": overlayFixture.regionCalls.push((payload as {args:typeof overlayFixture.regionCalls[number]}).args); return null;
    default: throw new Error(`隔离验收未实现命令: ${command}`);
  }
}, {shouldMockEvents:true});

// Use the production markup and script for layout and context-menu checks.
const markup = new DOMParser().parseFromString(await (await fetch("/overlay/index.html")).text(), "text/html");
document.body.append(markup.getElementById("root")!);
await import("../../overlay/overlay");
