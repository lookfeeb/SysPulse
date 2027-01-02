# 隔离界面验收

本入口使用 Tauri 的 `mockIPC` / `mockWindows` 加载真实组件；未知命令报错，模拟扫描、删除和 OAuth 只改变内存数据，刷新后恢复。它不进入生产构建，也不代替真实桌面、文件系统、硬件或 OAuth 服务验收。

在仓库根运行：

```powershell
node node_modules/vite/bin/vite.js --host 127.0.0.1 --port 5175
```

打开 `http://127.0.0.1:5175/tests/ui/index.html`。类型检查命令为 `npx --no-install tsc -p tests/ui/tsconfig.json`；其他检查见[项目 README](../../README.md)。

执行以下控制台脚本前，若刚修改源码触发了 HMR，请重启 Vite 并刷新页面。热更新入口可能带有 `?t=...`；再导入不带时间戳的 fixture 会重新执行 mockIPC、重置监听，导致验收状态失真。

## 场景

显示顺序：打开 `?overlay-order` 并进入“通用”，提供 6 个模拟显示项。控制台执行 `await (await import('/tests/ui/overlay-order-check.ts')).checkOverlayOrder()`，检查点击阈值、快速跨项拖动、稳定落点、高亮、单次保存、多指隔离、取消、延迟/失败回退和外部配置变更。该脚本使用浏览器 PointerEvent 与模拟 IPC；还需用真实鼠标/键盘检查捕获、跟手效果和焦点。分别用宽窗口单行、窄窗口换行验证；空格选中，左右移动，上下跨行，Home/End 到首尾，空格/Enter 保存，Esc/Tab 取消。保存期间禁用重复编辑，键盘焦点保留。

流量与自启：导入 `trafficFixture`、`autostartFixture`（`/tests/ui/fixtures.ts`）。默认提供最近 31 天的合成流量；运行 `tests/ui/history-live.py` 验证空闲零轮询、行推送及切页恢复，用 `trafficFixture.channel?.onmessage({event:'Row',row})` 模拟行更新，`fail` / `delayMs` 可验证失败保留与慢请求。`calls` / `exports` 记录查询和导出参数，导出只记录内存调用。`?autostart-enabled` 从开启状态启动；`autostartFixture.delayMs` 默认 600 ms，反复切入通用页时已确认开关不应加载闪动，真实启停操作仅修改模拟状态。

`?cleanup-paths` 使用带扩展前缀的盘符与 UNC 路径；路径显示应去掉前缀，点击后 `cleanupFixture.revealCalls` 保存原始路径，勾选不变。设置 `cleanupFixture.failNextReveal = true` 可检查定位失败提示。

`/tests/ui/overlay.html` 加载真实悬浮窗和模拟菜单。导入 `overlayFixture`（`/tests/ui/overlay-fixture.ts`）检查布局与菜单调用：右键增加 `popupCalls`。双击由原生鼠标入口处理，浏览器页面不模拟这条链路，见下方真实鼠标验收。

调用 `await overlayFixture.publish(38.6 * 1024 ** 2, 7.22 * 1024 ** 2)` 检查完整网速单位与两行布局；`sizes` 保存窗口尺寸请求，`configure(items)` 切换模拟显示项。可用 `publish(0, 128, 73, 0)` 验证数值变短后窗口收缩，所有调用仅影响隔离页面。

加入 `disk-read` 显示项后检查“硬”“盘”竖排、读取/写入 SVG 图标和完整单位。`regionCalls` 记录悬停区域：按下鼠标后最后一次 `regions` 为空，后续刷新仍为空，离开后恢复。自绘提示面板在 Rust 原生测试中检查；设置 `SYSORA_TOOLTIP_PREVIEW` 为 BMP 路径可导出同一绘制函数的预览。

