import packageInfo from '../../package.json';
import { defaultAppearance } from "../../src/utils/islandAppearance";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { AiSessionSummary, AppConfig, ScanResult, Snapshot } from "../../src/bindings";
import type { CleanResult, HwSnapshot, FanHw, FanControlStatus } from "../../src/bindings";
import { emit } from "@tauri-apps/api/event";
import dayjs from "dayjs";
import type { Channel } from "@tauri-apps/api/core";
import type { DailyTraffic, HistoryQuery, HistoryChange } from "../../src/bindings";

export const trafficFixture = {
  channel: null as Channel<HistoryChange> | null,
  calls: [] as HistoryQuery[], delayMs: 0, fail: false,
  exports: [] as HistoryQuery[],
  rows: Array.from({ length: 31 }, (_, i) => ({ date: dayjs().subtract(i, "day").format("YYYY-MM-DD"),
    iface: null, bytesRecv: (i + 1) * 1024 ** 3, bytesSent: (i + 1) * 512 * 1024 ** 2 })) as DailyTraffic[],
};
export const autostartFixture = { enabled: new URLSearchParams(location.search).has("autostart-enabled"), delayMs: 600, reads: 0, writes: 0, fail: false };

// Only this test entry imports the mock. No native commands or real files are accessed.
const config: AppConfig = { schemaVersion: 1, general: { sampleIntervalMs: 1000, adaptiveInterval: false }, overlay: { ...defaultAppearance, overviewSections:["music","coding","metrics","apps","unread"], musicSpectrum:false, dockPreview:false, autoRetract:false, monitorMode:"fixed", scene:"custom", scenes:[], noticeRules:[], hideFullscreen:false, wheelVolume:false, hardwareAlerts:false, cpuAlertC:85, memoryAlertPct:90, bandwidthMonitor:false, clipboardHistory:false, items: [], desktop: false, anchor: null, trayPins: [], keepTrayIcons: [], foldTray: true, manageBanners: false, codingHooks: false, windowsNotifications: false, codingNotifications: false, noticeDurationMs: 4800, privatePreviews: false, mutedSources: [] }, network: { monitorMode: "all", monitorInterfaces: [], includeLoopback: false, includeVirtual: false }, history: { retainDays: 30 } };
if (new URLSearchParams(location.search).has("overlay-order")) {
  config.overlay.items = ["net-down", "net-up", "cpu", "cpu-temp", "mem", "disk-read", "disk-write", "fan-rpm"];
}
let trusted = 0;
export const pinsFixture = {
  checks: 0, permissions: 0,
  scans: 0, edits: 0, failEdit: false, failScan: false,
  async replace(ids: string[]) {
    config.overlay.trayPins = ids;
    config.overlay.keepTrayIcons = config.overlay.keepTrayIcons.filter(id => ids.includes(id));
    await emit("config:changed", structuredClone(config));
  },
};
if (new URLSearchParams(location.search).has("island-pins")) {
  config.overlay.desktop = true;
  config.overlay.trayPins = ["sysora.exe", "example.exe", "music.exe", "offline.exe"];
}
export const overlayOrderFixture = { writes: [] as AppConfig["overlay"]["items"][], delayMs: 150, failNext: false };
let sessions: AiSessionSummary[] = Array.from({length: 10000}, (_, i) => ({ sessionId: `fixture-${i}`, title: `验收会话 ${String(i).padStart(5, '0')}`, sessionType: i % 2 ? 'claude' : 'gemini', source: i % 2 ? 'claude' : 'gemini', workspaceHash: 'fixture-workspace', workspaceDirectory: 'C:/Synthetic/Fixture', messageCount: 80, fileSize: 1000, createdAt: Date.now() - i * 1000, modifiedAt: Date.now() - i * 1000 }));
let sessionWorkspaces = ['fixture-workspace'];
if (new URLSearchParams(location.search).has('session-sidebar')) {
  sessionWorkspaces = ['project-a', 'project-b', 'claude:C:/Synthetic/Empty', 'project-readonly'];
  sessions = sessions.slice(0, 30).map((s, i) => ({...s, workspaceHash:'project-a', workspaceDirectory:'C:/Synthetic/Work/Sysora',
    title: i === 0 ? 'codex://threads/01a14a07-57f0-7ff0-adcd-58f5f2da1011改进硬件数据采集与会话管理的交互体验' : i === 1 ? '长标题'.repeat(45) + '尾部检索目标' : `项目会话 ${i}：检查请求、切换与分页`,
    modifiedAt:Date.now()-i*3600000 }));
  sessions.push({...sessions[0],sessionId:'project-b-1',workspaceHash:'project-b',workspaceDirectory:'D:/Synthetic/Archive/Sysora',title:'归档项目的独立会话'});
  sessions.push({...sessions[0],sessionId:'@readonly/1',source:'antigravity-backup',workspaceHash:'project-readonly',workspaceDirectory:'C:/Synthetic/Backups',title:'只读备份记录'});
}
export const sessionFixture = {
  jump: (source:string, session:string) => emit("island:session", [source,session,"Claude Code"]),
  fallback: 0,
  listCalls: 0, loadCalls: [] as Array<{sessionId:string;page:number}>, deleteCalls: 0,
  listDelayMs: 0, loadDelayMs: 0, failNextList: false, failNextLoad: false,
  get remaining() { return sessions.length; },
};
const scan: ScanResult = {scanId: 'fixture-scan', categories: [{id:'node-cache',name:'Node 缓存（测试）',description:'内存模拟数据',sizeBytes:1024,fileCount:2,riskLevel:'safe',defaultSelected:true,minAgeDays:7,paths:[{path:'C:/Synthetic/Fixture/cache',sizeBytes:1024,fileCount:2,matchedRule:'fixture',source:'fixture',volumeSerial:1,fileId:1}]}],totalSizeBytes:1024,totalFileCount:2,scannedAtMs:Date.now(),durationMs:100,scannedPaths:1,skippedPaths:0,ignoredPaths:0,hotspotCount:0,scoutWorkers:1,engineerWorkers:1,scoutTasks:1,engineerTasks:1,projectRoots:[],warnings:[],complete:true,cancelled:false};
const failConfig = new URLSearchParams(location.search).has('config-failure');
if (new URLSearchParams(location.search).has('cleanup-paths')) {
  scan.categories[0].paths = [
    String.raw`\\?\C:\Synthetic\中文 项目\target`,
    String.raw`\\?\UNC\server\share\项目\cache`,
  ].map(path => ({...scan.categories[0].paths[0], path, sizeBytes:512, fileCount:1}));
  scan.scannedPaths = 2;
}
const backgroundCleanup = new URLSearchParams(location.search).has('cleanup-background');
let finishLarge: ((cancelled:boolean)=>void) | undefined;
let pendingScan: ((result: ScanResult) => void) | null = null;
let pendingClean: ((result: CleanResult) => void) | null = null;
let hardwareSnapshot: HwSnapshot | null = null;
let hardwareFanControl: FanControlStatus = {fuseHold:false,fuseReason:null,maxTempC:null,entries:[]};
export const hardwareFixture = {
  publishSystemPeriod: (sampleIntervalMs: number) =>
    emit("stats:update", { timestampMs: Date.now(), network:{ sampleIntervalMs } }),
  async publishSnapshot(snapshot: HwSnapshot) {
    hardwareSnapshot = snapshot;
    await emit('hw:helper-status', { status: 'running', reason: null });
    await emit('hw:update', snapshot);
  },
  fanWrites: [] as Array<{fanId:string;mode:string;pwm?:number}>,
  fanWriteDelayMs: 150,
  failNextFanWrite: false,
  async publish(fans?: FanHw[]) {
    hardwareSnapshot = {
      timestampMs: Date.now(), cpu: { name: '模拟 CPU', packageTempC: 62, totalUsage: null,
        perCoreUsage: [null, 35], perCoreTempsC: [null, 64], frequencyMhz: 3500, powerW: 45 },
      memory: null, gpus: [], disks: [], motherboard: null,
      fans: fans ?? [{ id: '/fixture/fan/0', name: '模拟风扇', rpm: 900, pwmPercent: 35, controllable: true }],
    };
    await emit('hw:helper-status', { status: 'running', reason: null });
    await emit('hw:update', hardwareSnapshot);
  },
};
export const cleanupFixture = {
  directoryChoices: [] as string[],
  revealCalls: [] as string[][],
  failNextReveal: false,
  scanCalls: 0,
  scanRoots: [] as string[],
  cleanCalls: 0,
  async progress(scannedPaths: number) {
    await emit('cleanup:scan-progress', {stage:'scout',phase:'模拟深度扫描',scannedPaths,
      skippedPaths:0,ignoredPaths:0,scoutTasks:3,engineerTasks:2,currentPath:'C:/Synthetic/Fixture',done:false,cancelled:false});
  },
  finishScan(cancelled = false) {
    const resolve = pendingScan;
    pendingScan = null;
    resolve?.({...scan,scanId:`fixture-scan-${this.scanCalls}`,scannedAtMs:Date.now(),
      complete:!cancelled,cancelled});
  },
  finishClean(cancelled = false) {
    const resolve = pendingClean;
    pendingClean = null;
    resolve?.({freedBytes:512,deletedFiles:1,skippedFiles:1,cancelled,errors:[],paths:[{category:'应用缓存',path:'C:/Synthetic/Fixture/cache',freedBytes:512,deletedFiles:1,changedFiles:0,missingFiles:0,busyFiles:cancelled?0:1,failedFiles:0,cancelledFiles:cancelled?1:0,examples:[]}]});
  },
};
let configAttempts = 0;
let authorized = false;
const oauthStatus = () => ({oauthSupported:true,authorized,expiresAt:Math.floor(Date.now()/1000)+3600,expiringSoon:false,expired:false,refreshFailed:false,needsReauth:false,message:null});
export const mcpFixture = {
  listCalls: [] as string[], overviewCalls: 0, oauthCalls: 0, toggleCalls: 0, readDelayMs: 0, failNextRead: false,
};
let mcpDisabled = false;
mockWindows('config');
mockIPC(async (cmd, payload) => {
  const args = (payload as { args?: Record<string, any> } | undefined)?.args ?? {};
  switch (cmd) {
    case 'plugin:opener|reveal_item_in_dir':
      cleanupFixture.revealCalls.push((payload as {paths:string[]}).paths);
      if (cleanupFixture.failNextReveal) {
        cleanupFixture.failNextReveal = false;
        throw new Error('模拟目录已不存在');
      }
      return null;
    case 'island_displays': return [
      {name:"Left", x:-960,y:540,width:1920,height:1080,scale:100},
      {name:"Main", x:1280,y:720,width:2560,height:1440,scale:150},
    ];
    case 'island_hook_plan': return [["Claude Code","追加到 .claude/settings.json",["StopFailure","PreCompact"]]];
    case 'island_trust_codex': trusted = 14; return true;
    case 'island_takeover_status': {
      pinsFixture.checks++;
      const active = config.overlay.foldTray
        ? config.overlay.trayPins.filter(id => !config.overlay.keepTrayIcons.includes(id)) : [];
      return {
        hidden: active.filter(id => id === "example.exe"),
        folded: active.filter(id => ["example.exe","music.exe"].includes(id)),
        banners: config.overlay.manageBanners ? 2 : 0,
        hooks: config.overlay.codingHooks ? ["Codex","Claude Code","Gemini CLI","Antigravity",...(config.overlay.islandOptions?.hookCopilot === "1" ? ["VS Code Copilot"] : [])] : [],
        codexReview: { total: 14, trusted, disabled: 0 },
        warnings: [],
      };
    }
    case 'island_tray_apps':
      pinsFixture.scans++;
      if (pinsFixture.failScan) throw new Error("模拟读取失败");
      return [{id:"sysora.exe",name:"Sysora",icon:"/app-icon.png"},{id:"example.exe",name:"Example",icon:""},
        {id:"music.exe",name:"Music",icon:""}];
    case 'island_move_pin':
    case 'island_unpin_app': {
      const {id, target} = payload as {id:string; target:string};
      pinsFixture.edits++;
      await new Promise(resolve => setTimeout(resolve, 75));
      if (pinsFixture.failEdit) throw new Error("模拟写入失败");
      const pins = [...config.overlay.trayPins];
      const from = pins.indexOf(id);
      const to = pins.indexOf(target);
      if (from < 0 || (cmd === "island_move_pin" && to < 0)) return false;
      pins.splice(from, 1);
      if (cmd === "island_move_pin") pins.splice(to, 0, id);
      await pinsFixture.replace(pins);
      return true;
    }
    case 'island_notification_access': pinsFixture.permissions++; return true;
    case 'island_preview': case 'island_system_settings': return null;
    case 'get_config':
      if (failConfig && ++configAttempts <= 2) throw new Error('模拟配置读取失败');
      await new Promise(resolve => setTimeout(resolve, 300));
      return config;
    case 'set_config': {
      const patch = args.patch as Partial<AppConfig>;
      if (patch.overlay?.items) overlayOrderFixture.writes.push([...patch.overlay.items]);
      await new Promise(resolve => setTimeout(resolve, overlayOrderFixture.delayMs));
      if (overlayOrderFixture.failNext) {
        overlayOrderFixture.failNext = false;
        throw new Error('模拟保存失败');
      }
      Object.assign(config, { ...patch, general: { ...config.general, ...patch.general },
        overlay: { ...config.overlay, ...patch.overlay } });
      return structuredClone(config);
    }
    case 'get_realtime_stats': case 'plugin:updater|check': return null;
    case 'get_hw_snapshot': return hardwareSnapshot && Date.now() - hardwareSnapshot.timestampMs < 5000 ? hardwareSnapshot : null;
    case 'get_helper_status': return hardwareSnapshot ? 'running' : 'unavailable';
    case 'get_fan_control_state': return hardwareFanControl;
    case 'set_fan_manual': case 'set_fan_curve': case 'reset_fan_control': {
      const mode = cmd==='set_fan_curve' ? 'curve' : cmd==='set_fan_manual' ? 'manual' : 'bios';
      hardwareFixture.fanWrites.push({fanId:args.fanId,mode,pwm:args.pwm});
      await new Promise(r=>setTimeout(r,hardwareFixture.fanWriteDelayMs));
      if (hardwareFixture.failNextFanWrite) {hardwareFixture.failNextFanWrite=false;throw new Error('模拟风扇写入失败');}
      hardwareFanControl = {...hardwareFanControl, maxTempC: Math.max(hardwareSnapshot?.cpu?.packageTempC ?? 0,
        ...(hardwareSnapshot?.gpus ?? []).map(gpu => gpu.tempC ?? 0)), entries:hardwareFanControl.entries.filter(e=>e.fanId!==args.fanId)};
      if (mode!=='bios') hardwareFanControl.entries.push({fanId:args.fanId,mode,manualPwm:args.pwm??40,curve:args.curve??[],lastWrittenPwm:args.pwm??null,writeFailures:0});
      return hardwareFanControl;
    }
    case 'get_app_info': return {name:'Sysora',version:packageInfo.version,os:'Windows',arch:'x64',configDir:'C:/Synthetic',logsDir:'C:/Synthetic',dbFile:'C:/Synthetic/fixture.db'};
    case 'is_admin': return true;
    case 'autostart_is_enabled': {
      autostartFixture.reads++;
      const enabled = autostartFixture.enabled;
      await new Promise(resolve => setTimeout(resolve, autostartFixture.delayMs));
      if (autostartFixture.fail) throw new Error('模拟自启状态读取失败');
      return enabled;
    }
    case 'autostart_enable': case 'autostart_disable':
      autostartFixture.writes++;
      autostartFixture.enabled = cmd === 'autostart_enable';
      return null;
    case 'unwatch_traffic_history':
      if (trafficFixture.channel?.id === (payload as {id:number}).id) trafficFixture.channel = null;
      return null;
    case 'query_traffic_history': {
      const {query, onChange} = payload as {query:HistoryQuery; onChange:Channel<HistoryChange>};
      trafficFixture.calls.push(query);
      const rows = trafficFixture.rows.filter(row => (!query.from || row.date >= query.from) && (!query.to || row.date <= query.to)).map(row => ({...row}));
      await new Promise(resolve => setTimeout(resolve, trafficFixture.delayMs));
      if (trafficFixture.fail) throw new Error('模拟流量读取失败');
      trafficFixture.channel = onChange;
      if (query.granularity === 'day') return rows;
      const months = new Map<string, DailyTraffic>();
      rows.forEach(row => {
        const date = row.date.slice(0,7);
        const total = months.get(date) ?? {date,iface:null,bytesRecv:0,bytesSent:0};
        total.bytesRecv += row.bytesRecv;
        total.bytesSent += row.bytesSent;
        months.set(date,total);
      });
      return [...months.values()];
    }
    case 'plugin:dialog|save': return 'C:/Synthetic/traffic.csv';
    case 'export_traffic_csv': trafficFixture.exports.push(args.query); return {savedTo:args.path,rows:trafficFixture.rows.length};
    case 'ai_get_mcp_overview': mcpFixture.overviewCalls++; return {totalServers:1,enabledServers:1,clients:[{client:'codex',totalServers:1,enabledServers:1}]};
    case 'ai_get_mcp_servers':
      mcpFixture.listCalls.push(args.client);
      await new Promise(resolve => setTimeout(resolve, mcpFixture.readDelayMs));
      if (mcpFixture.failNextRead) { mcpFixture.failNextRead = false; throw new Error('模拟 MCP 读取失败'); }
      return args.client==='codex' ? [{name:'隔离 OAuth',client:'codex',type:'http',detail:'https://example.invalid/mcp',disabled:mcpDisabled}] : [];
    case 'ai_mcp_oauth_status': mcpFixture.oauthCalls++; return oauthStatus();
    case 'ai_toggle_mcp_server': mcpFixture.toggleCalls++; mcpDisabled = args.disabled; return null;
    case 'plugin:dialog|open': return cleanupFixture.directoryChoices.shift() ?? null;
    case 'ai_mcp_oauth_authorize': authorized=true; return null;
    case 'ai_mcp_oauth_refresh': return oauthStatus();
    case 'ai_mcp_oauth_revoke': authorized=false; return '已撤销模拟授权';
    case 'ai_list_session_tree': {
      sessionFixture.listCalls++;
      const result = {workspaces:[...sessionWorkspaces],sessionsByWorkspace:Object.fromEntries(sessionWorkspaces.map(hash=>[hash,sessions.filter(s=>s.workspaceHash===hash)]))};
      await new Promise(r=>setTimeout(r,sessionFixture.listDelayMs));
      if (sessionFixture.failNextList) { sessionFixture.failNextList=false; throw new Error('模拟会话列表读取失败'); }
      return result;
    }
    case 'ai_load_session': {
      sessionFixture.loadCalls.push({sessionId:args.sessionId,page:args.page});
      const summary = sessions.find(s=>s.sessionId===args.sessionId && s.workspaceHash===args.workspaceHash)!;
      await new Promise(r=>setTimeout(r, sessionFixture.loadDelayMs || (args.sessionId==='fixture-1' ? 300 : 20)));
      if (sessionFixture.failNextLoad) { sessionFixture.failNextLoad=false; throw new Error('模拟会话正文读取失败'); }
      return {sessionId:summary.sessionId,title:summary.title,sessionType:summary.source,workspaceDirectory:summary.workspaceDirectory,conversationSummary:null,totalMessages:80,page:args.page,pageSize:args.pageSize,history:Array.from({length:Math.min(args.pageSize,80-(args.page-1)*args.pageSize)},(_,i)=>({message:{role:i%2?'assistant':'user',id:`${args.page}-${i}`,isHidden:false,content:[{type:'text',text:`${summary.title} 正文 ${(args.page-1)*args.pageSize+i+1}`}]}}))};
    }
    case 'ai_delete_session': sessionFixture.deleteCalls++; sessions = sessions.filter(s=>s.sessionId!==args.sessionId || s.workspaceHash!==args.workspaceHash); return null;
    case 'ai_delete_workspace': sessionFixture.deleteCalls++; sessions = sessions.filter(s=>s.workspaceHash!==args.workspaceHash); sessionWorkspaces=sessionWorkspaces.filter(hash=>hash!==args.workspaceHash); return null;
    case 'ai_refresh_session_cache': return null;
    case 'island_open_coding': sessionFixture.fallback++; return "tool";
    case 'scan_large_files': {
      await emit("island:job",{kind:"large",seq:10,id:8,count:12345,state:"active"});
      await emit("island:job",{kind:"large",seq:7,id:4,count:1,state:"active"});
      return new Promise(resolve => {
        finishLarge = cancelled => resolve({totalScanned:12345,cancelled,files:[
          {sizeBytes:123456789,path:"C:/Synthetic/Fixture/large.bin"},
        ]});
      });
    }
    case 'cancel_island_job':
      if((payload as {id:number}).id !== 8) return false;
      finishLarge?.(true);
      return true;
    case 'scan_cleanup':
      cleanupFixture.scanCalls++;
      cleanupFixture.scanRoots = args.projectRoots ?? [];
      return backgroundCleanup ? new Promise<ScanResult>(resolve => { pendingScan = resolve; }) : scan;
    case 'cancel_cleanup': cleanupFixture.finishClean(true); return true;
    case 'cancel_cleanup_scan': cleanupFixture.finishScan(true); return true;
    case 'clean_categories':
      cleanupFixture.cleanCalls++;
      return backgroundCleanup ? new Promise<CleanResult>(resolve => { pendingClean = resolve; })
        : {freedBytes:1024,deletedFiles:2,skippedFiles:0,cancelled:false,paths:[],errors:[]};
    default: throw new Error(`隔离验收未实现命令: ${cmd}`);
  }
}, { shouldMockEvents: true });
const { useLiveStore } = await import('../../src/stores/liveStore');
for (let i = 0; i < 12; i++) {
  const snapshot: Snapshot = {timestampMs:Date.now()-12000+i*1000,cpu:{usagePercent:20+i,perCore:null,model:'Fixture CPU',physicalCores:4},memory:{totalBytes:8e9,usedBytes:4e9,usedPercent:50,swapTotalBytes:0,swapUsedBytes:0},network:{sampleIntervalMs:1000,interfaces:[],total:{luid:0,name:'Fixture',description:'模拟网卡',isUp:true,isPhysical:true,bytesSentTotal:1024,bytesRecvTotal:2048,acceptedBytesSentTotal:1024,acceptedBytesRecvTotal:2048,bytesSentPerSec:100+i*50,bytesRecvPerSec:200+i*100}}};
  useLiveStore.getState().push(snapshot);
}
await import('../../src/main');
