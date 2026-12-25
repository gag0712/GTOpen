//! Available system memory, cross-platform. The solver arenas are sized
//! against this so a laptop refuses a workstation-sized spot instead of
//! thrashing into OOM.

/// Currently available RAM in MB (Linux MemAvailable / Windows
/// ullAvailPhys / macOS: see there). None on platforms without a probe.
pub fn avail_mem_mb() -> Option<f64> {
    imp::avail_mem_mb()
}

/// Memory other programs do not need right now, in bytes: what macOS hands out
/// before it squeezes or swaps anything. (A GPU's buffers are held for good, so
/// they do not count on more than that.)
#[cfg(all(feature = "metal", target_os = "macos"))]
pub(crate) fn idle_bytes() -> Option<u64> {
    imp::idle_bytes()
}

#[cfg(target_os = "linux")]
mod imp {
    pub fn avail_mem_mb() -> Option<f64> {
        let s = std::fs::read_to_string("/proc/meminfo").ok()?;
        s.lines()
            .find(|l| l.starts_with("MemAvailable:"))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|kb| kb.parse::<f64>().ok())
            .map(|kb| kb / 1024.0)
    }
}

#[cfg(windows)]
mod imp {
    // GlobalMemoryStatusEx from kernel32 — declared here to avoid pulling in
    // the windows-sys crate for one call.
    #[repr(C)]
    struct MemoryStatusEx {
        length: u32,
        memory_load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page_file: u64,
        avail_page_file: u64,
        total_virtual: u64,
        avail_virtual: u64,
        avail_extended_virtual: u64,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(buf: *mut MemoryStatusEx) -> i32;
    }

    pub fn avail_mem_mb() -> Option<f64> {
        let mut st = MemoryStatusEx {
            length: std::mem::size_of::<MemoryStatusEx>() as u32,
            memory_load: 0,
            total_phys: 0,
            avail_phys: 0,
            total_page_file: 0,
            avail_page_file: 0,
            total_virtual: 0,
            avail_virtual: 0,
            avail_extended_virtual: 0,
        };
        // SAFETY: `st` is a correctly sized, initialised MEMORYSTATUSEX.
        let ok = unsafe { GlobalMemoryStatusEx(&mut st) };
        (ok != 0).then_some(st.avail_phys as f64 / (1024.0 * 1024.0))
    }
}

#[cfg(target_os = "macos")]
mod imp {
    /// The memory of a Mac in pages, by what macOS does with it.
    pub(super) struct Pages {
        /// Free, not looked at for a while, or given up by its program: macOS
        /// hands these out before it squeezes or swaps anything.
        pub idle: f64,
        /// In use by programs a moment ago.
        pub active: f64,
        pub total: f64,
    }

    impl Pages {
        /// What a solve can have. Most of a small Mac is always in use by
        /// something, and macOS squeezes what the other programs hold when
        /// one asks for more: five eighths of the machine can be had, unless
        /// it is held for good (wired, or squeezed already).
        pub fn available(&self) -> f64 {
            let squeezed = (self.idle + self.active).min(self.total * 0.625);
            self.idle.max(squeezed)
        }
    }

    #[allow(deprecated)] // the libc crate points to `mach2` for one call
    fn pages() -> Option<Pages> {
        // SAFETY: plain counters are written into `stats`, `count` words at most.
        unsafe {
            let mut stats: libc::vm_statistics64 = std::mem::zeroed();
            let mut count = libc::HOST_VM_INFO64_COUNT;
            let got = libc::host_statistics64(
                libc::mach_host_self(),
                libc::HOST_VM_INFO64,
                (&raw mut stats).cast(),
                &mut count,
            );
            let total = libc::sysconf(libc::_SC_PHYS_PAGES);
            (got == libc::KERN_SUCCESS && total > 0).then(|| Pages {
                idle: f64::from(stats.free_count)
                    + f64::from(stats.inactive_count)
                    + f64::from(stats.purgeable_count),
                active: f64::from(stats.active_count),
                total: total as f64,
            })
        }
    }

    /// Bytes in a page.
    fn page() -> Option<f64> {
        // SAFETY: asks for a number.
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        (page > 0).then_some(page as f64)
    }

    pub fn avail_mem_mb() -> Option<f64> {
        Some(pages()?.available() * page()? / (1024.0 * 1024.0))
    }

    #[cfg(feature = "metal")]
    pub fn idle_bytes() -> Option<u64> {
        Some((pages()?.idle * page()?) as u64)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod imp {
    pub fn avail_mem_mb() -> Option<f64> {
        None
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos", windows)))]
mod tests {
    /// A number a computer could have.
    #[test]
    fn available_memory_is_read() {
        let mb = super::avail_mem_mb().expect("no available memory read");
        assert!(mb > 50.0 && mb < 64e6, "{mb} MB");
    }

    /// Macs of 8, 16 and 64 GB, in GB for pages.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_small_mac_that_is_in_use_still_solves() {
        let of = |idle, active, total| {
            let pages = super::imp::Pages {
                idle,
                active,
                total,
            };
            pages.available()
        };
        assert_eq!(of(2.0, 3.5, 8.0), 5.0);
        // little is left that macOS could squeeze
        assert_eq!(of(1.0, 2.0, 8.0), 3.0);
        assert_eq!(of(12.0, 2.0, 16.0), 12.0);
        assert_eq!(of(42.0, 15.0, 64.0), 42.0);
        assert_eq!(of(10.0, 45.0, 64.0), 40.0);
    }
}
