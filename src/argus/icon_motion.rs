// SPDX-License-Identifier: AGPL-3.0-or-later
// Argus contributors, Ray-lea/Argus @ acddf326d76863180b2b4ccaf1eb55c910cc7e91.
// Modified 2026-12-14 for PvPlayer. Extracted toolkit-independent portions.
// icon_motion.rs, LTR mapping. GPUI state replaced by View.
//! Icons that move: a control's icon plays one short motion when the pointer
//! comes onto the control, and comes in anew when the control swaps it for
//! another (pause for play).
//!
//! An icon is one rasterized sprite, so a motion is a transform of the whole
//! icon: a turn, a swing, a nudge, a swell or a squash. Every motion ends on
//! the icon exactly as it rests, drawn untransformed on whole pixels, and
//! none repeats. Under reduced motion nothing starts.
use super::theme;
use std::f32::consts::PI;
use std::time::{Duration, Instant};

/// What an icon does when its control is pointed at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Motion {
    /// Turns from this many degrees back to its place. The icon looks the
    /// same at the start: a whole turn, or one of its own symmetries.
    Spin(f32),
    /// Swings this many degrees and back.
    Swing(f32),
    /// Moves this far (px) and back.
    Nudge(f32, f32),
    /// Swells a little and settles.
    Pop,
    /// Closes and opens, as an eye.
    Blink,
    /// Comes in for the icon it replaced.
    Enter,
}

/// How an icon is drawn at one moment of its motion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pose {
    pub scale: (f32, f32),
    /// Clockwise, in radians.
    pub turn: f32,
    pub shift: (f32, f32),
    pub alpha: f32,
}

impl Pose {
    const REST: Pose = Pose {
        scale: (1., 1.),
        turn: 0.,
        shift: (0., 0.),
        alpha: 1.,
    };
}

/// Out quickly and back at leisure: 0 at both ends, 1 a fifth of the way in.
fn there_and_back(t: f32) -> f32 {
    (PI * theme::ease_enter(t)).sin()
}

impl Motion {
    /// The motion of a product icon. Icons with a direction follow it, those
    /// that turn in real life turn, and the rest swell.
    pub(crate) fn of(name: &str) -> Self {
        match name {
            // The gear has six teeth: a sixth of a turn brings it onto itself.
            "SettingsIcon" => Self::Spin(-60.),
            // The crosshair has four arms: a quarter turn brings it onto itself.
            "CrosshairIcon" => Self::Spin(90.),
            "RefreshIcon" | "RestartIcon" => Self::Spin(-360.),
            "ResetIcon" => Self::Spin(360.),
            "HistoryIcon" | "DataIcon" => Self::Swing(-40.),
            "ThemeIcon" => Self::Swing(180.),
            "PinIcon" | "PinFilledIcon" | "UnpinIcon" => Self::Swing(-9.),
            "TimerIcon" | "SparkleIcon" | "MotionIcon" => Self::Swing(18.),
            "ServicesIcon" => Self::Swing(12.),
            "TrashIcon" => Self::Swing(-10.),
            "UpdateIcon" | "DownloadIcon" | "TrayIcon" | "SortDescendingIcon" | "ChevronDown" => {
                Self::Nudge(0., 2.)
            }
            "UploadIcon" | "SortAscendingIcon" | "ChevronUp" | "TransferIcon" => {
                Self::Nudge(0., -2.)
            }
            "ExternalIcon" | "ExternalLinkIcon" => Self::Nudge(1.5, -1.5),
            "GoToIcon" | "ArrowRightIcon" | "LatestIcon" | "ChevronRight" | "RunTaskIcon" => {
                Self::Nudge(2., 0.)
            }
            "KeyboardIcon" => Self::Nudge(0., 1.),
            "EyeIcon" | "EyeOffIcon" => Self::Blink,
            _ => Self::Pop,
        }
    }

    pub(crate) fn duration(self) -> Duration {
        Duration::from_millis(match self {
            Self::Spin(degrees) if degrees.abs() >= 180. => 620,
            Self::Spin(_) => 240,
            Self::Swing(_) => 240,
            Self::Nudge(..) => 200,
            Self::Pop => 180,
            Self::Blink => 240,
            Self::Enter => 260,
        })
    }

    /// How far (0 to 1) a play of this motion begun at `since` is at `now`;
    /// `None` without a play and once it is over. A play runs its course
    /// once: a control drawn anew afterwards (another page and back, a
    /// dialog opened again) shows its icon at rest.
    pub(crate) fn played(self, since: Option<Instant>, now: Instant) -> Option<f32> {
        let t = now.saturating_duration_since(since?).as_secs_f32() / self.duration().as_secs_f32();
        (t < 1.).then_some(t)
    }

