//! One filtered projection drives every card, distribution, and request list.
use chrono::{DateTime, Days, Local, NaiveDate, Timelike};
use cosmos_agent::metrics::{UsageRow, cache_rate};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Clone, Debug)]
pub(super) struct Totals {
    pub requests: u64,
    pub missing: u64,
    pub partial: u64,
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cached: Option<u64>,
    uncached: Option<u64>,
    measured: u64,
    hits: u64,
}

fn add(sum: &mut Option<u64>, n: Option<u64>) {
    if let Some(n) = n {
        *sum = Some(sum.unwrap_or_default().saturating_add(n));
    }
}
impl Totals {
    fn push(&mut self, r: &UsageRow) {
        self.requests += 1;
        if r.input.is_none() && r.output.is_none() && r.cached.is_none() && r.uncached.is_none() {
            self.missing += 1;
        } else if r.input.is_none()
            || r.output.is_none()
            || r.cached.is_none()
            || r.uncached.is_none()
        {
            self.partial += 1;
        }
        add(&mut self.input, r.input);
        add(&mut self.output, r.output);
        add(&mut self.cached, r.cached);
        add(&mut self.uncached, r.uncached);
        // Never include input from providers that do not report cache reads.
        if let Some((n, h)) = r.input.zip(r.cached).filter(|(n, h)| h <= n) {
            self.measured = self.measured.saturating_add(n);
            self.hits = self.hits.saturating_add(h);
        }
    }
    pub fn rate(&self) -> Option<f64> {
        cache_rate(Some(self.measured), Some(self.hits))
    }
    pub fn score(&self, requests: bool) -> Option<u64> {
        if requests {
            return Some(self.requests);
        }
        let mut tokens = self.input;
        add(&mut tokens, self.output);
        tokens
    }
    pub fn series(&self) -> [Option<u64>; 3] {
        [self.cached, self.uncached, self.output]
    }
}

#[derive(Default)]
pub(super) struct Model {
    pub total: Totals,
    pub groups: BTreeMap<(String, String), Totals>,
}

#[derive(Clone)]
pub(super) struct Filter {
    pub source: &'static str,
    pub days: usize,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub by_requests: bool,
}
impl Default for Filter {
    fn default() -> Self {
        Self {
            source: "",
            days: 7,
            model: None,
            provider: None,
            by_requests: false,
        }
    }
}

#[derive(Default)]
pub(super) struct Report {
    pub ids: Vec<usize>,
    pub total: Totals,
    pub buckets: Vec<(String, Totals)>,
    pub models: Vec<(String, Model)>,
    pub types: BTreeSet<String>,
}
impl Report {
    pub fn build(rows: &[UsageRow], today: NaiveDate, f: &Filter) -> Self {
        let hours = f.days == 1;
        let len = if hours { 24 } else { f.days };
        let buckets = (0..len)
            .map(|i| {
                let label = if hours {
                    format!("{i:02}:00")
                } else {
                    (today - Days::new((len - i - 1) as u64))
                        .format("%-m/%-d")
                        .to_string()
                };
                (label, Totals::default())
            })
            .collect();
        let mut result = Self {
            buckets,
            ..Default::default()
        };
        let mut models = BTreeMap::<&str, Model>::new();
        for (id, r) in rows.iter().enumerate() {
            if (!f.source.is_empty() && r.source != f.source)
                || f.model.as_ref().is_some_and(|s| s != &r.model)
                || f.provider.as_ref().is_some_and(|s| s != &r.provider)
            {
                continue;
            }
            let Some(time) = DateTime::from_timestamp_millis(r.at).map(|t| t.with_timezone(&Local))
            else {
                continue;
            };
            // Calendar dates, not multiples of 24h: local days may cross DST.
            let age = (today - time.date_naive()).num_days();
            if age < 0 || age >= f.days as i64 {
                continue;
            }
            let i = if hours {
                time.hour() as usize
            } else {
                len - 1 - age as usize
            };
            result.buckets[i].1.push(r);
            result.total.push(r);
            result.ids.push(id);
            result.types.insert(r.kind.clone());
            let model = models.entry(&r.model).or_default();
            model.total.push(r);
            model
                .groups
                .entry((r.provider.clone(), r.config.clone()))
                .or_default()
                .push(r);
        }
        result.models = models.into_iter().map(|(s, m)| (s.to_owned(), m)).collect();
        result.sort(f.by_requests);
        result
    }
    pub fn sort(&mut self, by_requests: bool) {
        self.models.sort_by(|(a, x), (b, y)| {
            y.total
                .score(by_requests)
                .cmp(&x.total.score(by_requests))
                .then(a.cmp(b))
        });
    }
}

// The ledger is newest-first, including ties. Preserve expansion when new
// requests arrive by counting **backwards** within each millisecond. Using
// the timestamp alone would conflate simultaneous requests from two agents.
pub(super) fn refreshed_index(old: &[UsageRow], rows: &[UsageRow], id: usize) -> Option<usize> {
    let before = old.get(id)?;
    let ordinal = old.partition_point(|r| r.at >= before.at) - id;
    let next = rows
        .partition_point(|r| r.at >= before.at)
        .checked_sub(ordinal)?;
    let after = rows.get(next)?;
    (after.at == before.at
        && after.source == before.source
        && after.model == before.model
        && after.provider == before.provider
        && after.config == before.config
        && after.kind == before.kind)
        .then_some(next)
}

