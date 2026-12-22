//! Optional synced audio playback via `rodio` (WAV/MP3/OGG).
//! Provides a master wall-clock / audio playback position so VMD animation and
//! camera stay frame-locked to music even if viewport FPS dips.

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::Instant;

use rodio::{Decoder, OutputStream, Sink};

pub struct AudioPlayer {
    _stream: OutputStream,
    sink: Sink,
    path: PathBuf,
    started_at: Option<Instant>,
    accum_secs: f64,
}

impl AudioPlayer {
    pub fn load(path: &Path, autoplay: bool) -> Option<Self> {
        let Ok((stream, handle)) = OutputStream::try_default() else {
            eprintln!("Warning: no audio output device available; continuing muted.");
            return None;
        };
        let Ok(sink) = Sink::try_new(&handle) else {
            return None;
        };
        let Ok(file) = File::open(path) else {
            eprintln!("Warning: failed to open audio file {}", path.display());
            return None;
        };
        let Ok(source) = Decoder::new(BufReader::new(file)) else {
            eprintln!("Warning: failed to decode audio file {}", path.display());
            return None;
        };
        sink.append(source);
        if !autoplay {
            sink.pause();
        }
        Some(Self {
            _stream: stream,
            sink,
            path: path.to_path_buf(),
            started_at: autoplay.then(Instant::now),
            accum_secs: 0.0,
        })
    }

    pub fn set_playing(&mut self, playing: bool) {
        if playing {
            if self.started_at.is_none() {
                self.started_at = Some(Instant::now());
            }
            self.sink.play();
        } else {
            if let Some(t) = self.started_at.take() {
                self.accum_secs += t.elapsed().as_secs_f64();
            }
            self.sink.pause();
        }
    }

    pub fn restart(&mut self, playing: bool) {
        self.sink.stop();
        self.accum_secs = 0.0;
        self.started_at = playing.then(Instant::now);
        if let Ok(file) = File::open(&self.path) {
            if let Ok(source) = Decoder::new(BufReader::new(file)) {
                self.sink.append(source);
                if playing {
                    self.sink.play();
                } else {
                    self.sink.pause();
                }
            }
        }
    }

    pub fn position_secs(&self) -> f64 {
        let wall = self.accum_secs + self.started_at.map_or(0.0, |t| t.elapsed().as_secs_f64());
        // `rodio::Sink::get_pos` tracks decoded audio samples accurately on desktop hardware;
        // fall back to wall-clock if it stalls at 0 during startup.
        let sink_pos = self.sink.get_pos().as_secs_f64();
        if sink_pos > 0.01 {
            sink_pos
        } else {
            wall
        }
    }
}
