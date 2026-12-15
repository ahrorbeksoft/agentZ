//! The web app's addresses, as t3code's web app gives each thread its own
//! (`/$environmentId/$threadId`, TanStack Router over the browser's history): a thread is
//! `/<machine>/<thread>`, Workspaces `/workspaces` and Settings `/settings`, so the address
//! bar names what's shown, a reload or a copied link reopens it in the same browser, and Back
//! and Forward (and ⌘[ and ⌘], the browser's own keys) go through what was shown. `shell/
//! browser.rs` keeps the browser's history in step.

// Natively only its tests use it.
#![cfg_attr(not(target_family = "wasm"), allow(dead_code))]

use projects::ThreadId;

use crate::machines::{MachineId, ThreadKey};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The Threads view with no thread open.
    Home,
    Thread(ThreadKey),
    Workspaces,
    Settings,
    Usage,
    Stats,
}

impl Route {
    pub fn path(self) -> String {
        match self {
            Route::Home => "/".to_string(),
            Route::Thread(thread) => format!("/{}/{}", thread.machine.slug(), thread.thread.0),
            Route::Workspaces => "/workspaces".to_string(),
            Route::Settings => "/settings".to_string(),
            Route::Usage => "/usage".to_string(),
            Route::Stats => "/stats".to_string(),
        }
    }

    /// The route at a path; any other, such as `/pair`, is the home's.
    pub fn parse(path: &str) -> Self {
        let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        match parts.as_slice() {
            ["workspaces"] => Route::Workspaces,
            ["settings"] => Route::Settings,
            ["usage"] => Route::Usage,
            ["stats"] => Route::Stats,
            [machine, thread] => {
                match (MachineId::from_slug(machine), thread.parse::<u64>().ok()) {
                    (Some(machine), Some(thread)) => Route::Thread(ThreadKey {
                        machine,
                        thread: ThreadId(thread),
                    }),
                    _ => Route::Home,
                }
            }
            _ => Route::Home,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_view_and_thread_has_a_path_that_reads_back() {
        let thread = Route::Thread(ThreadKey {
            machine: MachineId::Remote(2),
            thread: ThreadId(41),
        });
        assert_eq!(thread.path(), "/remote-2/41");
        for route in [
            Route::Home,
            thread,
            Route::Workspaces,
            Route::Settings,
            Route::Usage,
            Route::Stats,
        ] {
            assert_eq!(Route::parse(&route.path()), route);
        }
        for path in ["/pair", "", "/remote-2/forty", "/nowhere/3", "/a/b/c"] {
            assert_eq!(Route::parse(path), Route::Home, "{path}");
        }
    }
}
