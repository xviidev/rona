import { Component, type ErrorInfo, type ReactNode } from "react";

interface ErrorBoundaryProps {
  children: ReactNode;
}

interface ErrorBoundaryState {
  error: Error | null;
}

/**
 * Error boundary tingkat aplikasi agar kegagalan render komponen tunggal tidak
 * menjatuhkan seluruh jendela Evetry Studio menjadi layar putih kosong.
 */
export class ErrorBoundary extends Component<
  ErrorBoundaryProps,
  ErrorBoundaryState
> {
  state: ErrorBoundaryState = { error: null };

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo): void {
    console.error("[Evetry Studio ErrorBoundary]", error, info.componentStack);
  }

  private handleReset = () => {
    this.setState({ error: null });
  };

  render(): ReactNode {
    if (!this.state.error) {
      return this.props.children;
    }

    return (
      <div className="flex h-screen w-screen flex-col items-center justify-center bg-[#0e0e11] p-6 text-[#fafafa]">
        <div className="w-full max-w-lg space-y-4 rounded-[10px] border border-[#272730] bg-[#141418] p-5 shadow-xl">
          <div className="space-y-1">
            <h1 className="text-sm font-semibold text-red-400">
              Terjadi Kesalahan Tampilan (UI Error)
            </h1>
            <p className="text-xs text-[#a1a1aa]">
              Sesi proyek di mesin Rust tetap aman. Coba pulihkan tampilan atau
              muat ulang jendela.
            </p>
          </div>
          <pre className="max-h-48 overflow-auto rounded-[6px] border border-[#23232a] bg-[#0e0e11] p-3 font-mono text-[11px] whitespace-pre-wrap text-red-300 select-text">
            {this.state.error.message || String(this.state.error)}
          </pre>
          <div className="flex items-center justify-end gap-2">
            <button
              type="button"
              onClick={this.handleReset}
              className="rounded-[6px] border border-[#2c2c35] bg-[#1c1c22] px-3 py-1.5 text-xs font-medium text-[#e4e4e7] hover:bg-[#272730]"
            >
              Pulihkan UI
            </button>
            <button
              type="button"
              onClick={() => window.location.reload()}
              className="rounded-[6px] bg-[#2563eb] px-3 py-1.5 text-xs font-medium text-white hover:bg-[#1d4ed8]"
            >
              Muat Ulang
            </button>
          </div>
        </div>
      </div>
    );
  }
}
