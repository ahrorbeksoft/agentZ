//! Bonjour through macOS's dns-sd API (`dns_sd.h`, in libSystem), which mDNSResponder serves:
//! `DNSServiceRegister` to announce, and `DNSServiceBrowse` with `DNSServiceResolve` on one
//! shared connection to browse. Each resolve stops at its first answer, as Apple asks.

use std::collections::{BTreeSet, HashMap};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::net::ToSocketAddrs as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use anyhow::{Context as _, Result, bail};

use super::{Announcement, FoundServer, SERVICE_TYPE};

#[repr(C)]
struct OpaqueServiceRef {
    _private: [u8; 0],
}
type ServiceRef = *mut OpaqueServiceRef;
type Flags = u32;
type ErrorCode = i32;

const NO_ERROR: ErrorCode = 0;
const FLAG_ADD: Flags = 0x2;
const FLAG_SHARE_CONNECTION: Flags = 0x4000;
/// How long the browsing thread waits on its socket before checking whether to stop.
const POLL_TIMEOUT_MS: c_int = 500;

type RegisterReply = extern "C" fn(
    ServiceRef,
    Flags,
    ErrorCode,
    *const c_char,
    *const c_char,
    *const c_char,
    *mut c_void,
);
type BrowseReply = extern "C" fn(
    ServiceRef,
    Flags,
    u32,
    ErrorCode,
    *const c_char,
    *const c_char,
    *const c_char,
    *mut c_void,
);
type ResolveReply = extern "C" fn(
    ServiceRef,
    Flags,
    u32,
    ErrorCode,
    *const c_char,
    *const c_char,
    u16,
    u16,
    *const u8,
    *mut c_void,
);

unsafe extern "C" {
    fn DNSServiceRegister(
        service: *mut ServiceRef,
        flags: Flags,
        interface: u32,
        name: *const c_char,
        kind: *const c_char,
        domain: *const c_char,
        host: *const c_char,
        port: u16,
        txt_length: u16,
        txt: *const c_void,
        reply: RegisterReply,
        context: *mut c_void,
    ) -> ErrorCode;
    fn DNSServiceCreateConnection(service: *mut ServiceRef) -> ErrorCode;
    fn DNSServiceBrowse(
        service: *mut ServiceRef,
        flags: Flags,
        interface: u32,
        kind: *const c_char,
        domain: *const c_char,
        reply: BrowseReply,
        context: *mut c_void,
    ) -> ErrorCode;
    fn DNSServiceResolve(
        service: *mut ServiceRef,
        flags: Flags,
        interface: u32,
        name: *const c_char,
        kind: *const c_char,
        domain: *const c_char,
        reply: ResolveReply,
        context: *mut c_void,
    ) -> ErrorCode;
    fn DNSServiceRefSockFD(service: ServiceRef) -> c_int;
    fn DNSServiceProcessResult(service: ServiceRef) -> ErrorCode;
    fn DNSServiceRefDeallocate(service: ServiceRef);
}

/// Announced until dropped.
pub(super) struct Registration {
    service: ServiceRef,
}

// The reference is only deallocated, once, wherever the registration is dropped.
unsafe impl Send for Registration {}
unsafe impl Sync for Registration {}

extern "C" fn registered(
    _service: ServiceRef,
    _flags: Flags,
    _error: ErrorCode,
    _name: *const c_char,
    _kind: *const c_char,
    _domain: *const c_char,
    _context: *mut c_void,
) {
}

impl Registration {
    pub(super) fn new(announcement: &Announcement) -> Result<Self> {
        let name = CString::new(announcement.instance()).context("the instance's name")?;
        let kind = CString::new(SERVICE_TYPE).context("the service type")?;
        let txt = announcement.txt_record();
        let txt_length = u16::try_from(txt.len()).context("the TXT record's length")?;
        let mut service: ServiceRef = std::ptr::null_mut();
        // SAFETY: the strings and the record outlive the call, which copies them; the port
        // goes in network byte order.
        let error = unsafe {
            DNSServiceRegister(
                &mut service,
                0,
                0,
                name.as_ptr(),
                kind.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                announcement.port.to_be(),
                txt_length,
                txt.as_ptr().cast(),
                registered,
                std::ptr::null_mut(),
            )
        };
        if error != NO_ERROR || service.is_null() {
            bail!("Bonjour refused to announce the server (error {error})");
        }
        Ok(Self { service })
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        // SAFETY: made by DNSServiceRegister and deallocated only here.
        unsafe { DNSServiceRefDeallocate(self.service) }
    }
}

