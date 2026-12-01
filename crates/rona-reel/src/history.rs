use std::time::{Duration, Instant};

use rona_core::Rona;
use uuid::Uuid;

/// Batas maksimum riwayat Undo yang disimpan di memori.
pub const DEFAULT_MAX_HISTORY: usize = 60;

/// Jendela waktu penggabungan (coalescing) untuk aksi kontinu seperti geser slider,
/// drag klip di kanvas/timeline, atau mengetik teks agar 1 sesi geser = 1 langkah Undo.
pub const DEFAULT_COALESCE_WINDOW: Duration = Duration::from_millis(800);

/// Potret keadaan dokumen proyek Reel untuk satu langkah Undo/Redo.
#[derive(Debug, Clone)]
pub struct ReelSnapshot {
    /// Label aksi berbahasa manusia yang ditampilkan pada tooltip Undo/Redo.
    pub label: String,
    /// Pohon dokumen proyek Rona lengkap pada titik sebelum/sesudah mutasi.
    pub root: Rona,
    /// Indeks track terpilih saat snapshot diambil.
    pub selected_track: usize,
    /// ID klip terpilih saat snapshot diambil.
    pub selected_clip_id: Option<Uuid>,
}

/// Pengelola tumpukan Undo/Redo untuk `ReelWorkspace` dengan dukungan coalescing.
#[derive(Debug, Clone)]
pub struct ReelHistory {
    undo_stack: Vec<ReelSnapshot>,
    redo_stack: Vec<ReelSnapshot>,
    max_entries: usize,
    coalesce_window: Duration,
    last_coalesce: Option<(String, Instant)>,
}

impl Default for ReelHistory {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_HISTORY, DEFAULT_COALESCE_WINDOW)
    }
}

impl ReelHistory {
    pub fn new(max_entries: usize, coalesce_window: Duration) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            max_entries: max_entries.max(1),
            coalesce_window,
            last_coalesce: None,
        }
    }

    /// Menyimpan snapshot untuk aksi diskrit (mis. potong, hapus, tambah klip/mask/transisi).
    pub fn push(&mut self, snapshot: ReelSnapshot) {
        if self.undo_stack.len() >= self.max_entries {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snapshot);
        self.redo_stack.clear();
        self.last_coalesce = None;
    }

    /// Menyimpan snapshot untuk aksi kontinu (slider/drag/typing) dengan penggabungan berbasis kunci.
    /// Jika kunci sama dipanggil berulang dalam jendela waktu `coalesce_window`, snapshot awal
    /// sebelum drag tetap dipertahankan sehingga seluruh gerakan menjadi satu langkah Undo.
    pub fn push_coalesced(&mut self, snapshot: ReelSnapshot, coalesce_key: &str) {
        self.push_coalesced_at(snapshot, coalesce_key, Instant::now());
    }

    pub(crate) fn push_coalesced_at(
        &mut self,
        snapshot: ReelSnapshot,
        coalesce_key: &str,
        now: Instant,
    ) {
        if !self.undo_stack.is_empty() {
            if let Some((last_key, last_at)) = &self.last_coalesce {
                if last_key == coalesce_key
                    && now.saturating_duration_since(*last_at) <= self.coalesce_window
                {
                    self.last_coalesce = Some((coalesce_key.to_string(), now));
                    self.redo_stack.clear();
                    return;
                }
            }
        }
        if self.undo_stack.len() >= self.max_entries {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snapshot);
        self.redo_stack.clear();
        self.last_coalesce = Some((coalesce_key.to_string(), now));
    }

    /// Mengembalikan snapshot sebelumnya dan mendorong keadaan saat ini ke tumpukan Redo.
    pub fn undo(&mut self, mut current: ReelSnapshot) -> Option<ReelSnapshot> {
        let prev = self.undo_stack.pop()?;
        current.label = prev.label.clone();
        self.redo_stack.push(current);
        self.last_coalesce = None;
        Some(prev)
    }

    /// Mengulangi snapshot dari tumpukan Redo dan mendorong keadaan saat ini ke tumpukan Undo.
    pub fn redo(&mut self, mut current: ReelSnapshot) -> Option<ReelSnapshot> {
        let next = self.redo_stack.pop()?;
        current.label = next.label.clone();
        self.undo_stack.push(current);
        self.last_coalesce = None;
        Some(next)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo_stack.last().map(|s| s.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo_stack.last().map(|s| s.label.as_str())
    }

    pub fn undo_count(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_count(&self) -> usize {
        self.redo_stack.len()
    }

    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.last_coalesce = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rona_core::{RonaBody, RonaKind};

    fn snap(label: &str, name: &str) -> ReelSnapshot {
        ReelSnapshot {
            label: label.to_string(),
            root: Rona::new(RonaKind::Project, name, RonaBody::Empty),
            selected_track: 1,
            selected_clip_id: None,
        }
    }

    #[test]
    fn discrete_undo_redo_preserves_labels_and_state() {
        let mut h = ReelHistory::default();
        assert!(!h.can_undo());
        assert!(!h.can_redo());

        h.push(snap("Potong Klip", "v0"));
        assert!(h.can_undo());
        assert_eq!(h.undo_label(), Some("Potong Klip"));

        let restored = h.undo(snap("", "v1")).expect("undo should succeed");
        assert_eq!(restored.root.name, "v0");
        assert_eq!(restored.label, "Potong Klip");
        assert!(!h.can_undo());
        assert!(h.can_redo());
        assert_eq!(h.redo_label(), Some("Potong Klip"));

        let redone = h.redo(snap("", "v0")).expect("redo should succeed");
        assert_eq!(redone.root.name, "v1");
        assert_eq!(redone.label, "Potong Klip");
        assert!(h.can_undo());
        assert!(!h.can_redo());
    }

    #[test]
    fn coalesced_drag_collapses_into_single_undo_step() {
        let mut h = ReelHistory::new(10, Duration::from_millis(800));
        let t0 = Instant::now();

        h.push_coalesced_at(snap("Geser Klip", "pos_0"), "move:clip1", t0);
        h.push_coalesced_at(
            snap("Geser Klip", "pos_1"),
            "move:clip1",
            t0 + Duration::from_millis(100),
        );
        h.push_coalesced_at(
            snap("Geser Klip", "pos_2"),
            "move:clip1",
            t0 + Duration::from_millis(300),
        );
        assert_eq!(h.undo_count(), 1);

        // Setelah jeda melebihi window, drag baru membuat entri undo baru
        h.push_coalesced_at(
            snap("Geser Klip", "pos_3"),
            "move:clip1",
            t0 + Duration::from_millis(1500),
        );
        assert_eq!(h.undo_count(), 2);

        let r1 = h.undo(snap("", "pos_4")).unwrap();
        assert_eq!(r1.root.name, "pos_3");
        let r2 = h.undo(snap("", "pos_3")).unwrap();
        assert_eq!(r2.root.name, "pos_0");
    }

    #[test]
    fn new_edit_clears_redo_and_respects_max_entries() {
        let mut h = ReelHistory::new(3, Duration::from_millis(800));
        h.push(snap("A", "s0"));
        h.push(snap("B", "s1"));
        h.push(snap("C", "s2"));
        h.push(snap("D", "s3"));
        assert_eq!(h.undo_count(), 3);
        assert_eq!(h.undo_label(), Some("D"));

        let _ = h.undo(snap("", "s4")).unwrap();
        assert!(h.can_redo());
        h.push(snap("E", "s3"));
        assert!(!h.can_redo());
    }
}
