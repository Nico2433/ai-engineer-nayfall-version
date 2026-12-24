//! One fair, cancellable inference queue per local endpoint: with several engineers
//! sharing one local model server, their model requests wait in turn (first come, first served) for a slot, by default one
//! in flight; the slot is held for one model request only (not a turn: tool calls between requests don't keep it), and a
//! request that is cancelled (its turn aborted: the engineer was removed, the chat cleared, the app paired again) leaves the
//! queue at once. Hosted APIs aren't gated: they keep their own rate and spend limits.
use crate::agent::AgentConfig;
use crate::api::{ApiError, MessagesApi, Signal};
use crate::config::{LOCAL_URL, server_identity};
use crate::runner::Backend;
use async_trait::async_trait;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use tokio::sync::Semaphore;

/// How many requests a local endpoint is asked at once, by default.
pub const DEFAULT_SLOTS: usize = 1;

/// The slots of one endpoint. A tokio semaphore is first-in first-out, and a waiter that is dropped leaves the line.
pub struct InferenceQueue {
    slots: Arc<Semaphore>,
    waiting: Cell<usize>,
    in_flight: Cell<usize>,
    /// Requests served in all (tests, status).
    served: Cell<u64>,
}

impl InferenceQueue {
    pub fn new(slots: usize) -> Rc<InferenceQueue> {
        let slots = slots.max(1);
        Rc::new(InferenceQueue {
            slots: Arc::new(Semaphore::new(slots)),
            waiting: Cell::new(0),
            in_flight: Cell::new(0),
            served: Cell::new(0),
        })
    }

    /// Requests waiting for a slot.
    pub fn waiting(&self) -> usize {
        self.waiting.get()
    }
    /// Requests holding a slot.
    pub fn in_flight(&self) -> usize {
        self.in_flight.get()
    }
    pub fn served(&self) -> u64 {
        self.served.get()
    }

    /// Waits for a slot; Err when `signal` aborts first (the request leaves the line).
    async fn acquire(self: &Rc<Self>, signal: &Signal) -> Result<Slot, ApiError> {
        struct Waiting<'a>(&'a Cell<usize>);
        impl Drop for Waiting<'_> {
            fn drop(&mut self) {
                self.0.set(self.0.get() - 1);
            }
        }
        self.waiting.set(self.waiting.get() + 1);
        let line = Waiting(&self.waiting);
        // (Its turn says it is waiting; whichever way this ends, it isn't any more.)
        struct Marked(Signal);
        impl Drop for Marked {
            fn drop(&mut self) {
                self.0.set_waiting(false);
            }
        }
        signal.set_waiting(true);
        let _marked = Marked(signal.clone());
        let permit = tokio::select! {
            p = self.slots.clone().acquire_owned() => p.map_err(|_| ApiError::Other("aborted".into()))?,
            _ = signal.cancelled() => return Err(ApiError::Other("aborted".into())),
        };
        drop(line);
        self.in_flight.set(self.in_flight.get() + 1);
        Ok(Slot {
            queue: self.clone(),
            _permit: permit,
        })
    }
}

/// A slot in use: released when dropped (the request ended, failed or was cancelled).
struct Slot {
    queue: Rc<InferenceQueue>,
    _permit: tokio::sync::OwnedSemaphorePermit,
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.queue.in_flight.set(self.queue.in_flight.get() - 1);
        self.queue.served.set(self.queue.served.get() + 1);
    }
}

/// A backend's API behind an endpoint's queue: each `create` takes a slot for its own length.
pub struct QueuedApi {
    inner: Rc<dyn MessagesApi>,
    queue: Rc<InferenceQueue>,
}

impl QueuedApi {
    pub fn new(inner: Rc<dyn MessagesApi>, queue: Rc<InferenceQueue>) -> QueuedApi {
        QueuedApi { inner, queue }
    }
}

