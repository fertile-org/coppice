use crate::domain::usage::{UsageEvent, UsageSnapshot, UsageTracker};
use crate::domain::Id;
use crate::providers::usage::{reader_for, ProcessContext, UsageReader};
use crate::sessions::run_artifact_log::RunArtifactLog;
use crate::sessions::LiveMessage;
use coppice_connectors::UsageFormat;
use dashmap::DashMap;
use serde_json::Value;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, watch};

/// How often a growing console text or thinking block is published.
pub const CONSOLE_STREAM_INTERVAL: Duration = Duration::from_millis(55);
pub struct RunStreamHandle {
    tx: broadcast::Sender<LiveMessage>,
    cancel_tx: watch::Sender<bool>,
    buffer: Arc<Mutex<Vec<LiveMessage>>>,
    snapshot: Arc<Mutex<Option<Value>>>,
    /// A live session snapshot, read only when someone asks for it.
    snapshot_source: Mutex<Option<Arc<Mutex<crate::sessions::session_snapshot::SessionSnapshot>>>>,
    /// First non-empty model the CLI reported for this run.
    reported: Mutex<Option<String>>,
    reported_tx: watch::Sender<String>,
    /// Token usage read from the connector's output, in its declared format.
    usage: Mutex<UsageState>,
    /// The latest usage snapshot. Holds no handle, so a writer subscribed to
    /// it ends when the run's handle is dropped.
    usage_tx: watch::Sender<Option<Arc<UsageSnapshot>>>,
    /// Appends console events and frames to the run folder as they arrive.
    artifact_log: Option<RunArtifactLog>,
    /// Bumped on every snapshot change, so a checkpoint can wait for idle.
    snapshot_version: watch::Sender<u64>,
    /// Set after `register` so a delayed flush can publish without the caller.
    self_weak: Mutex<Weak<RunStreamHandle>>,
    coalesce: Mutex<ConsoleCoalesce>,
    timing: Mutex<StreamTiming>,
    /// Set when the connector has a terminal result or final text, before
    /// process cleanup finishes.
    result_ready_tx: watch::Sender<bool>,
}

#[derive(Default)]
struct ConsoleCoalesce {
    pending: Option<Value>,
    last_flush: Option<Instant>,
    scheduled: bool,
}

/// Wall-clock marks for one run's live output. Chat turns log these.
#[derive(Default, Clone, Copy)]
pub struct StreamTiming {
    pub process_started: Option<Instant>,
    pub first_text: Option<Instant>,
    pub last_text: Option<Instant>,
}

/// Structured console events are typed `<connector>.console.<kind>`.
#[derive(Default)]
struct UsageState {
    reader: Option<Box<dyn UsageReader>>,
    tracker: UsageTracker,
}

pub fn is_console_event_type(ty: &str) -> bool {
    let mut parts = ty.split('.');
    matches!(
        (parts.next(), parts.next(), parts.next(), parts.next()),
        (Some(prefix), Some("console"), Some(kind), None) if !prefix.is_empty() && !kind.is_empty()
    )
}

fn is_console_text_event(event: &Value) -> bool {
    event
        .get("type")
        .and_then(|v| v.as_str())
        .is_some_and(|ty| ty.ends_with(".console.text") || ty.ends_with(".console.thinking"))
}

fn is_streaming_console_event(event: &Value) -> bool {
    is_console_text_event(event)
        && event
            .get("id")
            .and_then(|v| v.as_str())
            .is_some_and(|id| !id.is_empty())
}

/// Replace the last buffered streaming event when it has the same type and id.
/// Returns `Some(true)` when replaced, `Some(false)` when the caller should push.
fn replace_streaming_tail(buf: &mut [LiveMessage], msg: &LiveMessage) -> Option<bool> {
    let LiveMessage::Event { event } = msg else {
        return None;
    };
    if !is_streaming_console_event(event) {
        return None;
    }
    let ty = event.get("type").and_then(|v| v.as_str())?;
    let id = event.get("id").and_then(|v| v.as_str())?;
    let Some(LiveMessage::Event { event: last }) = buf.last_mut() else {
        return Some(false);
    };
    if last.get("type").and_then(|v| v.as_str()) == Some(ty)
        && last.get("id").and_then(|v| v.as_str()) == Some(id)
    {
        *last = event.clone();
        Some(true)
    } else {
        Some(false)
    }
}

impl RunStreamHandle {
    pub fn subscribe(&self) -> broadcast::Receiver<LiveMessage> {
        self.tx.subscribe()
    }

