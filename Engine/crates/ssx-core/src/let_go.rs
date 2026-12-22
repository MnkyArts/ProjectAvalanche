//! Large data let go of on a thread of its own: freeing a rider's pictures and meshes took the menus' thread 5 to 8 ms,
//! a stutter each time one was let go.

use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};

/// `what` dropped on the thread kept for it (here, if it couldn't be started).
pub fn let_go<T: Send + 'static>(what: T) {
    static TO: OnceLock<Option<Sender<Box<dyn Send>>>> = OnceLock::new();
    let to = TO.get_or_init(|| {
        let (tx, rx) = channel::<Box<dyn Send>>();
        let thread = std::thread::Builder::new().name("let go".to_string());
        thread.spawn(move || rx.into_iter().for_each(drop)).ok().map(|_| tx)
    });
    if let Some(to) = to {
        // (the thread gone: given back, and dropped here)
        let _ = to.send(Box::new(what));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_is_let_go_is_dropped() {
        struct Told(std::sync::mpsc::Sender<std::thread::ThreadId>);
        impl Drop for Told {
            fn drop(&mut self) {
                let _ = self.0.send(std::thread::current().id());
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        super::let_go(Told(tx));
        let on = rx.recv_timeout(std::time::Duration::from_secs(10)).expect("dropped");
        assert_ne!(on, std::thread::current().id());
    }
}