任务栏层级必须在真实 Windows 桌面验证，浏览器模拟入口不能覆盖：打开、关闭开始菜单和搜索面板时，悬浮窗应持续可见、读数继续刷新，菜单焦点不被抢走；改变显示项后窗口仍紧贴通知区域，悬停卡和双击入口有效。另检查负坐标副屏、DPI 调整和自动隐藏任务栏；手动重启 Explorer 后，悬浮窗应在后备检查周期（2 秒）内开始销毁失效 WebView，旧窗口清理后通常在下一周期重新显示，随后读数刷新、双击和右键菜单均应可用。连续重启两次再验一次，并在主窗口隐藏及最小化时分别双击检查。Windows 11 打开开始菜单会把任务栏从桌面 band 1 切到系统 band 6，普通置顶窗口无法跨层级显示。

原生回归运行 `cargo test --manifest-path src-tauri/Cargo.toml --locked --lib windows_api::taskbar -- --test-threads=1`，覆盖任务栏子窗口挂载、负坐标定位、重复检查不重绘、撤销顶层置顶、兄弟窗口层级恢复、WebView2 后代窗口命中、挂载失败回滚及父窗口销毁后的新窗口挂载。测试使用离屏合成窗口，不重启真实 Explorer。

新增回归还覆盖任务栏广播、句柄/进程复用、宿主 HWND 仍存在时主动销毁、异步清理期间避免重复创建，以及 WebView 子窗口的鼠标激活请求不会交给任务栏吞掉。层级通知测试显式发送 `NotifyWinEvent`，通过真实系统钩子验证回调，避免依赖离屏合成窗口是否自动产生通知。

Windows 任务栏模式的双击由原生鼠标入口处理，仅在悬浮窗及其 WebView2 后代 HWND 内识别按下/松开序列，使用系统双击时间和距离设置；拖动、右键、窗口外点击会取消序列。钩子不拦截鼠标消息，识别后向 UI 线程投递打开主窗口的消息，窗口销毁时解除钩子。

真实鼠标验收：运行 `cargo test --manifest-path src-tauri/Cargo.toml --locked --features desktop-tests --lib physical_double_click_opens_hidden_minimized_and_recreated_overlay -- --ignored --test-threads=1 --nocapture`，在“Sysora 悬浮窗双击验收”的蓝色区域双击。前两轮主窗口打开后关闭它继续；测试分别验证隐藏、最小化、悬浮窗重建三种情况，断言主窗口可见且获得前台焦点。这个测试页面没有任何网页双击处理，也不直接调用打开窗口命令，必须通过真实鼠标走完整原生链路；它使用测试父窗口和独立浏览器配置，不重启 Explorer。

独立运行 `cargo test --manifest-path src-tauri/Cargo.toml --locked --features desktop-tests --lib shell_broadcast_recreates_a_live_tauri_host_and_settings_ipc_still_works -- --ignored --test-threads=1` 可用真实 Tauri/WebView2 验证两轮“宿主仍存活 → 重建广播 → 销毁/注册移除 → 同名重建 → 打开设置 IPC”。该测试使用独立临时浏览器配置和离屏窗口，不启动采样、不读取用户应用配置、不重启 Explorer；它不代替真实鼠标双击验收。`desktop-tests` 仅供测试，额外为测试程序嵌入公共控件 v6 清单，以加载 Tauri 的原生窗口依赖。

| 地址参数 | 数据与检查重点 |
| --- | --- |
| 无参数 | 一万条会话、80 条消息分页、12 个概览采样点、模拟清理和 OAuth；检查虚拟列表、键盘导航、详情分页、删除确认及授权状态 |
| `?session-sidebar` | 同名不同路径项目、空项目、只读备份、链接前缀与长标题；检查项目下拉选择、品牌图标、全部来源会话、页码恢复和慢请求切换 |
| `?config-failure` | 配置请求先失败后恢复；检查错误提示、首次失败诊断和“重新读取” |
| `?cleanup-background` | 扫描和清理等待显式完成；检查切页后进度延续、报告保留和取消 |

在 1000×680 和 800×560 视口检查页面与弹窗无横向溢出，查看控制台错误。通用页现有 `InputNumber.addonAfter` 弃用提示见项目 README。

## 会话控制

浏览器控制台加载：

```javascript
const { sessionFixture } = await import('/tests/ui/fixtures.ts');
```

`listDelayMs`、`loadDelayMs` 控制延迟，`failNextList`、`failNextLoad` 注入一次失败；`listCalls`、`loadCalls`、`deleteCalls`、`remaining` 用于核对请求和数据。