#[cfg(test)]
mod tests {
    use super::{Filter, Report, refreshed_index};
    use chrono::{Days, Local, NaiveDate, TimeZone};
    use cosmos_agent::metrics::UsageRow;
    use std::prelude::v1::test;

    fn row(age: u64, input: u64, cached: u64) -> UsageRow {
        let day = today() - Days::new(age);
        UsageRow {
            at: Local
                .from_local_datetime(&day.and_hms_opt(13, 35, 0).unwrap())
                .earliest()
                .unwrap()
                .timestamp_millis(),
            source: "cosmos".into(),
            model: "a".into(),
            provider: "p".into(),
            config: "default".into(),
            kind: "append".into(),
            input: Some(input),
            cached: Some(cached),
            uncached: Some(input - cached),
            written: Some(input - cached),
            output: Some(5),
            stable_percent: Some(98.),
        }
    }
    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 1, 5).unwrap()
    }
    #[test]
    fn weighted_only_over_measured_pairs_and_no_double_counting() {
        let mut partial = row(0, 1000, 0);
        partial.cached = None;
        partial.uncached = None;
        let rows = [
            row(0, 100, 90),
            row(0, 900, 10),
            partial,
            UsageRow {
                at: row(0, 0, 0).at,
                ..Default::default()
            },
        ];
        let result = Report::build(&rows, today(), &Filter::default());
        let t = &result.total;
        assert_eq!((t.requests, t.partial, t.missing), (4, 1, 1));
        assert_eq!(t.rate(), Some(10.));
        assert_eq!(t.series(), [Some(100), Some(900), Some(15)]);
        assert_eq!(t.score(false), Some(2015));
        assert_eq!(result.buckets[6].1.rate(), t.rate());
        assert_eq!(result.models[0].1.total.rate(), t.rate());
        assert_eq!(
            result.models[0].1.groups.values().next().unwrap().rate(),
            t.rate()
        );
        let missing = &result.models[1].1.total;
        assert_eq!(missing.rate(), None);
        assert_eq!(missing.score(false), None);
        assert_eq!(missing.series(), [None; 3]);
        assert_eq!(missing.score(true), Some(1));
    }
    #[test]
    fn reported_zero_is_not_missing_and_no_denominator_is_not_a_miss() {
        let mut zero = row(0, 0, 0);
        zero.output = Some(0);
        let result = Report::build(&[zero], today(), &Filter::default());
        let t = result.total;
        assert_eq!((t.requests, t.missing, t.partial), (1, 0, 0));
        assert_eq!(t.score(false), Some(0));
        assert_eq!(t.series(), [Some(0); 3]);
        assert_eq!(t.rate(), None);
    }
    #[test]
    fn refresh_does_not_merge_ties_or_attach_old_details_to_a_different_request() {
        let old = [row(1, 10, 0), row(1, 15, 1), row(2, 10, 0)];
        let new = [row(0, 1, 0), row(1, 30, 1), old[0].clone(), old[1].clone()];
        assert_eq!(refreshed_index(&old, &new, 0), Some(2));
        assert_eq!(refreshed_index(&old, &new, 1), Some(3));
        assert_eq!(refreshed_index(&old, &new, 2), None);
    }
    #[test]
    fn local_days_cross_the_year_and_today_has_hourly_buckets() {
        let rows = [0, 0, 6, 7, 29, 30].map(|age| row(age, 1, 0));
        for (days, len, n) in [(1, 24, 2), (7, 7, 3), (30, 30, 5)] {
            let result = Report::build(
                &rows,
                today(),
                &Filter {
                    days,
                    ..Default::default()
                },
            );
            assert_eq!(result.buckets.len(), len);
            assert_eq!(result.ids.len(), n);
            assert_eq!(
                result.buckets.iter().map(|(_, t)| t.requests).sum::<u64>(),
                n as u64
            );
            if days == 1 {
                assert_eq!(result.buckets[13].0, "13:00");
                assert_eq!(result.buckets[13].1.requests, 2);
            }
            if days == 7 {
                assert_eq!(result.buckets[0].0, "12/30");
                assert_eq!(result.buckets[6].0, "1/5");
            }
        }
    }
    #[test]
    fn composite_filters_and_provider_configuration_groups_share_the_same_population() {
        let mut rows = [row(0, 5, 0), row(1, 5, 2), row(2, 5, 1), row(3, 500, 400)];
        rows[0].source = "memory".into();
        rows[0].config = "other".into();
        rows[1].source = "coding".into();
        rows[1].provider = "q".into();
        rows[3].model = "b".into();
        let mut result = Report::build(&rows, today(), &Filter::default());
        assert_eq!(result.models[0].0, "b");
        result.sort(true);
        assert_eq!(result.models[0].0, "a");
        assert_eq!(result.models[0].1.groups.len(), 3);
        let mut f = Filter {
            model: Some("a".into()),
            provider: Some("p".into()),
            ..Default::default()
        };
        assert_eq!(Report::build(&rows, today(), &f).ids, vec![0, 2]);
        f.source = "memory";
        let result = Report::build(&rows, today(), &f);
        assert_eq!(result.ids, vec![0]);
        assert_eq!(result.total.rate(), Some(0.));
        f.source = "coding";
        assert!(Report::build(&rows, today(), &f).ids.is_empty());
    }
}
