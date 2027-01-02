# Native ERP Lite example

An interactive native ERP demo built on the Trel deterministic runtime and
`trel-render-wgpu` (no generated app, no HTML/JS).

## Run

```sh
cargo run -p erp-app --locked
cargo run -p erp-app --locked -- --section inventory
TREL_COLOR_SCHEME=dark cargo run -p erp-app --locked
cargo run -p erp-app --locked -- --snapshot target/erp.png
cargo run -p erp-app --locked -- --section purchasing --dialog --snapshot target/erp-dialog.png
```

Options:

- `--section overview|purchasing|inventory|invoices|suppliers|activity|settings`
- `--dialog` — open the New purchase order dialog
- `--snapshot FILE` — render the initial screen to PNG instead of opening a window
- `--scale N` — snapshot scale factor
- `--dark` / `--light` — select the Trel Zinc color scheme
- `--control` — expose the live native window over the local Trel control protocol
- `--descriptor FILE` — control descriptor path (default `.trel/session.json`)
- `--demo-play FILE` — play a demo script offscreen and record frames
- `--out FILE` — recording output (`.mp4` via ffmpeg, or PNG frame directory)
- `--width N` / `--height N` / `--fps N` / `--png-frames` — recording overrides
- `--help`

## Agent control and demo recording

```sh
# Terminal 1: launch with the local token-authenticated control server
cargo run -p erp-app --locked -- --control
# Terminal 2 (from the workspace root)
cargo run -p trel-cli --locked -- tree --role button
cargo run -p trel-cli --locked -- locate erp/nav/purchasing
cargo run -p trel-cli --locked -- act erp/nav/purchasing click
cargo run -p trel-cli --locked -- stop

# Deterministic offscreen purchasing demo (1920x1080 @ 60fps)
cargo run -p trel-cli --locked -- demo play examples/erp/scripts/purchasing-demo.json
# Force a PNG frame sequence instead of MP4
cargo run -p erp-app --locked -- --demo-play examples/erp/scripts/purchasing-demo.json --out target/erp-demo --png-frames
```

## Modules

- **Overview** — inventory value, low-stock count, open orders, receivables,
  inventory-by-warehouse bar chart, purchase-spend donut, approval queue and
  low-stock watchlist
- **Purchasing** — searchable/filterable purchase order table, detail panel,
  approve/reject/receive workflow, new-order dialog with supplier/item/quantity
  selection and approval-threshold routing
- **Inventory** — searchable/filterable SKU table, stock detail with reorder
  threshold, -10/+10 adjustments and Restock dialog prefill
- **Invoices** — searchable/filterable customer invoices with overdue filter and
  Mark paid action
- **Suppliers** — supplier cards with status, terms, contacts, on-time delivery
  progress and purchase spend; on-hold suppliers cannot create new orders
- **Activity** — deterministic audit trail for approvals, receipts, stock moves
  and payments
- **Settings** — approval threshold and auto-reorder toggle; orders below the
  threshold are auto-approved when created

## Architecture

`ErpApp` implements `trel::runtime::App` directly:

- plain serializable state with deterministic seeds
- semantic actions and intents mutate state through `Session`
- undo/redo and checkpoints work through the runtime snapshot/restore hooks
- the native window runs a `Session` and feeds the committed tree into
  `run_dynamic`
- `render_snapshot(&app, scheme, scale)` renders the same semantic tree
  offscreen via `NativeRenderer`