检查慢加载期间切换项目不会被旧响应覆盖；删除取消不改数据，重复确认只提交一次；删除成功但刷新失败时，已删除行仍应消失。只读记录保持只读。项目下拉框只允许选择；侧栏不显示搜索框、项目路径、本机会话数、来源筛选或结果栏。列表快捷键包括 ↓、End 和 Enter。

## 历史日期查询

进入“流量历史”，日期面板和月份选择面板应显示 `1月` 至 `12月`，星期使用中文。
加载 `const { trafficFixture } = await import('/tests/ui/fixtures.ts')`，向 `rows` 加入一条 `2001-01-01` 的记录；清空开始、结束日期后点击“查询”，应显示“全部历史记录”，统计包含这条旧记录，最后一次 `calls` 的 `from`、`to` 均为 `null`。
切换按月后查询、等待实时刷新、切页返回及导出 CSV，仍应保留空日期范围；`exports` 中的查询参数同样为 `null`。仅指定一端日期时，只应用该端限制。

## 后台清理控制

在 `?cleanup-background` 场景加载：

```javascript
const { cleanupFixture } = await import('/tests/ui/fixtures.ts');
```

1. 点击开始扫描，调用 `await cleanupFixture.progress(123)`；切到概览，再调用 `await cleanupFixture.progress(456)`。返回清理页仍为扫描中，`scanCalls` 为 1。
2. 调用 `cleanupFixture.finishScan()`；确认模拟清理后切页，`cleanCalls` 为 1。
3. 调用 `cleanupFixture.finishClean()`；返回清理页显示已清理 512 B、保留锁定文件的分目录报告。不会自动发起第二次扫描。
4. 再次主动扫描后报告仍保留；清理期间点击“停止清理”应保存部分结果。`finishScan(true)` 可模拟扫描取消结果。

## 硬件控制

```javascript
const { hardwareFixture } = await import('/tests/ui/fixtures.ts');
await hardwareFixture.publish();
```

CPU 温度应为 62°C，缺失占用显示未知；等待 6 秒后读数标记为延迟并停用风扇控制，超过 30 秒显示未知，再次发布后恢复。

`publish(fans)` 接受模拟 `FanHw[]`；`fanWrites` 记录请求，`fanWriteDelayMs` 控制延迟，`failNextFanWrite` 注入失败。检查只有唯一明确 CPU 风扇时才默认选择、0/未知/高速读数可区分、控制关联未知时只读、传感器消失不自动替换，以及重复操作去重和失败回退。所有写入仅修改模拟状态。

## MCP 缓存与目录弹窗

在控制台加载 `const { mcpFixture, cleanupFixture } = await import('/tests/ui/fixtures.ts')`。

- 启动后 `mcpFixture.listCalls` 应包含三个客户端各一次；反复进入 AI 管理、切换 MCP 客户端或会话页后计数不变；每两小时静默更新一次。点击“刷新状态”后增加三个读取请求。
- `mcpFixture.oauthCalls` 在切页或发布 `mcp-tokens-updated` 事件后不增加。启停服务器只增加 `toggleCalls`，界面与统计立即更新，切页后保留。
- 设 `mcpFixture.failNextRead = true` 后手动刷新，旧列表应保留；切页不重试，再手动刷新可恢复。
- 向 `cleanupFixture.directoryChoices` 放入合成路径后，“添加目录”和“替换目录”的选择框返回该路径。检查空态、长路径、16 项上限、取消移除及保存后重新打开；全部操作只改变模拟数据和此测试页面的本地存储。

在 `/tests/ui/overlay.html` 执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkCodingTasks()`，用模拟事件验证三边编程面板、同工具多会话、跳转标识、切换 Git 后的会话与返回入口、额度和关闭清理。主窗口隔离页的 `sessionFixture.jump(source, sessionId)` 可验证资料库精确匹配和回退。

在 `/tests/ui/overlay.html` 执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkCodexReplies()`，检查连续多轮的 Codex 摘录、横幅与悬停预览、点击直达编程任务、返回详情、长文滚动、隐私和无正文回退。开启 Windows 通知时，验证两种到达顺序、阅读中合并及关闭编程提醒后移除摘录。

