//! The data bus (DESIGN §3): the latest value of every key, and which
//! widgets a new value makes dirty.
//!
//! A publish marks a subscribed widget dirty only when the value moved past
//! that subscription's epsilon since the value the subscription last saw, so
//! slow drift still redraws eventually. Dirty marks are merged: the UI thread
//! is notified once, and not again until it has taken the marks, so at most
//! one notification is ever waiting for it.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

use crate::value::{Key, Value};

/// A widget as the bus knows it while the host runs; its stable id
/// (`clock#1`) is [`crate::widget::InstanceId`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WidgetId(pub u64);

/// Tells the UI thread there are dirty widgets. Returns whether the message
/// was sent; when it wasn't (no window yet), the next publish tries again.
pub type Notify = Box<dyn Fn() -> bool + Send + Sync>;

pub struct Bus {
    inner: Mutex<Inner>,
    /// Set while a notification is waiting for the UI thread.
    posted: AtomicBool,
    notify: Notify,
}

#[derive(Default)]
struct Inner {
    values: HashMap<Key, Value>,
    subs: HashMap<Key, Vec<Sub>>,
    dirty: BTreeSet<WidgetId>,
}

struct Sub {
    widget: WidgetId,
    epsilon: f64,
    seen: Option<Value>,
}

impl Bus {
    pub fn new(notify: Notify) -> Self {
        Self {
            inner: Mutex::default(),
            posted: AtomicBool::new(false),
            notify,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic while holding the lock leaves plain maps behind; carry on.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `widget` redraws when `key` moves past `epsilon`. If the key already
    /// has a value, the widget is dirty at once.
    pub fn subscribe(&self, widget: WidgetId, key: Key, epsilon: f64) {
        let mut inner = self.lock();
        let seen = inner.values.get(&key).cloned();
        if seen.is_some() {
            inner.dirty.insert(widget);
        }
        inner.subs.entry(key).or_default().push(Sub {
            widget,
            epsilon,
            seen,
        });
    }

    /// Drops every subscription of `widget`.
    pub fn unsubscribe(&self, widget: WidgetId) {
        let mut inner = self.lock();
        for subs in inner.subs.values_mut() {
            subs.retain(|s| s.widget != widget);
        }
        inner.subs.retain(|_, subs| !subs.is_empty());
        inner.dirty.remove(&widget);
    }

    /// Stores each value and marks the widgets it changes for dirty; one
    /// notification for the whole batch, and none while one is waiting.
    pub fn publish(&self, batch: Vec<(Key, Value)>) {
        let any_dirty = {
            let mut inner = self.lock();
            let Inner {
                values,
                subs,
                dirty,
            } = &mut *inner;
            for (key, value) in batch {
                if let Some(subs) = subs.get_mut(&key) {
                    for s in subs {
                        if s.seen
                            .as_ref()
                            .is_none_or(|seen| value.differs(seen, s.epsilon))
                        {
                            s.seen = Some(value.clone());
                            dirty.insert(s.widget);
                        }
                    }
                }
                values.insert(key, value);
            }
            !dirty.is_empty()
        };
        if any_dirty && !self.posted.swap(true, Ordering::AcqRel) && !(self.notify)() {
            self.posted.store(false, Ordering::Release);
        }
    }

    /// The dirty widgets, for the UI thread to redraw. The flag is cleared
    /// before the marks are taken, so a publish in between notifies again
    /// rather than being missed (an empty notification is harmless).
    pub fn take_dirty(&self) -> Vec<WidgetId> {
        self.posted.store(false, Ordering::Release);
        std::mem::take(&mut self.lock().dirty).into_iter().collect()
    }

    /// The latest value of `key`, cloned so no lock is held while drawing.
    pub fn get(&self, key: &str) -> Option<Value> {
        self.lock().values.get(key).cloned()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    use super::*;

    fn bus(sent: &Arc<AtomicUsize>, ok: bool) -> Bus {
        let sent = Arc::clone(sent);
        Bus::new(Box::new(move || {
            sent.fetch_add(1, Ordering::SeqCst);
            ok
        }))
    }

    fn n(v: f64) -> Value {
        Value::Number(v)
    }

    #[test]
    fn a_widget_is_dirty_only_past_its_epsilon_and_drift_adds_up() {
        let sent = Arc::new(AtomicUsize::new(0));
        let b = bus(&sent, true);
        let w = WidgetId(1);
        b.subscribe(w, "cpu.total".into(), 1.0);
        b.publish(vec![("cpu.total".into(), n(10.0))]);
        assert_eq!(b.take_dirty(), vec![w]);
        b.publish(vec![("cpu.total".into(), n(10.6))]);
        assert!(b.take_dirty().is_empty(), "0.6 is inside the epsilon");
        b.publish(vec![("cpu.total".into(), n(11.2))]);
        assert_eq!(b.take_dirty(), vec![w], "1.2 from the value it last saw");
        assert_eq!(b.get("cpu.total"), Some(n(11.2)));
    }

    #[test]
    fn a_burst_of_publishes_notifies_once_until_the_marks_are_taken() {
        let sent = Arc::new(AtomicUsize::new(0));
        let b = bus(&sent, true);
        b.subscribe(WidgetId(1), "a".into(), 0.0);
        b.subscribe(WidgetId(2), "b".into(), 0.0);
        b.publish(vec![("a".into(), n(1.0)), ("b".into(), n(1.0))]);
        b.publish(vec![("a".into(), n(2.0))]);
        b.publish(vec![("b".into(), n(2.0))]);
        assert_eq!(sent.load(Ordering::SeqCst), 1);
        assert_eq!(b.take_dirty(), vec![WidgetId(1), WidgetId(2)]);
        b.publish(vec![("a".into(), n(3.0))]);
        assert_eq!(sent.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_notification_that_could_not_be_sent_is_tried_again() {
        let sent = Arc::new(AtomicUsize::new(0));
        let b = bus(&sent, false);
        b.subscribe(WidgetId(1), "a".into(), 0.0);
        b.publish(vec![("a".into(), n(1.0))]);
        b.publish(vec![("a".into(), n(2.0))]);
        assert_eq!(sent.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn unchanged_or_unsubscribed_values_dirty_nothing() {
        let sent = Arc::new(AtomicUsize::new(0));
        let b = bus(&sent, true);
        b.publish(vec![("a".into(), n(1.0))]);
        assert_eq!(sent.load(Ordering::SeqCst), 0, "no subscriber");
        b.subscribe(WidgetId(1), "a".into(), 0.0);
        assert_eq!(
            b.take_dirty(),
            vec![WidgetId(1)],
            "a known value draws at once"
        );
        b.publish(vec![("a".into(), n(1.0))]);
        assert!(b.take_dirty().is_empty(), "same value");
        b.unsubscribe(WidgetId(1));
        b.publish(vec![("a".into(), n(5.0))]);
        assert!(b.take_dirty().is_empty());
    }
}
