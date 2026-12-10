//! Decide qué paquetes codificados entran a una salida.
//!
//! Una salida nueva (o atascada) solo puede empezar en un keyframe; si no, el
//! receptor recibe vídeo corrupto. Los tiempos se rebasan a cero en ese punto.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Track {
    Video,
    Audio,
}

/// Tiempos en nanosegundos de running time.
#[derive(Debug)]
pub struct Gate {
    base: Option<u64>,
    waiting: bool,
}

impl Default for Gate {
    fn default() -> Self {
        Self {
            base: None,
            waiting: true,
        }
    }
}

impl Gate {
    /// Devuelve el desplazamiento a restar si el paquete debe enviarse.
    pub fn admit(&mut self, track: Track, keyframe: bool, time: u64, full: bool) -> Option<u64> {
        if full {
            self.waiting = true;
            return None;
        }
        if self.waiting {
            if track != Track::Video || !keyframe {
                return None;
            }
            self.waiting = false;
            self.base.get_or_insert(time);
        }
        self.base.filter(|base| time >= *base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_only_on_video_keyframe() {
        let mut g = Gate::default();
        assert_eq!(g.admit(Track::Audio, true, 10, false), None);
        assert_eq!(g.admit(Track::Video, false, 20, false), None);
        assert_eq!(g.admit(Track::Video, true, 30, false), Some(30));
        assert_eq!(g.admit(Track::Audio, true, 35, false), Some(30));
    }

    #[test]
    fn drops_audio_older_than_first_keyframe() {
        let mut g = Gate::default();
        g.admit(Track::Video, true, 100, false);
        assert_eq!(g.admit(Track::Audio, true, 90, false), None);
    }

    #[test]
    fn full_queue_waits_for_next_keyframe_and_keeps_base() {
        let mut g = Gate::default();
        g.admit(Track::Video, true, 100, false);
        assert_eq!(g.admit(Track::Video, false, 110, true), None);
        assert_eq!(g.admit(Track::Video, false, 120, false), None);
        assert_eq!(g.admit(Track::Audio, true, 125, false), None);
        assert_eq!(g.admit(Track::Video, true, 160, false), Some(100));
    }
}
