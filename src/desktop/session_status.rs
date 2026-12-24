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

    pub(super) fn row_color(self, p: &Ink) -> Hsla {
        match self {
            Self::Running => p.status.info,
            Self::Waiting | Self::Interrupted => p.status.warning,
            _ => self.color(p),
        }
    }

    pub(super) fn tide(self, clock: Sweep) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |b, _, win, cx| {
                if b.is_empty() || !win.content_mask().bounds.intersects(&b) {
                    return;
                }
                let ink = self.row_color(cx.ink());
                // Static markers and offscreen rows never arm the sidebar clock.
                let time = if self.active() && !cx.reduce_motion() {
                    clock.phase(win, cx)
                } else {
                    0.
                };
                let breath = (std::f32::consts::TAU * time / 3.).cos();
                if self.active() {
                    let (back, front, opacity) = if self == Self::Waiting {
                        (0., 0., 0.12 + 0.05 * breath)
                    } else {
                        (time / 4., -time / 6., 0.19)
                    };
                    for (phase, height, alpha) in
                        [(back, 30., opacity), (front, 23., opacity * 0.55)]
                    {
                        if let Ok(path) = wave(b, phase, height).build() {
                            win.paint_path(path, ink.alpha(alpha));
                        }
                    }
                }
                let center = b.origin + point(px(16.), b.size.height / 2.);
                let mut mark = |dy, w, h, radius, color| {
                    let rect =
                        Bounds::centered_at(center + point(px(0.), px(dy)), size(px(w), px(h)));
                    win.paint_quad(fill(rect, color).corner_radii(px(radius)));
                };
                match self {
                    Self::Running | Self::Completed => mark(0., 8., 8., 4., ink),
                    Self::Waiting => mark(0., 8., 8., 4., ink.alpha(0.84 + 0.16 * breath)),
                    Self::Failed => mark(0., 4., 14., 2., ink),
                    Self::Interrupted => {
                        mark(-5., 4., 7., 2., ink);
                        mark(5., 4., 7., 2., ink);
                    }
                    Self::Stopped => mark(0., 7., 7., 2., ink),
                    Self::Idle | Self::Offline => (),
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

// One wavelength per row. Round the lower corners inside the path because
// the canvas is not clipped by the row's background radius.
fn wave(b: Bounds<Pixels>, phase: f32, height: f32) -> PathBuilder {
    let w = f32::from(b.size.width);
    let h = f32::from(b.size.height);
    let at = |x, y| b.origin + point(px(x), px(y));
    let depth =
        |t: f32| height * (0.47 + 0.4 * ((t + phase.fract()) * std::f32::consts::TAU).sin());
    let radius = 6_f32.min(depth(0.)).min(w / 2.);
    let mut path = PathBuilder::fill();
    path.move_to(at(0., h - depth(0.)));
    for i in 1..=48 {
        let t = i as f32 / 48.;
        path.line_to(at(w * t, h - depth(t)));
    }
    path.line_to(at(w, h - radius));
    path.curve_to(at(w - radius, h), at(w, h));
    path.line_to(at(radius, h));
    path.curve_to(at(0., h - radius), at(0., h));
    path.close();
    path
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
