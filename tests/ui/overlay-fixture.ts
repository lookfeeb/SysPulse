import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";

const monochrome = (color: string) => "data:image/svg+xml," + encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 20 20"><circle cx="10" cy="10" r="6" fill="' + color + '"/></svg>'
);

let settings: Record<string, unknown> = {};
export const overlayFixture = {
  transparency:true,
  usb:[] as unknown[],
  transfers:[] as unknown[],
  usbActions:[] as string[],
  clips: [1,2],
  clipPaused: false,
  clipRead: null as Promise<never> | null,
  clipActions: [] as string[],
  trafficReads: 0,
  trafficWarming: false,
  trafficDenied: false,
  trafficExhausted: false,
  reading: (temperature:number, memory:number, sampleAgeMs=0) => Promise.all([
    emit("overlay:stats",{cpu:{usagePercent:11},memory:{usedPercent:memory},network:{total:{bytesSentPerSec:3,bytesRecvPerSec:4}}}),
    emit("overlay:hardware",{sampleAgeMs,cpu:{packageTempC:temperature,frequencyMhz:3300}}),
  ]),
  codingLinks: [] as string[],
  codingNotice: (reply?: string) => emit("island:notice", {
    kind: "coding", source: "Codex", session: "task-110003", title: "本轮回复已完成",
    body: "可返回查看结果", reply,
  }),
  singleTask: (detail: string, elapsed: number | null, project = "Sysora", source = "Codex") => emit("island:tasks", [{
    source, id: "task-110001", state: "running", updated: Date.now(), elapsed,
    detail, project, quotaAt: 0, quota: [],
  }]),
  tasks: (first = "running", second = "waiting") => {
    const now = Date.now();
    return emit("island:tasks", ["Codex","Claude Code","Antigravity","Gemini CLI"].map((source,i)=>({
      source, id:"task-" + (110001+i), updated:now-10000, elapsed:85100+i*31400,
      project:["Sysora","控制台","AppKit",undefined][i],
      state:[first,second,"done","failed"][i],
      quotaAt:i===0 ? now-60000 : 0, quota:i===0 ? [{minutes:300,used:24,reset:now+7200000}] : [],
    })));
  },
  gitResult: null as [string,string,number,number,number,number|null] | null,
  mediaActions: [] as string[],
  seeks: [] as number[],
  previews: [] as string[],
  previewBounds: [] as number[][],
  previewWindows: [[101,"项目窗口",true],[102,"文档窗口",true]] as [number,string,boolean][],
  spectrumReads: 0,
  spectrumSource: null as string | null,
  unavailable: false,
  subscribed: false,
  playbackRate: 1,
  elapsed: 73,
  artworkReads: 0,
  mediaChanged: (artwork = false) => emit("island:media-changed", artwork),
  canSeek: true,
  playing: false,
  mediaAvailable: true,
  mediaTitle: "晴空下的列车",
  mediaCover: "",
  canPrevious: false,
  volumeSteps: [] as number[],
  failPreference: false,
  failTransport: false,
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
  overlap: (over: boolean) => emit("island:overlap", over),
  hover: (over: boolean) => emit("island:tray-hover", over),
  drop: (message: string) => emit("island:drop", message),
  returnToTray: (x: number, y: number) => emit("island:return", [x, y]),
  island: (desktop = true, edge = "left", offset = 5000, trayPins = ["sysora.exe","dark.exe","offline.exe"], items = ["cpu", "mem"]) => emit("overlay:config-changed", settings = {
    desktop, items, trayPins, autoRetract:false, monitorMode:"fixed", scene:"custom", scenes:[], noticeRules:[],
    noticeDurationMs: 4800, privatePreviews: false, mutedSources: [], hardwareAlerts:false, cpuAlertC:85, memoryAlertPct:90, bandwidthMonitor:false, clipboardHistory:false,
    windowsNotifications: true, anchor: {edge, offset}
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
    emit("overlay:stats", {cpu:{usagePercent:cpu},memory:{usedPercent:81},network:{total:{bytesSentPerSec:up,bytesRecvPerSec:down}}}),
    emit("overlay:hardware", {cpu:{packageTempC:60,frequencyMhz:4200},fans:[{rpm}],disks:[{readBytesPerSec:down,writeBytesPerSec:up,tempC:42}]}),
  ]),
};

