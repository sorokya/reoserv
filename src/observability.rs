use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use tracing::{
    Level, Metadata, Subscriber,
    field::{Field, Visit},
    span,
};
use tracing_subscriber::{
    EnvFilter,
    filter::{LevelFilter, filter_fn},
    fmt::{self, time::ChronoLocal},
    layer::{Layer, SubscriberExt},
    registry::LookupSpan,
    util::SubscriberInitExt,
};

/// Configure the global tracing subscriber as a layered registry:
///
/// - a `fmt` layer for human-readable logs, filtered by `RUST_LOG`
/// - a [`SlowSpanLayer`] that warns when an application span overruns `SLOW_SPAN_MS`
pub fn init_tracing() {
    if std::env::var("RUST_LOG").is_err() {
        // SAFETY: called once at startup, before any other thread reads it.
        unsafe { std::env::set_var("RUST_LOG", "info") }
    }

    let env_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    let fmt_layer = fmt::layer()
        .with_timer(ChronoLocal::new(String::from("%Y-%m-%d %I:%M:%S%.3f %p")))
        .with_target(true)
        .with_filter(env_filter);

    tracing_subscriber::registry()
        .with(fmt_layer)
        .with(SlowSpanLayer::from_env().with_application_span_filter())
        .init();
}

/// Matches only the application spans [`SlowSpanLayer`] should time.
///
/// The target of a span created by `#[tracing::instrument]` or the `span!`
/// macros is the module path, e.g. `reoserv::player::player::tick`. Any other
/// target (tokio's `runtime.*`/`tokio*` spans, other crates, …) is rejected at
/// callsite registration, so it is never dispatched to the layer at all.
/// Events are rejected too — the layer only times spans — as is anything above
/// `DEBUG`, which keeps the registry's max level hint at `DEBUG` when the `fmt`
/// filter is at `info` (so `trace!` callsites remain statically disabled).
fn is_application_span(metadata: &Metadata<'_>) -> bool {
    metadata.is_span()
        && metadata.target().starts_with("reoserv")
        && *metadata.level() <= Level::DEBUG
}

/// Emits a warning for any span whose lifetime exceeds `threshold`.
///
/// Override the default (100 ms) at runtime with the `SLOW_SPAN_MS`
/// environment variable.
///
/// The layer is normally combined with [`is_application_span`] so that only
/// spans emitted by this crate are timed; everything else (tokio's runtime
/// spans, other crates, and events) is rejected at callsite registration. The
/// per-actor task-root spans ([`LONG_LIVED_SPAN_NAMES`]) are excluded, since
/// they are expected to live far longer than any reasonable threshold.
pub struct SlowSpanLayer {
    threshold: Duration,
    start_times: Mutex<HashMap<span::Id, Instant>>,
    fields: Mutex<HashMap<span::Id, Vec<(String, String)>>>,
}

impl SlowSpanLayer {
    pub fn new(threshold: Duration) -> Self {
        Self {
            threshold,
            start_times: Mutex::new(HashMap::new()),
            fields: Mutex::new(HashMap::new()),
        }
    }

    pub fn from_env() -> Self {
        let threshold = std::env::var("SLOW_SPAN_MS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .map(Duration::from_millis)
            .unwrap_or_else(|| Duration::from_millis(100));
        Self::new(threshold)
    }

    /// Restricts this layer to application spans (see [`is_application_span`]).
    ///
    /// Non-matching callsites are registered with `Interest::never()`, so they
    /// are never dispatched, and the filter's `DEBUG` max level hint keeps the
    /// registry from enabling `trace!` callsites unless the `fmt` filter asks
    /// for them.
    fn with_application_span_filter<S>(self) -> impl Layer<S>
    where
        S: Subscriber + for<'lookup> LookupSpan<'lookup>,
    {
        self.with_filter(filter_fn(is_application_span).with_max_level_hint(LevelFilter::DEBUG))
    }
}

/// Names of the per-actor task-root spans (`#[tracing::instrument(name = "...")]`
/// on `run_world`/`run_map`/`run_db`) that wrap an actor's entire `rx.recv()`
/// loop for the lifetime of the process. Their "duration" is meaningless for
/// slow-span detection — they're expected to run for hours or days — so they're
/// excluded rather than reported as one giant slow span whenever the actor
/// finally shuts down.
const LONG_LIVED_SPAN_NAMES: &[&str] = &["world", "map", "db", "player_session"];

/// Records span fields as plain `name=value` pairs.
///
/// The `fmt` layer's own `FormattedFields` extension bakes in ANSI color
/// codes (dim/italic styling for field names) whenever ANSI is enabled, which
/// then shows up as literal escape sequences in the slow-span warning
/// whenever that warning's output isn't a real terminal (a log file, `docker
/// logs`, journald, etc.). Collecting fields ourselves, independent of the
/// `fmt` layer's rendering, avoids that.
#[derive(Default)]
struct PlainFieldVisitor {
    fields: Vec<(String, String)>,
}

impl PlainFieldVisitor {
    fn set(&mut self, field: &Field, value: String) {
        match self
            .fields
            .iter_mut()
            .find(|(name, _)| name == field.name())
        {
            Some(existing) => existing.1 = value,
            None => self.fields.push((field.name().to_owned(), value)),
        }
    }

