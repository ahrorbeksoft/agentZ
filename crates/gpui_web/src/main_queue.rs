//! The main thread's queue of GPUI's tasks, run from a `MessageChannel`'s messages.
//!
//! A `setTimeout` for each task made every chain of them slow: browsers hold back a timer set
//! by a timer to 4 ms, so a wait of ten tasks, each waking the next, took 40 ms with nothing to
//! do, and Safari holds every timer for a millisecond more. A page in the background gets its
//! timers once a second, so what a connection brought waited there too. A message has no such
//! hold, and leaves the browser free to draw and take input between two of them.

use std::cell::{Cell, RefCell};

use gpui::{Priority, PriorityQueueReceiver, PriorityQueueSender, RunnableVariant};
use wasm_bindgen::prelude::*;

/// How long tasks run before the browser gets its turn: well under a frame, whose rest is for
/// drawing.
const SLICE_MS: f64 = 4.;

struct MainQueue {
    sender: PriorityQueueSender<RunnableVariant>,
    receiver: RefCell<PriorityQueueReceiver<RunnableVariant>>,
    port: web_sys::MessagePort,
    /// Whether a message is on its way, so tasks waiting together cost one.
    message_sent: Cell<bool>,
    performance: Option<web_sys::Performance>,
    _on_message: Closure<dyn FnMut()>,
}

thread_local! {
    static QUEUE: Option<MainQueue> = MainQueue::new();
}

/// Queues a task for the main thread, or gives it back in a browser without message channels.
pub(crate) fn push(runnable: RunnableVariant, priority: Priority) -> Result<(), RunnableVariant> {
    QUEUE.with(|queue| match queue {
        Some(queue) => {
            if queue.sender.spin_send(priority, runnable).is_err() {
                log::error!("the main thread's queue is gone");
            }
            queue.send_message();
            Ok(())
        }
        None => Err(runnable),
    })
}

impl MainQueue {
    fn new() -> Option<Self> {
        let channel = web_sys::MessageChannel::new().ok()?;
        let on_message = Closure::<dyn FnMut()>::new(run_slice);
        channel
            .port1()
            .set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        let (sender, receiver) = PriorityQueueReceiver::new();
        Some(Self {
            sender,
            receiver: RefCell::new(receiver),
            port: channel.port2(),
            message_sent: Cell::new(false),
            performance: web_sys::window().and_then(|window| window.performance()),
            _on_message: on_message,
        })
    }

    fn send_message(&self) {
        if self.message_sent.replace(true) {
            return;
        }
        if let Err(error) = self.port.post_message(&JsValue::NULL) {
            log::error!("couldn't wake the main thread's queue: {error:?}");
            self.message_sent.set(false);
        }
    }

    fn now(&self) -> f64 {
        self.performance
            .as_ref()
            .map_or_else(js_sys::Date::now, |performance| performance.now())
    }
}

fn run_slice() {
    QUEUE.with(|queue| {
        let Some(queue) = queue else {
            return;
        };
        queue.message_sent.set(false);
        let started = queue.now();
        loop {
            // Let go of before the task runs, which may queue others.
            let runnable = queue.receiver.borrow_mut().spin_try_pop();
            let Ok(Some(runnable)) = runnable else {
                return;
            };
            if !queue.receiver.borrow().is_empty() {
                // Sent before the task, so one that panics doesn't leave the rest waiting.
                queue.send_message();
            }
            runnable.run();
            if queue.now() - started >= SLICE_MS {
                if !queue.receiver.borrow().is_empty() {
                    queue.send_message();
                }
                return;
            }
        }
    });
}
