//! Headless session host for the persistent Tasks SQLite example. Spawned by
//! `trel run --headless --detach`.

fn main() {
    let args = trel::proto::SessionArgs::parse_or_exit();
    trel::proto::serve_session::<tasks_sqlite_app::generated::app::TasksApp>(args);
}