    pub fn publish(&self, msg: LiveMessage) {
        if let LiveMessage::Event { event } = &msg {
            if is_streaming_console_event(event) {
                self.note_text();
                self.queue_stream_event(event.clone());
                return;
            }
            if is_console_text_event(event) {
                self.note_text();
            }
            self.flush_console();
        }
        self.publish_now(msg);
    }

    /// Publish any coalesced console text immediately. Call at the end of a
    /// turn so the last tokens are not left waiting for the 55 ms window.
    pub fn flush_console(&self) {
        let pending = {
            let mut coalesce = self.coalesce.lock().unwrap_or_else(|e| e.into_inner());
            coalesce.scheduled = false;
            coalesce.last_flush = Some(Instant::now());
            coalesce.pending.take()
        };
        if let Some(event) = pending {
            self.publish_now(LiveMessage::Event { event });
        }
    }

    /// The CLI process for this run has started.
    pub fn note_process_started(&self) {
        let mut timing = self.timing.lock().unwrap_or_else(|e| e.into_inner());
        if timing.process_started.is_none() {
            timing.process_started = Some(Instant::now());
        }
    }

    pub fn stream_timing(&self) -> StreamTiming {
        *self.timing.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The turn's result or final text is in. Chat can save the reply while
    /// the CLI is still shutting down.
    pub fn note_result_ready(&self) {
        let _ = self.result_ready_tx.send(true);
    }

    pub fn subscribe_result_ready(&self) -> watch::Receiver<bool> {
        self.result_ready_tx.subscribe()
    }

    fn note_text(&self) {
        let now = Instant::now();
        let mut timing = self.timing.lock().unwrap_or_else(|e| e.into_inner());
        if timing.first_text.is_none() {
            timing.first_text = Some(now);
        }
        timing.last_text = Some(now);
    }

    fn queue_stream_event(&self, event: Value) {
        let mut coalesce = self.coalesce.lock().unwrap_or_else(|e| e.into_inner());
        coalesce.pending = Some(event);
        let due = coalesce
            .last_flush
            .map(|at| at.elapsed() >= CONSOLE_STREAM_INTERVAL)
            .unwrap_or(true);
        if due {
            coalesce.last_flush = Some(Instant::now());
            coalesce.scheduled = false;
            let event = coalesce.pending.take();
            drop(coalesce);
            if let Some(event) = event {
                self.publish_now(LiveMessage::Event { event });
            }
            return;
        }
        if coalesce.scheduled {
            return;
        }
        coalesce.scheduled = true;
        let wait = CONSOLE_STREAM_INTERVAL.saturating_sub(
            coalesce
                .last_flush
                .map(|at| at.elapsed())
                .unwrap_or(Duration::ZERO),
        );
        drop(coalesce);
        let Some(handle) = self
            .self_weak
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .upgrade()
        else {
            self.flush_console();
            return;
        };
        if tokio::runtime::Handle::try_current().is_err() {
            handle.flush_console();
            return;
        }
        tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            handle.flush_console();
        });
    }

    fn publish_now(&self, msg: LiveMessage) {
        if let Some(log) = &self.artifact_log {
            match &msg {
                LiveMessage::Frame { data, .. } => log.frame(data),
                LiveMessage::Event { event }
                    if event
                        .get("type")
                        .and_then(|v| v.as_str())
                        .is_some_and(is_console_event_type) =>
                {
                    log.console(event)
                }
                _ => {}
            }
        }
        let _ = self.tx.send(msg.clone());
        if let Ok(mut buf) = self.buffer.lock() {
            let replaced = replace_streaming_tail(&mut buf, &msg).unwrap_or(false);
            if !replaced {
                buf.push(msg);
            }
            if buf.len() > 500 {
                let drop = buf.len() - 500;
                buf.drain(0..drop);
            }
        }
    }

    pub fn set_snapshot(&self, snapshot: Value) {
        if let Ok(mut snap) = self.snapshot.lock() {
            *snap = Some(snapshot);
        }
        self.snapshot_version.send_modify(|version| *version += 1);
    }

    pub fn subscribe_snapshot_changes(&self) -> watch::Receiver<u64> {
        self.snapshot_version.subscribe()
    }

    /// The on-disk console and terminal writer, when the registry has one.
    pub fn artifact_log(&self) -> Option<&RunArtifactLog> {
        self.artifact_log.as_ref()
    }

    pub fn snapshot(&self) -> Option<Value> {
        let source = self
            .snapshot_source
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(source) = source {
            return Some(source.lock().unwrap_or_else(|e| e.into_inner()).to_value());
        }
        self.snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Serve snapshots from a live session that the caller keeps updating.
    /// Nothing is serialized until a reader asks.
    pub fn set_snapshot_source(
        &self,
        source: Arc<Mutex<crate::sessions::session_snapshot::SessionSnapshot>>,
    ) {
        *self
            .snapshot_source
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(source);
    }

    /// The live session changed; idle checkpoints wait for this to settle.
    pub fn touch_snapshot(&self) {
        self.snapshot_version.send_modify(|version| *version += 1);
    }

    pub fn publish_frame(&self, seq: u64, data: Vec<u8>) {
        self.publish(LiveMessage::Frame { seq, data });
    }

    pub fn buffered_tail(&self) -> Vec<LiveMessage> {
        self.buffer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn cancel(&self) {
        let _ = self.cancel_tx.send(true);
    }

    pub fn cancelled_rx(&self) -> watch::Receiver<bool> {
        self.cancel_tx.subscribe()
    }

    /// Keep the first non-empty model. Later reports, including a different
    /// model, do not replace it. Blank strings are not reports.
    pub fn note_reported_model(&self, model: &str) {
        let model = model.trim();
        if model.is_empty() {
            return;
        }
        let mut guard = self.reported.lock().unwrap_or_else(|err| err.into_inner());
        if guard.is_some() {
            return;
        }
        *guard = Some(model.to_string());
        drop(guard);
        let _ = self.reported_tx.send(model.to_string());
    }

    pub fn reported_model(&self) -> Option<String> {
        self.reported
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .clone()
    }

    pub fn subscribe_reported_model(&self) -> watch::Receiver<String> {
        self.reported_tx.subscribe()
    }

    /// A CLI process starts writing to this run; read its usage in `format`.
    /// Call once per process, before its output. The first format with a
    /// reader wins; a format without one leaves usage off.
    ///
    /// Publishes a snapshot right away, so a tracked run that reports nothing
    /// is still stored as tracked.
    pub fn track_usage(&self, format: UsageFormat, process: &ProcessContext) {
        let mut state = self.usage.lock().unwrap_or_else(|err| err.into_inner());
        if state.reader.is_none() {
            state.reader = reader_for(format);
        }
        let UsageState { reader, tracker } = &mut *state;
        let Some(reader) = reader.as_mut() else {
            return;
        };
        for usage in reader.start_process(process) {
            tracker.apply(usage);
        }
        self.usage_tx
            .send_replace(Some(Arc::new(tracker.snapshot())));
    }

    /// One output event from the connector. Ignored until [`Self::track_usage`].
    /// Context-window readings go out live on the run's stream; the rest is
    /// counted.
    pub fn observe_usage(&self, event: &Value) {
        let mut state = self.usage.lock().unwrap_or_else(|err| err.into_inner());
        let UsageState { reader, tracker } = &mut *state;
        let Some(reader) = reader.as_mut() else {
            return;
        };
        let mut counted = false;
        for usage in reader.read(event) {
            match usage {
                UsageEvent::ContextWindow(context) => self.publish(LiveMessage::Event {
                    event: UsageEvent::context_window_event(&context),
                }),
                usage => {
                    tracker.apply(usage);
                    counted = true;
                }
            }
        }
        if !counted {
            return;
        }
        // Sent under the lock so snapshots go out in version order.
        self.usage_tx
            .send_replace(Some(Arc::new(tracker.snapshot())));
    }

    /// `None` until usage is tracked ([`Self::track_usage`] with a readable format).
    pub fn usage_snapshot(&self) -> Option<Arc<UsageSnapshot>> {
        self.usage_tx.borrow().clone()
    }

    pub fn subscribe_usage(&self) -> watch::Receiver<Option<Arc<UsageSnapshot>>> {
        self.usage_tx.subscribe()
    }
}

#[derive(Default)]
pub struct RunStreamRegistry {
    inner: DashMap<Id, Arc<RunStreamHandle>>,
    /// `artifacts_dir` and the per-run byte cap. Without it, nothing is
    /// written while a run streams (unit tests).
    artifacts: Option<(String, u64)>,
}

impl RunStreamRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Streams registered here append their console and terminal output under
    /// `<artifacts_dir>/runs/<run_id>/` as it arrives.
    pub fn with_artifacts(artifacts_dir: impl Into<String>, max_bytes: u64) -> Self {
        Self {
            inner: DashMap::new(),
            artifacts: Some((artifacts_dir.into(), max_bytes)),
        }
    }

    pub fn register(&self, run_id: Id) -> Arc<RunStreamHandle> {
        let (tx, _) = broadcast::channel(2048);
        let (cancel_tx, _) = watch::channel(false);
        let (reported_tx, _) = watch::channel(String::new());
        let (usage_tx, _) = watch::channel(None);
        let (snapshot_version, _) = watch::channel(0);
        let (result_ready_tx, _) = watch::channel(false);
        let artifact_log = self.artifacts.as_ref().map(|(dir, max_bytes)| {
            RunArtifactLog::start(
                std::path::Path::new(dir)
                    .join("runs")
                    .join(run_id.to_string()),
                *max_bytes,
            )
        });
        let handle = Arc::new(RunStreamHandle {
            tx,
            cancel_tx,
            buffer: Arc::new(Mutex::new(Vec::new())),
            snapshot: Arc::new(Mutex::new(None)),
            snapshot_source: Mutex::new(None),
            reported: Mutex::new(None),
            reported_tx,
            usage: Mutex::new(UsageState::default()),
            usage_tx,
            artifact_log,
            snapshot_version,
            self_weak: Mutex::new(Weak::new()),
            coalesce: Mutex::new(ConsoleCoalesce::default()),
            timing: Mutex::new(StreamTiming::default()),
            result_ready_tx,
        });
        *handle.self_weak.lock().unwrap_or_else(|e| e.into_inner()) = Arc::downgrade(&handle);
        self.inner.insert(run_id, handle.clone());
        handle
    }

    pub fn get(&self, run_id: Id) -> Option<Arc<RunStreamHandle>> {
        self.inner.get(&run_id).map(|e| e.clone())
    }

    pub fn remove(&self, run_id: Id) {
        self.inner.remove(&run_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::usage::UsageStatus;

    #[tokio::test]
    async fn usage_is_read_only_after_track_usage() {
        let registry = RunStreamRegistry::new();
        let run_id = Id::new();
        let handle = registry.register(run_id);
        let event = serde_json::json!({ "kind": "request", "tokens": { "output": 4 } });
        handle.observe_usage(&event);
        assert!(handle.usage_snapshot().is_none());

        let mut rx = handle.subscribe_usage();
        // A format without a reader leaves usage off.
        let fresh = ProcessContext::default();
        handle.track_usage(UsageFormat::None, &fresh);
        assert!(handle.usage_snapshot().is_none());

        handle.track_usage(UsageFormat::Normalized, &fresh);
        // Tracked before anything is reported: a version-0 snapshot.
        let snapshot = handle.usage_snapshot().expect("tracked");
        assert_eq!(snapshot.version, 0);
        assert_eq!(snapshot.totals.status, UsageStatus::None);

        // A later format does not replace the first reader.
        handle.track_usage(UsageFormat::None, &ProcessContext::new(Some("sid"), None));
        handle.observe_usage(&event);
        handle.observe_usage(&serde_json::json!({ "type": "unrelated" }));
        let snapshot = handle.usage_snapshot().expect("snapshot");
        assert_eq!(snapshot.version, 1);
        assert_eq!(snapshot.totals.tokens.output, Some(4));
        assert!(rx.borrow_and_update().is_some());
        // The writer's receiver closes once the run's handle is gone.
        registry.remove(run_id);
        drop(handle);
        assert!(rx.changed().await.is_err());
    }

    #[tokio::test]
    async fn context_window_goes_out_live_and_is_not_counted() {
        let registry = RunStreamRegistry::new();
        let handle = registry.register(Id::new());
        let mut live = handle.subscribe();
        handle.track_usage(UsageFormat::Normalized, &ProcessContext::default());
        handle.observe_usage(&serde_json::json!({
            "kind": "contextWindow", "used": 84000, "size": 200000
        }));
        match live.recv().await.unwrap() {
            LiveMessage::Event { event } => {
                assert_eq!(event["type"], "usage.contextWindow");
                assert_eq!(event["used"], 84000);
                assert_eq!(event["size"], 200000);
            }
            other => panic!("expected an event, got {other:?}"),
        }
        // Still the version-0 snapshot: nothing to store.
        assert_eq!(handle.usage_snapshot().expect("tracked").version, 0);
    }

    #[tokio::test]
    async fn registry_broadcasts_live_messages() {
        let registry = RunStreamRegistry::new();
        let run_id = Id::new();
        let handle = registry.register(run_id);
        let mut rx = handle.subscribe();

        handle.publish(LiveMessage::Event {
            event: serde_json::json!({"type": "message.part.delta"}),
        });

        let msg = rx.recv().await.unwrap();
        assert!(matches!(msg, LiveMessage::Event { .. }));
    }

    #[tokio::test]
    async fn registry_broadcasts_frames() {
        let registry = RunStreamRegistry::new();
        let run_id = Id::new();
        let handle = registry.register(run_id);
        let mut rx = handle.subscribe();

        handle.publish_frame(0, b"hello\n".to_vec());

        let msg = rx.recv().await.unwrap();
        match msg {
            LiveMessage::Frame { data, .. } => assert_eq!(data, b"hello\n"),
            _ => panic!("expected frame"),
        }
    }

    #[test]
    fn reported_model_keeps_the_first_non_blank_value() {
        let registry = RunStreamRegistry::new();
        let handle = registry.register(Id::new());
        handle.note_reported_model("  ");
        assert_eq!(handle.reported_model(), None);
        handle.note_reported_model(" composer-2.5 ");
        handle.note_reported_model("gpt-5");
        assert_eq!(handle.reported_model().as_deref(), Some("composer-2.5"));
    }

    #[test]
    fn live_buffer_keeps_only_the_last_500_messages() {
        let registry = RunStreamRegistry::new();
        let handle = registry.register(Id::new());
        for seq in 0..600 {
            handle.publish_frame(seq, format!("line-{seq}\n").into_bytes());
        }
        let tail = handle.buffered_tail();
        assert_eq!(tail.len(), 500);
        match &tail[0] {
            LiveMessage::Frame { seq, .. } => assert_eq!(*seq, 100),
            other => panic!("expected first kept frame, got {other:?}"),
        }
        match tail.last() {
            Some(LiveMessage::Frame { seq, .. }) => assert_eq!(*seq, 599),
            other => panic!("expected last frame, got {other:?}"),
        }
    }

    #[test]
    fn streaming_console_text_replaces_the_same_block() {
        let registry = RunStreamRegistry::new();
        let handle = registry.register(Id::new());
        handle.publish(LiveMessage::Event {
            event: serde_json::json!({
                "type": "claude.console.text",
                "id": "block-1",
                "markdown": "Hel"
            }),
        });
        handle.publish(LiveMessage::Event {
            event: serde_json::json!({
                "type": "claude.console.text",
                "id": "block-1",
                "markdown": "Hello"
            }),
        });
        handle.flush_console();
        let texts: Vec<_> = handle
            .buffered_tail()
            .into_iter()
            .filter_map(|msg| match msg {
                LiveMessage::Event { event } => Some(event),
                _ => None,
            })
            .collect();
        assert_eq!(texts.len(), 1);
        assert_eq!(texts[0]["markdown"], "Hello");
        let timing = handle.stream_timing();
        assert!(timing.first_text.is_some());
        assert!(timing.last_text.is_some());
    }

    #[tokio::test]
    async fn streaming_console_text_is_grouped_within_the_interval() {
        let registry = RunStreamRegistry::new();
        let handle = registry.register(Id::new());
        let mut rx = handle.subscribe();
        handle.publish(LiveMessage::Event {
            event: serde_json::json!({
                "type": "opencode.console.text",
                "id": "t1",
                "markdown": "A"
            }),
        });
        handle.publish(LiveMessage::Event {
            event: serde_json::json!({
                "type": "opencode.console.text",
                "id": "t1",
                "markdown": "AB"
            }),
        });
        handle.publish(LiveMessage::Event {
            event: serde_json::json!({
                "type": "opencode.console.text",
                "id": "t1",
                "markdown": "ABC"
            }),
        });
        let first = rx.recv().await.expect("first");
        match first {
            LiveMessage::Event { event } => assert_eq!(event["markdown"], "A"),
            other => panic!("{other:?}"),
        }
        tokio::time::sleep(CONSOLE_STREAM_INTERVAL + Duration::from_millis(20)).await;
        let second = rx.recv().await.expect("grouped");
        match second {
            LiveMessage::Event { event } => assert_eq!(event["markdown"], "ABC"),
            other => panic!("{other:?}"),
        }
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn remove_drops_the_handle_so_ten_runs_do_not_accumulate() {
        let registry = RunStreamRegistry::new();
        let mut ids = Vec::new();
        for _ in 0..10 {
            let id = Id::new();
            let handle = registry.register(id);
            for seq in 0..80 {
                handle.publish_frame(seq, b"chunk\n".to_vec());
            }
            ids.push(id);
            registry.remove(id);
        }
        for id in ids {
            assert!(
                registry.get(id).is_none(),
                "stream {id} stayed after remove"
            );
        }
    }
}