    /// The icon `t` (0 to 1) into the motion; at rest once it is over.
    pub(crate) fn pose(self, t: f32) -> Pose {
        if t >= 1. {
            return Pose::REST;
        }
        let t = t.max(0.);
        match self {
            Self::Spin(degrees) => Pose {
                turn: degrees.to_radians() * (1. - theme::ease_move(t)),
                ..Pose::REST
            },
            Self::Swing(degrees) => Pose {
                turn: degrees.to_radians() * there_and_back(t),
                ..Pose::REST
            },
            Self::Nudge(x, y) => {
                let far = there_and_back(t);
                Pose {
                    shift: (x * far, y * far),
                    ..Pose::REST
                }
            }
            Self::Pop => {
                let scale = 1. + 0.055 * there_and_back(t);
                Pose {
                    scale: (scale, scale),
                    ..Pose::REST
                }
            }
            Self::Blink => Pose {
                scale: (1., 1. - 0.82 * (PI * t).sin()),
                ..Pose::REST
            },
            Self::Enter => {
                // Passes its size a little before it settles.
                let scale = 0.6 + 0.4 * theme::bezier(0.34, 1.56, 0.64, 1., t);
                Pose {
                    scale: (scale, scale),
                    alpha: theme::ease_out((t / 0.5).min(1.)),
                    ..Pose::REST
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Motion, Pose, there_and_back};
    use std::time::{Duration, Instant};

    #[test]
    fn a_play_runs_once_whenever_its_icon_is_drawn_again() {
        let since = Instant::now();
        let at = |ms: u64| since + Duration::from_millis(ms);
        let motion = Motion::Spin(-60.);
        // Never set moving: at rest.
        assert_eq!(motion.played(None, at(0)), None);
        // Partway through, by the play's own clock.
        let t = motion
            .played(Some(since), since + motion.duration() / 2)
            .unwrap();
        assert!((t - 0.5).abs() < 1e-3, "{t}");
        // Drawn again after the play is over (another page and back, a
        // dialog opened again): at rest rather than playing anew.
        assert_eq!(motion.played(Some(since), since + motion.duration()), None);
        assert_eq!(motion.played(Some(since), at(60_000)), None);
        // Drawn a moment before the play's stamp: at its start.
        assert_eq!(motion.played(Some(at(5)), since), Some(0.));
    }

    fn at_rest(pose: Pose) -> bool {
        (pose.scale.0 - 1.).abs() < 1e-4
            && (pose.scale.1 - 1.).abs() < 1e-4
            && pose.turn.abs() < 1e-4
            && pose.shift.0.abs() < 1e-4
            && pose.shift.1.abs() < 1e-4
            && pose.alpha > 0.9999
    }

    const ALL: [Motion; 8] = [
        Motion::Spin(-60.),
        Motion::Spin(360.),
        Motion::Swing(-18.),
        Motion::Nudge(2., 0.),
        Motion::Nudge(1.5, -1.5),
        Motion::Pop,
        Motion::Blink,
        Motion::Enter,
    ];

    #[test]
    fn every_motion_ends_on_the_icon_at_rest() {
        for motion in ALL {
            assert_eq!(motion.pose(1.), Pose::REST, "{motion:?}");
            assert_eq!(motion.pose(1.5), Pose::REST, "{motion:?}");
            assert!(motion.duration().as_millis() <= 700, "{motion:?}");
            // Close to rest just before the end: nothing jumps on the last frame.
            let last = motion.pose(0.995);
            assert!((last.scale.0 - 1.).abs() < 0.02, "{motion:?}");
            assert!((last.scale.1 - 1.).abs() < 0.02, "{motion:?}");
            assert!(last.turn.abs() < 0.03, "{motion:?}");
            assert!(
                last.shift.0.abs() < 0.1 && last.shift.1.abs() < 0.1,
                "{motion:?}"
            );
            assert!(last.alpha > 0.99, "{motion:?}");
        }
    }

    #[test]
    fn motions_that_go_and_return_start_at_rest_too() {
        assert!(there_and_back(0.).abs() < 1e-5);
        assert!(there_and_back(0.2) > 0.9);
        for motion in [
            Motion::Swing(-18.),
            Motion::Nudge(2., 0.),
            Motion::Pop,
            Motion::Blink,
        ] {
            assert!(at_rest(motion.pose(0.)), "{motion:?}");
        }
        // A nudge goes where it points and no further.
        let far = (0..=100)
            .map(|step| Motion::Nudge(2., -1.).pose(step as f32 / 100.).shift)
            .fold((0f32, 0f32), |far, at| (far.0.max(at.0), far.1.min(at.1)));
        assert!(far.0 > 1.9 && far.0 <= 2.);
        assert!(far.1 < -0.95 && far.1 >= -1.);
    }

    #[test]
    fn a_spin_starts_on_a_symmetry_of_the_icon_and_turns_one_way() {
        // The gear turns clockwise through a sixth of a turn.
        let start = Motion::Spin(-60.).pose(0.).turn;
        assert!((start + std::f32::consts::FRAC_PI_3).abs() < 1e-4);
        let mut last = start;
        for step in 1..=100 {
            let turn = Motion::Spin(-60.).pose(step as f32 / 100.).turn;
            assert!(turn >= last - 1e-4);
            last = turn;
        }
        assert!(Motion::Spin(360.).pose(0.).turn > 6.2);
    }

    #[test]
    fn icons_get_the_motion_their_shape_asks_for() {
        assert_eq!(Motion::of("SettingsIcon"), Motion::Spin(-60.));
        assert_eq!(Motion::of("CrosshairIcon"), Motion::Spin(90.));
        assert_eq!(Motion::of("RestartIcon"), Motion::of("RefreshIcon"));
        assert_eq!(Motion::of("EyeOffIcon"), Motion::Blink);
        assert_eq!(Motion::of("UpdateIcon"), Motion::Nudge(0., 2.));
        assert_eq!(Motion::of("ProcessesIcon"), Motion::Pop);
        assert_eq!(Motion::of("NoSuchIcon"), Motion::Pop);
        // An icon coming in grows from small and faint.
        let coming = Motion::Enter.pose(0.);
        assert!(coming.scale.0 < 0.7 && coming.alpha < 0.1);
    }
}
