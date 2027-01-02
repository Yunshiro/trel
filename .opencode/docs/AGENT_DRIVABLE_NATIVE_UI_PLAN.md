# Trel 原生界面 Agent 可控与自动录屏计划（Agent-Drivable & Self-Recording Native UI）

> 文档状态：v0.2（Phase 0–4 已实现）· 2027-01-02
> 目标：在不依赖操作系统全局鼠标注入与外部录屏权限的前提下，让 AI Agent 与 CLI 能够**实时观察、驱动可见的 `trel-render-wgpu` 原生窗口**，并**以确定性帧率直接录制导出高清演示视频与视觉回归序列**。

---

## 1. 背景与核心动机

### 1.1 现状与缺口

Trel 目前已经具备两块强有力的基础能力，但两者之间尚未打通：

1. **无头语义控制链路已完备**：
   `trel-runtime::Session`、`trel-proto`（逐行 JSON + 每会话 token 鉴权）与 `trel-cli`（`run --headless`、`tree`、`observe`、`act`、`invoke`、`wait` 等）已经支持 Agent 完整地读取语义树并驱动状态转移。
2. **原生 GPU 渲染与离屏出图已完备**：
   `trel-render-wgpu` 已经具备 `winit` 原生窗口（`platform::{run, run_dynamic}`）、`Taffy` 布局（`layout::LayoutResult`）、`motion` 动效、`WgpuRenderer` 以及真实 GPU 离屏 PNG 快照能力。

**当前断点**：`erp-app`、`dashboard-app` 等原生窗口应用在自己的 `winit` 事件循环中独立运行，没有暴露 `trel-proto` 控制通道，也没有提供：
- 节点屏幕坐标反查（Agent 知道按钮的 `NodeId`，但不知道它在窗口中的 `(x, y, w, h)`）；
- 面向演示的虚拟指针与平滑交互动画（直接调用 `act` 会导致界面状态“瞬移”，缺乏视觉因果感）；
- 渲染器内置的确定性帧流导出（无法在不依赖桌面录屏工具的情况下稳定产出 60fps 视频）。

### 1.2 最终愿景：Video-as-Code 与 Agent GUI 沙盒

打通这条链路后，Trel 将同时获得三种能力：
1. **自动化发版宣传片 / 文档 GIF**：用一段脚本或 Agent 对话即可自动操作 `erp-app` / `dashboard-app` 并导出无弹窗干扰的 `1080p60` / 竖屏视频。
2. **所见即所得的 Agent 协同**：Agent 不仅能在后台无头跑状态机，还能在用户眼前的真实窗口里移动指针、点击按钮、切换主题。
3. **带视觉轨迹的 E2E 回归验证**：测试脚本可基于真实交互与帧比对验证弹窗、滚动、悬停与动画状态。

---

## 2. 总体架构

核心原则：**单一 `Session`（或统一的状态回调源）同时连接 `winit` 窗口事件循环与 `trel-proto` 控制服务**。

```mermaid
flowchart LR
    Agent["Agent / trel CLI / 演示脚本"] -->|"trel-proto JSON + Token"| Bridge["Live Control Bridge (Socket/TCP)"]
    Bridge -->|"EventLoopProxy 唤醒 + 非阻塞队列"| Loop["winit 主事件循环"]
    User["人类鼠标/键盘输入"] --> Loop
    Loop --> Session["Session / App 状态机"]
    Session -->|"SemanticTree"| Renderer["NativeRenderer (Taffy + Scene + WgpuRenderer)"]
    Renderer -->|"bounds 反馈"| Bridge
    Renderer -->|"顶层叠加"| Cursor["VirtualCursor & 点击波纹"]
    Renderer -->|"Surface 呈现"| Window["桌面可见窗口"]
    Renderer -->|"固定步长 RgbaImage 帧流"| Recorder["FrameRecorder -> ffmpeg / PNG 序列"]
```

### 关键设计约束

1. **零 OS 注入依赖**：所有指针移动、点击、输入、滚动全部在 `trel-render-wgpu` 内部转换为 `InputEvent` 或语义动作，**不调用** macOS Accessibility 鼠标注入或 Windows `SendInput`，跨平台行为一致且无需系统隐私授权。
2. **不阻塞渲染主线程**：`trel-proto` 监听运行在独立后台线程，通过 `winit::event_loop::EventLoopProxy` 向主线程投递控制命令，并通过 oneshot channel 取回查询结果（如 `tree` / `bounds` / `screenshot`）。
3. **安全模型不降级**：继续沿用 `trel-proto` 的用户私有 Unix domain socket / Windows `127.0.0.1` 回环 TCP、每会话随机 `token` 鉴权、1 MiB 请求行上限与 30s 超时限制；原生窗口默认**不开启**控制端口，仅在显式传入 `--control` / `--session` 相关标志或环境变量时启用。

---

## 3. 四大核心子系统设计

### 3.1 Live Control Bridge（原生窗口接入 `trel-proto`）

