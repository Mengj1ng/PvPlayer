use super::*;

const HOLD: Duration = Duration::from_millis(260);

pub(super) struct Coast {
    start: Instant,
    generation: u64,
}

#[derive(Clone, Copy)]
pub(super) struct Press {
    key: usize,
    left: bool,
    start: Instant,
    generation: u64,
    restore: Option<Transport>,
    rewind: Option<(Instant, f64)>,
}

#[derive(Clone, Copy)]
struct Transport {
    paused: bool,
    backward: bool,
    rate: f64,
}

impl Press {
    pub(super) fn matches(self, key: usize) -> bool {
        // Num Lock can change the virtual key between down and up.
        self.key == key || matches!((self.key, key), (37 | 100, 37 | 100) | (39 | 102, 39 | 102))
    }
}

fn direction(s: &Session, backward: bool) {
    s.m.set(
        "play-direction",
        &Value::Str(if backward { "backward" } else { "forward" }.into()),
    );
}

impl App {
    pub(super) fn press_arrow(&mut self, key: usize, left: bool) {
        self.release_arrow(false);
        self.session.quick.prime_keys();
        self.last_move = Instant::now();
        self.arrow = Some(Press {
            key,
            left,
            start: self.last_move,
            generation: self.session.generation,
            restore: None,
            rewind: None,
        });
        // Do not depend on the Windows keyboard repeat delay, even when paused.
        if self.timer != 16 {
            self.timer = 16;
            unsafe {
                SetTimer(self.win, 1, self.timer, None);
            }
        }
    }

    pub(super) fn update_arrow(&mut self) -> bool {
        if let Some(c) = &self.coast {
            let ms = c.start.elapsed().as_millis();
            let s = &mut self.session;
            if ms >= 230 || s.generation != c.generation || s.st.pause || !s.ready {
                s.m.set("framedrop", &Value::Str("vo".into()));
                self.coast = None;
            }
            return false;
        }
        let Some(press) = &mut self.arrow else {
            return false;
        };
        let s = &mut self.session;
        if !s.ready
            || s.generation != press.generation
            || self.popup.is_some()
            || self.input.is_some()
            || (s.scrubbing && press.rewind.is_none())
        {
            self.release_arrow(false);
            return true;
        }
        if let Some((start, base)) = press.rewind {
            // The GPU decoder cannot hold a whole long GOP in reverse.
            // Reuse the scrub cache, with just one outstanding cold decode.
            let target = s.st.snap(base - start.elapsed().as_secs_f64() * 3.);
            if s.shuttle == Some(target) {
                return false;
            }
            s.shuttle = Some(target);
            s.scrub(target, self.compare.is_some());
            return true;
        }
        if press.restore.is_some() || press.start.elapsed() < HOLD {
            return false;
        }
        if press.left {
            if s.st.dur > 0. {
                s.begin_drag();
                press.rewind = Some((Instant::now(), s.st.time()));
            }
            return true;
        }
        press.restore = Some(Transport {
            paused: s.st.pause || s.st.eof,
            backward: s.st.backward,
            rate: s.requested_rate,
        });
        s.quick.clear();
        // Keep only a short tail at triple speed. A full 200 ms device queue
        // advances the media clock by 600 ms even after key-up.
        s.m.set("audio-buffer", &Value::Double(0.02));
        if s.st.backward {
            direction(s, false);
        }
        s.configure_audio(self.prefs, Some(3.));
        s.m.set("pause", &Value::Flag(false));
        true
    }

    pub(super) fn release_arrow(&mut self, tap: bool) {
        if self.coast.take().is_some() {
            self.session.m.set("framedrop", &Value::Str("vo".into()));
        }
        let Some(press) = self.arrow.take() else {
            return;
        };
        let s = &mut self.session;
        let same = press.generation == s.generation && s.ready;
        if let Some((_, base)) = press.rewind {
            if same {
                let t = s.shuttle.unwrap_or(base);
                s.finish_drag(Some(t));
            }
        } else if let Some(old) = press.restore {
            if same && old.paused {
                s.m.set("pause", &Value::Flag(true));
            }
            if old.backward {
                direction(s, old.backward);
            }
            if tap && same && !old.paused && !old.backward && !s.st.eof && old.rate < 3. {
                // Queued audio still spans the old speed. Present the intervening
                // frames while the clock settles, then restore normal VO drops.
                s.m.set("framedrop", &Value::Str("no".into()));
                self.coast = Some(Coast {
                    start: Instant::now(),
                    generation: s.generation,
                });
            }
            s.configure_audio(self.prefs, Some(old.rate));
            s.m.set(
                "audio-buffer",
                &Value::Str(prefs::AUDIO_BUFFERS[self.prefs[prefs::audio_buffer]].into()),
            );
        } else if same && tap && !s.scrubbing && press.start.elapsed() < HOLD {
            self.action(Step(if press.left { -1 } else { 1 }));
        }
    }
}
