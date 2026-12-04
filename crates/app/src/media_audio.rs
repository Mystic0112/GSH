use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::time::Duration;

use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink, Source};

pub struct AudioPlayer {
    _stream: OutputStream,
    sink: Sink,
    duration: Option<Duration>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct AudioStatus {
    pub playing: bool,
    pub position_seconds: f32,
    pub duration_seconds: f32,
    pub volume: f32,
}

impl AudioPlayer {
    pub fn open(path: &Path) -> Result<Self, String> {
        let stream =
            OutputStreamBuilder::open_default_stream().map_err(|error| error.to_string())?;
        let file = File::open(path).map_err(|error| error.to_string())?;
        let decoder = Decoder::try_from(BufReader::new(file)).map_err(|error| error.to_string())?;
        let duration = decoder.total_duration();
        let sink = Sink::connect_new(stream.mixer());
        sink.append(decoder);
        sink.pause();
        Ok(Self {
            _stream: stream,
            sink,
            duration,
        })
    }

    pub fn toggle(&self) {
        if self.sink.is_paused() {
            self.sink.play();
        } else {
            self.sink.pause();
        }
    }

    pub fn pause(&self) {
        self.sink.pause();
    }

    pub fn seek(&self, seconds: f32) {
        let position = Duration::from_secs_f32(seconds.max(0.0));
        let _ = self.sink.try_seek(position);
    }

    pub fn set_volume(&self, volume: f32) {
        self.sink.set_volume(volume.clamp(0.0, 1.0));
    }

    pub fn status(&self) -> AudioStatus {
        AudioStatus {
            playing: !self.sink.is_paused() && !self.sink.empty(),
            position_seconds: self.sink.get_pos().as_secs_f32(),
            duration_seconds: self.duration.map_or(0.0, |duration| duration.as_secs_f32()),
            volume: self.sink.volume(),
        }
    }
}
