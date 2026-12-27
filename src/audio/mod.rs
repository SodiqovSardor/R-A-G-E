use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};

/// Minimal optional audio backend. Missing devices or files never panic.
pub struct Audio {
    sink: Option<MixerDeviceSink>,
    music: Option<Player>,
    music_path: Option<String>,
    master_volume: f32,
    music_volume: f32,
    sfx_volume: f32,
}

impl Audio {
    pub fn new() -> Self {
        let sink = match DeviceSinkBuilder::open_default_sink() {
            Ok(mut sink) => {
                sink.log_on_drop(false);
                Some(sink)
            }
            Err(err) => {
                eprintln!("Warning: audio output unavailable ({err}); running silent.");
                None
            }
        };
        Self {
            sink,
            music: None,
            music_path: None,
            master_volume: 1.0,
            music_volume: 0.7,
            sfx_volume: 0.9,
        }
    }

    pub fn is_available(&self) -> bool {
        self.sink.is_some()
    }

    pub fn is_music_playing(&self) -> bool {
        self.music.as_ref().is_some_and(|player| !player.empty())
    }

    pub fn current_music_path(&self) -> Option<&str> {
        self.music_path.as_deref()
    }

    pub fn set_master_volume(&mut self, volume: f32) {
        self.master_volume = volume.clamp(0.0, 2.0);
        self.apply_music_volume();
    }

    pub fn set_music_volume(&mut self, volume: f32) {
        self.music_volume = volume.clamp(0.0, 2.0);
        self.apply_music_volume();
    }

    pub fn set_sfx_volume(&mut self, volume: f32) {
        self.sfx_volume = volume.clamp(0.0, 2.0);
    }

    fn apply_music_volume(&self) {
        if let Some(player) = &self.music {
            player.set_volume(self.master_volume * self.music_volume);
        }
    }

    fn open_decoder(path: &Path) -> Result<Decoder<BufReader<File>>, String> {
        let file = File::open(path)
            .map_err(|err| format!("failed to open audio file {}: {err}", path.display()))?;
        Decoder::new(BufReader::new(file))
            .map_err(|err| format!("failed to decode audio file {}: {err}", path.display()))
    }

    /// Play a one-shot sound effect. Returns false (with a warning) on failure.
    pub fn play_sfx(&mut self, path: impl AsRef<Path>, volume: f32) -> bool {
        let path = path.as_ref();
        let Some(sink) = &self.sink else {
            eprintln!(
                "Warning: cannot play sound effect {}: audio unavailable.",
                path.display()
            );
            return false;
        };
        if !path.exists() {
            eprintln!(
                "Warning: sound effect file not found: {}.",
                path.display()
            );
            return false;
        }
        let decoder = match Self::open_decoder(path) {
            Ok(decoder) => decoder,
            Err(err) => {
                eprintln!("Warning: {err}");
                return false;
            }
        };
        let gain = (volume.max(0.0) * self.sfx_volume * self.master_volume).max(0.0);
        sink.mixer().add(decoder.amplify(gain));
        true
    }

    /// Start background music, optionally looping it.
    pub fn play_music(
        &mut self,
        path: impl AsRef<Path>,
        volume: f32,
        looped: bool,
    ) -> bool {
        let path = path.as_ref();
        if self.sink.is_none() {
            eprintln!(
                "Warning: cannot play music {}: audio unavailable.",
                path.display()
            );
            return false;
        }
        if !path.exists() {
            eprintln!("Warning: music file not found: {}.", path.display());
            return false;
        }

        self.stop_music();
        self.music_volume = volume.max(0.0).clamp(0.0, 2.0);
        let Some(sink) = &self.sink else {
            return false;
        };
        let player = Player::connect_new(sink.mixer());
        if looped {
            let file = match File::open(path) {
                Ok(file) => file,
                Err(err) => {
                    eprintln!(
                        "Warning: failed to open music file {}: {err}",
                        path.display()
                    );
                    return false;
                }
            };
            let decoder = match Decoder::new_looped(BufReader::new(file)) {
                Ok(decoder) => decoder,
                Err(err) => {
                    eprintln!(
                        "Warning: failed to decode music file {}: {err}",
                        path.display()
                    );
                    return false;
                }
            };
            player.append(decoder);
        } else {
            let decoder = match Self::open_decoder(path) {
                Ok(decoder) => decoder,
                Err(err) => {
                    eprintln!("Warning: {err}");
                    return false;
                }
            };
            player.append(decoder);
        }
        player.set_volume(self.master_volume * self.music_volume);
        self.music = Some(player);
        self.music_path = Some(path.to_string_lossy().into_owned());
        true
    }

    pub fn stop_music(&mut self) {
        if let Some(player) = self.music.take() {
            player.stop();
        }
        self.music_path = None;
    }
}

impl Default for Audio {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.stop_music();
    }
}