mockWindows(location.search === "?secondary" ? "overlay-screen-test" : "overlay");
mockIPC((command, payload) => {
  switch (command) {
    case "island_bandwidth":
      overlayFixture.trafficReads++;
      if (overlayFixture.trafficExhausted) throw {code:"ETW_RESOURCES",message:"Windows 跟踪资源不足。"};
      if (overlayFixture.trafficDenied) throw new Error("拒绝访问");
      return overlayFixture.trafficWarming ? null : [
        {pid:11,name:"上传.exe",uploadBytesPerSec:304502,downloadBytesPerSec:30},
        {pid:12,name:"下载.exe",uploadBytesPerSec:2300,downloadBytesPerSec:6321321},
        {pid:13,name:"非常长的程序名称用于验证省略显示.exe",uploadBytesPerSec:34123,downloadBytesPerSec:3121241},
      ];
    case "island_clipboard_history": {
      const {action,id} = payload as {action:string,id:number};
      overlayFixture.clipActions.push(action);
      if (action === "list" && overlayFixture.clipRead) return overlayFixture.clipRead;
      if (action==="pause") overlayFixture.clipPaused = true;
      if (action==="resume") overlayFixture.clipPaused = false;
      if (action==="clear") overlayFixture.clips = [];
      if (action==="delete") overlayFixture.clips = overlayFixture.clips.filter(x=>x!==id);
      return {paused:overlayFixture.clipPaused,items:overlayFixture.clips.map(id=>({
        id,kind:id===1?"text":"image",at:Date.now(),preview:id===1?"周五下午三点 · 产品设计评审":"图片 · 840 × 520",
      }))};
    }
    case "island_open_coding":
      overlayFixture.codingLinks.push((payload as {id:string}).id);
      return "session";
    case "island_system_activity":return structuredClone({transparency:overlayFixture.transparency,color:"#2478db",operations:overlayFixture.transfers,usb:overlayFixture.usb});
    case "island_usb_action":{
      const {letter}=payload as {letter:string};
      overlayFixture.usbActions.push(letter);
      if(!letter)throw "设备正被占用，请关闭文件后重试";
      return;
    }
    case "island_git":return overlayFixture.gitResult;
    case "island_spectrum":
      overlayFixture.spectrumReads++;
      overlayFixture.spectrumSource = (payload as {source: string | null}).source;
      if (overlayFixture.unavailable) return [];
      return [10,30,50,70,30,80,30,10];
    case "island_dock_preview": {
      const {id,bounds} = payload as {id:string;bounds:number[]|null};
      overlayFixture.previews.push(id);
      if (bounds) overlayFixture.previewBounds.push(bounds);
      return structuredClone(overlayFixture.previewWindows);
    }
    case "island_media": {
      const {source,action} = payload as {source:string;action:string};
      overlayFixture.mediaActions.push(action);
      const previous = (payload as {previous: string[]}).previous;
      if (previous.length === 0) overlayFixture.artworkReads++;
      const {subscribed,playbackRate,elapsed} = overlayFixture;
      if (action === "seek") overlayFixture.seeks.push((payload as {position:number}).position);
      if (!overlayFixture.mediaAvailable || (action === "nowPlaying" && !source && !overlayFixture.playing)) {
        return {sources:[], selected:"", playing:false, subscribed};
      }
      if (overlayFixture.failTransport && action === "toggle") throw Error("不可用");
      if (action === "toggle") overlayFixture.playing = !overlayFixture.playing;
      return {sources:["播放器 A","播放器 B"], selected:source || "播放器 A",
        title:source === "播放器 B" ? "第二个音源" : overlayFixture.mediaTitle, artist:"演示艺人",
        elapsed, subscribed, playbackRate, duration:249, canSeek:overlayFixture.canSeek, playing:overlayFixture.playing,
        canToggle:true, canNext:true, canPrevious:overlayFixture.canPrevious, cover:subscribed && previous[1] === overlayFixture.mediaTitle && previous[0] === source ? null : overlayFixture.mediaCover};
    }
    case "island_volume": {
      const {steps} = payload as {steps:number};
      overlayFixture.volumeSteps.push(steps);
      return [50 + steps * 2, steps === 0];
    }
    case "plugin:menu|new": return [1, "fixture-menu"];
    case "plugin:menu|popup": overlayFixture.popupCalls++; return null;
    case "set_config": {
      if (overlayFixture.failPreference) throw new Error("模拟写入失败");
      const {args} = payload as {args:{patch:{overlay:Record<string, unknown>}}};
      return overlayFixture.preferences(args.patch.overlay);
    }
    case "island_tray_apps": overlayFixture.trayCalls++; return [
      {id:"sysora.exe",name:"Sysora",icon:"/app-icon.png"},
      {id:"dark.exe",name:"Dark",icon:monochrome("gray")},
      {id:"light.exe",name:"Light",icon:monochrome("white")},
      {id:"small.exe",name:"Small",icon:monochrome("black").replaceAll("128", "20")},
      {id:"solid.exe",name:"Solid",icon:"data:image/svg+xml," + encodeURIComponent(
        '<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128"><rect width="128" height="128" rx="32" fill="#04d268"/></svg>'
      )},
      ...Array.from({length:12}, (_, i) => ({id:i + ".exe",name:"App " + i,icon:"/app-icon.png"})),
    ].filter(app => app.id === "sysora.exe" || overlayFixture.statuses.some(s => s.id === app.id));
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
    case "cancel_island_job": return true;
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

// Use the same instance when Vite adds a module timestamp.
Object.assign(window,{overlayFixture,emitFixture:emit});
