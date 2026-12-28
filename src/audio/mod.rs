use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use glam::Vec3;
use rodio::source::ChannelVolume;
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
    cooldowns: HashMap<String, Instant>,
    pitch_counter: u32,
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
            cooldowns: HashMap::new(),
            pitch_counter: 0,
        }
    }

    #[allow(dead_code)] // Public audio device query reserved for game menus.
    pub fn is_available(&self) -> bool {
        self.sink.is_some()
    }

    pub fn is_music_playing(&self) -> bool {
        self.music.as_ref().is_some_and(|player| !player.empty())
    }

    #[allow(dead_code)] // Public music state query reserved for game menus.
    pub fn current_music_path(&self) -> Option<&str> {
        self.music_path.as_deref()
    }

    #[allow(dead_code)] // Public volume getter used by tests and settings screens.
    pub fn master_volume(&self) -> f32 {
        self.master_volume
    }

    #[allow(dead_code)] // Public volume setter reserved for settings screens.
    pub fn set_master_volume(&mut self, volume: f32) {
        self.master_volume = if volume.is_finite() {
            volume.clamp(0.0, 2.0)
        } else {
            0.0
        };
        self.apply_music_volume();
    }

    #[allow(dead_code)] // Public volume setter reserved for settings screens.
    pub fn set_music_volume(&mut self, volume: f32) {
        self.music_volume = if volume.is_finite() {
            volume.clamp(0.0, 2.0)
        } else {
            0.0
        };
        self.apply_music_volume();
    }

    #[allow(dead_code)] // Public volume setter reserved for settings screens.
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
        match crate::core::read_asset_bytes(&key) {
            Ok(bytes) => {
                self.sfx_cache.insert(key, Arc::from(bytes));
                true
            }
            Err(err) => {
                eprintln!("Warning: sound effect unavailable: {err}");
                false
            }
        }
    }

    /// Cache a sound effect only when the file exists; missing optional files
    /// return false without logging a warning.
    pub fn preload_sfx_optional(&mut self, relative_path: &str) -> bool {
        if !crate::core::asset_exists(relative_path) {
            return false;
        }
        let path = crate::core::asset_path(relative_path);
        let key = path.to_string_lossy().into_owned();
        if self.sfx_cache.contains_key(&key) {
            return true;
        }
        match crate::core::read_asset_bytes(&key) {
            Ok(bytes) => {
                self.sfx_cache.insert(key, Arc::from(bytes));
                true
            }
            Err(_) => false,
        }
    }

    /// Compute distance rolloff and equal-power pan for a positional source.
    /// Returns `(gain, pan)` where gain is in `0..=1` and pan is in `-1..=1`
    /// (`-1` = left, `+1` = right). A source at the listener is full gain,
    /// centered, and never produces NaN.
    pub fn spatial_params(
        source_pos: Vec3,
        listener_pos: Vec3,
        listener_right: Vec3,
        ref_distance: f32,
        max_distance: f32,
    ) -> (f32, f32) {
        if !source_pos.is_finite() || !listener_pos.is_finite() {
            return (0.0, 0.0);
        }
        let ref_distance = if ref_distance.is_finite() && ref_distance > 1e-4 {
            ref_distance
        } else {
            1.0
        };
        let max_distance = if max_distance.is_finite() {
            max_distance.max(ref_distance + 1e-4)
        } else {
            ref_distance * 100.0
        };
        let delta = source_pos - listener_pos;
        let distance = delta.length();
        if !distance.is_finite() {
            return (0.0, 0.0);
        }
        // Zero-distance guard: listener is on top of the source.
        if distance <= 1e-4 {
            return (1.0, 0.0);
        }
        if distance >= max_distance {
            return (0.0, 0.0);
        }
        // Smooth inverse-distance rolloff clamped at 1, then smooth far fade.
        let rolloff = (ref_distance / distance).clamp(0.0, 1.0);
        let t = ((distance - ref_distance) / (max_distance - ref_distance).max(1e-4))
            .clamp(0.0, 1.0);
        let far_fade = 1.0 - t * t * (3.0 - 2.0 * t);
        let gain = (rolloff * far_fade).clamp(0.0, 1.0);
        let right = if listener_right.is_finite() && listener_right.length_squared() > 1e-8 {
            listener_right.normalize()
        } else {
            Vec3::X
        };
        let pan = (delta / distance).dot(right).clamp(-1.0, 1.0);
        (
            if gain.is_finite() { gain } else { 0.0 },
            if pan.is_finite() { pan } else { 0.0 },
        )
    }

    fn take_cooldown(&mut self, key: Option<&str>, cooldown_secs: f32) -> bool {
        let Some(key) = key else {
            return true;
        };
        let cooldown_secs = if cooldown_secs.is_finite() {
            cooldown_secs.max(0.0)
        } else {
            0.0
        };
        let now = Instant::now();
        if let Some(last) = self.cooldowns.get(key) {
            if cooldown_secs > 0.0 && now.duration_since(*last).as_secs_f32() < cooldown_secs {
                return false;
            }
        }
        if self.cooldowns.len() > 128 {
            self.cooldowns.clear();
        }
        self.cooldowns.insert(key.to_string(), now);
        true
    }

    fn play_sfx_internal(
        &mut self,
        path: &Path,
        volume: f32,
        pan: f32,
        pitch: f32,
    ) -> bool {
        let path = Self::resolve_sfx_path(path);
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
            match crate::core::read_asset_bytes(&key) {
                Ok(data) => {
                    let bytes: Arc<[u8]> = Arc::from(data);
                    self.sfx_cache.insert(key, Arc::clone(&bytes));
                    bytes
                }
                Err(err) => {
                    eprintln!("Warning: sound effect unavailable: {err}");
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
        let base = volume.max(0.0) * self.sfx_volume * self.master_volume;
        if !base.is_finite() || base <= 0.0 {
            return true;
        }
        let pan = if pan.is_finite() { pan.clamp(-1.0, 1.0) } else { 0.0 };
        // Equal-power stereo pan using rodio's built-in ChannelVolume mixer.
        let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
        let left = base * angle.cos();
        let right = base * angle.sin();
        let pitch = if pitch.is_finite() {
            pitch.clamp(0.25, 4.0)
        } else {
            1.0
        };
        let source = ChannelVolume::new(decoder, vec![left, right]).speed(pitch);
        sink.mixer().add(source);
        true
    }

    /// Play a one-shot sound effect. Returns false (with a warning) on failure.
    pub fn play_sfx(&mut self, path: impl AsRef<Path>, volume: f32) -> bool {
        self.play_sfx_internal(path.as_ref(), volume, 0.0, 1.0)
    }

    /// Play a one-shot sound effect at a 3D world position. Uses
    /// [`Self::spatial_params`] for smooth rolloff and equal-power pan, then
    /// plays through rodio's `ChannelVolume` pan mixer. Spatial gain is applied
    /// directly so rodio's own inverse-square attenuation is not added twice.
    #[allow(clippy::too_many_arguments)]
    pub fn play_sfx_at(
        &mut self,
        path: impl AsRef<Path>,
        volume: f32,
        source_pos: Vec3,
        listener_pos: Vec3,
        listener_right: Vec3,
        ref_distance: f32,
        max_distance: f32,
    ) -> bool {
        let (gain, pan) = Self::spatial_params(
            source_pos,
            listener_pos,
            listener_right,
            ref_distance,
            max_distance,
        );
        if gain <= 1e-4 {
            return false;
        }
        self.play_sfx_internal(path.as_ref(), volume * gain, pan, 1.0)
    }

    /// Play a one-shot sound effect with a per-key cooldown and small pitch
    /// variation. Repeated impacts do not stack into clipping or sound robotic.
    pub fn play_sfx_varied(
        &mut self,
        path: impl AsRef<Path>,
        volume: f32,
        cooldown_key: Option<&str>,
        cooldown_secs: f32,
        pitch_variation: f32,
    ) -> bool {
        if !self.take_cooldown(cooldown_key, cooldown_secs) {
            return false;
        }
        self.pitch_counter = self.pitch_counter.wrapping_add(1);
        let step = ((self.pitch_counter.wrapping_mul(37) % 101) as f32 / 100.0) * 2.0 - 1.0;
        let variation = if pitch_variation.is_finite() {
            pitch_variation.abs().clamp(0.0, 0.25)
        } else {
            0.0
        };
        let pitch = 1.0 + step * variation;
        self.play_sfx_internal(path.as_ref(), volume, 0.0, pitch)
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
        let path_key = path.to_string_lossy().into_owned();
        let bytes = match crate::core::read_asset_bytes(&path_key) {
            Ok(bytes) => bytes,
            Err(err) => {
                eprintln!("Warning: music unavailable: {err}");
                return false;
            }
        };

        self.stop_music();
        self.music_volume = volume.max(0.0).clamp(0.0, 2.0);
        let Some(sink) = &self.sink else {
            return false;
        };
        let player = Player::connect_new(sink.mixer());
        if looped {
            let decoder = match Decoder::new_looped(Cursor::new(bytes)) {
                Ok(decoder) => decoder,
                Err(err) => {
                    eprintln!("Warning: failed to decode music file {}: {err}", path.display());
                    return false;
                }
            };
            player.append(decoder);
        } else {
            let decoder = match Decoder::new(Cursor::new(bytes)) {
                Ok(decoder) => decoder,
                Err(err) => {
                    eprintln!("Warning: failed to decode music file {}: {err}", path.display());
                    return false;
                }
            };
            player.append(decoder);
        }
        player.set_volume(self.effective_music_volume());
        self.music = Some(player);
        self.music_path = Some(path_key);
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
            cooldowns: HashMap::new(),
            pitch_counter: 0,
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
    fn spatial_params_handles_distance_and_pan() {
        let listener = Vec3::ZERO;
        let right = Vec3::X;

        // At the listener: full gain, centered, no NaN.
        let (gain, pan) = Audio::spatial_params(listener, listener, right, 2.0, 20.0);
        assert!(gain.is_finite() && pan.is_finite());
        assert!((gain - 1.0).abs() < 1e-6);
        assert!(pan.abs() < 1e-6);

        // At reference distance: full gain; right and left sources pan hard.
        let (gain, pan) = Audio::spatial_params(Vec3::new(2.0, 0.0, 0.0), listener, right, 2.0, 20.0);
        assert!((gain - 1.0).abs() < 1e-6);
        assert!((pan - 1.0).abs() < 1e-6);
        let (_, pan) = Audio::spatial_params(Vec3::new(-2.0, 0.0, 0.0), listener, right, 2.0, 20.0);
        assert!((pan + 1.0).abs() < 1e-6);

        // Between reference and maximum: smooth rolloff in (0, 1).
        let (mid_gain, _) = Audio::spatial_params(Vec3::new(6.0, 0.0, 0.0), listener, right, 2.0, 20.0);
        assert!(mid_gain > 0.0 && mid_gain < 1.0);

        // At or beyond max distance: silent.
        for distance in [20.0, 50.0] {
            let (gain, pan) = Audio::spatial_params(
                Vec3::new(distance, 0.0, 0.0),
                listener,
                right,
                2.0,
                20.0,
            );
            assert_eq!(gain, 0.0);
            assert!(pan.is_finite());
        }

        // Bad inputs and zero right vector stay finite.
        let (gain, pan) = Audio::spatial_params(Vec3::new(f32::NAN, 0.0, 0.0), listener, right, 2.0, 20.0);
        assert_eq!((gain, pan), (0.0, 0.0));
        let (gain, pan) = Audio::spatial_params(Vec3::new(1.0, 0.0, 0.0), listener, Vec3::ZERO, 2.0, 20.0);
        assert!(gain > 0.0 && pan.is_finite());
    }

    #[test]
    fn per_key_cooldown_suppresses_rapid_repeats() {
        let mut audio = silent_audio();
        assert!(audio.take_cooldown(Some("impact"), 0.2));
        assert!(!audio.take_cooldown(Some("impact"), 0.2));
        // A different key is independent.
        assert!(audio.take_cooldown(Some("pickup"), 0.2));
        // Zero cooldown always passes.
        assert!(audio.take_cooldown(Some("impact"), 0.0));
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

    #[test]
    fn preload_sfx_optional_skips_missing_files_quietly() {
        let mut audio = silent_audio();
        assert!(!audio.preload_sfx_optional("audio/definitely_missing_rage_sfx.wav"));
        assert!(audio.sfx_cache.is_empty());

        let path = std::env::temp_dir().join(format!(
            "rage_sfx_optional_test_{}_{}.wav",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::write(&path, b"optional-bytes").unwrap();
        let key = path.to_string_lossy().into_owned();
        assert!(audio.preload_sfx_optional(&key));
        assert_eq!(audio.sfx_cache.get(&key).unwrap().as_ref(), b"optional-bytes");
        let _ = std::fs::remove_file(&path);
        assert!(!audio.preload_sfx_optional("audio/definitely_missing_rage_sfx.wav"));
    }
}
