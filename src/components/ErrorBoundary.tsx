import React from "react";
import { AlertTriangle, RefreshCw } from "lucide-react";

interface ErrorBoundaryState {
  hasError: boolean;
  message: string;
}

export class ErrorBoundary extends React.Component<
  { children: React.ReactNode },
  ErrorBoundaryState
> {
  constructor(props: { children: React.ReactNode }) {
    super(props);
    this.state = { hasError: false, message: "" };
  }

  static getDerivedStateFromError(error: unknown): ErrorBoundaryState {
    const message =
      error instanceof Error
        ? error.message
        : typeof error === "string"
        ? error
        : "Đã xảy ra lỗi hiển thị ngoài ý muốn.";
    return { hasError: true, message };
  }

  componentDidCatch(error: unknown, info: React.ErrorInfo): void {
    console.error("StreamVault ErrorBoundary caught error:", error, info);
  }

  render(): React.ReactNode {
    if (!this.state.hasError) {
      return this.props.children;
    }

    return (
      <div className="h-full w-full flex items-center justify-center bg-[var(--sv-bg-well)] text-[var(--sv-ink)] p-6">
        <div className="max-w-md w-full rounded-[16px] sv-glass-float border border-rose-500/30 p-6 shadow-2xl space-y-4">
          <div className="flex items-start gap-3">
            <div className="p-2.5 rounded-xl bg-rose-500/15 border border-rose-500/30 text-[var(--sv-rec)] shrink-0">
              <AlertTriangle className="w-5 h-5" />
            </div>
            <div className="space-y-1 min-w-0">
              <h2 className="text-sm font-semibold text-[var(--sv-ink)]">
                Giao diện gặp sự cố bất ngờ
              </h2>
              <p className="text-xs text-[var(--sv-ink-3)] leading-relaxed break-words">
                {this.state.message || "Không thể hiển thị thành phần hiện tại."}
              </p>
            </div>
          </div>

          <div className="flex items-center justify-end gap-2 pt-1">
            <button
              type="button"
              onClick={() => window.location.reload()}
              className="flex items-center gap-1.5 px-4 py-2 rounded-lg sv-btn-primary text-xs font-semibold text-white transition-colors cursor-pointer"
            >
              <RefreshCw className="w-3.5 h-3.5" />
              <span>Tải lại giao diện</span>
            </button>
          </div>
        </div>
      </div>
    );
  }
}
