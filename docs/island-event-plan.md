# 灵动岛任务进度与 AI 事件接入方案

## 当前实现与使用

灵动岛已接入 Sysora 后台任务。打开「灵动岛 → 系统与效率」中的「扫描、清理与更新进度」可控制显示，默认开启。用「磁盘清理 → 大文件」选择目录，只读列出符合大小条件的前 100 项，最多下探 20 层，跳过不可访问的目录和重解析点。停止扫描或清理时，已完成的操作会保留。更新期间不提供停止按钮。

启用桌面灵动岛时，Sysora 自动配置五种客户端的个人事件回调。旧版的编程提醒、回调和客户端开关不再生效。切回任务栏会停止接收、清空恢复状态并移除 Sysora 自行添加的回调。普通退出后保留回调，重启可继续接收新活动。

| 客户端 | 自动配置范围 |
| --- | --- |
| Codex | 在当前用户的 hooks.json 添加本机事件助手，按事件和位置核对 config.toml 中对应命令的信任记录，缺失或路径变化时自动更新 |
| Claude Code | 用户级 settings.json，适用于加载该配置的本地 CLI 与扩展 |
| Gemini CLI | ~/.gemini/settings.json，保留项目安全提示 |
| Antigravity（AGY） | ~/.gemini/config/hooks.json，供 App、CLI 和 IDE 使用 |
| VS Code Copilot | ~/.copilot/hooks/sysora-island.json，同一配置可能被本机 Copilot CLI 使用 |

Codex、Claude 和 Copilot 遵循 CODEX_HOME、CLAUDE_CONFIG_DIR、COPILOT_HOME。Sysora 仅为与当前主程序同目录的 SysoraEvent.exe 生成的完整 Codex 回调写入信任记录。客户端禁用项、其他程序的命令、项目与工作区信任设置及工具执行审批保持原样。配置有冲突时跳过写入。Codex 使用当前用户配置格式，具体支持情况取决于客户端版本和策略。

首次接入或更换路径时，已缓存旧命令的客户端可能要重新加载配置。管道异常会自动重试。远程、容器或云端会话可能无法调用本机程序。

SysoraEvent.exe 以调用方权限通过当前用户的本地 Windows 管道发送结构化状态。请和 Sysora.exe 一起安装。开发环境先运行 npm run build:event，或使用 npm run tauri:dev。超过 4 MiB 的输入和超过 8 KiB 的管道消息会被丢弃。客户端回调超时为 2 秒。接收端离线时，辅助程序会尝试合并保存最近的活动状态，并再尝试投递一次。退出或崩溃后保留回调，明确关闭或正常卸载时仅清理本程序追加的配置。授权记录仍由 Codex 保管。

