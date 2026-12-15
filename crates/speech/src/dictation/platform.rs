//! How tinyasr is run on this machine, as its header advises for Apple (and Telegram does on a
//! phone's big cores): from a thread of high QoS, its steps split over the performance cores, at
//! most 4 (Telegram's `MAX_THREADS`; more is no faster).

/// Telegram's `MAX_THREADS`.
const MAX_THREADS: usize = 4;

/// The threads a model splits its steps over.
pub(super) fn recognizer_threads() -> usize {
    performance_cores()
        .or_else(|| std::thread::available_parallelism().ok().map(usize::from))
        .unwrap_or(1)
        .clamp(1, MAX_THREADS)
}

#[cfg(target_os = "macos")]
fn performance_cores() -> Option<usize> {
    unsafe extern "C" {
        fn sysctlbyname(
            name: *const std::ffi::c_char,
            old: *mut std::ffi::c_void,
            old_length: *mut usize,
            new: *mut std::ffi::c_void,
            new_length: usize,
        ) -> std::ffi::c_int;
    }
    let mut cores: u32 = 0;
    let mut length = std::mem::size_of::<u32>();
    // SAFETY: reads a 32-bit integer into `cores`, whose size `length` gives.
    let result = unsafe {
        sysctlbyname(
            c"hw.perflevel0.physicalcpu".as_ptr(),
            (&raw mut cores).cast(),
            &mut length,
            std::ptr::null_mut(),
            0,
        )
    };
    (result == 0 && cores > 0).then_some(cores as usize)
}

#[cfg(not(target_os = "macos"))]
fn performance_cores() -> Option<usize> {
    None
}

/// Runs the calling thread, and the threads tinyasr starts from it, at user-initiated QoS, so
/// macOS keeps it on the performance cores while the user waits for the words.
#[cfg(target_os = "macos")]
pub(super) fn raise_priority() {
    const QOS_CLASS_USER_INITIATED: u32 = 0x19;
    unsafe extern "C" {
        fn pthread_set_qos_class_self_np(class: u32, relative_priority: i32) -> i32;
    }
    // SAFETY: changes only the calling thread's scheduling class.
    let result = unsafe { pthread_set_qos_class_self_np(QOS_CLASS_USER_INITIATED, 0) };
    if result != 0 {
        log::debug!("couldn't raise the recognizer's QoS: {result}");
    }
}

#[cfg(not(target_os = "macos"))]
pub(super) fn raise_priority() {}
