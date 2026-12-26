//! Hands freed heap memory back to the operating system after a one-off burst
//! of large allocations, such as parsing the pricing catalog or hashing a
//! password with Argon2id (about 19 MiB per hash).
//!
//! glibc keeps freed memory in its arenas, so a short peak stays in RSS for the
//! life of the process. `malloc_trim(0)` returns the free pages. Other
//! platforms and allocators have no such call; there this is a no-op.

/// Asks the allocator to release free heap pages. Runs on the blocking pool
/// because a trim walks every arena and can take a few milliseconds.
pub async fn release_free_memory() {
    let _ = tokio::task::spawn_blocking(release_free_memory_blocking).await;
}

/// Trims on the blocking pool without waiting, for sync code that may run on an async worker
/// (for example the NER Remove button). Without a Tokio runtime it trims on this thread.
pub fn release_free_memory_soon() {
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => drop(handle.spawn_blocking(release_free_memory_blocking)),
        Err(_) => release_free_memory_blocking(),
    }
}

/// Same as [`release_free_memory`], for code that already runs on a blocking
/// thread (for example inside `spawn_blocking` right after a password hash).
pub fn release_free_memory_blocking() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // SAFETY: `malloc_trim` takes no pointers, only walks glibc's own
        // arenas under their locks, and is safe to call from any thread.
        unsafe {
            libc::malloc_trim(0);
        }
    }
}