相关协议见 [Codex Hooks](https://developers.openai.com/codex/hooks/)、[Claude Code](https://code.claude.com/docs/en/hooks)、[Gemini CLI](https://geminicli.com/docs/hooks/)、[Antigravity](https://antigravity.google/docs/hooks/)、[VS Code](https://code.visualstudio.com/docs/copilot/customization/hooks) 和 [Copilot 事件格式](https://docs.github.com/en/copilot/reference/hooks-reference)。

Codex 主会话的 Stop 回调可附带 last_assistant_message。事件助手仅提取前 768 个字符（含截断标记），按会话和轮次的完成状态投递一次。摘录仅用于内存中的通知，不保存到任务快照、恢复库或稍后提醒。未收到摘录时仍可用 5 秒内唯一匹配的 Windows 通知补充。开启「隐藏消息预览」可隐藏横幅、悬停和最近通知的正文，通知中心内仍可查看。

灵动岛的 AI 监控不再读取会话日志。仅显示启用后收到的事件，内存中保留最近 24 小时内最多 32 个会话。重启时恢复最近 15 分钟内尚未结束的任务，标记为「等待更新」。同一客户端下一条实时事件即可继续更新，无需重新发送会话开始事件。离线期间已结束的任务不会重复弹出通知。

本机恢复库 `island-activity-v1.db` 最多保留 64 条状态，只记录客户端、会话标识的单向摘要、最近活动时间及运行、等待或结束状态。只在活动变化、收到事件或设置变更时更新。同一运行状态的写入间隔至少 15 秒。过期记录在启动、设置变更或下次状态写入时清除。切回任务栏时清除恢复记录。未能写入恢复库时仍可接收实时事件。

普通重启不改动有效回调。启动调试版时优先沿用已有安装版回调。若存在一整套与失效调试版匹配的重复命令，Claude、Gemini、AGY 和 Copilot 在核对现有命令后清理。Codex 的授权绑定回调位置，Sysora 会自动核对清理前后的位置并更新对应的信任记录。遇到禁用项、手工改写的命令或会改变其他命令位置的情况会跳过自动清理。已缓存旧命令的客户端可能仍须重新加载一次配置。

「当前」只统计 15 分钟内有新活动、正在运行或等待确认的会话。重启待更新、已停止和已完成的记录可在「近24h」查看，手动中止不计入异常。异常筛选仅显示状态为失败的记录。会话按客户端和会话标识区分，同项目下的不同对话分别计数。

首次收到未知 Codex UUID 的活动时，会按 ID 只读查询 Codex 用户目录的 `state_5.sqlite` 会话索引，核对归档、来源和父子关系。不会读取标题或会话正文，也不轮询。索引可用但没有匹配项时，单独的模型请求不会创建新会话，用户提交、工具活动、等待授权或压缩事件仍可接入。缺少索引或格式不兼容时只依据回调。

Token 统计按客户端上报的各次请求累计，合计等于新输入、输出和缓存输入之和。缓存可以在不同请求中多次命中，累计量无法代表模型当前的上下文长度。本轮、会话和今日是不同统计范围，不能相加。会话内仅有一轮且都在今天时，三行数值可能相同。若客户端提供请求标识，会按最近 64 个请求去重。

失败、限流、重试按本次监控期间的本地自然日计数。HTTP 状态码、用量和重试取决于客户端提供的字段，未上报的错误、客户端内部重试和历史用量无法还原。旧的回复摘要、额度、补丁行数和上下文占用不再从会话文件提取。

以下为原始设计和验收目标。当前通过配置目录、配置内容和回调实收情况诊断接入，未自动运行客户端探测版本。五端的真实会话与正式安装包仍需联调。

## 先接入 Sysora 自己的进度

| 任务 | 收起时 | 数据和缺口 |
| --- | --- | --- |
| 垃圾扫描 | 扫描中 · 已检查 12,486 条路径 | 复用 `cleanup:scan-progress` 的阶段和计数。总量未知时用流动动画，最终体积取扫描结果 |
| 垃圾清理 | 清理 68% · 已释放 1.26 GB | 复用 `cleanup:progress`。百分比按已处理文件数计算，实际释放量单独显示 |
| 软件更新 | 下载 76% · 3.2 MB/s | 由 Rust 下载器向主窗口和灵动岛同时发送进度。总大小未知时只显示已下载量和速度，区分校验、安装、就绪、失败 |
| 大文件扫描 | 已检查 32,680 个文件 | `cleanup/large_files.rs` 发送进度并返回最终计数 |

在 Rust 侧保留正在运行的任务快照。灵动岛创建或重连时先订阅再读取快照，按任务 ID 和递增序号忽略旧事件。进度只转发白名单字段，隐藏完整路径。扫描、清理需要补齐带任务 ID 的结束事件，根据命令返回值区分成功、部分跳过、取消、失败。现有清理事件的 `done` 只表示结束。

收起时优先显示等待确认和失败。正常运行的 AI 与清理并行时，在底边或侧边保留清理细进度条。悬停展开列表，点击回对应页面。停止按钮只对支持取消的活动任务启用，等后端确认后再显示已取消。

## AI 监控选型

| 方式 | 适用场景 | 限制 |
| --- | --- | --- |
| 官方 Hooks → 本机命名管道 | 用户照常从桌面、IDE 或终端启动客户端。建议作为默认方案 | 需要客户端加载并信任配置。只接收之后的事件，无法还原之前的完整会话 |
| 官方协议或 SDK | 由 Sysora 发起或明确连接的会话，可获得更细的状态 | 需管理连接和会话生命周期。不能假定新启动的服务能旁听所有已打开窗口 |
| OpenTelemetry | 客户端支持时，独立的可选诊断功能 | 部分请求事件通过遥测日志导出，严格无日志模式下关闭。指标也不能代替会话级事件 |

### 四个客户端

| 来源 | 建议接入的官方事件 | 展示边界 |
| --- | --- | --- |
| [Codex](https://learn.chatgpt.com/docs/hooks.md) | UserPromptSubmit、Pre/PostModelRequest、Pre/PostToolUse、PermissionRequest、Pre/PostCompact、Stop、Interrupt、子代理事件 | 压缩按成对事件切换。PostModelRequest 可提供单次请求的结果、可选错误和用量，失败一次不等于整轮失败 |
| [Claude Code](https://code.claude.com/docs/en/hooks) | UserPromptSubmit、PermissionRequest、Pre/PostToolUse、Pre/PostCompact、StopFailure、Stop、Interrupt | StopFailure 表示本轮因 API 错误终止，可取类型和可选详情。只在有明确证据时显示具体 HTTP 状态码 |
| [Gemini CLI](https://geminicli.com/docs/hooks/reference/) | BeforeAgent、BeforeModel、Before/AfterTool、Notification、PreCompress、AfterAgent | 只有压缩开始信号时，等下一次明确活动再切换。AfterModel 按响应块触发，避免为每块启动进程 |
| [AGY](https://antigravity.google/docs/hooks/) | SessionStart、Pre/PostInvocation、Pre/PostToolUse、Stop | 按 conversationId 和 rootConversationId 归组。检查 terminationReason、fullyIdle，区分取消、失败和后台仍在运行。工具错误单独计，不推断为模型错误 |

本机 Codex CLI 0.180.0-alpha.5.1 的 `features list` 显示 hooks 已启用，导出的协议 Schema 包含上述 Hook 名和压缩事件。[Codex App Server](https://learn.chatgpt.com/docs/app-server.md) 的错误通知有 `willRetry`，部分错误携带 `httpStatusCode`。本机 AGY 1.6.0 提供 [ACP](https://antigravity.google/docs/ide/extensions/acp/) 和 stream-json。这些是接口核对，尚未在真实会话中逐一触发。

### 实现顺序

1. 把现有 `island_cmd/hooks.rs` 的完成信号扩展成结构化事件。现有 Windows 事件只携带客户端标识，同一客户端多次触发可能合并。新增轻量接收程序，从标准输入筛选字段，通过限当前用户、拒绝远程连接的 Windows 命名管道发送给 Rust。回调只观察，出错或 Sysora 退出时快速返回客户端要求的中性响应，不批准、不拒绝、不改变模型输入。
2. 对每个客户端单独检测版本和事件能力。启用前展示配置差异，保留已有 Hooks，支持只移除 Sysora 写入的条目。Codex 非托管 Hooks 需要用户信任。区分未配置、待验证、已收到事件和来源不可用。
3. 先接 Codex 和 Claude，再接 AGY 和 Gemini。禁用会话目录监听、历史回读和摘要提取。忽略 transcript 路径，不留存提示、回复、工具参数或原始错误。仅将来源、会话与轮次标识、时间、事件类型、工具类别、可选错误码与计数送入状态机。沿用 `island:tasks` 推送。缺失字段显示未知或隐藏，不用零值替代。
4. 按客户端、会话、轮次与子任务区分并发。无轮次 ID 的来源按明确开始事件分组。对重复和乱序事件做去重，已取消或失败的轮次不被迟到的完成覆盖。子任务结束不能关闭主任务。重连无快照时等下一条事件，禁止静默回读会话文件。
5. 利用现有任务列表增加“运行 3 · 待确认 1”的汇总。按轮次统计失败，单独统计明确的请求重试。连续 3 分钟未收到事件仅提示“暂无新活动”，等待确认、已知长命令和明确退避期不报卡死。该时长是建议默认值。

### 验收条件

- 关闭日志读取后，四个客户端分别触发开始、工具、结束、取消和错误，按各自支持范围验收。没有完整信号时显示可确认的状态。
- 回放压缩开始与结束、两轮并发、子任务先结束、失败后重试成功、重试耗尽、重复完成和客户端异常退出。确认 403、404、429、503 仅来自明确的 API 错误，普通回复和工具输出里的数字不触发提醒。
- 验证 Sysora 未运行、管道繁忙、设置被手工修改、升级和卸载。确认不阻塞 AI 工作，不覆盖其他回调。验证只有主会话完成事件可带 Codex 摘录，持久化统计始终不含正文。
- 扫描中重建灵动岛、清理中取消、部分文件跳过、更新未知大小和并行 AI 等待确认时，验证顶部、左侧和右侧布局及最终状态。
