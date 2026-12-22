export type StudioPlatform = "desktop" | "web";

export type VideoBackendKind = "ffmpeg" | "mediabunny" | "unavailable";

export interface PlatformCapabilities {
  platform: StudioPlatform;
  /** Native Tauri wgpu::Surface zero-copy viewport (Windows/macOS/Linux desktop) */
  nativeGpuSurface: boolean;
  /** Akses filesystem OS langsung + native file dialogs */
  nativeFilesystem: boolean;
  /** Ekspor video tersedia (FFmpeg/GPU di Desktop atau Mediabunny/WebCodecs di Web) */
  videoExport: boolean;
  /** Backend media aktif untuk encoding/decoding video & audio */
  videoBackend: VideoBackendKind;
  /** WebCodecs API tersedia di browser */
  webCodecsAvailable: boolean;
  /** WebGPU tersedia di browser (siap untuk rona-wasm WebGPU tahap 2) */
  webGpuAvailable: boolean;
  /** Label singkat untuk tampilan UI */
  badgeLabel: string;
}

export function isDesktopTauri(): boolean {
  if (typeof window === "undefined") return false;
  const w = window as unknown as {
    __TAURI__?: { core?: { invoke?: unknown } };
    __TAURI_INTERNALS__?: unknown;
  };
  return Boolean(w.__TAURI__?.core?.invoke || w.__TAURI_INTERNALS__);
}

export function getStudioPlatform(): StudioPlatform {
  return isDesktopTauri() ? "desktop" : "web";
}

export function getPlatformCapabilities(): PlatformCapabilities {
  const desktop = isDesktopTauri();
  const webGpuAvailable =
    typeof navigator !== "undefined" &&
    Boolean((navigator as unknown as { gpu?: unknown }).gpu);
  const webCodecsAvailable =
    typeof window !== "undefined" &&
    typeof (window as unknown as { VideoEncoder?: unknown }).VideoEncoder !== "undefined" &&
    typeof (window as unknown as { VideoDecoder?: unknown }).VideoDecoder !== "undefined";

  if (desktop) {
    return {
      platform: "desktop",
      nativeGpuSurface: true,
      nativeFilesystem: true,
      videoExport: true,
      videoBackend: "ffmpeg",
      webCodecsAvailable,
      webGpuAvailable,
      badgeLabel: "Desktop",
    };
  }

  return {
    platform: "web",
    nativeGpuSurface: false,
    nativeFilesystem: false,
    videoExport: webCodecsAvailable,
    videoBackend: webCodecsAvailable ? "mediabunny" : "unavailable",
    webCodecsAvailable,
    webGpuAvailable,
    badgeLabel: webGpuAvailable
      ? "Web · WebGPU & Mediabunny"
      : webCodecsAvailable
        ? "Web · Mediabunny"
        : "Web Studio",
  };
}

/** Membuka file picker browser standar tanpa dependensi OS native */
export function pickBrowserFiles(accept: string, multiple = false): Promise<File[]> {
  return new Promise((resolve) => {
    if (typeof document === "undefined") {
      resolve([]);
      return;
    }
    const input = document.createElement("input");
    input.type = "file";
    input.accept = accept;
    input.multiple = multiple;
    input.style.display = "none";
    const cleanup = () => {
      input.remove();
    };
    input.onchange = () => {
      const files = input.files ? Array.from(input.files) : [];
      cleanup();
      resolve(files);
    };
    input.oncancel = () => {
      cleanup();
      resolve([]);
    };
    document.body.appendChild(input);
    input.click();
  });
}

/** Mengunduh file hasil export atau proyek di browser */
export function downloadBrowserBlob(blob: Blob, filename: string): void {
  if (typeof document === "undefined") return;
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  a.style.display = "none";
  document.body.appendChild(a);
  a.click();
  setTimeout(() => {
    URL.revokeObjectURL(url);
    a.remove();
  }, 500);
}