/// Browses until dropped.
pub(super) struct Browser {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// The network interfaces each instance is on.
#[derive(Default)]
struct Interfaces(HashMap<String, BTreeSet<u32>>);

impl Interfaces {
    fn add(&mut self, instance: &str, interface: u32) {
        self.0
            .entry(instance.to_string())
            .or_default()
            .insert(interface);
    }

    /// The instance left `interface`: another it's still on, if any.
    fn remove(&mut self, instance: &str, interface: u32) -> Option<u32> {
        let on = self.0.get_mut(instance)?;
        on.remove(&interface);
        let left = on.first().copied();
        if left.is_none() {
            self.0.remove(instance);
        }
        left
    }
}

/// What the callbacks share, on the browsing thread alone.
struct BrowseState {
    connection: ServiceRef,
    on_change: Box<dyn Fn(Vec<FoundServer>) + Send>,
    /// Each instance's resolve, until it answers.
    resolving: HashMap<String, ServiceRef>,
    /// Resolves that answered, deallocated once the callback has returned.
    resolved: Vec<ServiceRef>,
    found: HashMap<String, FoundServer>,
    /// The network interfaces each instance is on: it's told of once for each.
    interfaces: Interfaces,
    changed: bool,
}

impl Browser {
    pub(super) fn start(on_change: Box<dyn Fn(Vec<FoundServer>) + Send>) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let (started, started_answer) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("bonjour-browser".into())
            .spawn({
                let stop = stop.clone();
                move || browse(on_change, &stop, started)
            })
            .context("starting the Bonjour browser")?;
        match started_answer.recv() {
            Ok(Ok(())) => Ok(Self {
                stop,
                thread: Some(thread),
            }),
            Ok(Err(error)) => Err(error),
            Err(_) => bail!("the Bonjour browser ended"),
        }
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            log::error!("the Bonjour browser panicked");
        }
    }
}

