use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Profil resolusi dan kualitas untuk berkas video proxy pratinjau.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ProxyQuality {
    /// 540p — paling cepat untuk scrubbing dan proyek 4K multi-track.
    #[default]
    Low540p,
    /// 720p — seimbang antara ketajaman monitor dan kecepatan decode.
    Medium720p,
    /// 1080p — tajam untuk monitor besar saat sumber 4K/6K.
    High1080p,
}

impl ProxyQuality {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Low540p => "540p",
            Self::Medium720p => "720p",
            Self::High1080p => "1080p",
        }
    }

    pub fn max_short_side(self) -> u32 {
        match self {
            Self::Low540p => 540,
            Self::Medium720p => 720,
            Self::High1080p => 1080,
        }
    }

    pub fn crf(self) -> u8 {
        match self {
            Self::Low540p => 28,
            Self::Medium720p => 24,
            Self::High1080p => 22,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Low540p => "540p (Cepat)",
            Self::Medium720p => "720p (Seimbang)",
            Self::High1080p => "1080p (Tajam)",
        }
    }
}

/// Pengelola cache disk untuk berkas proxy video pratinjau.
/// Kunci berkas deterministik berbasis `(path, ukuran_file, mtime, kualitas)` sehingga
/// proxy otomatis terinvalidasi bila berkas sumber berubah di disk.
#[derive(Debug, Clone)]
pub struct ProxyCache {
    cache_dir: PathBuf,
}

impl Default for ProxyCache {
    fn default() -> Self {
        Self::default_cache()
    }
}

impl ProxyCache {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self { cache_dir }
    }

    /// Direktori cache proxy default (`%APPDATA%/Evetry/Rona/proxy_cache` atau `$HOME/Evetry/Rona/proxy_cache`).
    pub fn default_cache() -> Self {
        let base = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        Self::new(base.join("Evetry").join("Rona").join("proxy_cache"))
    }

    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    /// Menghitung path berkas proxy deterministik untuk sumber `source` dan `quality`.
    pub fn proxy_path_for(&self, source: &Path, quality: ProxyQuality) -> PathBuf {
        let canonical = std::fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());
        let mut h = DefaultHasher::new();
        canonical.to_string_lossy().hash(&mut h);
        quality.tag().hash(&mut h);
        if let Ok(meta) = std::fs::metadata(source) {
            meta.len().hash(&mut h);
            if let Ok(modified) = meta.modified() {
                if let Ok(dur) = modified.duration_since(UNIX_EPOCH) {
                    dur.as_secs().hash(&mut h);
                }
            }
        }
        let stem = source
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("media")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .take(24)
            .collect::<String>();
        let clean_stem = if stem.is_empty() {
            "media".to_string()
        } else {
            stem
        };
        let hash_hex = format!("{:016x}", h.finish());
        self.cache_dir
            .join(format!("{clean_stem}_{}_{}.mp4", hash_hex, quality.tag()))
    }

    /// Mengembalikan path proxy apabila sudah tersedia di cache disk dan tidak kosong.
    pub fn existing_proxy(&self, source: &Path, quality: ProxyQuality) -> Option<PathBuf> {
        let p = self.proxy_path_for(source, quality);
        let ok = std::fs::metadata(&p).is_ok_and(|m| m.is_file() && m.len() > 0);
        if ok {
            Some(p)
        } else {
            None
        }
    }

    /// Memilih path pratinjau: memakai proxy jika `proxy_enabled` dan tersedia, selain itu sumber asli.
    pub fn resolve_playback_path(
        &self,
        source: &Path,
        quality: ProxyQuality,
        proxy_enabled: bool,
    ) -> PathBuf {
        if proxy_enabled {
            if let Some(proxy) = self.existing_proxy(source, quality) {
                return proxy;
            }
        }
        source.to_path_buf()
    }

    /// Menghapus seluruh berkas `.mp4` pada direktori cache proxy dan mengembalikan jumlah berkas terhapus.
    pub fn clear_cache(&self) -> Result<usize, std::io::Error> {
        if !self.cache_dir.exists() {
            return Ok(0);
        }
        let mut removed = 0usize;
        for entry in std::fs::read_dir(&self.cache_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_file()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
            {
                std::fs::remove_file(&path)?;
                removed += 1;
            }
        }
        Ok(removed)
    }

    /// Menghitung total ukuran berkas proxy pada disk dalam byte.
    pub fn cache_size_bytes(&self) -> u64 {
        let Ok(rd) = std::fs::read_dir(&self.cache_dir) else {
            return 0;
        };
        rd.filter_map(Result::ok)
            .filter_map(|e| e.metadata().ok())
            .filter(|m| m.is_file())
            .map(|m| m.len())
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn proxy_cache_resolve_invalidation_and_clear_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("rona_proxy_test_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let src = tmp.join("clip_4k.mp4");
        std::fs::write(&src, b"dummy_source_v1").unwrap();

        let cache = ProxyCache::new(tmp.join("cache"));
        // Sebelum proxy dibuat, resolve selalu fallback ke sumber asli
        assert_eq!(
            cache.resolve_playback_path(&src, ProxyQuality::Low540p, true),
            src
        );

        // Simulasikan berkas proxy sudah dihasilkan
        let p_path = cache.proxy_path_for(&src, ProxyQuality::Low540p);
        std::fs::create_dir_all(cache.cache_dir()).unwrap();
        std::fs::write(&p_path, b"encoded_proxy_bytes").unwrap();

        assert_eq!(
            cache.resolve_playback_path(&src, ProxyQuality::Low540p, true),
            p_path
        );
        // Jika mode proxy nonaktif -> kembali ke sumber asli
        assert_eq!(
            cache.resolve_playback_path(&src, ProxyQuality::Low540p, false),
            src
        );
        assert!(cache.cache_size_bytes() > 0);

        // Jika ukuran sumber berubah -> kunci proxy otomatis berubah (invalidasi)
        std::fs::write(&src, b"dummy_source_v2_longer_content").unwrap();
        assert_ne!(cache.proxy_path_for(&src, ProxyQuality::Low540p), p_path);
        assert!(cache.existing_proxy(&src, ProxyQuality::Low540p).is_none());

        // Clear cache menghapus berkas proxy
        assert_eq!(cache.clear_cache().unwrap(), 1);
        assert_eq!(cache.cache_size_bytes(), 0);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
