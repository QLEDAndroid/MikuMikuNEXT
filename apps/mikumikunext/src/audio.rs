//! Optional synced audio playback via `rodio` (WAV/MP3/OGG).
//! Fails gracefully without panicking on headless or device-less machines.

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

use rodio::{Decoder, OutputStream, Sink};

pub struct AudioPlayer {
    _stream: OutputStream,
    sink: Sink,
    path: PathBuf,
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
        })
    }

    pub fn set_playing(&self, playing: bool) {
        if playing {
            self.sink.play();
        } else {
            self.sink.pause();
        }
    }

    pub fn restart(&self, playing: bool) {
        self.sink.stop();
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
}
