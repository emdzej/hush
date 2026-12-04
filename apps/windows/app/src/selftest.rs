//! End-to-end self-test (filled in below).

use crate::app::Shared;
use crate::input::InputThread;
use hush_client::Client;
use std::sync::Arc;

pub fn run(_shared: Arc<Shared>, _client: Client, _input: Arc<InputThread>, _out: std::path::PathBuf) -> i32 {
    0
}
