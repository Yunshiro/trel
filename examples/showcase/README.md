# Trel shadcn/ui Showcase Examples

Four complete example screens built from Trel semantic trees and rendered through the HTML preview pipeline with the default shadcn/ui New York + Zinc theme.

Open `index.html` in a browser to browse them:

- `dashboard.html` — analytics dashboard with statistics, charts, heatmap, timeline and open tasks.
- `settings.html` — profile form, preferences, notification channels and danger zone.
- `tasks.html` — task table with toolbar, filters, sortable headers, checkboxes, badges and row actions.
- `assistant.html` — AI assistant workspace with conversations, rich messages, code diff, uploads and composer.

Regenerate all pages from source:

```sh
cargo run -p trel-render-html --example showcase --locked
```

The source semantic trees live in `crates/trel-render-html/src/showcase.rs`; the generator entrypoint is `crates/trel-render-html/examples/showcase.rs`.
