# Sysora（星枢）品牌与升级兼容说明

Sysora 是 Windows 智能桌面与系统管理工具。面向用户的产品名、发布者、窗口名、快捷方式和安装项统一为 **Sysora**，中文名 **星枢** 用于品牌说明和关于页。主程序为 `Sysora.exe`。npm 和 Cargo 包名为 `sysora`，Rust 库为 `sysora_lib`，常量前缀使用 `SYSORA`。

## 图标和颜色

原图为仓库根目录的 `作品-20261231-135921627.png`，2048 × 2048 RGBA。原件保留。使用 Pillow、NumPy 和 SciPy 运行 `python scripts/brand-icons.py`，按透明度剔除外围零散噪点，保留中心负空间和曲面渐变。预乘 Alpha 后用 Lanczos 缩小。64 像素及以下调整轮廓和对比度，32 像素及以下增加图形占比。未对原图进行放大或重新绘制。

| 位置 | 用途 |
| --- | --- |
| `src-tauri/icons/icon-source.png`、`icon.png` | 1024 像素规范源图、512 像素应用图 |
| `src-tauri/icons/{尺寸}x{尺寸}.png` | 16、20、24、32、48、64、128、256、512、1024 像素 |
| `src-tauri/icons/icon.ico` | 前八档独立图层，供 Windows 主程序、Helper、安装和卸载使用 |
| `src-tauri/icons/128x128@2x.png`、`public/app-icon.png` | 256 像素，供 Tauri、加载页、favicon、侧栏、关于页和灵动岛通知预览使用 |
| `src-tauri/src/tray.rs` | 按启动时系统 DPI 选用托盘 PNG，100%、125%、150%、200% 对应 16、20、24、32 像素 |

图标渐变的局部采样约为蓝 `#26A3FC`、青绿 `#44E8C8`、紫 `#8175F9`、橙 `#FAB543`。界面强调色采用蓝 `#267BFF`（系统与硬件）、青绿 `#12C7A5`（清理）、紫 `#7355FF`（AI）、橙 `#FF963D`（灵动岛）。变量见 `src/styles/global.css`。保留用户主题、灵动岛配色及第三方图标。

![八档图标的深浅背景对照](brand/icons.png)

界面截图使用隔离的 Tauri IPC 测试数据，来自实际组件。[概览](brand/dashboard.png) · [关于](brand/about.png) · [灵动岛通知](brand/notice.png)

## 旧名称分类

1. 界面、消息、启动页、托盘、导出文件、应用属性和发布产物采用新名称。旧链接和路径按实际值显示。
2. 可更换的代码标识包括包、库、内部类名、日志、测试、Helper 程序集和构建产物。IPC 命令和事件继续沿用现有协议。用 `cargo run --manifest-path src-tauri/Cargo.toml --locked --example export_bindings` 生成 TypeScript 绑定。导出工具放在 examples，避免 Tauri 把开发工具打入安装包。
3. 以下标识用于升级、持久化和兼容测试，应保留。

| 标识 | 作用及处理 |
| --- | --- |
| `Local\SysPulse.Island.*`、`Local\SysPulse.IslandComplete.*` | 托盘恢复守护进程和编程工具的本地事件协议。旧回调路径由现有接管记录核对和重建。 |
| `SysPulse.exe`、`SysPulse` | 用于识别旧托盘、快捷方式、启动项和安装记录。现用固定 ID 为 `sysora.exe`。 |
| `Software\SysPulse\SysPulse`、`…\CurrentVersion\Uninstall\SysPulse` | 安装位置、安装范围和 NSIS 卸载身份保持不变。新安装默认目录名和卸载显示名为 Sysora。 |
| `6036d17c-c3b3-574f-892c-923dbccf78c1` | MSI 升级身份，按旧名 `SysPulse.exe.app.x64` 在 DNS 命名空间计算 UUID v5 后固定。 |

4. 历史研究文档保留当时的名称。本机 Cargo 缓存已统一为 `Z:\SysoraBuildCache\target`，开发启动器与编译脚本均从 Cargo 读取实际路径。Helper 和测试缓存默认按用途分放在同级目录，路径规则见 [README](../README.md)。

## 新身份与数据导入

| 原位置 | Sysora 使用的位置 |
| --- | --- |
| `com.syspulse.app` | `com.sysora.app`，用于 Tauri、Windows AppUserModelID、单实例插件和 WebView2 数据目录 |
| `%APPDATA%\SysPulse\config.toml` | `%APPDATA%\Sysora\config.toml` |
| `%APPDATA%\SysPulse\traffic.db` | `%APPDATA%\Sysora\sysora.db` |
| `%LOCALAPPDATA%\SysPulse\ai-tools\ai-tools.db` | `%LOCALAPPDATA%\Sysora\ai-tools\sysora-ai.db` |
| `%LOCALAPPDATA%\SysPulse` 下的日志、清理索引、恢复记录和 AI 登录信息 | `%LOCALAPPDATA%\Sysora` 下相同的相对位置 |
| `syspulse-reminders`、`syspulse.cleanup.*` | `sysora-reminders`、`sysora.cleanup.*` |