在 `/tests/ui/overlay.html` 执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkIslandActivity()`，检查自适应三边的播放与编程状态优先级、暂停恢复、动画、图标距离放大和点击区域。启用系统减少动画后再运行一次。

在 `/tests/ui/overlay.html` 执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkMiniPlayer()`，模拟三边应用面板播放、操作失败后恢复可用按钮、暂停恢复、切歌、长标题、通知刷新、打开完整播放器、结束收起和停止轮询。

同页运行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkMusicHover()`，检查自适应三边的音乐悬停、系统概览、固定应用和未读列表同屏显示，以及铃铛切换、跨间隙、切歌、暂停恢复和移开后的轮询清理。

在 `/tests/ui/overlay.html` 执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkIslandTools()`，检查三边媒体图标、切换会话、停止轮询、外部文件拖入不影响当前面板及工具栏入口。使用模拟接口，不运行程序或改动文件。

在 `/tests/ui/overlay.html` 执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkIslandControls()`，检查三边悬停曲线、跨面板间隙、通知抢占、滚轮和中键。测试通过模拟接口记录音量操作，不改变系统音量。

在 `/tests/ui/overlay.html` 执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkOverlayLayout()`，检查顶部横排、两侧竖排、切回任务栏、单项及读数边界。三边的灵动岛收起、展开和松开鼠标后均不应注册悬停区域，切回任务栏后应恢复实时监控卡命中区域。

在同一页面执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkIslandPanel()`，检查三边右击应用后面板保持展开、点击外部收起、菜单失败重试、展开时监控读数边界、通知方向、卡片间隙、同来源叠放、分组清除、通知中心与分组返回应用面板时保留滚动位置、通知中心长消息、未读提示、托盘拖入高亮、隐藏离线图标、拖回运行中的图标、无效落点、通知队列、去重、最近 100 条淘汰顺序、隐藏滚动条和阅读位置、超时和切换清空。测试使用模拟应用、原生事件和通知。Windows 下另可运行只读探针 `cargo test --manifest-path src-tauri/Cargo.toml --lib tray_snapshot_probe -- --ignored --nocapture` 检查托盘区域与图标命中。

在 /tests/ui/index.html?overlay-order 的「通用 → 桌面灵动岛」检查固定数量。确认「应用与活动」不再显示编程回调和信任开关。开启 Windows 通知和横幅接管，确认显示 2 项横幅。点击「恢复托盘和通知」后应保留固定列表，关闭托盘与横幅接管。此页面只写模拟配置。

在 `/tests/ui/overlay.html` 执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkIslandStability()`，检查三条边各三个吸附位置。通知和应用开关时，固定视口中的监控条及读数位移应为 0，空托盘应跳过图标扫描。

启动 `npm run dev -- --host 127.0.0.1 --port 5186 --strictPort` 后，单独运行 `cargo test --manifest-path src-tauri/Cargo.toml --locked --features desktop-tests --lib island_webview_keeps -- --ignored --test-threads=1 --nocapture`，使用独立配置和透明的 WebView2 窗口检查三边展开及关闭时的窗口位置、视口尺寸和读数坐标。随后依次验证 Codex、Claude Code、Gemini CLI 和 Antigravity 的横幅来源、标题和收起。该步骤直接发出测试通知，文件监听由 Rust 测试 `four_client_writes_reach_the_watcher_once_each` 在临时目录验证。

在 `/tests/ui/overlay.html` 执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkPinUpdates()`，检查应用排序、取消、保存失败、动态图标、同步与未读标记、退出隐藏、全部离线、重启恢复原顺序和重新展开时清理旧图标，收起后应停止刷新。模拟排序只记录请求，配置回传由测试触发。Windows 上另可用已固定的应用验证重启后顺序，以及从岛内拖回系统托盘。

在 `/tests/ui/overlay.html` 执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkNoticePreferences()`，覆盖顶部、左侧、右侧的固定应用图标、通知唤起和失败重试、来源静音、同名来源隔离、横幅依次出队、隐私设置实时生效、手动预览与记录保留。

