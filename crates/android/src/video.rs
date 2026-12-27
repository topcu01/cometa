//! The core's decoder on Android: it hands the pictures to MediaCodec, which paints them
//! straight on the screen, so no picture comes back.

use cometa_core::video::{Decoder, RgbFrame, VideoStats, HEVC_AUD};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// Half a second at 30 pictures per second. Beyond that the picture is old.
const MAX_WAITING: usize = 15;

#[derive(Default)]
pub struct Queue {
    waiting: Mutex<VecDeque<Vec<u8>>>,
    ready: Condvar,
    restart: AtomicBool,
}

impl Queue {
    pub fn next(&self, timeout: Duration) -> Option<Vec<u8>> {
        let mut waiting = cometa_core::sync::lock(&self.waiting);
        if waiting.is_empty() {
            waiting = self
                .ready
                .wait_timeout(waiting, timeout)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        waiting.pop_front()
    }

    pub fn restart(&self) {
        self.restart.store(true, Ordering::Release);
        cometa_core::sync::lock(&self.waiting).clear();
    }

    /// False if the phone does not keep up: everything waiting is dropped.
    fn push(&self, picture: Vec<u8>) -> bool {
        let mut waiting = cometa_core::sync::lock(&self.waiting);
        let full = waiting.len() >= MAX_WAITING;
        if full {
            waiting.clear();
        } else {
            waiting.push_back(picture);
            self.ready.notify_one();
        }
        !full
    }
}

pub struct Forward {
    queue: Arc<Queue>,
    stats: Arc<VideoStats>,
    /// Without the pictures before it, only a random access point can be decoded.
    synced: bool,
}

impl Forward {
    pub fn new(queue: Arc<Queue>, stats: Arc<VideoStats>) -> Self {
        Self {
            queue,
            stats,
            synced: false,
        }
    }

    fn lost(&mut self) {
        self.synced = false;
        self.stats.recovering.store(true, Ordering::Release);
    }
}

/// HEVC NAL types 16 to 21: a picture that needs none before it.
fn random_access(es: &[u8]) -> bool {
    es.windows(4)
        .any(|w| w[..3] == [0, 0, 1] && (16..=21).contains(&((w[3] >> 1) & 0x3f)))
}

impl Decoder for Forward {
    fn discontinuity(&mut self) {
        self.lost();
    }

    fn decode_latest(&mut self, es: &[u8], _: Option<(u32, u32, bool)>) -> Option<RgbFrame> {
        if self.queue.restart.swap(false, Ordering::AcqRel) {
            self.lost();
        }
        // The core closes each picture with the mark that opens the next one.
        let es = es.strip_suffix(&HEVC_AUD).unwrap_or(es);
        if !self.synced && !random_access(es) {
            self.stats
                .skipped_until_irap
                .fetch_add(1, Ordering::Relaxed);
            return None;
        }
        if self.queue.push(es.to_vec()) {
            self.synced = true;
            self.stats.recovering.store(false, Ordering::Release);
        } else {
            self.lost();
        }
        None
    }

    fn last_full_frame(&mut self) -> Option<RgbFrame> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 6] = [0, 0, 1, 19 << 1, 1, 0xaa];
    const DELTA: [u8; 6] = [0, 0, 1, 1 << 1, 1, 0xbb];

    #[test]
    fn after_a_gap_it_waits_for_a_whole_picture() {
        let (queue, stats) = (Arc::new(Queue::default()), Arc::new(VideoStats::default()));
        let mut video = Forward::new(queue.clone(), stats.clone());
        let next = || queue.next(Duration::ZERO);

        video.decode_latest(&DELTA, None);
        assert!(next().is_none(), "nothing to refer to yet");
        video.decode_latest(&KEY, None);
        video.decode_latest(&DELTA, None);
        assert_eq!(next().unwrap(), KEY);
        assert_eq!(next().unwrap(), DELTA);

        video.discontinuity();
        assert!(stats.recovering.load(Ordering::Acquire));
        video.decode_latest(&DELTA, None);
        assert!(next().is_none());
        video.decode_latest(&KEY, None);
        assert_eq!(next().unwrap(), KEY);
        assert!(!stats.recovering.load(Ordering::Acquire));

        // The same with a new screen.
        queue.restart();
        video.decode_latest(&DELTA, None);
        assert!(next().is_none());
        assert!(stats.recovering.load(Ordering::Acquire));
        let mut closed = KEY.to_vec();
        closed.extend_from_slice(&HEVC_AUD);
        video.decode_latest(&closed, None);
        assert_eq!(next().unwrap(), KEY);
    }

    #[test]
    fn a_phone_that_does_not_keep_up_never_shows_old_pictures() {
        let (queue, stats) = (Arc::new(Queue::default()), Arc::new(VideoStats::default()));
        let mut video = Forward::new(queue.clone(), stats.clone());
        for _ in 0..=MAX_WAITING {
            video.decode_latest(&KEY, None);
        }
        assert!(queue.next(Duration::ZERO).is_none());
        assert!(stats.recovering.load(Ordering::Acquire));
        video.decode_latest(&DELTA, None);
        assert!(queue.next(Duration::ZERO).is_none());
    }
}
