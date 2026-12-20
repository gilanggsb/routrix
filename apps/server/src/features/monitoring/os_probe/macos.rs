use super::OsHealthProbe;

pub(super) struct MacOsProbe;

impl MacOsProbe {
    fn rusage_v0() -> Option<libc::rusage_info_v0> {
        let mut info = std::mem::MaybeUninit::<libc::rusage_info_v0>::uninit();
        // SAFETY: the output buffer has the layout and size required for V0.
        // Only read the initialized fields after a successful call.
        let result = unsafe {
            libc::proc_pid_rusage(
                libc::getpid(),
                libc::RUSAGE_INFO_V0,
                info.as_mut_ptr().cast(),
            )
        };
        (result == 0).then(|| unsafe { info.assume_init() })
    }

    fn timeval_to_ns(tv: libc::timeval) -> Option<u64> {
        let secs = u64::try_from(tv.tv_sec).ok()?;
        let usecs = u64::try_from(tv.tv_usec).ok()?;
        secs.checked_mul(1_000_000_000)
            .and_then(|ns| ns.checked_add(usecs.checked_mul(1_000)?))
    }
}

impl OsHealthProbe for MacOsProbe {
    fn sample_rss_bytes(&self) -> Option<u64> {
        Self::rusage_v0().map(|info| info.ri_resident_size)
    }

    fn sample_cpu_time_ns(&self) -> Option<u64> {
        let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
        // SAFETY: writes to a valid stack-allocated libc::rusage for the calling process.
        let result = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) };
        if result != 0 {
            return None;
        }
        let usage = unsafe { usage.assume_init() };
        let user_ns = Self::timeval_to_ns(usage.ru_utime)?;
        let sys_ns = Self::timeval_to_ns(usage.ru_stime)?;
        user_ns.checked_add(sys_ns)
    }

    fn sample_network_bytes(&self) -> Option<(u64, u64)> {
        let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
        // SAFETY: getifaddrs allocates a linked list freed by freeifaddrs before return.
        if unsafe { libc::getifaddrs(&mut head) } != 0 || head.is_null() {
            return None;
        }
        let mut rx_total = 0u64;
        let mut tx_total = 0u64;
        let mut found = false;
        let mut cur = head;
        while !cur.is_null() {
            // SAFETY: cur points to a valid node in the list returned by getifaddrs.
            unsafe {
                let flags = (*cur).ifa_flags as libc::c_int;
                let addr = (*cur).ifa_addr;
                let data = (*cur).ifa_data;
                if (flags & libc::IFF_LOOPBACK) == 0
                    && !addr.is_null()
                    && (*addr).sa_family as libc::c_int == libc::AF_LINK
                    && !data.is_null()
                {
                    let stats = data as *const libc::if_data;
                    rx_total = rx_total.saturating_add(u64::from((*stats).ifi_ibytes));
                    tx_total = tx_total.saturating_add(u64::from((*stats).ifi_obytes));
                    found = true;
                }
                cur = (*cur).ifa_next;
            }
        }
        // SAFETY: frees the list allocated by getifaddrs exactly once.
        unsafe { libc::freeifaddrs(head) };
        found.then_some((rx_total, tx_total))
    }
}