1. 完全退出旧版。新单实例插件初始化后、启动 WebView2 及日志前，[迁移模块](../src-tauri/src/migration/mod.rs) 创建旧版插件兼容窗口与互斥对象。如果旧程序在运行，新版提示退出旧版。反向启动时旧程序可识别兼容窗口并退出。Windows 可能需要重新授权通知或重新固定任务栏图标。
2. 按清单分别导入漫游、本地和 WebView 目录。旧目录原样保留作备份。SQLite 以只读连接调用在线备份，包含已提交的 WAL 数据，合并临时日志并执行 `quick_check`。临时文件与目标同卷，禁止替换现有数据。每个根目录写入一次 `.sysora-import-v1` 完成标记。遇到损坏、占用、重解析点或权限问题，暂停启动并提示，解决后重试。已导入文件优先，不自动合并两份历史。
3. WebView2 仅导入默认配置下的 IndexedDB 和 Local Storage，已有同类存储目录优先，不拼接 LevelDB 文件。提醒首次使用时将加密队列和不可导出的本地密钥一起写入新库，已有新密钥时不再导入。清理偏好按键首次读取时复制。旧数据包含私密信息，应按用户数据保护。
4. 需要回退时先完全退出新程序并备份新目录，再用原版打开保留的旧目录。两个版本的新增历史、已取消的提醒和恢复记录不互相同步，避免交替运行。旧版退出后再启动新版，已完成的导入不会重放。

## GitHub 与更新

仓库已从 `lookfeeb/SysPulse` 改名为 [lookfeeb/Sysora](https://github.com/lookfeeb/Sysora)。其他检出可执行 `git remote set-url origin https://github.com/lookfeeb/Sysora.git`。清单生成从 `GITHUB_REPOSITORY` 读取地址。改名后校验新旧地址的 `releases/latest/download/latest.json` 内容一致，迁移前的最后一个 SysPulse 版本为 v0.1.42。不要重新占用旧仓库名称，否则可能破坏旧客户端的重定向。签名公钥、已发布版本及历史产物名保持原样。

## 升级与回退

- 固定列表含旧自身 ID 时，先备份原配置到同目录的 `config.toml.pre-sysora`。优先使用硬链接，不支持时独占创建并刷盘。已有备份内容不同时另加唯一后缀。随后按首次出现顺序去重并原子替换。备份或保存失败时继续使用内存配置，后续保存重试，备份未成功前拒绝覆盖。回退时先退出软件，另存当前配置，再按需要从备份复制恢复。
- 正式版启动时检查同目录的旧登录任务和当前用户 Run 项。以新名称创建并确认目标后再移除匹配的旧项。Run 不转换为高权限任务。其他路径、带参数、禁用或无法确认的计划任务不自动迁移。若手动更换安装目录、任务有定制条件或权限不足，需核对任务计划程序和设置页。调试版不执行启动项迁移。
- 生产包在 `sysora-hw` 加载 `Sysora.HwHelper.dll`、hostfxr 及私有 .NET 运行时，使用原 SPW2 快照协议。开发资源位于 `src-tauri/resources/hw-helper`。当前项目没有独立常驻硬件服务，诊断 EXE 不随包启动。升级可能保留旧目录中的闲置文件，不递归删除未知内容。
- NSIS 只迁移指向旧安装目录的原快捷方式，并核对新目标。原安装目录名可能继续是 SysPulse。推荐升级时保持安装方式、账户和范围一致。模板位于 `src-tauri/nsis/installer.nsi` 和 `src-tauri/wix/main.wxs`，源于锁定的 Tauri CLI。升级 CLI 时与上游模板比较，复核注册表、旧二进制处理、图标、快捷方式和卸载逻辑。

## 验收与下次发版

在项目根目录运行 `python tests/verify_brand.py`（Python 3.11+ 和 Pillow）。可追加本机 Cargo 的 `release` 目录参数，用 pefile 核对本地 x64 主程序、Helper 和 NSIS 的图层及两个安装模板的生成结果。隔离 UI 用例见 [tests/ui](../tests/ui/README.md)。

本地验收生成 x64 NSIS 和简中、英文 MSI，使用临时配置禁用更新签名产物。未运行安装、卸载或替换已安装版。已用临时 TOML 和 SQLite 验证重复升级与备份失败重试，并单独测试真实硬件只读调用和退出。

正式发版前应在 Windows 10/11 隔离机沿用旧版安装渠道，验证自动更新、覆盖安装、重启、单实例、登录任务、快捷方式、卸载和真实托盘多屏 DPI。补验 ARM64。同步提升 npm、Cargo 版本及锁文件，确保标签相符。继续由原签名环境为两种架构的 NSIS 生成同名 .sig，核对 latest.json 和下载地址，使用旧客户端验证签名。MSI 不加入现有 NSIS 自动更新渠道。
