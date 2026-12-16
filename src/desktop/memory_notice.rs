//! Transient feedback is scoped to the local main chat, not a timeline item.
use super::*;
use cosmos_agent::recollection::Receipt;
use std::time::Duration;

#[derive(Default)]
pub(crate) struct Notice {
    owner: String,
    generation: u64,
    receipt: Receipt,
    visible: bool,
    expanded: bool,
}
impl Notice {
    fn update(&mut self, receipt: Receipt, now: i64) -> bool {
        let changed =
            self.receipt.attempted != receipt.attempted || self.receipt.status != receipt.status;
        let pending =
            self.receipt.status == "pending" && self.receipt.attempted == receipt.attempted;
        self.receipt = receipt;
        let r = &self.receipt;
        if changed {
            self.expanded = false;
            self.visible = match r.status.as_str() {
                "ok" => pending || now.saturating_sub(r.attempted) <= 5000,
                "pending" => now.saturating_sub(r.attempted) < 60_000,
                "failed" => true,
                _ => false,
            };
        }
        if r.status == "ok" && r.changes.is_empty() {
            self.visible = false;
        }
        changed && self.visible && r.status != "failed"
    }
}
impl Desk {
    pub(crate) fn sync_memory_notice(&mut self, cx: &mut Context<Self>) {
        let id = self.identity.main_id.clone();
        let n = &mut self.memory_notice;
        if n.owner != id {
            *n = Notice {
                owner: id.clone(),
                ..Default::default()
            };
        }
        if id.is_empty()
            || !self.hosts[0].ssh.is_empty()
            || !self.machines[0]
                .data
                .sessions
                .iter()
                .any(|s| s.id == id && s.personal && s.state == "idle")
        {
            return;
        }
        n.generation += 1;
        let generation = n.generation;
        let owner = id.clone();
        let job = cx
            .background_executor()
            .spawn(async move { Receipt::local(&id).unwrap_or_default() });
        cx.spawn(async move |this, cx| {
            let r = job.await;
            let _ = this.update(cx, |d, cx| {
                let n = &mut d.memory_notice;
                if n.owner != owner || generation != n.generation {
                    return;
                }
                let changed = n.receipt.status != r.status || n.receipt.attempted != r.attempted;
                let visible = n.visible;
                let timer = n.update(r, chrono::Utc::now().timestamp_millis());
                if visible || n.visible {
                    cx.notify();
                }
                if changed && d.menu == Menu::Settings(Page::Memory) {
                    let desk = cx.weak_entity();
                    cx.defer(move |cx| {
                        let _ = desk.update(cx, |d, cx| {
                            if d.menu == Menu::Settings(Page::Memory) {
                                d.refresh_memory(cx);
                            }
                        });
                    });
                }
                if !timer {
                    return;
                }
                let attempt = n.receipt.attempted;
                let status = n.receipt.status.clone();
                let seconds = if status == "ok" { 5 } else { 60 };
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_secs(seconds))
                        .await;
                    let _ = this.update(cx, |d, cx| {
                        let n = &mut d.memory_notice;
                        if n.owner == owner
                            && n.receipt.attempted == attempt
                            && n.receipt.status == status
                            && !n.expanded
                        {
                            n.visible = false;
                            cx.notify();
                        }
                    });
                })
                .detach();
            });
        })
        .detach();
    }
    pub(super) fn receipt_hint(&self, cx: &Context<Self>) -> Option<Div> {
        let n = &self.memory_notice;
        if !n.visible
            || self.host != 0
            || n.owner != self.id
            || self.identity.main_id != self.id
            || self.temporary.is_some()
        {
            return None;
        }
        let p = cx.ink();
        let r = &n.receipt;
        let (icon, caption, detail) = match r.status.as_str() {
            "pending" => (I::Sparkles, tr("Organizing memory…").to_owned(), ""),
            "ok" => (
                I::Check,
                tr(if r.changes.len() == 1 {
                    "Updated 1 memory"
                } else {
                    "Updated {count} memories"
                })
                .replace("{count}", &r.changes.len().to_string()),
                "View changes",
            ),
            "failed" => (
                I::Info,
                tr("Memory update incomplete").to_owned(),
                "View reason",
            ),
            _ => return None,
        };
        let line = row()
            .gap_2()
            .text_color(p.accent.text)
            .child(glyph(icon, 14.))
            .child(label(caption, p.foreground.secondary))
            .when(!detail.is_empty(), |d| {
                d.child(
                    row()
                        .id("receipt-detail")
                        .cursor_pointer()
                        .text_size(px(12.))
                        .child(tr(if n.expanded { "Dismiss" } else { detail }))
                        .on_click(cx.listener(|desk, _, _, cx| {
                            let n = &mut desk.memory_notice;
                            if n.expanded {
                                n.visible = false;
                            }
                            n.expanded = !n.expanded;
                            cx.stop_propagation();
                            cx.notify();
                        })),
                )
            });
        Some(col().px_3().gap_1().child(line).when(n.expanded, |d| {
            d.child(
                col()
                    .id("memory-receipt")
                    .max_h(px(144.))
                    .overflow_y_scroll()
                    .rounded_lg()
                    .p_2()
                    .bg(p.surface.subtle)
                    .when(!r.error.is_empty(), |d| {
                        d.child(label(tr(&r.error).to_owned(), p.status.error))
                    })
                    .children(r.changes.iter().map(|c| {
                        label(format!("{} · {}", c.path, c.text), p.foreground.secondary)
                    })),
            )
        }))
    }
}
#[cfg(test)]
mod tests {
    use super::{Notice, Receipt};
    #[test]
    fn no_update_or_repeat_snapshot_does_not_restart_feedback() {
        let mut n = Notice::default();
        let receipt = |s: &str| Receipt {
            attempted: 100,
            status: s.into(),
            ..Default::default()
        };
        assert!(n.update(receipt("pending"), 101));
        assert!(!n.update(receipt("pending"), 102));
        assert!(!n.update(receipt("ok"), 105));
        assert!(!n.visible);
        n.update(receipt("failed"), 106);
        assert!(n.visible);
        n.update(Receipt::default(), 107);
        assert!(!n.visible);
    }
}