在 `/tests/ui/overlay.html` 执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkIslandTiming()`，检查横幅计时、暂停期间同来源和其他来源的通知队列。设置页可用 `/tests/ui/index.html?overlay-order`，进入「通用 → 桌面灵动岛 → 通知与隐私」，验证横幅停留时间和隐私设置。

在 `/tests/ui/overlay.html` 执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkHistoryManagement()`，检查三边分类计数、同名来源隔离、按分类及分组清除、5 秒内撤销、到期、撤销期间新通知、隐私遮挡及关闭提醒后的记录清理。

在 `/tests/ui/index.html?island-pins` 进入「通用」，保持「管理已固定应用」收起，执行 `await (await import("/tests/ui/overlay-order-check.ts")).checkIslandPins()`。验证模拟托盘状态、单独保留托盘、保存失败回退、暂停再恢复隐藏、离线偏好清理、上下移动、边界按钮、并发保护、读取与写入失败重试、离线取消固定、外部配置更新、12 项长名称列表和清空后停止扫描。

微信已启动且图标在任务栏可见时，可单独运行 `cargo test --manifest-path src-tauri/Cargo.toml --locked --lib live_weixin_visible_icon -- --ignored --test-threads=1 --nocapture`。它会读取高清图标、检查拖动起点、请求右键菜单并打开微信检查窗口响应，不修改固定列表。托盘的隐藏和恢复另用 `live_tray_hide_and_restore` 测试临时的 GUID 和 UID 图标。

在 `/tests/ui/overlay.html` 执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkEfficiency()`，用模拟数据检查三边告警与恢复、带宽权限失败和重试、首次采样、每秒刷新、切换后立即回显、关闭开关、长名称和收发顺序、剪贴板授权、迟到的读取失败、暂停和清理、跨窗口恢复及恢复时切页、收起后的倒计时以及模拟系统唤醒。测试不访问系统剪贴板。进程流量实机探针可在有 ETW 系统跟踪权限的终端运行 `cargo test --manifest-path src-tauri/Cargo.toml --locked --lib island_tools::bandwidth::tests::live_traffic -- --ignored --nocapture --test-threads=1`，只发送本机 UDP 测试数据。

### 交互与场景

- 在 `/tests/ui/overlay.html` 执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkScenes()`。把鼠标停在页面空白处。检查三边收纳后的真实尺寸请求、恢复、延时展开、从监控条移动到面板、单击固定、阅读时收到新消息、单独时长、写入失败重试和来源隔离。
- 在 `/tests/ui/overlay.html?secondary` 执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkSecondary()`。模拟辅助窗口，检查展开、失焦、通知和后台采集去重。双击不打开主窗口，单击面板中的设置按钮应打开主窗口。
- 在 `/tests/ui/index.html?overlay-order` 的「通用 → 桌面灵动岛 → 外观与交互」检查没有样式切换、样式预览和旧悬停模式。检查手动场景选择器已移除，通过隔离事件验证游戏场景切换前后均能显示横幅。检查不再显示手动选屏控件。原生多屏环境另测跨屏自动跟随、展开锁定和收起恢复。检查 620、800、1000 像素宽度。
- 实机多屏补验需使用扩展桌面。在不同缩放的显示器间移动鼠标并拖动监控条，检查三边定位、提醒、岛体右键无菜单和应用图标右键菜单。展开面板时拔掉所在屏幕，检查位置恢复、回接时无重复窗口、全屏仅隐藏同屏监控条，最后切回任务栏检查副屏退出。

### 灵动岛设置分区

- 新开 `/tests/ui/index.html?island-pins&overlay-order`，进入「通用」，执行 `await (await import("/tests/ui/overlay-order-check.ts")).checkIslandSettings()`。检查双活动设置和保存失败回退、告警阈值、吸附位置和指标保留、托盘按需扫描、通知授权和切走 8.3 秒后停止轮询。每次重新加载后运行。
- 在同一路径刷新，进入「通用 → 外观」，执行 `await (await import("/tests/ui/overlay-order-check.ts")).checkOverlayOrder()`。任务栏模式也应通过原有排序用例。
- 在 620、800、1000 像素宽度切换四个分区，检查无横向裁切。检查「应用与活动」的托盘管理与缩略图开关，往返「通知与隐私」后仍可访问。模拟权限拒绝后可重新开启，授权未完成时离开「通知与隐私」再返回应保留原值。

### 顶部刘海条和 Dock

- 在 5186 端口运行 Vite 后执行 `python tests/ui/island-session-insights.py`，使用真实鼠标移动和模拟会话事件检查三边独立预览、项目颜色、减少动画、时间线、隐私、异常优先级和准确跳转。
- 在 5186 端口运行 Vite 后执行 `python tests/ui/island-effects.py`，模拟背景亮度与活动事件，检查三边材质、明暗切换阈值、融合与分离、拖动中断、边缘光、减少动态效果和开关。
- 在 5186 端口运行 Vite 后执行 `python tests/ui/island-parallel.py`，检查多会话图标、阶段独立动效、节点复用、拖动冻结、三边布局、音乐和未读共存及减少动画。
- 在 5186 端口运行 Vite 后执行 `python tests/ui/island-phases.py`，检查三边停靠、四种缩放下带未读铃铛的 AI 阶段切换。覆盖计时跨分钟、任务排序变化、待确认优先、动效区分及减少动画，检查位置稳定且没有新的窗口缩放请求。
- 在 `/tests/ui/overlay.html` 执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkTopNotch()`，核对顶部自适应刘海的四角、任务留白、长计时、悬停未读及收起恢复。原生窗口区域与命中由 Rust taskbar 测试独立验证。

