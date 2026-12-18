//! Local inspector index. No results or task content are copied out of the Host snapshot.
use super::*;
use cosmos_agent::Task as Receipt;
use std::cell::OnceCell;

pub(super) fn attention(t: &Receipt) -> bool {
    matches!(t.state.as_str(), "failed" | "interrupted")
}

pub(super) fn execution_tip(task: &Receipt) -> String {
    let tier = match task.tier.as_str() {
        "light" => "Lightweight",
        "regular" => "Regular",
        "complex" => "Complex",
        _ => "Unknown",
    };
    let effort = match task.effort.as_str() {
        "" => tr("Unknown").to_owned(),
        "auto" => tr("Inherit").to_owned(),
        v => tr(&model_menu::effort_label(v)).to_owned(),
    };
    let value = |s: &str| {
        if s.is_empty() {
            tr("Unknown").to_owned()
        } else {
            timeline::single_line(s)
        }
    };
    let route = task
        .model
        .strip_prefix(&format!("agent:{}/", task.agent))
        .unwrap_or(&task.model);
    format!(
        "{} · {} · {}\n{}: {} · {}: {}",
        tr(tier),
        value(&task.agent),
        value(route),
        tr("Reported model"),
        value(&task.actual_model),
        tr("Reasoning parameter"),
        effort
    )
}

#[derive(Default)]
pub(crate) struct Dock {
    activity: OnceCell<Vec<Slot>>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Slot {
    pub index: usize,
    pub receipts: Vec<usize>,
}

// A follow-up can be queued while the original delivery needs an answer.
// Don't let that later receipt hide the question or create a second row.
fn priority(t: &Receipt) -> u8 {
    match t.state.as_str() {
        "waiting" => 0,
        "running" => 1,
        "queued" => 2,
        _ if !t.finished() => 3,
        _ if attention(t) => 4,
        _ => 5,
    }
}

// Keep every receipt available for inspection, including failed follow-ups.
// Equal session IDs on distinct Hosts and unrelated PA branches never merge.
fn group_sessions(tasks: &[Receipt], mut indices: Vec<usize>) -> Vec<Slot> {
    indices.sort_by_key(|&i| (tasks[i].started, &tasks[i].id));
    let mut rows: Vec<Slot> = Vec::new();
    let mut targets = HashMap::new();
    for index in indices {
        let t = &tasks[index];
        let pos = *targets
            .entry((
                &t.source,
                t.branch,
                &t.host,
                if t.session.is_empty() {
                    &t.id
                } else {
                    &t.session
                },
            ))
            .or_insert(rows.len());
        if let Some(slot) = rows.get_mut(pos) {
            slot.receipts.push(index);
            if priority(t) <= priority(&tasks[slot.index]) {
                slot.index = index;
            }
        } else {
            rows.push(Slot {
                receipts: vec![index],
                index,
            });
        }
    }
    rows
}

// Snapshot tasks already have non-owner results redacted by the Host.
fn visible(data: &Snapshot) -> Vec<usize> {
    let owners = data
        .sessions
        .iter()
        .filter(|s| s.personal)
        .map(|s| &s.id)
        .collect::<HashSet<_>>();
    data.tasks
        .iter()
        .enumerate()
        .filter_map(|(i, t)| owners.contains(&t.source).then_some(i))
        .collect()
}

fn end(t: &Receipt) -> i64 {
    if t.ended_at == 0 {
        t.started
    } else {
        t.ended_at
    }
}

impl Dock {
    // Group before paging so a follow-up never duplicates its session.
    pub(super) fn activity(&self, data: &Snapshot, limit: usize) -> (&[Slot], bool) {
        let rows = self.activity.get_or_init(|| {
            let tasks = &data.tasks;
            let mut rows = group_sessions(tasks, visible(data));
            for slot in &mut rows {
                if tasks[slot.index].finished() {
                    slot.index = *slot
                        .receipts
                        .iter()
                        .max_by_key(|&&i| end(&tasks[i]))
                        .unwrap();
                }
            }
            rows.sort_by_key(|s| {
                let task = &tasks[s.index];
                (task.finished(), std::cmp::Reverse(end(task)))
            });
            rows
        });
        (&rows[..limit.min(rows.len())], rows.len() > limit)
    }
}

impl Desk {
    pub(crate) fn sync_dock(&mut self, cx: &mut Context<Self>) {
        self.dock.activity.take();
        cx.notify();
    }

    pub(super) fn task_target(&self, task: &Receipt) -> Option<usize> {
        self.hosts
            .iter()
            .position(|h| h.name == task.host)
            .filter(|&n| {
                self.machines[n].data.sessions.iter().any(|s| {
                    !s.personal
                        && s.id == task.session
                        && (task.path.is_empty() || task.path == s.path)
                })
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Dock, Receipt, Session, Snapshot, group_sessions};
    fn task(n: i64, session: &str, state: &str) -> Receipt {
        Receipt {
            id: format!("t{n}"),
            source: "main".into(),
            branch: 2,
            source_node: 10,
            host: "local".into(),
            session: session.into(),
            state: state.into(),
            started: n,
            ..Default::default()
        }
    }

    #[test]
    fn waiting_outranks_later_followups_and_ids_are_host_and_branch_scoped() {
        let tasks = [
            task(1, "a", "running"),
            task(2, "b", "waiting"),
            task(3, "b", "queued"),
            Receipt {
                host: "remote".into(),
                ..task(4, "b", "running")
            },
            Receipt {
                source: "other".into(),
                ..task(5, "b", "waiting")
            },
            Receipt {
                branch: 3,
                ..task(6, "b", "idle")
            },
            task(7, "a", "idle"),
        ];
        let groups = group_sessions(&tasks, (0..tasks.len()).rev().collect());
        assert_eq!(groups.len(), 5);
        assert_eq!(groups[0].index, 0);
        assert_eq!(groups[1].index, 1);
        assert_eq!(groups[1].receipts, [1, 2]);
    }

    #[test]
    fn history_is_lazy_scoped_and_sorted_by_last_terminal_edge() {
        let mut data = Snapshot::default();
        for id in ["main", "other"] {
            data.sessions.push(Session {
                id: id.into(),
                personal: true,
                ..Default::default()
            });
        }
        data.tasks = vec![
            Receipt {
                ended_at: 500,
                ..task(1, "a", "idle")
            },
            Receipt {
                ended_at: 300,
                ..task(2, "a", "cancelled")
            },
            Receipt {
                ended_at: 400,
                source: "other".into(),
                ..task(3, "a", "stopped")
            },
            task(4, "legacy", "failed"),
            task(5, "running", "waiting"),
            Receipt {
                ended_at: 600,
                source: "private".into(),
                ..task(6, "x", "idle")
            },
        ];
        let mut dock = Dock::default();
        assert!(dock.activity.get().is_none());
        let (first, more) = dock.activity(&data, 1);
        assert!(more);
        assert_eq!(first[0].index, 4);
        let (all, more) = dock.activity(&data, 4);
        assert!(!more);
        assert_eq!(
            all.iter().map(|s| s.index).collect::<Vec<_>>(),
            [4, 0, 2, 3]
        );
        assert_eq!(all[1].receipts, [0, 1]);
        data.tasks[4].state = "idle".into();
        data.tasks[4].ended_at = 200;
        dock.activity.take();
        assert_eq!(dock.activity(&data, 1).0[0].index, 0);
    }
}
