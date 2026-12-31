# 性能基准（trel-bench）

`crates/trel-bench` 是 Trel 的可运行基准套件，仅使用 `std::time::Instant`（无 criterion 等
新增基准框架依赖），覆盖运行时启动、GPUI 上下文创建、运行时转移与流式批次吞吐、大列表
diff/observe、HTML 渲染吞吐，以及 GPUI mock-platform 帧绘制。完整运行说明与基线结果见
本文档；测试分层位置见 `TESTING.md`。

## 用法

```sh
# 默认配置（适合开发机快速观察，约数秒到十几秒）
cargo run -p trel-bench --release --

# CI / 冒烟：小规模
cargo run -p trel-bench --release -- --quick

# 较大规模，用于版本间对比
cargo run -p trel-bench --release -- --large

# 只跑某个场景（按名称子串过滤，可多次重复运行）
cargo run -p trel-bench --release -- --only runtime
cargo run -p trel-bench --release -- --only html
cargo run -p trel-bench --release -- --only native

# 自定义规模
cargo run -p trel-bench --release -- --rows 2000 --iterations 300 \
  --large-rows 5000 --html-rows 1500 --native-items 800 --native-frames 30 \
  --chat-messages 1000 --chat-updates 50
```

`--only` 匹配的场景名：

- `startup.session_launch`：`Session::launch_as` 启动（含首次 `view()` 构建语义树）
- `startup.gpui_context`：`TestAppContext::single()` + 打开真实 `TrelView` 窗口 +
  首次 mock 绘制
- `runtime.transition`：对 N 行会话执行 update 转移的吞吐（transitions/sec）
- `runtime.streaming_batch`：以 batch 为单位连续发送 token 追加转移（tokens/sec）
- `large_list.diff_observe`：大列表单次更新、`tree_diff`、`observe(Some(0))`
- `html.render` / `html.render.dark`：语义树 → 完整 HTML 文档（默认/暗色主题）吞吐
- `html.render.gallery`：全角色画廊树的 HTML 渲染
- `native.mock_frame`：GPUI mock-platform 上大列表树的布局+绘制帧时间
- `native.chat_stream`：1000 条虚拟化聊天消息（每项含 `RichText` 聊天 Markdown 块）持续追加 token 流的帧时间、增量解析统计（`full_parses`/`incremental_feeds`/`appended_bytes`）与虚拟化渲染项数/粘底偏移；并附加进程常驻内存字段 `rss_before_kb`/`rss_after_kb`/`rss_delta_kb`（单位 KiB，见下文内存口径）；`--only chat` 只跑该场景，`--chat-messages`/`--chat-updates` 控制规模

`cargo run -p trel-bench -- --help` 打印完整参数说明。`--quick` / `--large` 与显式参数可
组合（后面的显式参数覆盖 profile）；默认配置为：`rows=1200`、`runtime_iterations=200`、
`streaming_batches=10`、`batch_tokens=32`、`large_rows=3000`、`html_rows=800`、
`html_iterations=8`、`native_items=400`、`native_frames=15`、`chat_messages=1000`、
`chat_updates=50`。

## 测量口径与注意

- 所有计时都是进程内墙钟时间（`Instant::now`），在 release 模式运行；包含分配、序列化
  （运行时场景）与字符串构建成本。不要把它当作微基准 p99 或跨机器绝对性能承诺。
- `runtime.transition` 与 `runtime.streaming_batch` 使用内置 `ScaleApp`（表格行列表），
  每次 `Session::invoke` 都走完整的确定性运行时路径（视图构建、快照、diff、日志、undo 栈），
  因此能反映流式场景下的热路径成本；`trel-runtime/tests/runtime_perf.rs` 保留原有 ignore 规模
  测试作为正确性/规模补充。
- `large_list.diff_observe` 的 `tree_diff` 重复 5 次取均值/最小/最大；`observe` 对同一会话
  只读重复观测。
- `native.chat_stream` 同样使用 mock 平台（不测 GPU 帧时间/真实像素），但驱动真实 `TrelView` 虚拟列表 + `RichText` 增量解析缓存；`mock_fps` 是 update 循环吞吐倒数。
- `native.chat_stream` 的进程内存字段单位为 KiB（1024 字节），仅使用标准库与平台 API/系统调用，不引入新依赖：Linux 读取 `/proc/self/status` 的 `VmRSS:`（kB），macOS 调用 `task_info(MACH_TASK_BASIC_INFO)` 取 `resident_size`（失败时回退到单次 `ps -o rss= -p <pid>`），Windows 调用 `GetProcessMemoryInfo` 取工作集大小（`WorkingSetSize / 1024`）。`rss_before_kb` 在构建聊天消息列表之前采样，`rss_after_kb` 在全部流式更新、最终绘制与统计读取之后采样，`rss_delta_kb = rss_after_kb - rss_before_kb`（有符号整数，内存回落时可为负）。它反映整个进程 RSS（含 GPUI mock 上下文、解析缓存与分配器保留的空闲页），不是精确堆分配量或泄漏判定；`rss_delta_kb` 受首次初始化/分配器行为影响，跨机器仅作量级参考。某个平台无法取得 RSS 时相应字段打印 `-`（`rss_delta_kb` 也打印 `-`）。
- `native.mock_frame` 使用 `gpui::TestAppContext` 的 mock 平台执行真实元素树布局与绘制记录，
  **不创建 GPU 设备/窗口、不测量真实 GPU 帧时间，也不产生 PNG 像素**（GPUI 0.3.0 在 Windows
  不提供 `PlatformHeadlessRenderer`）。`mock_fps` 只是 mock 平台布局+绘制吞吐的倒数，不能
  当作真实显卡帧率。
