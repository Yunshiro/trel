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

## Agent control and demo recording

```sh
# Live control server with token auth (.trel/session.json)
cargo run -p dashboard-app --locked -- --control
cargo run -p trel-cli --locked -- locate dashboard/nav/analytics
cargo run -p trel-cli --locked -- act dashboard/nav/analytics click

# Deterministic product tour recording (1920x1080 @ 60fps)
cargo run -p trel-cli --locked -- demo play examples/dashboard/scripts/product-tour.json
```

The tour script switches periods, visits Analytics and Projects, types a project
search query with the virtual cursor, and toggles to the dark theme. Use
`--png-frames` to force PNG sequence output when `ffmpeg` is unavailable.
