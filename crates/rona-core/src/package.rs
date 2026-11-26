use crate::{RonaError, RonaProject};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub struct RonaPackage;

impl RonaPackage {
    /// Menyimpan proyek dan seluruh asetnya menjadi 1 file arsip tunggal `.rona`
    pub fn save<P: AsRef<Path>>(project: &RonaProject, output_path: P) -> Result<(), RonaError> {
        let file = File::create(output_path)?;
        let mut zip = ZipWriter::new(file);

        // 1. Tulis project.json (Metadata terkompresi Deflate)
        let json_data = serde_json::to_vec_pretty(project)?;
        let json_options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated);

        zip.start_file("project.json", json_options)?;
        zip.write_all(&json_data)?;

        // 2. Selesaikan penulisan file .rona
        zip.finish()?;
        tracing::info!("Proyek .rona berhasil disimpan untuk ID: {}", project.id);
        Ok(())
    }

    /// Membaca file .rona dan mem-parsing data proyek utama
    pub fn open<P: AsRef<Path>>(input_path: P) -> Result<RonaProject, RonaError> {
        let file = File::open(input_path)?;
        let mut archive = ZipArchive::new(file)?;

        // Cari dan baca project.json
        let mut project_file = archive
            .by_name("project.json")
            .map_err(|_| RonaError::InvalidPackage("project.json tidak ditemukan di file .rona".into()))?;

        let mut content = Vec::new();
        project_file.read_to_end(&mut content)?;

        let project: RonaProject = serde_json::from_slice(&content)?;
        tracing::info!("Proyek .rona berhasil dimuat: '{}' ({})", project.title, project.id);
        Ok(project)
    }
}