- 在 `/tests/ui/overlay.html` 执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkCompactStyles()`，覆盖顶部和两侧的上下行读数及双色曲线、零速和长读数、旧样式配置自动使用合并曲线、悬停期间更新未读消息、移开保留未读、隐私、静音、侧边透明图标、应用菜单和模式切换。
- 在同一页面执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkSmartIsland()`，覆盖阶段宽度、延迟收窄、标题栏避让、微信独立开关、分组与隐私。分别使用普通动效和减少动态效果。真实环境另查微信通知中心和自绘弹窗。
- 在同一页面执行 `await (await import("/tests/ui/overlay-layout-check.ts")).checkStripDrag()`，检查三边展开曲线、应用和通知时拖动常驻条，覆盖松手早于原生事件、轻移点击与取消。检查从 Codex 切到硬件图标后拖动时的边界与圆角，确认任务和未读通知在松手后再更新。开启自动收纳后，将鼠标按住拖出常驻条再松手，确认约 4 秒后收纳，移入唤醒后仍能单击。原生吸附位置由 `expanded_strip_drags_without_moving_the_panel_or_losing_the_grab_point` 独立检查。
- `checkIslandSettings()` 检查已移除样式选择及预览，覆盖保存失败回退、三边吸附位置和任务栏指标保留。Windows 实机另验跨屏拖动、不同缩放比例下的裁切和真实托盘菜单。

在隔离页执行 checkIslandEnhancements()，检查三边的悬停模块顺序、频谱、封面取色、拖动提交、只读进度、缩略图关闭与隐私、待确认优先及指定会话直达。使用模拟媒体、任务和窗口，不操作真实播放器。


### 第三阶段隔离回归

在项目根目录使用已安装 Playwright 和 Chromium 的 Python 环境。先启动 Vite，再在第二个终端执行脚本。

~~~powershell
node node_modules/vite/bin/vite.js --host 127.0.0.1 --port 5186 --strictPort
~~~

~~~powershell
python -X utf8 tests/ui/phase3.py
~~~

脚本只操作隔离页。覆盖通知分组与去重、稍后提醒重载和改期、旧配置兼容与预览隐私、USB 多分区和占用、复制进度降级、唱片暂停与减少动效、编程统计、副屏、三边旧配置迁移与双主题、100% / 125% / 150% 缩放、通知抢占和恢复，以及三档宽度下四个设置分区。常规截图和圆角回归截图分别保存在缓存目录下的 `screenshots/island-ui/latest` 和 `screenshots/island-corners/latest`。加 `--quick` 可跳过副屏、布局矩阵和设置页。界面为项目实际代码，输入为测试夹具。Windows 侧验证范围见 [第三阶段验收](../../docs/island-phase3.md)。

