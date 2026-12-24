//! Host-owned cumulative counters. Only snapshots cross the wire / journal boundary;
//! in particular an Instant is never reconstructed from a wall clock.
mod ledger;
mod prefix;
pub use ledger::{UsageRow, usage_since};
pub use prefix::{PrefixReport, clear_prefix, recent_prefix};
pub(crate) use prefix::{Probe, checkpoint};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Metrics {
    pub session: SessionMetrics,
    pub context: Option<ContextMetrics>,
    pub mean_ttft_us: Option<u64>,
    pub mean_tps: Option<f64>,
    pub hit_rate: Option<f64>,
    pub uncached: Option<u64>,
}
impl Metrics {
    pub(crate) fn new(session: SessionMetrics, context: Option<ContextMetrics>) -> Self {
        Self {
            mean_ttft_us: session.ttft(),
            mean_tps: session.tps(),
            hit_rate: session.usage.rate(),
            uncached: session.usage.uncached(),
            session,
            context,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContextMetrics {
    pub used: u64,
    pub window: Option<u64>,
    pub percent: Option<f64>,
    pub system: u64,
    pub tools: u64,
    pub messages: u64,
    pub other: u64,
    pub estimated: bool,
    pub measured_tools: bool,
    pub measured_messages: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionMetrics {
    pub partial: bool,
    pub turns: u64,
    pub active_us: u64,
    pub model_us: u64,
    pub tools_us: u64,
    pub ttft_us: u64,
    pub ttft_samples: u64,
    pub generation_us: u64,
    pub generation_tokens: f64,
    pub estimated_tps: bool,
    pub usage: Usage,
}

impl SessionMetrics {
    pub fn ttft(&self) -> Option<u64> {
        self.ttft_us.checked_div(self.ttft_samples)
    }
    pub fn tps(&self) -> Option<f64> {
        if self.generation_us == 0 {
            return None;
        }
        Some(self.generation_tokens * 1e6 / self.generation_us as f64)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    pub total: u64,
    pub input: u64,
    pub cached: u64,
    pub output: u64,
    pub samples: u64,
    pub output_samples: u64,
    pub missing_cache: bool,
    pub partial: bool,
}
pub fn cache_rate(input: Option<u64>, cached: Option<u64>) -> Option<f64> {
    input
        .zip(cached)
        .filter(|&(n, h)| n > 0 && h <= n)
        .map(|(n, h)| h as f64 * 100. / n as f64)
}
impl Usage {
    pub fn rate(&self) -> Option<f64> {
        cache_rate(
            Some(self.input),
            (!self.missing_cache).then_some(self.cached),
        )
    }
    pub fn uncached(&self) -> Option<u64> {
        (!self.missing_cache && self.samples > 0).then(|| self.input - self.cached)
    }
    fn add(&mut self, u: Report) {
        let Some(total) = u.total else {
            self.partial = true;
            return;
        };
        self.samples += 1;
        self.total = self.total.saturating_add(total);
        self.partial |= u.input.is_none() || u.output.is_none();
        if let Some(n) = u.output {
            self.output_samples += 1;
            self.output = self.output.saturating_add(n);
        }
        let input = u.input.unwrap_or_default();
        self.input = self.input.saturating_add(input);
        if let Some(hit) = u.cached.filter(|v| *v <= input) {
            self.cached = self.cached.saturating_add(hit);
        } else if input > 0 || u.input.is_none() {
            self.missing_cache = true;
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Report {
    total: Option<u64>,
    input: Option<u64>,
    output: Option<u64>,
    cached: Option<u64>,
    written: Option<u64>,
}
impl Report {
    fn read(v: &Value) -> Self {
        let input = v["input"].as_u64();
        let output = v["output"].as_u64();
        Self {
            total: input
                .zip(output)
                .map(|(i, o)| i.saturating_add(o))
                .or_else(|| v["total"].as_u64()),
            input,
            output,
            cached: v["cached"].as_u64(),
            written: v["raw"]["cache_creation_input_tokens"].as_u64(),
        }
    }
}

fn micros(start: Instant, end: Instant) -> u64 {
    end.saturating_duration_since(start).as_micros() as u64
}

// All frames decoded from one network read have the same receipt timestamp.
// Do not time parsing, duplicate terminal items, or tokens already in batch one.
#[derive(Default)]
struct Stream {
    first: Option<Instant>,
    last: Option<Instant>,
    first_weight: u64,
    weight: u64,
    report: Report,
    visible_tokens: Option<u64>,
}
impl Stream {
    fn observe(&mut self, at: Instant, weight: u64) {
        if weight <= self.weight {
            return;
        }
        if *self.first.get_or_insert(at) == at {
            self.first_weight = weight;
        }
        self.last = Some(at);
        self.weight = weight;
    }
    fn include(&self, totals: &mut SessionMetrics, start: Instant, finished: bool) {
        if finished || self.report.total.is_some() {
            totals.usage.add(self.report);
        }
        let (Some(first), Some(last)) = (self.first, self.last) else {
            return;
        };
        totals.ttft_samples += 1;
        totals.ttft_us += micros(start, first);
        let us = micros(first, last);
        // Sub-10ms bursts are commonly buffered deliveries, not a measurable rate.
        if us < 10_000 {
            return;
        }
        let later = (self.weight - self.first_weight) as f64;
        // No supported stream supplies per-delta token IDs. Scale by reported output
        // only for fully visible streams, never by hidden Responses reasoning.
        let estimate = self.weight as f64 / 6.;
        let tokens = match self.visible_tokens {
            Some(0) => return,
            Some(n) => n as f64,
            // Reported output is an upper bound, not necessarily observable output.
            None => self
                .report
                .output
                .filter(|&n| n > 0)
                .map_or(estimate, |n| estimate.min(n as f64)),
        } * later
            / self.weight as f64;
        totals.generation_tokens += tokens;
        totals.generation_us += us;
        totals.estimated_tps = true;
    }
}

#[derive(Default)]
struct Clock {
    totals: SessionMetrics,
    active: Option<Instant>,
    model: Option<(Instant, Stream)>,
    tools: usize,
    tool_start: Option<Instant>,
}
impl Clock {
    fn pause(&mut self, at: Instant) {
        if let Some(start) = self.active.take() {
            self.totals.active_us += micros(start, at);
        }
        if let Some(start) = self.tool_start.take() {
            self.totals.tools_us += micros(start, at);
        }
    }
    fn resume(&mut self, at: Instant) {
        self.active.get_or_insert(at);
        if self.tools > 0 {
            self.tool_start.get_or_insert(at);
        }
    }
    fn snapshot(&self, now: Instant) -> SessionMetrics {
        let mut t = self.totals;
        if let Some(s) = self.active {
            t.active_us += micros(s, now);
        }
        if let Some(s) = self.tool_start {
            t.tools_us += micros(s, now);
        }
        if let Some((s, stream)) = &self.model {
            t.model_us += micros(*s, now);
            stream.include(&mut t, *s, false);
        }
        t
    }
}

#[derive(Default, Clone)]
pub(crate) struct Meter(Arc<Mutex<Clock>>);
impl Meter {
    fn lock(&self) -> MutexGuard<'_, Clock> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn snapshot(&self) -> SessionMetrics {
        self.lock().snapshot(Instant::now())
    }
    pub fn restore(&self, t: SessionMetrics) {
        self.lock().totals = t;
    }
    pub fn legacy(&self, e: &crate::Entry) {
        let mut clock = self.lock();
        let t = &mut clock.totals;
        t.partial = true;
        if matches!(e.kind.as_str(), "assistant" | "summary") {
            let mut u = Report::read(&e.data["usage"]);
            if u.total == Some(0) || u.total.is_none() {
                u.total = e.data["tokens"].as_u64().filter(|n| *n > 0);
            }
            t.usage.add(u);
        }
    }
    pub fn begin(&self) {
        let mut c = self.lock();
        c.totals.turns += 1;
        c.resume(Instant::now());
    }
    pub fn pause(&self) {
        self.lock().pause(Instant::now());
    }
    pub fn resume(&self) {
        self.lock().resume(Instant::now());
    }
    pub fn tool(&self) -> Tool {
        let mut c = self.lock();
        c.tools += 1;
        c.tool_start.get_or_insert_with(Instant::now);
        Tool(self.clone())
    }
    pub fn request(&self, probe: Option<Probe>) -> Attempt<'_> {
        self.lock().model = Some((Instant::now(), Stream::default()));
        Attempt {
            meter: self,
            probe,
            row: None,
        }
    }
}
pub(crate) struct Tool(Meter);
impl Drop for Tool {
    fn drop(&mut self) {
        let mut c = self.0.lock();
        c.tools -= 1;
        if c.tools == 0
            && let Some(s) = c.tool_start.take()
        {
            c.totals.tools_us += micros(s, Instant::now());
        }
    }
}
// Drop runs even when select! cancels a send or an unfinished stream.
pub(crate) struct Attempt<'a> {
    meter: &'a Meter,
    pub probe: Option<Probe>,
    pub row: Option<UsageRow>,
}
impl Attempt<'_> {
    pub fn observe(&self, at: Instant, weight: u64, usage: &Value, visible_tokens: Option<u64>) {
        let mut c = self.meter.lock();
        let (_, stream) = c.model.as_mut().unwrap();
        stream.observe(at, weight);
        if usage.is_object() {
            stream.report = Report::read(usage);
            stream.visible_tokens = visible_tokens;
        }
    }
}
impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        let mut c = self.meter.lock();
        let (start, stream) = c.model.take().unwrap();
        c.totals.model_us += micros(start, Instant::now());
        stream.include(&mut c.totals, start, true);
        drop(c);
        let prefix = self
            .probe
            .take()
            .and_then(|probe| probe.finish(stream.report));
        if let Some(mut row) = self.row.take() {
            if let Some(p) = prefix {
                row.kind = p.reason;
                row.stable_percent = p.stable_percent;
            }
            row.input = stream.report.input;
            row.output = stream.report.output;
            row.cached = stream.report.cached;
            row.written = stream.report.written;
            row.record();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn ssh_fraction_survives_checkpoint_and_wire_round_trip() {
        let t = SessionMetrics {
            generation_us: 247_028,
            generation_tokens: 20. * 73. / 77.,
            ..Default::default()
        };
        let json = serde_json::to_vec(&t).unwrap();
        let restored: SessionMetrics = serde_json::from_slice(&json).unwrap();
        assert_eq!(t, restored);
        assert_eq!(t.tps(), restored.tps());
    }
    #[test]
    fn coalesced_first_batch_and_weighted_generation() {
        let mut totals = SessionMetrics::default();
        let start = Instant::now();
        let mut a = Stream::default();
        a.observe(start, 0); // metadata
        a.include(&mut totals, start, true);
        assert_eq!(totals.ttft(), None);
        let first = start + Duration::from_millis(200);
        a.observe(first, 6);
        a.observe(first, 24);
        a.observe(first + Duration::from_secs(1), 84);
        a.observe(first + Duration::from_secs(9), 84); // terminal echo
        a.include(&mut totals, start, true);
        assert_eq!(totals.tps(), Some(10.));
        let mut b = Stream {
            visible_tokens: Some(90),
            ..Default::default()
        };
        b.observe(start, 12);
        b.observe(start + Duration::from_secs(3), 36);
        b.include(&mut totals, start, true);
        assert_eq!(totals.tps(), Some(17.5)); // (10+60)/(1+3)
        assert_eq!(totals.ttft(), Some(100_000));
        assert!(totals.estimated_tps);
    }
    #[test]
    fn overlapping_tools_and_user_wait_freeze() {
        let meter = Meter::default();
        meter.begin();
        let a = meter.tool();
        let start = meter.lock().tool_start.unwrap();
        let b = meter.tool();
        drop(a);
        let at = start + Duration::from_secs(1);
        meter.lock().pause(at);
        let frozen = meter.snapshot();
        assert_eq!(frozen.tools_us, 1_000_000);
        let resume = at + Duration::from_secs(20);
        assert_eq!(frozen, meter.lock().snapshot(resume));
        meter.lock().resume(resume);
        meter.lock().pause(resume + Duration::from_secs(2));
        drop(b);
        let done = meter.snapshot();
        assert_eq!(done.tools_us, 3_000_000);
        assert_eq!(done.active_us - frozen.active_us, 2_000_000);
    }
    #[test]
    fn rates_require_known_cache_and_weight_by_input() {
        let mut u = Usage::default();
        assert_eq!(u.rate(), None);
        for (input, cached) in [(10, 0), (90, 90)] {
            u.add(Report::read(
                &serde_json::json!({"input":input,"cached":cached,"output":2}),
            ));
        }
        assert_eq!(u.rate(), Some(90.));
        assert_eq!(u.total, 104);
        assert_eq!(u.uncached(), Some(10));
        u.add(Report::read(&serde_json::json!({"input":10,"output":2})));
        assert_eq!(u.rate(), None);
        assert_eq!(u.uncached(), None);
    }
}