* **启动方式**：
  为 `trel-render-wgpu::platform`（及示例应用 `erp-app`、`dashboard-app`）增加可选控制配置（如 `ControlServerConfig { socket_path, token }` 或复用 `SessionArgs`）。
* **命令分发**：
  - **语义与状态命令**（`tree`、`describe`、`observe`、`act`、`invoke`、`undo`、`redo`、`checkpoint` 等）：直接转发给窗口持有的 `Session`，执行后标记窗口需要重绘（`request_redraw`）。
  - **视觉与演出命令**（`bounds`、`ui_*`、`record_*`）：由 `NativeRenderer` 与窗口壳层处理。
* **兼容性**：
  无头 `trel run --headless` 模式下收到视觉/录制专属命令时，返回结构化的 `Unsupported` 错误，不影响现有无头测试与 CLI 行为。

### 3.2 布局反查接口（`bounds` / `locate`）

`trel-render-wgpu::layout::LayoutResult` 在每次布局后已经持有各节点的精确几何盒（`LayoutBox`）。新增反查能力：

* **查询输入**：`node_id`（或 `TreeQuery` 过滤器，如按 `role` + `label` 匹配）。
* **返回数据结构**：
  - `rect`：`{ x, y, width, height }`（逻辑像素坐标）
  - `center`：`{ x, y }`（建议点击中心点）
  - `visible`：`bool`（是否位于当前视口与滚动裁剪区内）
  - `occluded`：`bool`（是否被更高 `z_order` 的 `overlay` 模态层遮挡）
  - `viewport`：`{ width, height, scale_factor }`
* **用途**：Agent 在执行可视化点击前可先确认目标是否在视口内；若被滚动遮挡，先下发滚动指令使其进入可视区，再移动指针。

### 3.3 虚拟指针与拟人化演出层（`VirtualCursor` + `Choreographer`）

为了避免录屏时画面“瞬间跳变”，在 `trel-render-wgpu` 中增加轻量演出层：

1. **视觉渲染（`scene` / `paint` 顶层叠加）**：
   - 在所有普通节点与 `overlay` 之上绘制一个矢量光标（支持 Zinc 风格黑底白边 / 白底黑边自适应），可选开启**点击扩散波纹**、**按键提示气泡（Keystroke HUD）**与**焦点高亮环**。
   - 仅在启用演示/虚拟指针模式时绘制，普通用户打开窗口完全不可见。
2. **平滑插值驱动**：
   - `ui_move_to(target, duration_ms)`：使用 `ease-in-out` 曲线将虚拟指针从当前坐标平滑移动到目标节点中心（或偏移坐标），每帧触发对应 `InputEvent::PointerMove` 以激活真实的 hover 态。
   - `ui_click(target)`：若指针不在目标上，先平滑移动过去并短暂停顿（如 120ms），再派发 `PointerDown` → 短暂按压态（80ms） → `PointerUp` + 点击波纹。
   - `ui_type(target, text, cps)`：先点击聚焦目标输入框，再按固定字符速率（如 18–25 字符/秒）逐字派发输入事件，呈现出自然的打字录屏效果。
   - `ui_scroll(target, delta_y, duration_ms)`：将滚轮增量平滑分摊到多帧派发。
   - `ui_set_theme(light | dark)`：支持在录屏过程中一键切换明暗主题，方便展示双主题对比镜头。

### 3.4 确定性帧捕获与视频导出（`FrameRecorder`）

利用 `WgpuRenderer` 现有的离屏渲染与 `RgbaImage` 读取能力：

1. **固定时间步长模式（Deterministic Frame Stepping）**：
   - 开启录制时，允许将渲染时钟切换为固定步长（例如 `60fps` 即每帧推进 `16.666ms`），动画（`motion` 180ms 过渡、虚拟指针插值、打字节奏）与虚拟时钟严格同步。
   - 这样即使电脑后台负载波动或某些帧 GPU 读取稍慢，导出视频的帧率与动画速度也**绝对平滑、零掉帧**。
2. **输出管线**：
   - **模式 A（直接管道喂给 `ffmpeg`）**：由录制器将原始 `RGBA8` 帧流写入管道（或临时命名管道），直接编码为 `H.264 / MP4`（`1920×1080@60fps` 或自定义分辨率如 `1080×1920` 竖屏）。
   - **模式 B（PNG 帧序列导出）**：写入编号 PNG 目录，供 Remotion / DaVinci Resolve 做进一步包装剪辑。
3. **无头离屏录制（Headless Visual Recording）**：
   - 结合 `WgpuRenderer` 离屏后端，未来甚至无需弹出真实桌面窗口，即可在后台纯离屏完成「Agent 操作 + 虚拟光标演出 + 60fps MP4 导出」，可直接跑在 CI 或无显示器的构建机上。

---

## 4. 协议与 CLI 扩展草案

### 4.1 `trel-proto` 新增方法（示意）

