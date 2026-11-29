# Rona — Native Creative Studio

Rona adalah **Creative Studio** desktop berbasis **Rust**, **egui**, dan **GPU rendering (`wgpu`)** untuk menyunting video/reel, desain grafis, motion graphics, teks animasi, dan aset vektor secara cepat tanpa hambatan browser sandbox.

## Filosofi: Everything is Rona (`.rona`)

Project, Page, Layer, Group, Clip, Text, Element, Template, Transition, ShaderEffect, dan Audio semuanya direpresentasikan oleh satu pohon komposabel `Rona` di `rona-core` dan dikemas dalam satu format portabel **`.rona`**.

## Arsitektur Modular

```text
rona/
├── AGENTS.md            # Panduan arsitektur wajib (Rona-Core First)
└── crates/
    ├── rona-core/       # Sumber kebenaran tunggal: pohon Rona, style, animasi, evaluator, paket .rona
    ├── rona-render/     # Engine komposisi & rendering frame (wgpu / WGSL)
    ├── rona-text/       # Sistem tipografi & layout teks
    ├── rona-media/      # Demuxing, decoding, dan encoding video/audio
    ├── rona-reel/       # Tool editor timeline video & reel
    ├── rona-still/      # Tool desain gambar & grafis statis
    ├── rona-forma/      # Tool elemen & vektor parametrik
    ├── rona-spark/      # Tool efek & preset gerak
    ├── rona-relay/      # Tool integrasi & orkestrasi
    └── rona-app/        # Aplikasi desktop utama (UI egui terpadu)
```

## Prasyarat & Menjalankan

- **Rust toolchain** (1.80+)
- Menjalankan aplikasi dalam mode pengembangan:

```bash
cargo run -p rona-app
```

- Menjalankan unit test inti & memeriksa seluruh workspace:

```bash
cargo test -p rona-core
cargo check --workspace
```
