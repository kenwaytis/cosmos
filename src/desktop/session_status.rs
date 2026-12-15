//! Presentation only: a question suspends progress but still owns a running worker.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Status {
    Waiting,
    Running,
    Completed,
    Failed,
    Interrupted,
    Stopped,
    Idle,
    Offline,
}

impl Status {
    pub(super) fn resolve(s: &Session, online: bool, seen: Option<i64>) -> Self {
        if !online {
            return Self::Offline;
        }
        match s.state.as_str() {
            "running" if s.activity == cosmos_agent::ask::WAITING => Self::Waiting,
            "running" => Self::Running,
            "failed" => Self::Failed,
            "interrupted" => Self::Interrupted,
            "stopped" => Self::Stopped,
            // A branch switch also advances the log cursor, without a result.
            "idle" if s.last > s.branch && seen.is_some_and(|cursor| cursor < s.last) => {
                Self::Completed
            }
            _ => Self::Idle,
        }
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Waiting => "Awaiting reply",
            Self::Running => "running",
            Self::Completed => "Completed · unread",
            Self::Failed => "failed",
            Self::Interrupted => "interrupted",
            Self::Stopped => "stopped",
            Self::Idle => "idle",
            Self::Offline => "Offline",
        }
    }

    pub(super) fn icon(self) -> I {
        match self {
            Self::Waiting => I::CircleQuestionMark,
            Self::Running => I::LoaderCircle,
            Self::Completed => I::CircleCheck,
            Self::Failed => I::CircleX,
            Self::Interrupted => I::TriangleAlert,
            Self::Stopped => I::Square,
            Self::Idle => I::MessageSquare,
            Self::Offline => I::Unplug,
        }
    }

    pub(super) fn color(self, p: &Ink) -> Hsla {
        match self {
            Self::Waiting => p.status.warning.blend(p.status.waiting.alpha(0.35)),
            Self::Running => p.status.info.blend(p.status.running.alpha(0.25)),
            Self::Completed => p.status.success,
            Self::Failed | Self::Interrupted => p.status.error,
            _ => p.foreground.muted,
        }
    }

    pub(super) fn active(self) -> bool {
        matches!(self, Self::Running | Self::Waiting)
    }

    pub(super) fn tinted(self) -> bool {
        self.active() || matches!(self, Self::Completed | Self::Failed | Self::Interrupted)
    }

    // Keep dots fixed; move the light through them. Only visible rows arm the
    // sidebar's shared clock, independent of the conversation's sweep clock.
    pub(super) fn tide(self, clock: Sweep) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |b, _, win, cx| {
                if b.is_empty() || !win.content_mask().bounds.intersects(&b) {
                    return;
                }
                let wait = self == Self::Waiting;
                let period = if wait { 8.8 } else { 4.8 };
                let phase = if cx.reduce_motion() {
                    0.
                } else {
                    clock.phase(win, cx) / period
                };
                let p = cx.ink();
                let (base, peak) = if wait {
                    (p.status.warning, p.status.waiting)
                } else {
                    (p.status.info, p.status.running)
                };
                let width = f32::from(b.size.width);
                let height = f32::from(b.size.height);
                let mut x = 4.;
                while x < width - 4. {
                    let angle = (x / 224. - phase) * std::f32::consts::TAU;
                    let (wave, hue) = angle.sin_cos();
                    let center = height * 0.5 + wave * if wait { 7. } else { 9. };
                    let ink = base.blend(peak.alpha(0.45 + 0.4 * hue));
                    let strength = 0.14 + 0.28 * x / width;
                    let mut y = 3.;
                    while y < height - 2. {
                        let distance = (y - center).abs() / if wait { 15. } else { 11. };
                        if distance < 1. {
                            let alpha = strength * (1. - distance).powi(2);
                            let bounds =
                                Bounds::new(b.origin + point(px(x), px(y)), size(px(2.), px(2.)));
                            win.paint_quad(fill(bounds, ink.alpha(alpha)).corner_radii(px(1.)));
                        }
                        y += 3.4;
                    }
                    x += 3.4;
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

#[derive(Default)]
pub(super) struct Summary {
    pub waiting: usize,
    pub running: usize,
    errors: usize,
    completed: usize,
}

impl FromIterator<Status> for Summary {
    fn from_iter<T: IntoIterator<Item = Status>>(iter: T) -> Self {
        let mut counts = Self::default();
        for state in iter {
            match state {
                Status::Waiting => counts.waiting += 1,
                Status::Running => counts.running += 1,
                Status::Failed | Status::Interrupted => counts.errors += 1,
                Status::Completed => counts.completed += 1,
                _ => (),
            }
        }
        counts
    }
}

impl Summary {
    pub(super) fn badge(&self) -> Option<(Status, usize, &'static str)> {
        [
            (Status::Waiting, self.waiting, "Awaiting reply"),
            (Status::Failed, self.errors, "Needs attention"),
            (Status::Completed, self.completed, "Completed"),
            (Status::Running, self.running, "running"),
        ]
        .into_iter()
        .find(|(_, n, _)| *n > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::{Session, Status, Status::*, Summary};

    #[test]
    fn question_suspends_progress_without_double_counting() {
        let mut s = Session {
            state: "running".into(),
            last: 5,
            ..Default::default()
        };
        let status = |s: &Session| Status::resolve(s, true, Some(2));
        assert_eq!(status(&s), Running);
        s.activity = cosmos_agent::ask::WAITING.into();
        assert_eq!(status(&s), Waiting);
        assert_eq!(Status::resolve(&s, false, Some(2)), Offline);
        let counts: Summary = [status(&s), Offline, Running].into_iter().collect();
        assert_eq!((counts.waiting, counts.running), (1, 1));
        s.activity.clear();
        assert_eq!(status(&s), Running);
        s.activity = cosmos_agent::ask::WAITING.into();
        for (state, expected) in [
            ("stopped", Stopped),
            ("failed", Failed),
            ("interrupted", Interrupted),
        ] {
            s.state = state.into();
            assert_eq!(status(&s), expected);
        }
        assert!(!Stopped.tinted());
        assert!(Failed.tinted() && Interrupted.tinted());
    }

    #[test]
    fn unread_result_clears_when_seen_and_excludes_history_and_jumps() {
        let mut s = Session {
            state: "idle".into(),
            last: 9,
            ..Default::default()
        };
        assert_eq!(Status::resolve(&s, true, None), Idle);
        assert_eq!(Status::resolve(&s, true, Some(8)), Completed);
        assert_eq!(Status::resolve(&s, true, Some(9)), Idle);
        s.branch = 9;
        assert_eq!(Status::resolve(&s, true, Some(8)), Idle);
    }

    #[test]
    fn folded_project_counts_only_highest_priority_group() {
        let badge = |states: &[Status]| {
            states
                .iter()
                .copied()
                .collect::<Summary>()
                .badge()
                .map(|(s, n, _)| (s, n))
        };
        let states = [
            Waiting,
            Interrupted,
            Failed,
            Completed,
            Running,
            Running,
            Idle,
            Offline,
            Stopped,
        ];
        assert_eq!(badge(&states), Some((Waiting, 1)));
        assert_eq!(badge(&states[1..]), Some((Failed, 2)));
        assert_eq!(badge(&states[3..]), Some((Completed, 1)));
        assert_eq!(badge(&states[4..]), Some((Running, 2)));
        assert_eq!(badge(&states[6..]), None);
    }
}