    fn into_string(self) -> String {
        self.fields
            .into_iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

impl Visit for PlainFieldVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.set(field, format!("{value:?}"));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.set(field, value.to_owned());
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.set(field, value.to_string());
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.set(field, value.to_string());
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.set(field, value.to_string());
    }
}

impl<S> Layer<S> for SlowSpanLayer
where
    S: Subscriber + for<'lookup> LookupSpan<'lookup>,
{
    fn on_new_span(
        &self,
        attrs: &span::Attributes<'_>,
        id: &span::Id,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        // `is_application_span` already rejects non-`reoserv` targets (tokio's
        // runtime spans included) at callsite registration, so anything that
        // reaches this point is an application span.
        if LONG_LIVED_SPAN_NAMES.contains(&attrs.metadata().name()) {
            return;
        }

        let mut visitor = PlainFieldVisitor::default();
        attrs.record(&mut visitor);
        self.fields
            .lock()
            .unwrap()
            .insert(id.clone(), visitor.fields);

        self.start_times
            .lock()
            .unwrap()
            .insert(id.clone(), Instant::now());
    }

    fn on_record(
        &self,
        id: &span::Id,
        values: &span::Record<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        // Only spans we're actually tracking (i.e. not one of the long-lived
        // excluded ones above) have an entry here.
        if let Some(existing) = self.fields.lock().unwrap().get_mut(id) {
            let mut visitor = PlainFieldVisitor {
                fields: std::mem::take(existing),
            };
            values.record(&mut visitor);
            *existing = visitor.fields;
        }
    }

    fn on_close(&self, id: span::Id, ctx: tracing_subscriber::layer::Context<'_, S>) {
        let fields = self.fields.lock().unwrap().remove(&id);

        let Some(started) = self.start_times.lock().unwrap().remove(&id) else {
            return;
        };

        let elapsed = started.elapsed();
        if elapsed < self.threshold {
            return;
        }

        let name = ctx
            .span(&id)
            .map(|span| span.metadata().name().to_owned())
            .unwrap_or_else(|| String::from("unknown"));
        let fields = fields
            .map(|fields| PlainFieldVisitor { fields }.into_string())
            .unwrap_or_default();

        let message = format!(
            "slow span '{}' took {:?}{}",
            name,
            elapsed,
            if fields.is_empty() {
                String::new()
            } else {
                format!(" ({})", fields)
            }
        );

        tracing::warn!(target: "reoserv::slow_span", "{}", message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io,
        sync::{Arc, Mutex},
    };
    use tracing::{
        callsite::{Callsite, Identifier},
        field::FieldSet,
        metadata::Kind,
        subscriber::Interest,
    };

    /// Minimal callsite used only to attach a `FieldSet` to test metadata.
    struct DummyCallsite;

    impl Callsite for DummyCallsite {
        fn set_interest(&self, _: Interest) {}

        fn metadata(&self) -> &Metadata<'_> {
            unreachable!("dummy callsite metadata is never used")
        }
    }

    static DUMMY_CALLSITE: DummyCallsite = DummyCallsite;

    #[derive(Clone)]
    struct TestWriter(Arc<Mutex<Vec<u8>>>);

    impl io::Write for TestWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn capture_with(
        threshold: Duration,
    ) -> (
        Arc<Mutex<Vec<u8>>>,
        impl tracing::Subscriber + Send + Sync + 'static,
    ) {
        capture_with_ansi(threshold, false)
    }

    fn capture_with_ansi(
        threshold: Duration,
        ansi: bool,
    ) -> (
        Arc<Mutex<Vec<u8>>>,
        impl tracing::Subscriber + Send + Sync + 'static,
    ) {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let writer = TestWriter(buf.clone());

        let subscriber = tracing_subscriber::registry()
            .with(
                tracing_subscriber::fmt::layer()
                    .with_writer(move || writer.clone())
                    .with_target(false)
                    .with_ansi(ansi),
            )
            .with(SlowSpanLayer::new(threshold).with_application_span_filter());

        (buf, subscriber)
    }

    #[test]
    fn slow_span_emits_warning_when_over_threshold() {
        let (buf, subscriber) = capture_with(Duration::from_millis(0));

        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::info_span!("test_span");
            let _enter = span.enter();
            std::thread::sleep(Duration::from_millis(5));
        });

