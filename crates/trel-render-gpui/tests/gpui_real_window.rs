//! Manual real-window integration test for the Windows GPUI renderer path.
//!
//! This test opens a real GPUI window on the host desktop (a desktop session,
//! real HWND creation and a message loop are required). It is ignored by
//! default because headless CI/service sessions cannot reliably create and
//! pump a real window. Run manually on Windows with:
//!
//! ```sh
//! cargo test -p trel-render-gpui --locked --test gpui_real_window -- --ignored --nocapture
//! ```
//!
//! Deterministic/headless coverage of the same plumbing lives in
//! `tests/windows_native.rs` (real hidden Win32 window) and the mock-platform
//! tests.

#![cfg(windows)]

use std::sync::{Arc, Mutex};

use trel_core::{Node, Role, SemanticTree};
use trel_render_gpui::{open_window_with_config, RenderOptions, WindowConfig};

#[test]
#[ignore = "manual desktop test: opens a real GPUI window and requires an interactive Windows desktop/message loop"]
fn real_gpui_window_exposes_hwnd_and_applies_configured_flags() {
    let report: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let report_for_app = Arc::clone(&report);
    let application = gpui_platform::application();
    application.run(move |cx| {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Trel Real Window Test").child(Node::new(
                "body",
                Role::Text,
                "Real GPUI window integration",
            )),
        );
        let config = WindowConfig::default()
            .title("Trel Real Window Test")
            .size(360.0, 240.0)
            .always_on_top(true)
            .skip_taskbar(true);
        let task =
            open_window_with_config(cx, tree, RenderOptions::default().ole_drop(true), &config);
        let report = Arc::clone(&report_for_app);
        cx.spawn(async move |cx| {
            let summary = match task.await {
                Ok(handle) => match handle.update(cx, |view, window, _cx| {
                    let hwnd = trel_render_gpui::native::window_hwnd(window);
                    let flags = view.window_flags();
                    let style = view.window_style(window);
                    let ole = view.ole_drop_status();
                    format!("hwnd={hwnd:?} flags={flags:?} style={style:?} ole={ole:?}")
                }) {
                    Ok(summary) => summary,
                    Err(error) => format!("window update failed: {error}"),
                },
                Err(error) => format!("open_window_with_config failed: {error}"),
            };
            *report.lock().expect("report lock") = Some(summary);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    let summary = report
        .lock()
        .expect("report lock")
        .clone()
        .expect("real GPUI window should report a summary before quitting");
    assert!(
        summary.contains("hwnd=Some("),
        "expected a real Win32 HWND, got: {summary}"
    );
    assert!(
        summary.contains("always_on_top: true"),
        "expected configured window flags, got: {summary}"
    );
    assert!(
        summary.contains("skip_taskbar: true"),
        "expected configured skip-taskbar flag, got: {summary}"
    );
    assert!(
        summary.contains("style=Ok(") && summary.matches("always_on_top: true").count() >= 2,
        "expected query_window_style to report the applied topmost flag, got: {summary}"
    );
}
