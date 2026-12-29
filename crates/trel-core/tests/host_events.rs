use serde_json::json;
use trel_core::props::schema;
use trel_core::{
    Action, CompositionPhase, DragPayload, DragPhase, HostEvent, Role, TextCompositionEvent,
    WindowEvent,
};

#[test]
fn legacy_host_event_json_shapes_stay_unchanged() {
    let timer = HostEvent::TimerFired {
        name: "toast:1".into(),
    };
    assert_eq!(
        serde_json::to_value(&timer).unwrap(),
        json!({ "event": "timer_fired", "name": "toast:1" })
    );
    let signal = HostEvent::Signal {
        name: "token".into(),
        payload: json!({ "text": "x" }),
    };
    assert_eq!(
        serde_json::to_value(&signal).unwrap(),
        json!({ "event": "signal", "name": "token", "payload": { "text": "x" } })
    );
    for event in [timer, signal] {
        let back: HostEvent =
            serde_json::from_value(serde_json::to_value(&event).unwrap()).unwrap();
        assert_eq!(back, event);
        assert!(!event.kind().is_empty());
    }
}

#[test]
fn structured_host_events_round_trip_and_keep_action_copy() {
    fn assert_copy<T: Copy>() {}
    assert_copy::<Action>();
    assert_eq!(Action::ALL.len(), 15);
    assert!(Action::Drag.needs_arg());

    let drag = HostEvent::Drag {
        phase: DragPhase::Drop,
        payload: DragPayload::new("card-a", "Task A")
            .with_source_parent("todo")
            .with_source_index(1)
            .with_source_column("todo")
            .with_target("card-b")
            .with_target_parent("done")
            .with_target_index(0)
            .with_target_column("done")
            .with_coordinates(100.0, 240.5),
    };
    let value = serde_json::to_value(&drag).unwrap();
    assert_eq!(value["event"], "drag");
    assert_eq!(value["phase"], "drop");
    assert_eq!(value["payload"]["source_id"], "card-a");
    assert_eq!(value["payload"]["target_column"], "done");
    let back: HostEvent = serde_json::from_value(value).unwrap();
    assert_eq!(back, drag);

    let window = HostEvent::Window {
        window: WindowEvent::resize(1280.0, 720.0)
            .with_window_id("main")
            .with_payload(json!({ "maximized": false })),
    };
    let value = serde_json::to_value(&window).unwrap();
    assert_eq!(value["event"], "window");
    assert_eq!(value["window"]["kind"], "resize");
    assert_eq!(value["window"]["width"], 1280.0);
    assert_eq!(value["window"]["payload"]["maximized"], false);
    assert_eq!(serde_json::from_value::<HostEvent>(value).unwrap(), window);

    let composition = HostEvent::TextComposition {
        composition: TextCompositionEvent::update("dialog.title", "ni").with_cursor(2),
    };
    let value = serde_json::to_value(&composition).unwrap();
    assert_eq!(value["event"], "text_composition");
    assert_eq!(value["composition"]["phase"], "update");
    assert_eq!(value["composition"]["text"], "ni");
    assert_eq!(value["composition"]["cursor"], 2);
    assert_eq!(
        serde_json::from_value::<HostEvent>(value).unwrap(),
        composition
    );

    assert_eq!(DragPhase::parse("start"), Some(DragPhase::Start));
    assert_eq!(DragPhase::Drop.to_string(), "drop");
    assert_eq!(
        CompositionPhase::parse("cancel"),
        Some(CompositionPhase::Cancel)
    );
}

#[test]
fn component_schema_exposes_structured_drag_capability() {
    for role in [
        Role::Row,
        Role::Card,
        Role::ListItem,
        Role::Upload,
        Role::ColumnHeader,
        Role::Scrollbar,
    ] {
        assert!(
            schema(role).supports_structured_drag(),
            "{role:?} should accept structured drag payloads"
        );
        assert!(schema(role).supports_action(Action::Drag));
    }
    for role in Role::ALL {
        assert_eq!(
            schema(role).supports_structured_drag(),
            schema(role).supports_action(Action::Drag),
            "{role:?}"
        );
    }
    assert!(!schema(Role::Button).supports_structured_drag());
    assert!(!schema(Role::TextInput).supports_structured_drag());
}
