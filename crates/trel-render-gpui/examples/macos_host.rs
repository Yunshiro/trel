//! macOS host wiring example for `trel-render-gpui` + `trel-platform-macos`.
//!
//! Run with:
//! `cargo run -p trel-render-gpui --example macos_host`
//!
//! On macOS this wires a GPUI window/TrelView host to the platform crate:
//!
//! - single-instance primary lock and second-launch activation forwarding
//! - Dock reopen observation (`install_reopen_observer`) while preserving
//!   GPUI's own `Application::on_reopen` delegate callback
//! - menu bar tray creation and menu event polling
//! - Carbon global hotkey registration and polling
//! - Dock badge / user-attention helpers
//! - notification posting, opt-in notification delegate install and click
//!   polling
//! - best-effort Keychain store/load/delete demo
//! - bundled `Contents/Resources/Fonts` font directory passed to the renderer
//!
//! The example is safe to run from a terminal (unbundled): notification and
//! Keychain calls report structured errors and are logged without crashing.
//! On non-macOS targets it compiles to a no-op stub.

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("macos_host is a macOS-only example; no-op on this target");
}

#[cfg(target_os = "macos")]
fn main() {
    macos::run();
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    use trel_core::{Node, Role, SemanticTree};
    use trel_platform_macos::{
        bundle_fonts_dir, cancel_user_attention, drain_notification_activations,
        drain_reopen_events, install_notification_delegate, install_reopen_observer,
        keychain_delete, keychain_load, keychain_store, request_user_attention, set_dock_badge,
        show_notification, try_recv_notification_activation, ErrorKind, HotkeyManager,
        SingleInstance, Tray, TrayConfig, TrayMenuEntry, WindowHandle,
    };
    use trel_render_gpui::{open_window, RenderOptions};

    const INSTANCE_NAME: &str = "trel-macos-host-example";
    const KEYCHAIN_SERVICE: &str = "dev.trel.macos-host-example";
    const KEYCHAIN_ACCOUNT: &str = "demo-token";
    const NOTIFICATION_ID: &str = "trel-macos-host-started";
    const HOTKEY_SHOW: &str = "Cmd+Shift+T";
    const HOTKEY_QUIT: &str = "Cmd+Shift+Q";

    fn host_tree(status: &str) -> SemanticTree {
        SemanticTree::new(
            Node::new("app", Role::Window, "Trel macOS Host").child(
                Node::new("host", Role::Screen, "Trel macOS Host")
                    .child(Node::new("host/title", Role::Heading, "Trel macOS Host"))
                    .child(
                        Node::new("host/status", Role::Text, format!("Status: {status}"))
                            .value(status.to_string()),
                    )
                    .child(Node::new(
                        "host/hint",
                        Role::Text,
                        "Try the tray menu, Cmd+Shift+T, or clicking the Dock icon.",
                    )),
            ),
        )
    }

    pub(super) fn run() {
        // Single instance: become the primary or forward activation and exit.
        let instance = match SingleInstance::acquire(INSTANCE_NAME) {
            Ok(instance) => instance,
            Err(error) if matches!(error.kind(), ErrorKind::AlreadyRunning) => {
                match SingleInstance::forward_activation(INSTANCE_NAME, b"activate") {
                    Ok(()) => println!("forwarded activation to the running instance"),
                    Err(error) => eprintln!("failed to forward activation: {error}"),
                }
                return;
            }
            Err(error) => {
                eprintln!("single-instance guard unavailable: {error}");
                return;
            }
        };

        // Best-effort Keychain demo: never fails the host when locked/missing.
        match keychain_store(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT, b"demo-secret") {
            Ok(()) => match keychain_load(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT) {
                Ok(secret) => println!("keychain demo stored/loaded {} bytes", secret.len()),
                Err(error) => println!("keychain demo load skipped: {error}"),
            },
            Err(error) => println!("keychain demo store skipped: {error}"),
        }
        let _ = keychain_delete(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT);

        // GPUI's own reopen callback should keep working alongside our observer.
        let gpui_reopen_flag = Rc::new(RefCell::new(false));
        let gpui_reopen_callback = Rc::clone(&gpui_reopen_flag);

        let mut options = RenderOptions::default()
            .title("Trel macOS Host")
            .size(720.0, 480.0);
        if let Some(fonts) = bundle_fonts_dir() {
            println!("registering bundled fonts from {}", fonts.display());
            options = options.font_dir(fonts);
        } else {
            println!("no bundled Contents/Resources/Fonts directory (running unbundled?)");
        }

        let application = gpui_platform::application();
        application.on_reopen(move |cx| {
            *gpui_reopen_callback.borrow_mut() = true;
            cx.activate(true);
        });
        application.run(move |cx| {
            let _instance = instance;

            // Dock reopen observation: dynamically subclasses GPUI's delegate
            // and forwards to it, so `on_reopen` above still fires.
            if let Err(error) = install_reopen_observer() {
                eprintln!("reopen observer not installed: {error}");
            }

            // Opt-in notification click activation. Unbundled runs get a
            // structured Unavailable and never touch UserNotifications.
            match install_notification_delegate() {
                Ok(()) => println!("notification click delegate installed"),
                Err(error) => println!("notification click delegate skipped: {error}"),
            }
            match show_notification(
                "Trel macOS Host",
                "Host started. Click this notification to test activation.",
                Some(NOTIFICATION_ID),
            ) {
                Ok(()) => println!("notification submitted"),
                Err(error) => println!("notification skipped: {error}"),
            }

            // Menu bar tray with action items, a separator and a checked item.
            let tray_config = TrayConfig::new("Trel")
                .tooltip("Trel macOS host example")
                .icon(trel_platform_macos::TrayIcon::SystemSymbol(
                    "sparkles".to_string(),
                ))
                .menu(vec![
                    TrayMenuEntry::Item(
                        trel_platform_macos::TrayMenuItem::new("show", "Show Window").checked(true),
                    ),
                    TrayMenuEntry::item("notify", "Send Notification"),
                    TrayMenuEntry::separator(),
                    TrayMenuEntry::item("quit", "Quit"),
                ]);
            let tray = Rc::new(RefCell::new(match Tray::create(tray_config) {
                Ok(tray) => Some(tray),
                Err(error) => {
                    eprintln!("tray unavailable: {error}");
                    None
                }
            }));

            // Carbon global hotkeys (must register on the main thread).
            let hotkeys = Rc::new(RefCell::new(
                match HotkeyManager::new(WindowHandle::from_raw(1)) {
                    Ok(mut manager) => {
                        if let Err(error) = manager.register(HOTKEY_SHOW) {
                            eprintln!("failed to register {HOTKEY_SHOW}: {error}");
                        }
                        if let Err(error) = manager.register(HOTKEY_QUIT) {
                            eprintln!("failed to register {HOTKEY_QUIT}: {error}");
                        }
                        Some(manager)
                    }
                    Err(error) => {
                        eprintln!("hotkey manager unavailable: {error}");
                        None
                    }
                },
            ));

            // Demonstrate Dock badge and attention helpers.
            let _ = set_dock_badge(Some("1"));

            let tree = host_tree("running");
            let task = open_window(cx, tree, options);
            cx.spawn(async move |cx| {
                let handle = match task.await {
                    Ok(handle) => handle,
                    Err(error) => {
                        eprintln!("failed to open window: {error}");
                        return;
                    }
                };
                let _ = handle.update(cx, |_view, window, cx| {
                    cx.spawn_in(window, async move |this, cx| {
                        let mut status = "running".to_string();
                        let mut notification_clicks = 0usize;
                        let mut attention_request: Option<usize> = None;
                        let mut running = true;
                        while running {
                            cx.background_executor()
                                .timer(Duration::from_millis(150))
                                .await;

                            let mut activate = false;

                            // Second-launch activation transport.
                            while _instance.try_recv_activation().is_some() {
                                status = "second-launch activation".to_string();
                                activate = true;
                            }

                            // Dock reopen queue from our observer.
                            for event in drain_reopen_events() {
                                status = if event.should_reopen_window() {
                                    "dock reopen (no visible windows)".to_string()
                                } else {
                                    "dock reopen (visible windows)".to_string()
                                };
                                activate = true;
                            }
                            if *gpui_reopen_flag.borrow() {
                                *gpui_reopen_flag.borrow_mut() = false;
                                status = "GPUI on_reopen callback".to_string();
                                activate = true;
                            }

                            // Tray menu clicks.
                            let tray_events = tray
                                .borrow()
                                .as_ref()
                                .map(|tray| tray.drain_events())
                                .unwrap_or_default();
                            for event in tray_events {
                                match event.id() {
                                    "show" => {
                                        status = "tray: show".to_string();
                                        activate = true;
                                    }
                                    "notify" => {
                                        status = "tray: notify".to_string();
                                        let _ = show_notification(
                                            "Trel macOS Host",
                                            "Tray menu requested a notification",
                                            None,
                                        );
                                    }
                                    "quit" => {
                                        running = false;
                                    }
                                    other => {
                                        status = format!("tray: {other}");
                                    }
                                }
                            }

                            // Carbon hotkey presses.
                            let mut hotkey_events = Vec::new();
                            if let Some(manager) = hotkeys.borrow_mut().as_mut() {
                                while let Some(event) = manager.poll_event() {
                                    hotkey_events.push(event);
                                }
                            }
                            for event in hotkey_events {
                                match event.hotkey.to_spec().as_str() {
                                    HOTKEY_QUIT => {
                                        status = "hotkey: quit".to_string();
                                        running = false;
                                    }
                                    HOTKEY_SHOW => {
                                        status = "hotkey: show".to_string();
                                        activate = true;
                                    }
                                    spec => {
                                        status = format!("hotkey: {spec}");
                                    }
                                }
                            }

                            // Notification click activations.
                            while let Some(event) = try_recv_notification_activation() {
                                notification_clicks += 1;
                                status = format!(
                                    "notification click: {} ({})",
                                    event.identifier,
                                    event.title.as_deref().unwrap_or("-")
                                );
                                activate = true;
                            }
                            // (drain in case a host installed its own callback)
                            for event in drain_notification_activations() {
                                notification_clicks += 1;
                                status = format!("notification activation: {}", event.identifier);
                                activate = true;
                            }

                            if notification_clicks > 0 || activate {
                                let _ =
                                    set_dock_badge(Some(&notification_clicks.max(1).to_string()));
                            } else {
                                let _ = set_dock_badge(None);
                            }
                            if activate {
                                if let Some(request) = attention_request.take() {
                                    let _ = cancel_user_attention(request);
                                }
                                if let Ok(request) = request_user_attention(false) {
                                    if request != 0 {
                                        attention_request = Some(request);
                                    }
                                }
                                this.update(cx, |_view, cx| cx.activate(true)).ok();
                            }

                            let tree = host_tree(&status);
                            if this.update(cx, |view, cx| view.set_tree(tree, cx)).is_err() {
                                break;
                            }
                            if !running {
                                // Remove the status item before quitting.
                                let _ = tray.borrow_mut().take();
                                let _ = hotkeys.borrow_mut().take();
                                let _ = set_dock_badge(None);
                                this.update(cx, |_view, cx| cx.quit()).ok();
                                break;
                            }
                        }
                    })
                    .detach();
                });
            })
            .detach();
            cx.activate(true);
        });
    }
}
