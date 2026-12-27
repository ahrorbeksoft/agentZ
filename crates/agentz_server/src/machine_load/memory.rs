//! How much of the machine's memory and swap is in use, where `sysinfo` can't say it. On macOS
//! the memory is Activity Monitor's Memory Used, read from the kernel: `sysinfo` takes the
//! compressor's pages off the free and inactive ones, which leaves nothing available on a Mac
//! with much compressed, so its memory always read as full. On Windows the swap is what its
//! page files hold: `sysinfo` gives the memory programs reserved past the physical, which is
//! nothing with a page file in use and gigabytes with an empty one.

use sysinfo::System;

/// The page counts Activity Monitor adds up, of the kernel's `vm_statistics64`.
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy, Debug)]
struct DarwinPages {
    /// Memory of no file: the apps' own. A file's pages are the cache's, which the system
    /// takes back when it needs them.
    internal: u64,
    /// Of `internal`, what its app lets the system drop.
    purgeable: u64,
    wired: u64,
    /// What the compressed memory takes, not what it held.
    compressor: u64,
}

#[cfg(any(target_os = "macos", test))]
impl DarwinPages {
    /// Activity Monitor's Memory Used: App Memory, Wired Memory and Compressed. Cached Files
    /// aren't in it.
    fn used_bytes(self, page_size: u64) -> u64 {
        self.internal
            .saturating_sub(self.purgeable)
            .saturating_add(self.wired)
            .saturating_add(self.compressor)
            .saturating_mul(page_size)
    }
}

#[cfg(target_os = "macos")]
pub(super) fn used_bytes() -> Option<u64> {
    use std::sync::LazyLock;

    // Kept, as each call takes another reference to the port.
    static HOST: LazyLock<libc::mach_port_t> = LazyLock::new(|| {
        // SAFETY: it takes nothing and only returns the host's port.
        unsafe { mach2::mach_init::mach_host_self() }
    });

    let mut statistics = std::mem::MaybeUninit::<libc::vm_statistics64>::zeroed();
    let mut count = libc::HOST_VM_INFO64_COUNT;
    // SAFETY: `statistics` has room for the `count` integers the kernel may write.
    let result = unsafe {
        libc::host_statistics64(
            *HOST,
            libc::HOST_VM_INFO64,
            statistics.as_mut_ptr().cast(),
            &mut count,
        )
    };
    if result != libc::KERN_SUCCESS {
        return None;
    }
    // SAFETY: it's all integers, zeroed before the kernel wrote them.
    let statistics = unsafe { statistics.assume_init() };
    // SAFETY: `sysconf` only reads a constant of the system's.
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    let pages = DarwinPages {
        internal: statistics.internal_page_count.into(),
        purgeable: statistics.purgeable_count.into(),
        wired: statistics.wire_count.into(),
        compressor: statistics.compressor_page_count.into(),
    };
    Some(pages.used_bytes(u64::try_from(page_size).ok()?))
}

/// Elsewhere `sysinfo`'s available memory is the system's own number (Linux's `MemAvailable`).
#[cfg(not(target_os = "macos"))]
pub(super) fn used_bytes() -> Option<u64> {
    None
}

/// Linux's `SwapTotal` less `SwapFree`, and macOS's `vm.swapusage`, Activity Monitor's Swap
/// Used. `system`'s swap has to be refreshed.
#[cfg(not(target_os = "windows"))]
pub(super) fn used_swap_bytes(system: &System) -> u64 {
    system.used_swap()
}

#[cfg(target_os = "windows")]
pub(super) fn used_swap_bytes(_: &System) -> u64 {
    use windows_sys::Win32::System::ProcessStatus::{
        ENUM_PAGE_FILE_INFORMATION, K32EnumPageFilesW, K32GetPerformanceInfo,
        PERFORMANCE_INFORMATION,
    };
    use windows_sys::core::{BOOL, PCWSTR};

    /// Adds a page file's pages in use to the count `pages` points at, and goes on.
    unsafe extern "system" fn add_pages(
        pages: *mut std::ffi::c_void,
        file: *mut ENUM_PAGE_FILE_INFORMATION,
        _: PCWSTR,
    ) -> BOOL {
        // SAFETY: `K32EnumPageFilesW` passes on the `u64` it's given below, which nothing else
        // uses until it returns, and the page file's information, which lives for this call.
        unsafe { *pages.cast::<u64>() += (*file).TotalInUse as u64 };
        1
    }

    let mut pages = 0u64;
    // SAFETY: the callback takes the pointer for the `u64` it is, before this returns.
    let listed = unsafe { K32EnumPageFilesW(Some(add_pages), (&raw mut pages).cast()) };
    let size = std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32;
    let mut information = PERFORMANCE_INFORMATION {
        cb: size,
        ..Default::default()
    };
    // SAFETY: `information` has the size it's said to.
    let read = unsafe { K32GetPerformanceInfo(&mut information, size) };
    if listed == 0 || read == 0 {
        return 0;
    }
    pages.saturating_mul(information.PageSize as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An 8 GB Mac's 524,288 pages with much compressed: free 5,000, active 130,000, inactive
    /// 124,000, speculative 1,000, wired 112,000 and the compressor's 150,000. Free, inactive
    /// and purgeable less the compressor's is below nothing, which read as 8 GB of 8 GB.
    #[test]
    fn a_mac_with_much_compressed_is_not_full() {
        let pages = DarwinPages {
            internal: 180_000,
            purgeable: 2_000,
            wired: 112_000,
            compressor: 150_000,
        };
        let page_size = 16 * 1024;
        let used = pages.used_bytes(page_size);
        // App Memory 178,000 pages, Wired 112,000 and Compressed 150,000; the 75,000 pages of
        // files' cache aren't used.
        assert_eq!(used, 440_000 * page_size);
        assert!(used < 7 << 30, "{used} of 8 GB");
    }
}
