# Native dashboard example

An interactive native analytics dashboard rendered directly with
`trel-render-wgpu`, without HTML/JS or generated app code.

## Run

```sh
cargo run -p dashboard-app --locked
TREL_COLOR_SCHEME=dark cargo run -p dashboard-app --locked
cargo run -p dashboard-app --locked -- --snapshot target/dashboard.png
cargo run -p dashboard-app --locked -- --dark --snapshot target/dashboard-dark.png
```

Use the sidebar to switch pages:

- **Overview** — KPI cards, revenue area chart, traffic donut, active projects and recent activity
- **Analytics** — KPI cards, sessions bar chart, channel progress and weekly heatmap
- **Projects** — project table with live search and status filters
- **Settings** — workspace name, switches, slider and save state

`--section overview|analytics|projects|settings` selects the initial page;
`--scale N` controls offscreen snapshot scale.

The example shows the intended native hosting pattern for Trel: keep view state
in a host struct, rebuild the `SemanticTree` in a `run_dynamic` callback, and
render with the same role/theme APIs used by the wgpu gallery.

`src/lib.rs` also exposes `DashboardState` and `render_snapshot()` so the
dashboard can be rendered offscreen to RGBA/PNG or reused as a starting point.
