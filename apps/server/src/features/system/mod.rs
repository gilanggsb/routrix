//! Server-level actions from the dashboard: restart the process in place and
//! report which build is running and whether a newer release exists.

mod handlers;
pub mod restart;
mod update_check;
mod version;

pub(crate) use handlers::{system_restart_route, system_update_check_route, system_version_route};
pub use restart::{ExecFn, RESTART_DRAIN, RestartController, StopReason, exec_self, wait_for_stop};
pub(crate) use update_check::UpdateChecker;
