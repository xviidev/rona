# Rona — Native Video Studio

Rona adalah studio video editor desktop berbasis **Rust**, **Slint**, dan **GPU rendering (wgpu)** yang dirancang untuk performa pengeditan dan render video berkecepatan tinggi tanpa hambatan browser sandbox.

## Arsitektur Modular

```
rona/
├── ui/                  # Tampilan & komponen antarmuka Slint (.slint)
└── crates/
    ├── rona-core/       # Skema data timeline, tracks, clips, transform, dan timebase
    ├── rona-render/     # Engine komposisi frame wgpu (WGSL compute & shader)
    ├── rona-text/       # Sistem tipografi & layout teks (cosmic-text + fontdb + swash)
    ├── rona-media/      # Demuxing, decoding, dan encoding video/audio
    └── rona-app/        # Aplikasi desktop utama (menghubungkan UI Slint dan engine)
```

## Prasyarat & Menjalankan

- **Rust toolchain** (1.80+)
- Menjalankan aplikasi dalam mode pengembangan:

```bash
cargo run -p rona-app
```

- Memeriksa kode (*typecheck*):

```bash
cargo check --workspace
```
