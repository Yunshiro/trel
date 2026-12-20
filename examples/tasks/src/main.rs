//! Headless session host for the Tasks example. Spawned by `trel run --headless --detach`.

fn main() {
    let args = trel::proto::SessionArgs::parse_or_exit();
    trel::proto::serve_session::<tasks_app::generated::app::TasksApp>(args);
}
