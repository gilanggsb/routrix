//! Server-level actions from the dashboard: restart the process in place and
//! report which build is running.

mod handlers;
pub mod restart;
mod version;

pub(crate) use handlers::{system_restart_route, system_version_route};
pub use restart::{ExecFn, RESTART_DRAIN, RestartController, StopReason, exec_self, wait_for_stop};