fn browse(
    on_change: Box<dyn Fn(Vec<FoundServer>) + Send>,
    stop: &AtomicBool,
    started: std::sync::mpsc::Sender<Result<()>>,
) {
    let mut connection: ServiceRef = std::ptr::null_mut();
    // SAFETY: fills in the shared connection, deallocated at the end of this function.
    let error = unsafe { DNSServiceCreateConnection(&mut connection) };
    if error != NO_ERROR || connection.is_null() {
        started
            .send(Err(anyhow::anyhow!(
                "couldn't reach mDNSResponder (error {error})"
            )))
            .ok();
        return;
    }
    let state = Box::into_raw(Box::new(BrowseState {
        connection,
        on_change,
        resolving: HashMap::new(),
        resolved: Vec::new(),
        found: HashMap::new(),
        interfaces: Interfaces::default(),
        changed: false,
    }));
    let kind = c"_agentz._tcp";
    let mut browsing = connection;
    // SAFETY: the state lives until after the connection, and with it every callback, is gone.
    let error = unsafe {
        DNSServiceBrowse(
            &mut browsing,
            FLAG_SHARE_CONNECTION,
            0,
            kind.as_ptr(),
            std::ptr::null(),
            browsed,
            state.cast(),
        )
    };
    if error != NO_ERROR {
        started
            .send(Err(anyhow::anyhow!(
                "Bonjour refused to browse (error {error})"
            )))
            .ok();
    } else {
        started.send(Ok(())).ok();
        // SAFETY: the connection's socket, polled until stopping.
        let socket = unsafe { DNSServiceRefSockFD(connection) };
        while !stop.load(Ordering::Relaxed) {
            let mut poll = libc::pollfd {
                fd: socket,
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one descriptor, owned by the connection.
            let ready = unsafe { libc::poll(&mut poll, 1, POLL_TIMEOUT_MS) };
            if ready < 0 {
                if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                log::warn!(
                    "Bonjour browsing stopped: {}",
                    std::io::Error::last_os_error()
                );
                break;
            }
            if ready == 0 {
                continue;
            }
            // SAFETY: runs the callbacks for what arrived, on this thread.
            let error = unsafe { DNSServiceProcessResult(connection) };
            if error != NO_ERROR {
                log::warn!("Bonjour browsing stopped (error {error})");
                break;
            }
            // SAFETY: no callback runs outside ProcessResult, so the state is this thread's.
            let state = unsafe { &mut *state };
            for resolve in state.resolved.drain(..) {
                // SAFETY: each answered resolve, removed from `resolving`, deallocated once.
                unsafe { DNSServiceRefDeallocate(resolve) };
            }
            if std::mem::take(&mut state.changed) {
                let mut servers: Vec<FoundServer> = state.found.values().cloned().collect();
                servers.sort_by(|a, b| a.identity.machine_id.cmp(&b.identity.machine_id));
                (state.on_change)(servers);
            }
        }
    }
    // SAFETY: deallocating the shared connection ends every operation on it, so no callback
    // runs after; then the state is freed, once.
    unsafe {
        DNSServiceRefDeallocate(connection);
        drop(Box::from_raw(state));
    }
}

/// A string from the API, which it gives in UTF-8.
fn text(pointer: *const c_char) -> String {
    if pointer.is_null() {
        return String::new();
    }
    // SAFETY: the API's strings are NUL-terminated and live through the callback.
    unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .into_owned()
}

extern "C" fn browsed(
    _service: ServiceRef,
    flags: Flags,
    interface: u32,
    error: ErrorCode,
    name: *const c_char,
    kind: *const c_char,
    domain: *const c_char,
    context: *mut c_void,
) {
    if error != NO_ERROR {
        return;
    }
    // SAFETY: the state given to DNSServiceBrowse, used on the browsing thread alone.
    let state = unsafe { &mut *context.cast::<BrowseState>() };
    let instance = text(name);
    let interface = if flags & FLAG_ADD == 0 {
        let left = state.interfaces.remove(&instance, interface);
        // Resolved again on an interface it's left on: the resolve under way, or the address it
        // found, may be the lost one's.
        if let Some(resolve) = state.resolving.remove(&instance) {
            state.resolved.push(resolve);
        }
        match left {
            Some(left) => left,
            None => {
                if state.found.remove(&instance).is_some() {
                    state.changed = true;
                }
                return;
            }
        }
    } else {
        state.interfaces.add(&instance, interface);
        if state.resolving.contains_key(&instance) {
            return;
        }
        interface
    };
    let mut resolve = state.connection;
    // SAFETY: the strings live through the call, which copies them; the resolve shares the
    // connection and calls back with the same state.
    let error = unsafe {
        DNSServiceResolve(
            &mut resolve,
            FLAG_SHARE_CONNECTION,
            interface,
            name,
            kind,
            domain,
            resolved,
            context,
        )
    };
    if error == NO_ERROR {
        state.resolving.insert(instance, resolve);
    } else {
        log::debug!("couldn't resolve {instance} (error {error})");
    }
}

extern "C" fn resolved(
    service: ServiceRef,
    _flags: Flags,
    _interface: u32,
    error: ErrorCode,
    full_name: *const c_char,
    host: *const c_char,
    port: u16,
    txt_length: u16,
    txt: *const u8,
    context: *mut c_void,
) {
    // SAFETY: the state given to DNSServiceResolve, used on the browsing thread alone.
    let state = unsafe { &mut *context.cast::<BrowseState>() };
    let instance = state
        .resolving
        .iter()
        .find(|(_, resolve)| **resolve == service)
        .map(|(instance, _)| instance.clone());
    let Some(instance) = instance else {
        return;
    };
    if let Some(resolve) = state.resolving.remove(&instance) {
        state.resolved.push(resolve);
    }
    if error != NO_ERROR {
        log::debug!("couldn't resolve {} (error {error})", text(full_name));
        return;
    }
    let txt = if txt.is_null() {
        &[][..]
    } else {
        // SAFETY: the API gives the record's bytes and their length, live through the callback.
        unsafe { std::slice::from_raw_parts(txt, usize::from(txt_length)) }
    };
    let host = text(host).trim_end_matches('.').to_string();
    let port = u16::from_be(port);
    // The host's IPv4 address, which mDNSResponder answers at once for a host it just
    // resolved; its name where it doesn't.
    let address = (host.as_str(), port)
        .to_socket_addrs()
        .ok()
        .and_then(|mut addresses| addresses.find(|address| address.is_ipv4()))
        .map_or(host, |address| address.ip().to_string());
    if let Some(found) = FoundServer::from_txt(txt, address, port) {
        state.found.insert(instance, found);
        state.changed = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_instance_stays_until_it_left_every_interface() {
        let mut interfaces = Interfaces::default();
        interfaces.add("devbox1", 4);
        interfaces.add("devbox1", 7);
        assert_eq!(interfaces.remove("devbox1", 4), Some(7));
        assert_eq!(interfaces.remove("devbox1", 7), None);
        assert_eq!(interfaces.remove("devbox1", 7), None);
    }
}