| 方法 | 参数 | 说明 |
|---|---|---|
| `locate` | `{ "id": "..." }` 或 `{ "query": {...} }` | 返回节点屏幕 `rect`、`visible`、`occluded` |
| `ui_move` | `{ "target": "...", "duration_ms": 350 }` | 平滑移动虚拟指针到目标节点 |
| `ui_click` | `{ "target": "...", "move_ms": 300 }` | 移动并执行带按压/波纹反馈的点击 |
| `ui_type` | `{ "target": "...", "text": "...", "cps": 20 }` | 聚焦并按节奏逐字输入 |
| `ui_scroll` | `{ "target": "...", "dy": -400, "duration_ms": 400 }` | 平滑滚动容器 |
| `ui_theme` | `{ "scheme": "dark" \| "light" }` | 切换当前窗口 `ColorScheme` |
| `record_start` | `{ "out": "demo.mp4", "fps": 60, "size": [1920, 1080] }` | 开始确定性帧录制 |
| `record_stop` | `{}` | 结束录制并 flush 编码器 |

### 4.2 `trel` CLI 扩展（示意）

在保持原有 `trel act` / `trel invoke` 语义的基础上，新增面向演示与录制的子命令或标志：
- `trel run --native --control`：启动带控制端口的原生渲染窗口；
- `trel locate <id>`：打印节点在当前窗口中的布局坐标；
- `trel demo play <script.json>`：按时间线顺序执行一组 `ui_*` 与 `record_*` 指令，自动输出视频或 GIF。

---

## 5. 分阶段实施计划

### Phase 1：窗口控制桥接与坐标反查（最小闭环）
* **改动范围**：`crates/trel-proto`、`crates/trel-render-wgpu/src/{platform.rs, renderer.rs, layout.rs}`。
* **任务**：
  1. 在 `winit` 主循环引入 `EventLoopProxy` 命令通道，支持外部连接读取 `SemanticTree` 并触发重绘。
  2. 实现 `locate` / `bounds` 查询，从 `LayoutResult` 计算可见性与遮挡状态。
  3. 用 `erp-app` 验证：终端执行 `trel tree` 与 `trel invoke` 时，原生窗口同步更新。
* **验收标准**：终端命令可实时驱动可见的 `erp-app` 窗口；查询任意可见节点能返回精确坐标。

### Phase 2：虚拟指针与拟人化演出层
* **改动范围**：`crates/trel-render-wgpu/src/{scene.rs, paint.rs, input.rs, motion.rs}`。
* **任务**：
  1. 实现 `VirtualCursor` 状态与顶层矢量绘制（指针图标 + 点击波纹）。
  2. 实现 `ui_move`、`ui_click`、`ui_type`、`ui_scroll`、`ui_theme` 调度器，与 `180ms` 组件动效共享时间推进。
  3. 在 `dashboard-app` 验证：一条脚本自动完成「切换 7/30/90 天 → 切 Analytics → 搜索项目 → 切换 Dark Mode」。
* **验收标准**：整个交互过程在窗口中呈现出平滑的鼠标移动、悬停高亮与点击反馈，无瞬移感。

### Phase 3：确定性帧导出与内置录制
* **改动范围**：`crates/trel-render-wgpu/src/{paint.rs, snapshot.rs, platform.rs}`。
* **任务**：
  1. 为录制模式实现固定步长时钟（锁定 60fps 推进 `motion` 与演出队列）。
  2. 实现 `RgbaImage` 帧读取 → `ffmpeg` 子进程 stdin 管道编码（无 `ffmpeg` 时优雅降级为 PNG 帧序列）。
  3. 支持离屏无窗口模式录制，确保分辨率独立于当前显示器 DPI。
* **验收标准**：自动导出一段 `1920×1080 @ 60fps` 的 `erp-app` 采购审批闭环 MP4，无掉帧、无桌面杂物入镜。

### Phase 4：CLI 整合与演示脚本复用
* **改动范围**：`crates/trel-cli`、示例文档与 `examples/{erp,dashboard}`。
* **任务**：
  1. 为 `trel` CLI 补充 `locate` 与演示脚本执行入口。
  2. 为 `erp-app` 与 `dashboard-app` 各提供一份可复现的演示剧本（作为后续发版宣传片与文档 GIF 的自动化生成器）。
* **验收标准**：单条命令即可从零重录并生成发版演示素材；通过 `sh scripts/check.sh` 全部门禁。

---

## 6. 风险与评审注意点

1. **高风险路径提醒**：
   按仓库 `REVIEW.md` 约定，`crates/trel-proto` 属于高风险路径（涉及本地会话协议与鉴权边界）。新增控制命令必须复用每会话随机 `token`、请求体大小上限与回环/私有 socket 限制，严禁开放未鉴权控制端口。
2. **文件写入边界**：
   `record_start` 的输出路径必须做规范化校验（仅允许写入工作区或明确允许的输出目录，防止路径穿越覆盖敏感文件）。
3. **跨平台与 MSRV 边界**：
   `trel-render-wgpu` 独立要求 Rust `1.89+` 且不参与 workspace `1.85` MSRV 检查；新增协议类型（若放在 `trel-proto`）需保证在无 `wgpu` 的纯无头环境及 Rust `1.85` 下依然可编译、可通过 `sh scripts/check.sh`。
