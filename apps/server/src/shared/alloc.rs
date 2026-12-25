//! Hands freed heap memory back to the operating system after a one-off burst
//! of large allocations, such as parsing the pricing catalog.
//!
//! glibc keeps freed memory in its arenas, so a short peak stays in RSS for the
//! life of the process. `malloc_trim(0)` returns the free pages. Other
//! platforms and allocators have no such call; there this is a no-op.

/// Asks the allocator to release free heap pages. Runs on the blocking pool
/// because a trim walks every arena and can take a few milliseconds.
pub async fn release_free_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        let _ = tokio::task::spawn_blocking(|| {
            // SAFETY: `malloc_trim` takes no pointers, only walks glibc's own
            // arenas under their locks, and is safe to call from any thread.
            unsafe { libc::malloc_trim(0) }
        })
        .await;
    }
}
