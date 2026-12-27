use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Cursor};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};

/// Minimal optional audio backend. Missing devices or files never panic.
pub struct Audio {
    sink: Option<MixerDeviceSink>,
    music: Option<Player>,
    music_path: Option<String>,
    master_volume: f32,
    music_volume: f32,
    sfx_volume: f32,
    muted: bool,
    sfx_cache: HashMap<String, Arc<[u8]>>,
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
            muted: false,
            sfx_cache: HashMap::new(),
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

    pub fn master_volume(&self) -> f32 {
        self.master_volume
    }

    pub fn set_master_volume(&mut self, volume: f32) {
        self.master_volume = if volume.is_finite() {
            volume.clamp(0.0, 2.0)
        } else {
            0.0
        };
        self.apply_music_volume();
    }

    pub fn set_music_volume(&mut self, volume: f32) {
        self.music_volume = if volume.is_finite() {
            volume.clamp(0.0, 2.0)
        } else {
            0.0
        };
        self.apply_music_volume();
    }

    pub fn set_sfx_volume(&mut self, volume: f32) {
        self.sfx_volume = if volume.is_finite() {
            volume.clamp(0.0, 2.0)
        } else {
            0.0
        };
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    /// Toggle mute and return the new mute state.
    pub fn toggle_mute(&mut self) -> bool {
        self.muted = !self.muted;
        self.apply_music_volume();
        self.muted
    }

    fn effective_music_volume(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            self.master_volume * self.music_volume
        }
    }

    fn apply_music_volume(&self) {
        if let Some(player) = &self.music {
            player.set_volume(self.effective_music_volume());
        }
    }

    fn open_decoder(path: &Path) -> Result<Decoder<BufReader<File>>, String> {
        let file = File::open(path)
            .map_err(|err| format!("failed to open audio file {}: {err}", path.display()))?;
        Decoder::new(BufReader::new(file))
            .map_err(|err| format!("failed to decode audio file {}: {err}", path.display()))
    }

    fn resolve_sfx_path(path: &Path) -> PathBuf {
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            crate::core::asset_path(&path.to_string_lossy())
        }
    }

    /// Read raw sound effect bytes into memory so later plays skip disk reads.
    pub fn preload_sfx(&mut self, relative_path: &str) -> bool {
        let path = crate::core::asset_path(relative_path);
        let key = path.to_string_lossy().into_owned();
        if self.sfx_cache.contains_key(&key) {
            return true;
        }
        if !path.exists() {
            eprintln!(
                "Warning: sound effect file not found: {}.",
                path.display()
            );
            return false;
        }
        match std::fs::read(&path) {
            Ok(bytes) => {
                self.sfx_cache.insert(key, Arc::from(bytes));
                true
            }
            Err(err) => {
                eprintln!(
                    "Warning: failed to read sound effect {}: {err}",
                    path.display()
                );
                false
            }
        }
    }

    /// Play a one-shot sound effect. Returns false (with a warning) on failure.
    pub fn play_sfx(&mut self, path: impl AsRef<Path>, volume: f32) -> bool {
        let path = Self::resolve_sfx_path(path.as_ref());
        if self.sink.is_none() {
            eprintln!(
                "Warning: cannot play sound effect {}: audio unavailable.",
                path.display()
            );
            return false;
        }
        let key = path.to_string_lossy().into_owned();
        let bytes = if let Some(bytes) = self.sfx_cache.get(&key) {
            Arc::clone(bytes)
        } else {
            if !path.exists() {
                eprintln!(
                    "Warning: sound effect file not found: {}.",
                    path.display()
                );
                return false;
            }
            match std::fs::read(&path) {
                Ok(data) => {
                    let bytes: Arc<[u8]> = Arc::from(data);
                    self.sfx_cache.insert(key, Arc::clone(&bytes));
                    bytes
                }
                Err(err) => {
                    eprintln!(
                        "Warning: failed to read sound effect {}: {err}",
                        path.display()
                    );
                    return false;
                }
            }
        };
        if self.muted {
            return true;
        }
        let decoder = match Decoder::new(Cursor::new(bytes)) {
            Ok(decoder) => decoder,
            Err(err) => {
                eprintln!("Warning: failed to decode sound effect {}: {err}", path.display());
                return false;
            }
        };
        let Some(sink) = &self.sink else {
            return false;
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
        player.set_volume(self.effective_music_volume());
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

#[cfg(test)]
mod tests {
    use super::*;

    fn silent_audio() -> Audio {
        Audio {
            sink: None,
            music: None,
            music_path: None,
            master_volume: 1.0,
            music_volume: 0.7,
            sfx_volume: 0.9,
            muted: false,
            sfx_cache: HashMap::new(),
        }
    }

    #[test]
    fn volume_setters_clamp_values() {
        let mut audio = silent_audio();
        audio.set_master_volume(5.0);
        assert_eq!(audio.master_volume(), 2.0);
        audio.set_master_volume(-3.0);
        assert_eq!(audio.master_volume(), 0.0);
        audio.set_master_volume(f32::NAN);
        assert_eq!(audio.master_volume(), 0.0);
        audio.set_music_volume(4.0);
        assert_eq!(audio.music_volume, 2.0);
        audio.set_sfx_volume(-1.0);
        assert_eq!(audio.sfx_volume, 0.0);
    }

    #[test]
    fn mute_toggles_without_audio_device() {
        let mut audio = silent_audio();
        assert!(!audio.is_muted());
        assert!(audio.toggle_mute());
        assert!(audio.is_muted());
        assert_eq!(audio.effective_music_volume(), 0.0);
        assert!(!audio.toggle_mute());
        assert!(!audio.is_muted());
        assert!((audio.effective_music_volume() - 0.7).abs() < 1e-6);
    }

    #[test]
    fn preload_sfx_caches_file_bytes() {
        let path = std::env::temp_dir().join(format!(
            "rage_sfx_cache_test_{}_{}.wav",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::write(&path, b"raw-test-bytes").unwrap();
        let mut audio = silent_audio();
        assert!(audio.preload_sfx(&path.to_string_lossy()));
        let key = path.to_string_lossy().into_owned();
        assert_eq!(audio.sfx_cache.get(&key).unwrap().as_ref(), b"raw-test-bytes");
        assert!(audio.preload_sfx(&path.to_string_lossy()));
        let _ = std::fs::remove_file(&path);
    }
}
