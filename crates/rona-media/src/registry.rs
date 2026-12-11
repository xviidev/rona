use std::sync::{Arc, OnceLock, RwLock};

use crate::backend::MediaBackend;
use crate::types::HardwareAccelPreference;

static ACTIVE_BACKEND: OnceLock<RwLock<Option<Arc<dyn MediaBackend>>>> = OnceLock::new();
static HW_ACCEL_PREF: OnceLock<RwLock<HardwareAccelPreference>> = OnceLock::new();

fn active_backend_slot() -> &'static RwLock<Option<Arc<dyn MediaBackend>>> {
    ACTIVE_BACKEND.get_or_init(|| RwLock::new(None))
}

fn hw_accel_slot() -> &'static RwLock<HardwareAccelPreference> {
    HW_ACCEL_PREF.get_or_init(|| RwLock::new(HardwareAccelPreference::Auto))
}

/// Mengatur preferensi akselerasi hardware global untuk backend default.
pub fn set_hardware_accel_preference(pref: HardwareAccelPreference) {
    if let Ok(mut guard) = hw_accel_slot().write() {
        *guard = pref;
    }
}

/// Mengembalikan preferensi akselerasi hardware global saat ini.
pub fn hardware_accel_preference() -> HardwareAccelPreference {
    hw_accel_slot()
        .read()
        .map(|g| *g)
        .unwrap_or(HardwareAccelPreference::Auto)
}

/// Mendaftarkan backend media aktif kustom (misalnya Android `MediaCodec`, Browser `WebCodecs`,
/// atau backend pengujian).
pub fn set_active_backend(backend: Arc<dyn MediaBackend>) {
    if let Ok(mut guard) = active_backend_slot().write() {
        *guard = Some(backend);
    }
}

/// Menghapus backend kustom yang terdaftar agar kembali ke [`default_backend`].
pub fn clear_active_backend() {
    if let Ok(mut guard) = active_backend_slot().write() {
        *guard = None;
    }
}

/// Mengembalikan backend media aktif: prioritas backend yang didaftarkan via [`set_active_backend`],
/// lalu fallback ke [`default_backend`].
pub fn active_backend() -> Option<Arc<dyn MediaBackend>> {
    if let Ok(guard) = active_backend_slot().read() {
        if let Some(ref b) = *guard {
            return Some(Arc::clone(b));
        }
    }
    default_backend()
}

/// Mengembalikan backend media default platform sesuai fitur kompilasi aktif.
pub fn default_backend() -> Option<Arc<dyn MediaBackend>> {
    #[cfg(feature = "ffmpeg")]
    {
        let cfg = crate::backends::ffmpeg::FfmpegConfig {
            hardware_accel: hardware_accel_preference(),
            ..Default::default()
        };
        Some(Arc::new(crate::backends::ffmpeg::FfmpegBackend::with_config(cfg)))
    }
    #[cfg(not(feature = "ffmpeg"))]
    {
        None
    }
}