        let output = String::from_utf8(buf.lock().unwrap().clone()).unwrap();
        assert!(
            output.contains("slow span"),
            "expected slow-span warning, got: {output}"
        );
    }

    #[test]
    fn slow_span_silent_when_under_threshold() {
        let (buf, subscriber) = capture_with(Duration::from_secs(3600));

        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::info_span!("test_span");
            let _enter = span.enter();
        });

        let output = String::from_utf8(buf.lock().unwrap().clone()).unwrap();
        assert!(
            !output.contains("slow span"),
            "unexpected slow-span warning: {output}"
        );
    }

    #[test]
    fn ignores_tokio_runtime_spans() {
        let (buf, subscriber) = capture_with(Duration::from_millis(0));

        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::info_span!(target: "runtime", "resource.async_op");
            let _enter = span.enter();
            std::thread::sleep(Duration::from_millis(5));
        });

        let output = String::from_utf8(buf.lock().unwrap().clone()).unwrap();
        assert!(
            !output.contains("slow span"),
            "tokio runtime spans should be ignored, got: {output}"
        );
    }

    #[test]
    fn filter_rejects_trace_events_and_foreign_targets() {
        fn metadata(target: &'static str, level: Level, kind: Kind) -> Metadata<'static> {
            Metadata::new(
                "test",
                target,
                level,
                None,
                None,
                None,
                FieldSet::new(&[], Identifier(&DUMMY_CALLSITE)),
                kind,
            )
        }

        // A `trace!` event is never a slow-span candidate, even from this crate.
        assert!(!is_application_span(&metadata(
            "reoserv::player::packet_bus",
            Level::TRACE,
            Kind::EVENT,
        )));
        // Trace-level spans are statically disabled at the default log level.
        assert!(!is_application_span(&metadata(
            "reoserv::player::player::tick",
            Level::TRACE,
            Kind::SPAN,
        )));
        // Foreign targets (e.g. tokio) are rejected regardless of level.
        assert!(!is_application_span(&metadata(
            "runtime.resource.async_op",
            Level::DEBUG,
            Kind::SPAN,
        )));
        assert!(!is_application_span(&metadata(
            "tokio::task",
            Level::INFO,
            Kind::SPAN,
        )));
        // Application spans at DEBUG and above are accepted.
        assert!(is_application_span(&metadata(
            "reoserv::player::player::tick",
            Level::DEBUG,
            Kind::SPAN,
        )));
        assert!(is_application_span(&metadata(
            "reoserv::map::map::events::act_npcs",
            Level::INFO,
            Kind::SPAN,
        )));
    }

    #[test]
    fn ignores_slow_trace_spans() {
        let (buf, subscriber) = capture_with(Duration::from_millis(0));

        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::trace_span!("trace_span");
            let _enter = span.enter();
            std::thread::sleep(Duration::from_millis(5));
        });

        let output = String::from_utf8(buf.lock().unwrap().clone()).unwrap();
        assert!(
            !output.contains("slow span"),
            "trace-level spans should be statically disabled, got: {output}"
        );
    }

    #[test]
    fn max_level_hint_stays_at_debug_with_info_rust_log() {
        let subscriber = tracing_subscriber::registry()
            .with(
                tracing_subscriber::fmt::layer()
                    .with_writer(io::sink)
                    .with_filter(EnvFilter::new("info")),
            )
            .with(SlowSpanLayer::new(Duration::from_secs(60)).with_application_span_filter());

        assert_eq!(subscriber.max_level_hint(), Some(LevelFilter::DEBUG));
    }

    #[test]
    fn ignores_actor_task_root_spans() {
        let (buf, subscriber) = capture_with(Duration::from_millis(0));

        tracing::subscriber::with_default(subscriber, || {
            for span in [
                tracing::info_span!("world"),
                tracing::info_span!("map"),
                tracing::info_span!("db"),
            ] {
                let _enter = span.enter();
                std::thread::sleep(Duration::from_millis(5));
            }
        });

        let output = String::from_utf8(buf.lock().unwrap().clone()).unwrap();
        assert!(
            !output.contains("slow span"),
            "actor task-root spans should be ignored, got: {output}"
        );
    }

    #[test]
    fn slow_span_fields_are_plain_text_even_with_ansi_enabled() {
        let (buf, subscriber) = capture_with_ansi(Duration::from_millis(0), true);

        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::info_span!("packet", family = "Login", action = "Request");
            let _enter = span.enter();
            std::thread::sleep(Duration::from_millis(5));
        });

        let output = String::from_utf8(buf.lock().unwrap().clone()).unwrap();
        // The fmt layer still colors its own timestamp/level, but the
        // `(field=value ...)` segment we build ourselves must be plain text —
        // that's the part that used to leak literal escape codes.
        assert!(
            output.contains("(family=Login action=Request)"),
            "expected plain-text fields with no ANSI escapes, got: {output:?}"
        );
    }

    #[test]
    fn slow_span_fields_reflect_late_record_calls() {
        let (buf, subscriber) = capture_with(Duration::from_millis(0));

        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::info_span!("test_span", character_name = tracing::field::Empty);
            let _enter = span.enter();
            span.record("character_name", "Bob");
            std::thread::sleep(Duration::from_millis(5));
        });

        let output = String::from_utf8(buf.lock().unwrap().clone()).unwrap();
        assert!(
            output.contains("character_name=Bob"),
            "expected recorded field to appear in slow-span message, got: {output}"
        );
    }
}
