/// Export pixel format for async double-buffered GPU readback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    /// Straight RGBA8 (`width * height * 4` bytes).
    Rgba8,
    /// Planar Y + interleaved UV (`width * height * 3 / 2` bytes, -62.5% bandwidth vs RGBA8).
    Nv12 { bt709: bool },
}

/// Target destination for `RenderContext::render_to_target`.
pub enum RenderTarget<'a> {
    /// Zero-copy GPU texture view (e.g. `egui_wgpu` native texture, Android ANativeWindow).
    TextureView(&'a wgpu::TextureView),
    /// Synchronous straight-RGBA8 CPU readback.
    RgbaCpu,
    /// Asynchronous double-buffered NV12 readback ring slot (`0` or `1`).
    Nv12AsyncRing { slot: usize, bt709: bool },
    /// Static SVG string output (for `rona-forma` vector export).
    #[cfg(feature = "svg")]
    Svg,
}

/// Ticket returned by `RenderContext::submit_export_frame` for pipelined async GPU->CPU export.
/// Stores `wgpu::SubmissionIndex` so `collect_export_frame` waits specifically for frame `N-1`
/// while the GPU renders frame `N` in parallel.
pub struct AsyncExportTicket {
    pub slot: usize,
    pub format: ExportFormat,
    pub(crate) byte_len: u64,
    pub(crate) unpadded_bpr: u32,
    pub(crate) padded_bpr: u32,
    pub(crate) height: u32,
    pub(crate) submission_index: Option<wgpu::SubmissionIndex>,
    pub(crate) rx: Option<std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>>,
    pub(crate) pre_encoded: Option<std::sync::Arc<Vec<u8>>>,
    pub(crate) readback_buf: Option<wgpu::Buffer>,
}

/// Output returned by `RenderContext::render_to_target`.
pub enum RenderOutput {
    TextureWritten,
    Rgba(Vec<u8>),
    AsyncExport(AsyncExportTicket),
    #[cfg(feature = "svg")]
    Svg(String),
}