运行 `python -X utf8 tests/ui/island-notice-icons.py` 可检查通知横幅、未读分组、通知中心和固定应用的图标。默认生成带透明留白的白色图标，也可在命令末尾传入同类 Windows 应用标志的 PNG 路径。通知内容由隔离页模拟。

## 品牌验收

启动专用隔离页，另开终端在仓库根目录运行已安装 Playwright 和 Chromium 的 Python 环境。

```powershell
node node_modules/vite/bin/vite.js --host 127.0.0.1 --port 5186 --strictPort
# 另一个终端
python tests/ui/brand.py
```

脚本用 100%、125%、150% 和 200% 的浏览器设备像素比加载关于页，检查侧栏和品牌图片、灵动岛自身固定与预览通知，并运行面板、活动、固定更新和通知偏好回归。会覆盖 `docs/brand/` 中的关于页、概览和通知截图。结果仅覆盖隔离界面。

### Sysora 存储迁移

在 5186 端口启动本地 Vite 后运行 `python -X utf8 tests/ui/storage_migration.py`。使用临时 Chromium 配置验证并发导入、密文解密、取消后重开、旧库保留及清理偏好优先级。

### 灵动岛设置布局

启动上面的 5186 端口隔离页后运行 `python -X utf8 tests/ui/island-settings.py`。覆盖 620、800 和 1040 像素窗口下的四个分类、排序面板、自适应设置和保存回滚，检查权限请求和托盘扫描。截图写入构建缓存的 `screenshots/island-settings/`。

运行 `python tests/ui/island-unread.py` 检查音乐、编程和两条未读消息同时出现时的布局与命中区域。覆盖 100%、125%、150%、200% 缩放、三边磁吸及动态伸缩开关。

运行 `python tests/ui/island-hover.py`，在隔离页面移动鼠标，验证三边分栏悬停分别预览音乐和任务、切栏时活动条保持可见、尺寸稳定、频谱同步和活动结束恢复。

运行 `python -X utf8 tests/ui/island-interactions.py`，验证三边右键、透明圆角、项目名称和推理与思考动效、单击概览、Git 原位展开、开关前后保留筛选与滚动位置、收起后的隐私切换和小视口工具入口。截图保存在构建缓存的 `screenshots/island-interactions/`。

### 第四阶段动效和 Dock

启动 5186 端口隔离页后运行 `python -X utf8 tests/ui/phase4.py`。脚本在顶部、左侧、右侧分别检查 100%、125%、150%、200% 的 Chromium 设备像素比，验证弹簧反向展开、任务阶段、图标间距、命中位置、减少动画时停止频谱请求，以及透明度和强制颜色降级。顶部额外检查托盘拖入、低分辨率图标、窗口分页、预览请求坐标和隐私切换时释放预览。

截图写到构建缓存的 `screenshots/phase4/`。页面使用实际组件和隔离测试数据，未连接桌面 IPC。物理显示器缩放和 DWM 资源生命周期需要单独做 Windows 验证。

### 正式版主窗口样式

先运行 `npm run build`，再单独运行以下命令，验证打包时 Tauri 写入的内容安全策略。测试使用独立 WebView2 配置，检查侧栏、菜单、概览卡片和样式拦截次数。初始测试读数后，使用生产事件发送函数分发 10 次真实 CPU、内存、网络采样及模拟显卡数据，同时发送悬浮窗精简读数和主窗口完整读数。检查网络和内存历史点数、累计流量与设备名称闪烁、数字左对齐及卡片位置。另可在 5186 端口的隔离页运行 `python -X utf8 tests/ui/dashboard-live.py` 检查五种宽度下的模拟交错采样。开发服务器不会走这条资源加载路径。

```powershell
cargo test --manifest-path src-tauri/Cargo.toml --locked --target x86_64-pc-windows-msvc --features desktop-tests,custom-protocol --lib packaged_dashboard_styles -- --ignored --test-threads=1 --nocapture
```