#[async_trait(?Send)]
impl MessagesApi for QueuedApi {
    async fn create(&self, request: &Value, signal: &Signal) -> Result<Value, ApiError> {
        let _slot = self.queue.acquire(signal).await?;
        self.inner.create(request, signal).await
    }
}

/// The queues by endpoint, shared by every engineer of the app.
pub struct QueueSet {
    slots: usize,
    queues: RefCell<HashMap<String, Rc<InferenceQueue>>>,
}

impl QueueSet {
    pub fn new(slots: usize) -> Rc<QueueSet> {
        Rc::new(QueueSet {
            slots: slots.max(1),
            queues: RefCell::new(HashMap::new()),
        })
    }

    /// The queue of `endpoint` (made on first use).
    pub fn queue(&self, endpoint: &str) -> Rc<InferenceQueue> {
        self.queues
            .borrow_mut()
            .entry(endpoint.to_string())
            .or_insert_with(|| InferenceQueue::new(self.slots))
            .clone()
    }

    /// The local endpoint a backend's requests go to, when it is one: a local server's, or an OpenAI-compatible one on this
    /// machine or its network. None for hosted APIs and coding CLIs (they keep their own limits).
    pub fn endpoint_of(settings: &AgentConfig) -> Option<String> {
        let local = |url: &Option<String>| url.as_deref().map(server_identity);
        match settings.provider.as_deref() {
            Some("local") => settings
                .local
                .as_ref()
                .and_then(|l| local(&l.url))
                .or_else(|| Some(server_identity(LOCAL_URL))),
            Some("openai") => settings
                .openai
                .as_ref()
                .and_then(|l| local(&l.url))
                .filter(|u| is_local_url(u)),
            _ => None,
        }
    }

    /// The backend with its API behind its endpoint's queue (as it came when it isn't a local one).
    pub fn gate(&self, backend: &Backend) -> Backend {
        let Some(endpoint) = QueueSet::endpoint_of(&backend.settings) else {
            return backend.clone();
        };
        let mut gated = backend.clone();
        gated.api = Rc::new(QueuedApi::new(backend.api.clone(), self.queue(&endpoint)));
        gated
    }
}

/// Whether the model is a small one: it runs on this machine or its network. (A hosted model that takes the same requests isn't.)
pub fn small_model(settings: &AgentConfig) -> bool {
    QueueSet::endpoint_of(settings).is_some()
}

