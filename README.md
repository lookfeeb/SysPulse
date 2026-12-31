<img src="public/app-icon.png" width="88" alt="Sysora" />

# Sysora · 星枢

Windows 智能桌面与系统管理工具。主程序为 `Sysora.exe`。从 SysPulse 升级前请完全退出旧版。首次启动会自动导入原配置、流量历史和 AI 数据，旧文件留作备份。详见[品牌与升级兼容说明](docs/brand-migration.md)。

[下载最新版本](https://github.com/lookfeeb/Sysora/releases/latest) · [多尺寸图标预览](docs/brand/icons.png) · [界面预览（隔离数据）](docs/brand/about.png)

Sysora 使用 Rust / Tauri 2、React 19、TypeScript 和 .NET 8。提供任务栏悬浮窗、硬件监控、实时流量历史、磁盘清理，以及本地 AI 客户端管理。

## 功能

- **悬浮窗与概览**：显示网速、CPU、GPU、内存、温度、硬盘读写和风扇转速；显示项可拖动排序，网速与硬盘读写成对排列，宽度随内容调整。透明窗口贴合任务栏；图表按实际采样时间展示数据。
- **桌面灵动岛** 在「通用 → 悬浮窗位置」切换任务栏或桌面灵动岛。首次开启时顶部居中，按住左键拖动，松手后吸附到当前屏幕工作区最近的上、左、右边缘。切换模式时保留吸附位置和固定应用。单击展开概览，点齿轮打开设置。
- **第三阶段** [22 项功能、验证范围与接口限制](docs/island-phase3.md)。设置分为基础与布局、外观与动画、音乐与媒体、AI 编程助手、应用与 Dock、系统活动、通知与隐私、性能与兼容性。
- **自适应样式** 顶部显示黑色刘海条，左右两侧显示 Dock。空闲时显示 CPU、内存和网速图标。悬停查看最近 60 秒的趋势，绿色 ↓ 表示下载，橙色 ↑ 表示上传。音乐和编程同时运行时，分别悬停可预览对应内容。单击打开概览，直接进入音乐、编程任务或监控与效率。旧版配置自动切换到自适应。
- **展开时移动灵动岛** 曲线、应用或通知展开时，按住屏幕边缘的三个图标中任意一个或旁边的空白处拖动。面板自动收起，松手吸附到最近的上、左或右边缘。面板内的应用图标仍可拖动排序或拖回托盘。
- **精简通知** 顶部刘海条和 Dock 上的通知横幅显示来源、未读数和时间，Codex 还可显示回复摘录。单击横幅进入通知中心。收起时角标显示未读总数。悬停铃铛可按来源查看未读数和最新消息，展开后可以逐条处理或整组标为已读。关闭分组时预览最近三条未读。悬停主区域可滚动浏览全部未读、点开某一条或全部标为已读。打开应用面板或通知中心后清零。应用自身的角标仍取自托盘。硬件和计时提醒保留具体内容。
- **监控条设置** 在「通用 → 桌面灵动岛 → 外观与交互」调整面板主题、布局与材质、概览内容、鼠标与收纳。滚轮调节音量开启后，每格调整默认输出设备音量 2%，中键切换静音。任务栏模式可单独选择监控指标和排列顺序。
- **悬停和收纳** 在「基础与布局 → 鼠标悬停」选择不展开、性能曲线或应用面板。停留约 0.45 秒展开应用，移开约 0.35 秒收起。单击监控条保持展开，再点一次收起。开启「边缘自动收纳」后，闲置 4 秒缩为 6 像素宽或高的细条，移入或收到横幅时恢复。两项新功能默认关闭。
- **自动场景** Windows 报告 Direct3D 全屏游戏时，临时隐藏被全屏覆盖的灵动岛。离开后自动恢复，固定应用和屏幕位置保持不变。无法识别时沿用个人设置。
- **显示位置** 默认固定在上次吸附的屏幕。可在下拉列表中按分辨率和缩放比例选屏。「跟随鼠标」会在收起后跟随鼠标所在屏幕，保留吸附边缘和相对位置。「每屏显示」在扩展屏幕各显示一个灵动岛，读数与设置共用，面板各自展开。请在主监控条上拖动位置、拖入或拖回托盘图标。屏幕识别依据工作区坐标，调整显示器排列后可重新选择。
- **监控与效率** 单击灵动岛后点「更多」。计时器可直接使用，另外三项在「通用 → 桌面灵动岛 → 系统活动」分别开启，默认关闭。
  - **计时器** 可选 25 分钟专注、5 分钟短休、15 分钟长休或 1 至 120 分钟倒计时。支持暂停、继续和取消。收起面板后继续计时，休眠期间到期会在唤醒后提醒一次。退出或切回任务栏会结束计时。
  - **硬件异常提醒** CPU 温度默认 85 °C，内存默认 90%。连续 3 次达到阈值时，已显示的对应读数变色并产生提醒。低于阈值时清色，下降至少 2 °C 或 2 个百分点后可再次提醒。温度读数超过 5 秒不计。
  - **带宽** 开启「进程带宽排行」后，灵动岛通过 Windows ETW 在后台每秒统计进程的 TCP 和 UDP 字节数。打开面板直接读取最近一秒的排行，多屏共享。关闭排行或灵动岛后停止采集并清空内存中的数据。按下载或上传列出前 5 名，统计范围与按网卡筛选的总网速可能不同。异常退出后仅接管身份匹配的 Sysora 网络会话。系统跟踪资源不足时，打开的带宽面板最多自动重试三次；缺少权限时请检查管理员权限。
  - **剪贴板** 开启后仅记录新复制的内容。点击记录可复制，支持暂停、恢复、删除和清空。内存最多保留 20 条、合计 32 MiB。支持 64 KiB 以内的 Unicode 文字和 8 MiB 以内的 24/32 位未压缩 DIB 位图，图片显示尺寸。关闭功能、切回任务栏或退出后清空历史。跳过带常见隐私排除标记的内容，未标记的密码等仍可能被记录。约每 750 毫秒检查一次，快速连续复制时可能只保留最后一项。
- **编程任务** 在「通用 → 灵动岛 → AI 编程助手」开启「编程完成提醒」，单击灵动岛再点「编程」。优先列出待确认及运行中的任务，最多保留 32 个本地会话，可按待确认、运行中或异常筛选，短编号仅用于本次运行的区分。面板只接收状态、时间和额度等元数据。关闭提醒、切回任务栏或退出后清空，重启后等文件有新写入才会再次识别。
- **编程统计** 任务详情显示可确认的本轮补丁、输入与输出及缓存用量、上下文容量和最近构建。今日合计只覆盖已观测会话。展开 Git 后按项目会话只读查询本地分支、待提交文件、已暂存、未暂存和待推送数量。缺失信息显示不可用。
- **状态与耗时** 从文件末尾的近期事件识别开始、运行、等待确认、完成、失败或中止。明确等待期间暂停计时，缺少开始时间则显示耗时未知。运行或等待超过 15 分钟没有可识别的状态更新时显示未知，24 小时没有更新的会话移出列表。「已完成」代表客户端结束回复。工具调用、模型请求和脚本执行可能仍需另行核对。不同客户端及版本提供的事件不同，未记录的确认或失败无法识别。
- **额度与跳转** Codex 本地记录含有用量窗口时，展示已用比例、更新时间和可用的重置时间。其他来源显示额度不可用，不联网查询。点击任务或编程通知详情的「查看会话」时，Codex 尝试用已注册的会话链接打开。Claude Code、Gemini CLI 和可匹配的 Antigravity 记录在 Sysora 会话资料库中打开。无法匹配时尝试唤起客户端已有窗口，纯终端进程可能没有独立窗口。
- **音乐** 播放时，应用面板在固定图标下方显示封面、曲名、艺人和上一曲、暂停、下一曲按钮。暂停后可继续播放，停止或结束会话后自动收起。点击封面、曲名或「音乐」进入完整播放器，切换 Windows 媒体会话或查看进度。悬停和完整播放器根据封面自动取色。支持跳转时可点击、拖动进度条或用方向键调整，播放器没有提供时间线时隐藏进度条。播放器未提供的操作显示为灰色。在「音乐与媒体」可分别设置唱片旋转、黑胶与光晕。收起时显示正在播放的封面、曲名与动态音符条，暂停后恢复监控。悬停约 0.16 秒即可在系统概览上方控制音乐，单击封面进入完整播放器。
- **系统活动** 默认关闭。开启后可查看资源管理器公开的操作进度和 USB 存储分区。只在观察到 100% 时提醒，窗口消失不推断成功。点击盘符打开目录，安全弹出由系统决定，遇到占用请关闭文件再重试。
- **悬停面板** 在「鼠标与显示」展开「综合概览 · 排序与显示」，可通过按钮调整音乐、编程任务、系统概览、固定应用、未读消息的顺序和显示。
- **实时频谱与窗口缩略图** 两项均默认关闭，分别在「音乐与媒体」和「应用与 Dock」开启。频谱显示默认音频输出的系统混音，包含其他程序声音。仅在播放且显示频谱时通过 WASAPI 读取，不保存音频。设备不支持或系统减少动效时保留基础播放指示。窗口缩略图通过 Windows DWM 在固定应用图标上方或下方显示，每页最多并排三个窗口，点击预览可切换窗口，移开即关闭。无可用窗口、空间不足或设置「隐藏消息预览」时只显示应用名。
- **动态状态** 开启编程完成提醒后，收起时优先显示等待确认的任务，然后显示运行中的任务。同一优先级有多个任务时自动轮换，超过 15 分钟未更新的任务退出轮换。悬停时点击任务行可查看会话，点击序号切换任务，点击「全部」查看完整列表。确认操作仍在对应编程工具内完成。悬停可查看监控，未读入口保留。默认同时显示音乐和编程任务，顶部左右排列，侧边上下排列。临时通知结束后恢复当前活动。自动收纳或展开面板后，收起条停止查询播放器。
- **灵动岛面板** 单击灵动岛展开应用和最近通知，鼠标靠近时固定图标随距离平滑放大。系统启用减少动画时关闭放大与伸缩动效。点击外部或监控条收起。顶部向下展开，左右向屏幕内侧展开。
- **托盘拖放** 按住 Windows 右下角或「∧」菜单中的图标，拖到灵动岛高亮处松手即可固定，最多 12 个。要取消固定，从展开的灵动岛把图标拖回托盘区域。应用退出后图标自动隐藏，重新运行后按原顺序显示。离线时可在设置的「管理已固定应用」里取消固定。自适应侧边 Dock 直接显示应用图标，顶部面板按明暗选择图标底色。优先读取已固定应用的高清 PNG 图标，缺少高清资源时按屏幕缩放比例限制托盘快照的显示尺寸。Sysora 会隐藏自身图标。顶部刘海条和 Dock 每行最多显示 6 个应用，最多展示两行，超出后可独立滚动。通过 IconGuid 或应用窗口与 UID 匹配第三方图标，尝试从常驻区和「∧」菜单隐藏，保留原注册。无法隐藏时尝试折叠到「∧」。拖回时恢复原偏好，原本折叠的图标仍在菜单中。关闭接管后，拖入新应用或点击「恢复隐藏」会重新启用托盘管理，并跳过勾选了「保留托盘」的应用。
- **管理已固定应用** 在「通用 → 灵动岛 → 应用与 Dock → 托盘应用」展开「管理已固定应用」，查看每个第三方图标的隐藏、折叠或未确认状态，点击「刷新状态」重新检查。未检测到应用可能是程序已退出或 Windows 未提供对应信息。使用上下箭头可调整顺序，离线时也能取消固定。取消固定会让 Sysora 尝试恢复该应用原来的托盘显示偏好。添加新应用仍从 Windows 托盘拖入。
- **保留托盘** 在固定列表里为第三方应用勾选「保留托盘」，Sysora 会尝试恢复它原来的 Windows 托盘位置，同时保留岛内图标。原本折叠的图标仍在「∧」里。此选项按程序文件名保存，排序、重启、重复拖入和全局关闭接管都不会清除它。取消勾选后按当前接管设置处理。取消固定会清除该应用的选项。
- **排序与状态** 拖到其他图标上可调整顺序，靠近列表上下边缘可滚动，顺序自动保存。面板打开时每 3 秒刷新托盘状态。应用明确提供未读数量或同步状态时显示角标，托盘图标发生变化时用小图保留状态。Windows 隐藏图标后可能无法继续提供更新。
- **兼容性** 通过 Windows 11 的托盘按钮名称、图标快照与运行进程识别应用。无名称、名称冲突或不受支持的图标可能无法固定。按可执行文件名管理，同名进程的多个图标会一起处理。Windows 刷新可能延迟，图标可能过时。右击固定图标时面板保持展开。灵动岛会尝试把新弹出的 Windows 标准菜单和 Qt 菜单（如 Telegram）移到点击位置附近，在屏幕边缘自动换方向。其他自绘菜单和无法移动的弹窗保留应用原来的位置，菜单内容和操作由应用提供。右击监控条仍显示灵动岛菜单。单击已固定图标优先调用系统托盘按钮，再尝试激活已有窗口。系统托盘回调不可用时只尝试激活可见或最小化的窗口，Notion 仅走托盘回调。调用已接管的隐藏图标时，目标图标可能在任务栏短暂出现，随后自动隐藏。程序不会展开「∧」。若系统未提供可用的按钮，OneDrive 会尝试打开同步目录。已退出的应用须先启动，程序不会执行托盘注册表中的路径。
- **通知** 两项提醒默认关闭，可分别开启，点击「预览通知」查看动效。Windows 通知需要系统授予读取权限。同步开始后每秒检查一次通知中心，已移除、未进入通知中心或系统未授权的通知无法显示。可选「接管通知横幅」会在同步正常时尝试关闭当前用户所有已有通知设置、启用通知且允许进入通知中心的应用横幅。同步中断时尝试恢复。Sysora 不会清除系统通知，系统关键提醒或自绘弹窗可能仍会出现。最近通知仅在内存中保留最新 100 条，超出后自动移除最旧的记录，切回任务栏或退出即清空。列表始终隐藏滚动条，可用鼠标滚轮或触控板浏览。点通知可回看，支持系统减少动画设置。
- **分类与撤销** 点击「最近通知」进入通知中心，按「全部」「系统」「编程」筛选。预览仅计入「全部」。展开消息后选择「同来源」可查看同类应用的通知。清除操作仅影响当前单条、分组、分类或全部记录，清空后返回应用面板。5 秒内可撤销最近一次清除，新消息保留，恢复后最多 100 条。切回任务栏、退出或关闭对应提醒后，相关消息无法恢复。
- **通知操作** 在灵动岛的通知中心点开消息详情，可以静音或取消静音该来源。Windows 通知和编程提醒按来源名称分别管理。在「通用 → 灵动岛 → 通知与隐私 → 已静音来源」也可以恢复提醒。静音名单最多保存 100 个来源。支持在详情中设置来源优先级。点「打开应用」可唤起匹配的已固定应用，或通过仍有效的系统通知打开来源应用。系统通知监听接口不提供第三方直接回复。
- **来源静音与隐私** 已静音来源的消息仍会进入灵动岛通知中心，解除静音后不会补弹。开启「隐藏消息预览」后，灵动岛横幅、悬停预览和最近通知会隐藏 Windows 消息内容和 Codex 回复摘录，进入岛上的通知中心后可见。这些设置自动保存，仅影响灵动岛，Windows 自带横幅和声音需另行管理。
- **稍后提醒** 消息详情支持 5 分钟、15 分钟、1 小时或自定义分钟数。手动设置的提醒在本机加密保存，清除通知历史不取消提醒。在应用面板可改期或取消，关闭稍后提醒会暂停到期处理。
- **横幅停留时间** 在「通用 → 灵动岛 → 通知与隐私」选择 3、4.8、8 或 15 秒，默认 4.8 秒，从下一条横幅生效。在通知中心展开一条消息，点「跟随全局」可循环切换此来源的停留时间。在设置页展开「来源停留时间」可更改或恢复跟随全局，最多 100 项。鼠标移到横幅上会暂停倒计时，移开后继续。阅读中的横幅会保留，新消息按来源合并排队。
- **编程完成提醒** 依据本地新增的会话记录判断本轮回复结束，不判断代码是否成功。支持 Codex 的 `task_complete`、Claude Code 的非错误主会话 `end_turn`、Gemini CLI 的无工具调用文本回复（兼容回复后追加的 `$set.lastUpdated` 时间更新）以及 Antigravity 的无工具调用 `PLANNER_RESPONSE` 完成记录。监听 `~/.codex/sessions`、`~/.claude/projects`、`~/.gemini/tmp/*/chats` 和 `~/.gemini/antigravity{,-cli,-ide}/brain`，兼容 `CODEX_HOME` 和 `CLAUDE_CONFIG_DIR`。仅在文件变动时本地解析。Codex 通知可显示本轮最终回复的前 240 个字符，匹配到常见密钥标记或代码块时隐藏摘录，不提取用户提问或工具输出。点击最近通知可展开对应摘录。只收到回调信号且没有正文时，会提示未提供回复正文。仅写数据库、禁用历史记录、时间戳过旧或格式不兼容的客户端可能漏报。
- **原生完成回调** 默认关闭。开启后在已有客户端目录中配置 Codex 的 `config.toml` 顶层 `notify`、Claude Code 的 `settings.json` 中的 `Stop` 以及 Gemini CLI 的 `settings.json` 中的 `AfterAgent`。如果已有 Codex 通知命令，保留原命令，在 `$CODEX_HOME/hooks.json` 追加独立的 `Stop` 回调。请在 Codex 的 `/hooks` 中审核并信任该回调，详见 [Codex Hooks](https://developers.openai.com/codex/hooks/)。会话监听继续运行。JSON 配置可能重新排版。客户端可能需要重启或批准回调。回调只向当前桌面实例发送工具标识。Antigravity 继续使用会话记录。
- **恢复设置** 切回任务栏或正常退出会尝试还原接管的偏好、移除本程序添加的回调，回到灵动岛时按保存的选项重新应用。「关闭接管并恢复」可停用这三项接管，保留固定列表和提醒开关。要恢复 Sysora 自身图标，请取消固定。Windows 托盘与横幅使用当前用户的系统偏好，兼容性随系统版本而异。程序先写入 `%LOCALAPPDATA%\Sysora\island-restore.json`，异常退出后下次启动按配置继续处理。恢复记录损坏时停止修改，避免覆盖用户设置。
- **任务栏悬停卡** 鼠标悬停于任务栏磁贴时显示实时监控。使用 DirectWrite 绘制中文和数值，适配不同 DPI，提供透明平滑圆角和状态灯呼吸效果。面板不抢焦点，隐藏后停止动画。桌面灵动岛的性能曲线可独立开启。
- **硬件监控**：普通传感器与磁盘独立采集，按 1 秒 / 3 秒周期刷新，超时跳过错过的周期。内存直接读取 Windows 原生字节计数；快照经同进程 C ABI 与二进制缓冲区读取。区分未知值与 `0 RPM`，超过 5 秒标记延迟、超过 30 秒显示未知。
- **风扇控制**：提供固件自动、手动 PWM 和 CPU 温控曲线。只有确认转速与控制通道关联后才允许写入；CPU 温度缺失、过期、达到 90°C 或连续写入失败时触发保护并尝试恢复固件控制。看门狗周期为 2 秒。
- **磁盘清理**：支持自定义项目根，按项目标记调整搜索深度。临时文件和安装器缓存同时检查文件类型与保留期，分别保留最近 7 天和 14 天的文件。切换页面后扫描和清理继续运行。删除前复核文件身份、时间、保留期及重解析点，跳过占用或变化的文件。
- **AI 管理**：管理 Kiro、Codex、Claude CLI 的 MCP 配置与 OAuth，启动时及每两小时静默扫描；按项目浏览全部来源会话，支持分页、导出及按来源能力删除 Kiro、Claude、Antigravity、Gemini 会话。包含本地 OAuth 代理、凭据加密和 Token 刷新。
- **流量历史**：按日/月查询，每秒刷新累计下行、上行和合计，包含尚未落盘的增量。日期均为空时查询全部现存历史，CSV 导出沿用查询范围；日期面板使用数字月份。
- **主板与扩展接口**：列出固件连接器、PCIe/M.2 插槽、PCIe 设备链路、USB 集线器逻辑端口和系统网卡；区分支持速率、当前链路速率、实时连接与固件开机占用状态，未报告的信息保持未知。USB/PCIe 链路/网卡约 5 秒刷新。
- **系统设置**：固定采样间隔为 500～5000 ms，自适应采样为 500～2000 ms。支持 Windows 计划任务自启、托盘操作和应用更新，自启状态在页面切换间保持同步。

传感器可用性和控制能力取决于硬件、驱动及权限。无法确认的数据与控制关联保持未知或只读。同进程模式不再具有子进程崩溃隔离；原生驱动故障可能影响主程序，不能安全强杀一个卡住的驱动调用。

## 架构

![Sysora 架构图](docs/architecture.svg)

- **显示层**：主窗口使用 React、Ant Design 和 Zustand；任务栏悬浮窗使用独立 TypeScript / CSS 入口。原生悬停卡由 Rust UI 线程绘制。
- **Rust 主进程**：Tauri 命令和事件连接界面与应用服务；共享快照供首次读取与悬停展示，采样、清理和持久化独立于页面运行。
- **同进程硬件模块**：Rust 加载随程序打包的 .NET 8 运行时和 Sysora.HwHelper.dll，在专用线程直接调用 C ABI，不启动硬件子进程。普通传感器、磁盘和接口分别采集；前端仍使用 Tauri 命令与事件。
- **数据与控制**：流量 Writer 串行处理增量、查询和事务落盘；Rust 负责配置、文件清理、AI 客户端适配和风扇保护。

调用链、模块入口、事件和生命周期见[架构文档](docs/architecture.md)。架构图提供 [Mermaid 源文件](docs/architecture.mmd)及可放大的 [SVG](docs/architecture.svg)。

## 开发环境

| 依赖 | 要求 |
| --- | --- |
| 系统 | Windows 10 1809+ / Windows 11，WebView2 Runtime |
| Node.js | 推荐 22.12+；Vite 也支持 20.19+ |
| Rust | stable MSVC 工具链；依赖约束见 [Cargo.toml](src-tauri/Cargo.toml) |
| C++ 工具链 | VS 2022 Build Tools 的“使用 C++ 的桌面开发”和 Windows SDK |
| .NET | .NET 8 SDK |
| PowerShell | 7（`pwsh.exe`），构建脚本与管理员启动脚本使用 |
| Python | 可选，仅管理员启动脚本使用 |

在仓库根目录执行以下 PowerShell 命令：

```powershell
npm ci
npm run tauri:dev
```

`tauri:dev` 在 helper 缺失或源码更新时编译它，再启动 Vite 和桌面程序。默认开发地址为 `http://localhost:6541`；设置 `TAURI_DEV_HOST` 时，独立 HMR 端口为 6542。需要完整硬件能力时，在管理员终端运行；也可以使用 `python run-dev-admin.py`，由脚本校验 PowerShell 7 后请求 UAC 提权。该脚本会结束它识别出的当前项目旧进程并重新启动开发环境，不会退回 Windows PowerShell 5。

仅调试前端时使用 `npm run dev`；普通浏览器的模拟 IPC 入口见[隔离界面验收](tests/ui/README.md)。

## 构建与打包

```powershell
# 前端类型检查和生产构建
npm run build

# 强制重新发布硬件 helper
npm run build:helper

# 发布 helper、构建前端和 Rust，并生成 NSIS 安装包
npm run tauri:build
```

正式更新包需要设置 `TAURI_SIGNING_PRIVATE_KEY`，并与 [tauri.conf.json](src-tauri/tauri.conf.json) 中的更新公钥匹配。仅验证桌面编译、不生成安装包时使用 `npm run tauri:build -- --no-bundle`。

本机 Rust/Tauri 编译缓存统一位于本地磁盘 `Z:\SysoraBuildCache\target`，默认安装包位于其 `release\bundle\nsis\`；指定 Rust 目标时位于 `<目标>\release\bundle\nsis\`。两个 [Cargo](.cargo/config.toml) [配置入口](src-tauri/.cargo/config.toml)使用相同的本地路径，使从项目根目录和 `src-tauri/` 启动时复用同一缓存，不依赖网络共享。

其他机器没有 Z 盘时，通过 `CARGO_TARGET_DIR` 指向可访问的编译目录，例如在 PowerShell 中执行 `$env:CARGO_TARGET_DIR = Join-Path $PWD 'target'`；管理员启动脚本也会保留此覆盖。GitHub Actions 已覆盖为工作区 `target/`。Helper、硬件测试和 UI 脚本使用独立缓存目录，运行 `./scripts/cache-dir.ps1` 可查看实际位置。Release 默认启用 LTO，可通过 Cargo 环境变量覆盖。

| 本机默认位置 | 用途 |
| --- | --- |
| `Z:\SysoraBuildCache\hw-helper` | .NET 中间文件和按架构分开的发布、打包目录 |
| `Z:\SysoraBuildCache\tests` | 硬件测试、验证结果与 ABI 样本 |
| `Z:\SysoraBuildCache\screenshots` | UI 回归截图。用于文档的图片仍在 `docs/` |
| `Z:\SysoraBuildCache\logs` | 迁移清单及本地构建、测试日志存档 |

可单独设置环境变量 `SYSORA_CACHE_DIR`。未设置时，非默认的 `CARGO_TARGET_DIR` 会将辅助缓存放到其 `sysora-cache` 子目录。两者都未设置时，优先使用本机 Z 盘；无 Z 盘则辅助缓存回退到项目下的 `.sysora-cache`。GitHub Actions 显式使用工作区的 `.sysora-cache`。`cargo clean` 会删除整个 Cargo 目标目录，请勿把需保留的资料存入其中。

也可运行 `pwsh -NoProfile -ExecutionPolicy Bypass -File build.ps1`，使用交互菜单选择 LTO / 普通构建或清理构建缓存，并将安装包复制到 `release/`。脚本沿用 Tauri 的前端构建钩子，前端只编译一次。菜单中的版本输入会修改版本文件；需要变更版本时还应同步锁文件。

[GitHub Actions](.github/workflows/build.yml) 构建 x64 和 ARM64：推送 `v*` 标签时发布安装包、签名及 `latest.json`，手动触发时上传构建产物。helper 的架构必须与桌面目标一致，例如 ARM64 使用：

```powershell
pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/build-helper.ps1 -Runtime win-arm64
npx tauri build --target aarch64-pc-windows-msvc --bundles nsis
```

## 测试与检查

全新检出后，先运行 `npm ci`、`npm run build:helper` 和 `npm run build`，准备依赖、打包资源和前端输出。

```powershell
# 前端行为回归、类型检查和构建
npm test
npm run build
npx --no-install tsc -p tests/ui/tsconfig.json

# Windows 管理员启动器回归（不实际提权或结束进程）
python -m unittest discover -s tests -p test_run_dev_admin.py -v

# Rust 单元测试与严格静态检查
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
cargo fmt --manifest-path src-tauri/Cargo.toml --all --check

# 可选：临时合成目录的扫描基准，不扫描真实磁盘缓存
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib scan_synthetic_benchmark -- --ignored --nocapture

# 硬件合成回归，不启动真实采集程序
dotnet run --project tests/hw-helper/HwHelper.Tests.csproj -c Release

# 合成微基准：缓存读取、108 个传感器的快照构建和 JSON 行编码
dotnet run --project tests/hw-helper/HwHelper.Tests.csproj -c Release -- --benchmark
```

硬件性能测量方法、实机只读探针和“纳秒级缓存读取”的适用范围见 [helper 验证说明](tests/hw-helper/README.md)。

前端测试覆盖状态恢复、请求去重、历史日期范围、清理任务跨页、会话导航、拖动排序和读数显示；Rust 回归覆盖流量查询与落盘一致性、文件删除边界、会话存储、OAuth、helper 生命周期及原生提示面板绘制。涉及删除的回归使用合成临时目录。硬件测试使用虚构设备和内存传感器，不查询 WMI、不加载驱动、不操作真实风扇。

[隔离界面验收](tests/ui/README.md) 使用真实组件与模拟 IPC。真实桌面 IPC、主板与驱动差异，以及同负载下的 CPU、内存和帧率表现需要单独验收。

## 项目结构

```text
Sysora/
├── .cargo/config.toml      统一 Cargo 输出到本地 Z 盘编译缓存
├── .github/workflows/      x64 / ARM64 构建与发布
├── index.html              配置窗口入口
├── src/
│   ├── routes/             页面和路由注册
│   ├── components/         组件与交互逻辑
│   ├── stores/             界面状态、事件订阅、任务状态和查询缓存
│   ├── utils/              公共工具；回归测试与源码就近放置
│   ├── ipc.ts              IPC 包装
│   └── bindings.ts         Rust 自动生成的类型与命令
├── overlay/                独立悬浮窗入口，纯 TypeScript / CSS
├── src-tauri/
│   ├── src/app.rs          服务初始化、共享快照与窗口生命周期
│   ├── src/sampler.rs      基础采样调度与流量增量
│   ├── src/ai/             MCP、OAuth 和多来源会话管理
│   ├── src/hw/             helper 通信、硬件采样和风扇保护
│   ├── src/monitor/        CPU、内存和网络采集
│   ├── src/ipc/            命令注册、清理服务和事件
│   ├── src/config/         配置读取、规范化和通知
│   ├── src/storage/        SQLite 流量持久化
│   ├── src/windows_api/    任务栏层级、Win32 接口和 DirectWrite 悬停卡
│   ├── icons/              打包图标和源图
│   └── tauri.conf.json     窗口、资源、安装包与更新配置
├── hw-helper/              .NET 硬件采集和控制程序
├── docs/                   长期架构说明、图源、SVG 与清理研究
├── scripts/                helper 构建与按需更新
├── public/                 侧栏和 favicon 共用图标
├── tests/hw-helper/         C# 合成回归
├── tests/ui/               浏览器模拟 IPC 入口与验收说明
├── build.ps1               交互式构建、缓存清理和安装包复制
└── run-dev-admin.py         可选的管理员开发启动入口
```

## 维护约定

Rust 库只公开应用启动与绑定导出入口。IPC 的生产注册和测试处理器共用 [命令清单](src-tauri/src/ipc/commands/mod.rs)。修改命令或数据类型后，在根目录重新生成绑定：

```powershell
cargo run --manifest-path src-tauri/Cargo.toml --locked --example export_bindings
```

不要手工修改 `src/bindings.ts`。`package-lock.json` 与 `src-tauri/Cargo.lock` 保留在版本控制中；Tauri 版本读取 `package.json`，发布前同步 Cargo 包版本及相关锁文件。

`docs/` 保留可持续维护的说明、图源和研究资料。已完成的临时任务清单、现场进程号与一次性构建记录不作为项目文档长期保留；实现变化同步到 README 和架构说明。架构图的重绘命令见[图形维护说明](docs/architecture.md#架构图维护)。

`node_modules/`、`dist/`、Cargo 配置的 target 目录（本机为 `Z:\SysoraBuildCache\target`）、`src-tauri/gen/`、Helper 编译缓存 和 `src-tauri/resources/hw-helper/` 都是生成物。后者是桌面运行和打包资源，不应在程序运行时删除。TypeScript 增量信息放在 `node_modules/.cache/`；`cargo clean` 跟随 Cargo 配置清理 Z 盘缓存，也可用 `--target-dir` 显式指定位置。

硬件库固定为 LibreHardwareMonitorLib **0.9.4**，升级时需复核两个适配点：

- `SnapshotBuilder.CorrectStorageRate` 修正该版本将 `Stopwatch` 计数按 `TimeSpan` ticks 换算的存储速率问题，避免升级后重复修正。
- `FanReadingFreshness` 在 NVIDIA 更新前清空精确 Sensor 类型的内存缓存，避免驱动读取失败后沿用旧值。该操作不写硬件控制；类型或属性不匹配时返回未知。`FanChannels.Resolve` 则由快照和控制写入共用，拒绝按相同索引猜测 RPM/PWM 关联。

上游依据：[存储采样](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/blob/v0.9.4/LibreHardwareMonitorLib/Hardware/Storage/AbstractStorage.cs)、[Sensor.Value](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/blob/v0.9.4/LibreHardwareMonitorLib/Hardware/Sensor.cs)、[NVIDIA 更新](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/blob/v0.9.4/LibreHardwareMonitorLib/Hardware/Gpu/NvidiaGpu.cs)、[主板通道标签](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/blob/v0.9.4/LibreHardwareMonitorLib/Hardware/Motherboard/SuperIOHardware.cs)。

## 数据位置与排查

| 内容 | 默认位置 |
| --- | --- |
| 配置 | `%APPDATA%\Sysora\config.toml` |
| 流量数据库 | `%APPDATA%\Sysora\sysora.db` |
| 日志 | `%LOCALAPPDATA%\Sysora\logs\app.log.YYYY-MM-DD` |
| AI 管理数据库 | `%LOCALAPPDATA%\Sysora\ai-tools\sysora-ai.db` |
| 清理热点索引 | `%LOCALAPPDATA%\Sysora\cleanup-hotspots-v1.json` |

应用标识为 `com.sysora.app`。WebView2 默认使用 `%LOCALAPPDATA%\com.sysora.app`，加密提醒保存在 IndexedDB 的 `sysora-reminders` 中。已有新数据优先。迁移失败时会暂停启动，排除文件占用或空间不足后可重试。旧目录和新目录不会双向同步。

提高开发日志级别：

```powershell
$env:RUST_LOG = 'debug,wry=info,tao=info'
npm run tauri:dev
```

通用页配置读取失败时，可展开并复制首次失败诊断，再点击“重新读取”。helper 按就绪状态开始采样，初始化超时和异常退出会记录到日志。排查时保留首条错误、发生时间与所用构建，避免仅根据后续界面空值判断根因。

使用网络编译缓存时，确保普通与管理员终端均能访问同一 UNC 目录；迁移缓存后若出现插件权限文件读取错误，应检查生成索引中的旧绝对路径。构建报无法覆盖 `Sysora.exe` 时，先正常退出正在运行的对应开发程序，再重建。

## 第三方与许可

项目自有代码采用 **MIT 许可证**。AI 管理模块包含采用 **CC-BY-NC-SA-4.0** 许可的第三方代码，相关许可与署名保留在 [AI 后端许可文件](src-tauri/src/ai/backend/LICENSE.KiroHub) 中。各部分代码按其适用许可证使用与分发。

硬件传感器使用 **LibreHardwareMonitorLib（MPL 2.0）**。第三方组件分别遵循其许可证。