- 基准不在默认 `cargo test` 中运行；Windows CI 的 `native-render-windows` 作业只运行
  `cargo run -p trel-bench --locked -- --quick --only native` 作为 headless 冒烟。
- 每次运行会打印 `trel-bench config: ...` 与一行一个场景的 `key=value` 结果，便于粘贴对比。

## 基线结果

> 以下为 2026-12-29 在 Windows 开发机（工作区 `tooling/native-consistency-bench-ci-docs` 分支）
> 的一次运行记录，仅代表该机器/工具链下的参考量级；在不同机器、Rust/GPUI 版本或调试/发布
> 配置下会有明显差异。重新运行后请按实机结果更新本节。

- 机器/工具链：Windows（PowerShell，Rust 1.100.1，`cargo 1.100.1`，release profile）
- 命令：`cargo run -p trel-bench --release --locked --`

```text
trel-bench config: rows=1200 runtime_iterations=200 streaming_batches=10 batch_tokens=32 large_rows=3000 html_rows=800 html_iterations=8 native_items=400 native_frames=15
startup.session_launch rows=1200 nodes=3603 runs=20 avg_ms=16.485 min_ms=9.401 max_ms=37.033
runtime.transition rows=1200 iterations=200 total_ms=6962.84 avg_ms=34.813 min_ms=17.187 max_ms=133.171 transitions_per_sec=28.7
runtime.streaming_batch rows=1200 batches=10 tokens_per_batch=32 tokens=320 total_ms=11271.20 batch_avg_ms=1127.119 batch_min_ms=857.746 batch_max_ms=1680.398 tokens_per_sec=28.4
large_list.diff_observe rows=3000 nodes=9003 launch_ms=46.52 update_ms=117.868 tree_diff_avg_ms=31.994 tree_diff_min_ms=23.377 tree_diff_max_ms=47.361 observe_since_zero_avg_ms=43.514 observe_since_zero_min_ms=34.491 observe_since_zero_max_ms=49.875 observe_since_zero_first_ms=22.813 changed_nodes=3
html.render rows=800 iterations=8 bytes=209526 total_ms=123.18 avg_ms=15.346 min_ms=6.701 max_ms=34.517 mb_per_sec=13.65
html.render.dark rows=800 iterations=8 bytes=209512 avg_ms=12.770 min_ms=5.324 max_ms=34.675 mb_per_sec=16.41
html.render.gallery iterations=8 bytes=156208 avg_ms=3.330 min_ms=3.057 max_ms=4.329 mb_per_sec=46.91
startup.gpui_context items=400 setup_and_first_draw_ms=85.816
native.mock_frame items=400 frames=15 setup_first_draw_ms=85.816 frame_avg_ms=19.029 frame_min_ms=11.401 frame_max_ms=44.101 mock_fps=52.6
```


补充基线（2026-12-29，macOS 开发机，Rust 1.101，release，quick）：
`cargo run -p trel-bench --release --locked -- --quick --only chat`

```text
native.chat_stream messages=1000 updates=15 setup_first_draw_ms=28.766 total_ms=86.59 frame_avg_ms=5.773 frame_min_ms=4.422 frame_max_ms=10.703 mock_fps=173.2 full_parses=1 incremental_feeds=15 appended_bytes=110 total_items=1000 rendered_items=9 scroll_offset=71841.0 max_offset=71841.0 rss_before_kb=9872 rss_after_kb=27968 rss_delta_kb=18096
```

（`full_parses=1` 表示 1000 条消息首次解析后 15 次追加只做增量尾部解析；`rendered_items=9` 说明虚拟列表只渲染可见项；`rss_*` 为本次运行的进程 RSS 采样，单位 KiB。）

`trel-bench` 的 RSS 辅助带有小型单元测试（`cargo test -p trel-bench --locked`），在支持的平台上断言返回正值并校验缺失值的 `-` 格式化。

- 解读：`runtime.transition` / `runtime.streaming_batch` 每次 `Session::invoke` 都重建 1200 行
  `ScaleApp` 的完整语义树并走快照/diff/日志/undo 路径，因此单次耗时约数十毫秒，反映当前运行时
  热路径成本而非纯序列化延迟；`native.mock_frame` 的 `mock_fps≈52.6` 仅表示 mock 平台布局+绘制
  记录的倒数，不代表真实 GPU 渲染帧率。