/// Whether an endpoint is on this machine or a private network (where one model server serves everyone).
pub fn is_local_url(url: &str) -> bool {
    let host = url
        .split("://")
        .nth(1)
        .unwrap_or(url)
        .split(['/', ':'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    host == "localhost"
        || host == "127.0.0.1"
        // (An IPv6 address in brackets, split at its first colon; a name only the home network knows.)
        || host.starts_with('[')
        || !host.is_empty() && !host.contains('.')
        || [
            ".local",
            ".localdomain",
            ".localhost",
            ".lan",
            ".home",
            ".home.arpa",
            ".internal",
            ".fritz.box",
        ]
        .iter()
            .any(|end| host.ends_with(end))
        || host.starts_with("10.")
        || host.starts_with("192.168.")
        || host
            .strip_prefix("172.")
            .and_then(|r| r.split('.').next())
            .and_then(|n| n.parse::<u8>().ok())
            .is_some_and(|n| (16..32).contains(&n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_at_home_is_known_by_address_or_by_name() {
        for home in [
            "http://localhost:1",
            "http://192.168.1.2/v1",
            "http://[::1]:8000/v1",
            "http://gamingpc:8000/v1",
            "http://gamingpc.local/v1",
            // (Names a home router gives, however they are written.)
            "http://nas.fritz.box:8080/v1",
            "http://pc.localdomain/v1",
            "http://GamingPC.LAN/v1",
        ] {
            assert!(is_local_url(home), "{home}");
        }
        for hosted in [
            "https://openrouter.ai/api/v1",
            "https://api.openai.com/v1",
            "http://8.8.8.8/",
        ] {
            assert!(!is_local_url(hosted), "{hosted}");
        }
    }
    use serde_json::json;
    use tokio::sync::Notify;

    /// An API whose requests end when told to: records the order they started in.
    struct Gate {
        started: Rc<RefCell<Vec<String>>>,
        release: Rc<Notify>,
    }

    #[async_trait(?Send)]
    impl MessagesApi for Gate {
        async fn create(&self, request: &Value, _signal: &Signal) -> Result<Value, ApiError> {
            self.started
                .borrow_mut()
                .push(request["who"].as_str().unwrap_or("").to_string());
            self.release.notified().await;
            Ok(json!({"content": []}))
        }
    }

    fn run<F: std::future::Future>(f: F) -> F::Output {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        tokio::task::LocalSet::new().block_on(&rt, f)
    }

    async fn settle() {
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
    }

    #[test]
    fn requests_take_the_one_slot_in_the_order_they_asked_and_a_cancelled_one_leaves_the_line() {
        run(async {
            let started = Rc::new(RefCell::new(vec![]));
            let release = Rc::new(Notify::new());
            let queue = InferenceQueue::new(1);
            let api: Rc<dyn MessagesApi> = Rc::new(QueuedApi::new(
                Rc::new(Gate {
                    started: started.clone(),
                    release: release.clone(),
                }),
                queue.clone(),
            ));
            let signals: Vec<Signal> = (0..3).map(|_| Signal::new()).collect();
            let mut tasks = vec![];
            for (i, who) in ["a", "b", "c"].iter().enumerate() {
                let (api, signal) = (api.clone(), signals[i].clone());
                let who = who.to_string();
                tasks.push(tokio::task::spawn_local(async move {
                    api.create(&json!({"who": who}), &signal).await
                }));
                settle().await;
            }
            assert_eq!(
                *started.borrow(),
                vec!["a"],
                "one in flight, the others wait"
            );
            assert_eq!((queue.in_flight(), queue.waiting()), (1, 2));
            // b is cancelled while queued: it leaves the line without ever starting.
            signals[1].abort();
            settle().await;
            assert_eq!(queue.waiting(), 1);
            assert!(tasks.remove(1).await.unwrap().is_err());
            // a ends: c (next in line) gets the slot, b never did.
            release.notify_one();
            settle().await;
            assert_eq!(*started.borrow(), vec!["a", "c"]);
            release.notify_one();
            settle().await;
            assert_eq!(
                (queue.in_flight(), queue.waiting(), queue.served()),
                (0, 0, 2)
            );
        });
    }

    #[test]
    fn a_request_in_flight_that_is_aborted_frees_its_slot_for_the_next() {
        run(async {
            let started = Rc::new(RefCell::new(vec![]));
            let release = Rc::new(Notify::new());
            let queue = InferenceQueue::new(1);
            let inner: Rc<dyn MessagesApi> = Rc::new(Gate {
                started: started.clone(),
                release: release.clone(),
            });
            let api: Rc<dyn MessagesApi> = Rc::new(QueuedApi::new(inner, queue.clone()));
            let (s1, s2) = (Signal::new(), Signal::new());
            let (a1, a2) = (api.clone(), api.clone());
            let (t1, t2) = (s1.clone(), s2.clone());
            // (The agent races the request against its signal: so does this.)
            let first = tokio::task::spawn_local(async move {
                let request = json!({"who": "a"});
                tokio::select! { r = a1.create(&request, &t1) => r, _ = t1.cancelled() => Err(ApiError::Other("aborted".into())) }
            });
            settle().await;
            let second =
                tokio::task::spawn_local(async move { a2.create(&json!({"who": "b"}), &t2).await });
            settle().await;
            assert_eq!((queue.in_flight(), queue.waiting()), (1, 1));
            s1.abort();
            settle().await;
            assert!(first.await.unwrap().is_err());
            assert_eq!(
                *started.borrow(),
                vec!["a", "b"],
                "the slot went on to the next request"
            );
            release.notify_one();
            assert!(second.await.unwrap().is_ok());
            drop(s2);
        });
    }

    #[test]
    fn the_slot_is_held_for_one_request_not_a_turn() {
        run(async {
            let started = Rc::new(RefCell::new(vec![]));
            let release = Rc::new(Notify::new());
            let queue = InferenceQueue::new(1);
            let api: Rc<dyn MessagesApi> = Rc::new(QueuedApi::new(
                Rc::new(Gate {
                    started: started.clone(),
                    release: release.clone(),
                }),
                queue.clone(),
            ));
            let signal = Signal::new();
            // One engineer's two requests with another's between them.
            let (x, s) = (api.clone(), signal.clone());
            let first =
                tokio::task::spawn_local(async move { x.create(&json!({"who": "a1"}), &s).await });
            settle().await;
            let (y, s) = (api.clone(), signal.clone());
            let other =
                tokio::task::spawn_local(async move { y.create(&json!({"who": "b1"}), &s).await });
            settle().await;
            release.notify_one();
            first.await.unwrap().unwrap();
            let (x, s) = (api.clone(), signal.clone());
            let second =
                tokio::task::spawn_local(async move { x.create(&json!({"who": "a2"}), &s).await });
            settle().await;
            assert_eq!(
                *started.borrow(),
                vec!["a1", "b1"],
                "b took the slot a's first request freed, before a's second"
            );
            release.notify_one();
            other.await.unwrap().unwrap();
            settle().await;
            release.notify_one();
            second.await.unwrap().unwrap();
            assert_eq!(*started.borrow(), vec!["a1", "b1", "a2"]);
        });
    }

    #[test]
    fn local_endpoints_are_gated_and_hosted_ones_are_not() {
        let mut local = AgentConfig {
            provider: Some("local".into()),
            model: "m".into(),
            effort: "high".into(),
            local: Some(crate::config::LocalModel {
                url: Some("http://127.0.0.1:11434/".into()),
                ..Default::default()
            }),
            openai: None,
            humor: None,
            cheats: None,
        };
        assert_eq!(
            QueueSet::endpoint_of(&local).as_deref(),
            Some("http://127.0.0.1:11434")
        );
        local.provider = Some("openai".into());
        local.openai = Some(crate::config::LocalModel {
            url: Some("https://api.example.com/v1".into()),
            ..Default::default()
        });
        assert_eq!(
            QueueSet::endpoint_of(&local),
            None,
            "a hosted OpenAI-compatible API keeps its own limits"
        );
        local.openai = Some(crate::config::LocalModel {
            url: Some("http://192.168.1.5:8080/v1".into()),
            ..Default::default()
        });
        assert!(
            QueueSet::endpoint_of(&local).is_some(),
            "a server on the local network is one endpoint"
        );
        local.provider = Some("claude".into());
        assert_eq!(QueueSet::endpoint_of(&local), None);
    }

    #[test]
    fn one_server_written_differently_has_one_queue() {
        let queue = |url: &str| {
            QueueSet::endpoint_of(&AgentConfig {
                model: "m".into(),
                provider: Some("local".into()),
                effort: "high".into(),
                local: Some(crate::config::LocalModel {
                    url: Some(url.into()),
                    ..Default::default()
                }),
                openai: None,
                humor: None,
                cheats: None,
            })
            .unwrap()
        };
        let one = queue("http://localhost:8080");
        for spelled in [
            "http://127.0.0.1:8080",
            "http://[::1]:8080/",
            "HTTP://LocalHost:8080/v1",
            "http://localhost:8080/v1/",
        ] {
            assert_eq!(queue(spelled), one, "{spelled}");
        }
        for other in [
            "http://localhost:8081",
            "http://pc:8080",
            "https://localhost:8080",
        ] {
            assert_ne!(queue(other), one, "{other}");
        }
    }
}
