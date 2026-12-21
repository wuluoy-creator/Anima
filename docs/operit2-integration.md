# Operit2 参考与移植方案

状态：v0.1 开发基线草案。本轮核对了上游公开文档及代表性源码，未构建或测试上游 APK，也未引入上游代码或素材。

配套文档：[产品需求](product.md) · [技术架构](architecture.md) · [开发路线与验收](roadmap.md)

## 1. 参考版本和对照表

上游：[Operit2 仓库](https://github.com/AAswordman/Operit2)。核对基线为公开 `main` 的提交 `d65368fde6f3c8e938a058d9b209ab6f2967013a`（2026-12-20）。上游处于预览阶段；这里参考已核对的界面和分层，不承诺兼容上游数据、插件协议或设备网络。

| 模块 | 上游定位与可借鉴内容 | v0.1 取舍 |
| --- | --- | --- |
| 主题与导航 | [OperitGlassSurface.dart](https://github.com/AAswordman/Operit2/blob/d65368fde6f3c8e938a058d9b209ab6f2967013a/apps/flutter/app/lib/ui/theme/OperitGlassSurface.dart)、[AdaptiveMainLayout.dart](https://github.com/AAswordman/Operit2/blob/d65368fde6f3c8e938a058d9b209ab6f2967013a/apps/flutter/app/lib/ui/main/layout/AdaptiveMainLayout.dart)：面板材质、窄屏抽屉与宽屏侧栏，布局改变不丢页面状态。 | 用本项目的 Flutter 主题和资产重建层级感；手机把陪伴置于首位，工具保留在可开合的工作区。 |
| 首次设置 | [OnboardingStartupRoute.dart](https://raw.githubusercontent.com/AAswordman/Operit2/d65368fde6f3c8e938a058d9b209ab6f2967013a/apps/flutter/app/lib/ui/features/onboarding/OnboardingStartupRoute.dart)：根据本机状态在进入主界面前显示分步向导，并记录完成状态。 | 采用[首次设置引导](product.md#首次设置引导)：欢迎与隐私说明、基础设置、完成后进入陪伴。用户可沿用默认档案并稍后配置模型；使用应用私有存储，不要求选择外部目录或授予系统权限。 |
| 聊天与工作区 | [ChatScreenContent.dart](https://github.com/AAswordman/Operit2/blob/d65368fde6f3c8e938a058d9b209ab6f2967013a/apps/flutter/app/lib/ui/features/chat/components/ChatScreenContent.dart)、[WorkspaceTopBarButton.dart](https://github.com/AAswordman/Operit2/blob/d65368fde6f3c8e938a058d9b209ab6f2967013a/apps/flutter/app/lib/ui/features/chat/components/workspace/WorkspaceTopBarButton.dart)：正文、输入区和顶部工具入口彼此独立。 | 保留聊天时的滚动位置与草稿；原有工作区概念适配为工具面板，新增养成状态卡、任务卡及审批卡。 |
| 权限 | [权限与执行边界](https://raw.githubusercontent.com/AAswordman/Operit2/d65368fde6f3c8e938a058d9b209ab6f2967013a/docs/permission-access-architecture.md)：区分系统授权、AI 能力与用户批准，在实际产生效果之前判断。 | 保留分层，不实现可绕过约束的全权限模式。见下方权限流程。 |
| 终端 | [WorkspaceTerminalContent.dart](https://github.com/AAswordman/Operit2/blob/d65368fde6f3c8e938a058d9b209ab6f2967013a/apps/flutter/app/lib/ui/features/chat/components/workspace/terminal/WorkspaceTerminalContent.dart)、[Android Terminal Host](https://github.com/AAswordman/Operit2/blob/d65368fde6f3c8e938a058d9b209ab6f2967013a/hosts/android/src/terminal.rs)：终端显示与实际 PTY 分离。 | 先做用户手动诊断终端，覆盖命令输入、输出滚动、清空和错误状态；不是通用 PTY。 |
| 浏览器 | [WorkspaceBrowserUrlBar.dart](https://github.com/AAswordman/Operit2/blob/d65368fde6f3c8e938a058d9b209ab6f2967013a/apps/flutter/app/lib/ui/features/chat/components/workspace/browser/chrome/WorkspaceBrowserUrlBar.dart)、[Hosts 文档](https://raw.githubusercontent.com/AAswordman/Operit2/d65368fde6f3c8e938a058d9b209ab6f2967013a/hosts/README.md)：地址编辑/浏览状态分离，WebView 有独立会话所有者。 | 实现本机单标签手动浏览，不移植远端投影、浏览器自动化或跨设备会话。 |
| 设备界面 | [WorkspaceDeviceSurfacePicker.dart](https://github.com/AAswordman/Operit2/blob/d65368fde6f3c8e938a058d9b209ab6f2967013a/apps/flutter/app/lib/ui/features/chat/components/workspace/device/WorkspaceDeviceSurfacePicker.dart)：本机优先、按能力展示入口。 | 首版显示本机与可用能力；不枚举窗口、不控制屏幕、不做配对或远程执行。 |

### 可共享的 Flutter 组件

主题统一管理前景/背景、圆角、间距、字体和状态色。基础组件先做导航容器、面板、分组列表、状态标签、输入工具栏、确认对话框；业务组件再组合成聊天消息、角色状态卡、任务卡和审批卡。窄屏工具采用可收起面板或独立页，宽屏采用侧栏；键盘弹出和屏幕旋转不丢草稿。模糊效果为可选装饰，关闭时仍有足够对比度。按 [验收矩阵](roadmap.md) 检查深浅主题、大字号、焦点与 TalkBack。

## 2. 权限中心和效果审批

决策顺序：识别可信发起者（用户界面、主会话、子 Agent 等）和实际资源效果 → 检查 Android 系统授权与 Host 可用性 → 检查产品能力上限、子 Agent 定义的工具范围、任务授权和预算 → 返回 `allow`、`ask` 或 `deny`。系统拒绝、越界和产品硬性禁用是终止条件；一次批准只处理 `ask`，不能扩大系统或工具能力。手动选择、快捷指令和意图建议只准备任务简报；用户确认简报是派发授权，不替代后续工具审批。主会话不直接调用设备工具或派发任务。

| 动作 | v0.1 默认决策 |
| --- | --- |
| 从选定文本读取任务数据 | 用户确认简报后，允许任务读取该任务持有的副本；不允许搜索用户目录或读取其他任务。 |
| 发送已确认的任务数据到模型 | 仅允许简报所示的提供方和数据范围。新增资料或更换提供方需重新确认；不允许 JS 或工具直接出网。 |
| 生成任务产物 | 在子 Agent 的任务能力允许发布的范围内返回 `ask`：展示动作和任务工作区目标，批准后发布一份产物。计算中间结果可保留在运行内，未批准不发布。 |
| 另存文件到外部位置 | 仅用户在结果页通过 Android 系统选择器发起；子 Agent 不可覆盖外部文件。 |
| 打开页面、执行诊断或读取本机能力 | 用户从工具界面发起。网页和模型均不能把界面当作调用入口。 |
| 任意系统命令、接管 WebView、其他 App 或远端设备 | `deny`，不在工具目录注册。 |

`ask` 卡片展示发起任务、动作、资源、目的地和影响，提供「允许一次」和「拒绝」。批准绑定发起者、运行 ID、动作、已解析的资源/参数和有效期；在执行前复验，原子消耗单次批准，拒绝重复或参数已变化的请求。因撤销、超时或中断产生的状态分别展示。「权限中心」能查看系统权限与待批/已处理记录，停止任务范围内的访问；撤销不自动删除已保存的产物，也不撤回已提交给模型提供方的数据。Android URI 权限撤销后不能再访问原文件；已确认导入的应用副本由用户在任务页管理或删除。审计仅记脱敏资源、决策时间与结果，不记录正文和密钥。

## 3. Android 工具落地

- **终端**：工具页标明「诊断终端」，处理 `help`、`status`、`storage`、`clear` 等固定内部命令；输入严格映射到内建动作，不交给系统命令解释器。输出只包含如 App 版本、核心运行状态和应用自有数据用量等脱敏信息；停止/清空操作不影响任务会话。后续手动 PTY 单独立项：复用输出视图，增加用户创建/关闭会话、键盘输入、尺寸变更与退出码，不接入 Agent 或 JS。先验收真实进程隔离、文件与网络影响范围、进程退出后的资源回收及 Android 发行限制；工作目录和界面配置都不是系统沙盒。
- **浏览器**：Android Host 负责 WebView，Flutter 提供地址栏、前进/后退、刷新/停止、加载及错误反馈。默认只做用户手动 HTTPS 导航，阻止不允许的协议、文件访问和混合内容；TLS 错误不忽略，不向页面提供原生/业务桥，默认拒绝相机、麦克风、位置、自动下载和文件上传。浏览器数据和模型请求隔离；网页摘录由用户复制后在任务简报确认，不自动传网页正文、表单、cookies 或历史。用户可清空浏览数据。见 [Android WebView 原生桥风险指南](https://developer.android.com/privacy-and-security/risks/insecure-webview-native-bridges)。
- **设备页**：本机卡片显示本机名称、Android 版本和核心状态；能力列表按 `可用 / 未授权 / 本版不支持 / 探测失败` 展示，不采集设备唯一标识。提供到权限设置、诊断终端和浏览器的入口。若以后需要屏幕预览、配对或同步，单独定义用户发起、系统授权、可见状态与撤销方式，不把设备登记当作设备权限。

## 4. 许可证与复用流程

Anima 采用 [GNU AGPL v3.0](../LICENSE)，Operit2 上游根目录也使用 [GNU AGPL v3.0](https://raw.githubusercontent.com/AAswordman/Operit2/d65368fde6f3c8e938a058d9b209ab6f2967013a/LICENSE)。首版以公开资料为设计参考，独立编写组件、Host 和素材；不拷贝 Dart/Rust/JS 源码、主题文件、图标、字体、标识或文案。

确需直接复用时，先登记上游提交、文件路径、子模块和素材许可、依赖、改动范围与发包方式；复核署名、许可证和对应源代码提供义务，以及 AGPL 对经网络交互的修改版本可能适用的条款，再决定是否引入。子组件可能采用不同许可证，引用根许可证不等于完成审查。复用获准后固定版本并保留许可证与追溯记录；不把上游预览分支作为自动更新的生产依赖。
