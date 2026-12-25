//! Binary server MCP Rona (JSON-RPC 2.0 via stdio) untuk klien agen seperti Claude Desktop,
//! Cursor, dan VS Code.
//!
//! Contoh:
//! `rona-mcp-server --project demo.rona --asset-dir assets --input-root media`
//!
//! Protokol hanya ditulis ke `stdout`; seluruh log/diagnostik ditulis ke `stderr`.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use rona_core::{load_package, Scene};
use rona_mcp::RonaMcpSession;
use rona_script::BoaScriptRuntime;

const USAGE: &str = "\
rona-mcp-server - server MCP (stdio) untuk Rona

OPSI:
  --project <path.rona>   Muat proyek bila ada, buat baru bila belum ada; auto-save ke path ini
  --asset-dir <dir>       Direktori keluaran aset hasil generate (juga diizinkan sebagai masukan)
  --input-root <dir>      Direktori yang boleh dibaca tool AI sebagai masukan (boleh diulang)
  --width <px>            Lebar proyek baru (default 1080)
  --height <px>           Tinggi proyek baru (default 1920)
  --fps <n>               FPS proyek baru (default 30)
  --all-tools             Ekspos seluruh 29+ tool MCP di tools/list (default: 7 tool standar)
  -h, --help              Tampilkan bantuan ini
";

struct Options {
    project: Option<PathBuf>,
    asset_dir: Option<PathBuf>,
    input_roots: Vec<PathBuf>,
    width: u32,
    height: u32,
    fps: u32,
    all_tools: bool,
}

fn parse_args() -> Result<Option<Options>, String> {
    let mut opts = Options {
        project: None,
        asset_dir: None,
        input_roots: Vec::new(),
        width: 1080,
        height: 1920,
        fps: 30,
        all_tools: false,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} membutuhkan nilai"));
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--project" => opts.project = Some(PathBuf::from(value("--project")?)),
            "--asset-dir" => opts.asset_dir = Some(PathBuf::from(value("--asset-dir")?)),
            "--input-root" => opts.input_roots.push(PathBuf::from(value("--input-root")?)),
            "--width" => opts.width = parse_num("--width", &value("--width")?)?,
            "--height" => opts.height = parse_num("--height", &value("--height")?)?,
            "--fps" => opts.fps = parse_num("--fps", &value("--fps")?)?,
            "--all-tools" => opts.all_tools = true,
            other => return Err(format!("Argumen tidak dikenal: {other}")),
        }
    }
    Ok(Some(opts))
}

fn parse_num(name: &str, raw: &str) -> Result<u32, String> {
    raw.parse::<u32>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| format!("{name} harus berupa bilangan bulat positif, dapat '{raw}'"))
}

fn run() -> Result<(), String> {
    let opts = match parse_args()? {
        Some(o) => o,
        None => {
            eprint!("{USAGE}");
            return Ok(());
        }
    };

    let scene = match &opts.project {
        Some(path) if path.exists() => {
            let pkg = load_package(path)
                .map_err(|e| format!("Gagal memuat proyek '{}': {e}", path.display()))?;
            eprintln!("Proyek dimuat: {}", path.display());
            pkg.scene
        }
        _ => Scene::new("Untitled", opts.width.max(64), opts.height.max(64), opts.fps),
    };

    let mut session =
        RonaMcpSession::new(scene).with_script_runtime(Arc::new(BoaScriptRuntime::new()));
    session.asset_output_dir = opts.asset_dir;
    session.input_roots = opts.input_roots;
    session.expose_all_tools = opts.all_tools;

    session
        .serve_stdio_with_path(opts.project.as_deref())
        .map_err(|e| format!("Server berhenti karena error I/O: {e}"))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {msg}\n\n{USAGE}");
            ExitCode::FAILURE
        }
    }
}
