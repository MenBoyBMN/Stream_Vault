import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { api } from "../lib/api";
import { isBrowserDevPreview } from "../lib/devMock";
import { formatError } from "../lib/format";
import type { ActiveWorkStatus } from "../types";

export type UpdateStatus =
  | "idle"
  | "checking"
  | "available"
  | "upToDate"
  | "preparing"
  | "downloading"
  | "installing"
  | "error";

export interface AvailableUpdateInfo {
  version: string;
  currentVersion: string;
  date: string | null;
  body: string | null;
}

export interface UpdateDownloadProgress {
  downloadedBytes: number;
  totalBytes: number | null;
  percent: number | null;
}

export interface UseAppUpdaterOptions {
  autoCheckUpdates: boolean;
  skippedUpdateVersion: string | null;
  ghostMode: boolean;
  ready: boolean;
  onSkipVersion: (version: string) => Promise<void>;
}

export interface AppUpdaterState {
  currentVersion: string;
  status: UpdateStatus;
  availableUpdate: AvailableUpdateInfo | null;
  downloadProgress: UpdateDownloadProgress;
  lastCheckedAt: string | null;
  errorMessage: string | null;
  modalOpen: boolean;
  activeWorkWarning: ActiveWorkStatus | null;
  checkForUpdates: (manual?: boolean) => Promise<void>;
  startUpdate: (forceStopActiveWork?: boolean) => Promise<void>;
  deferUpdate: () => void;
  skipCurrentUpdate: () => Promise<void>;
  openUpdateModal: () => void;
  dismissActiveWorkWarning: () => void;
}

const STARTUP_CHECK_DELAY_MS = 5_000;
const PERIODIC_CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000; // 6 hours

async function isMainWindowCurrentlyVisible(): Promise<boolean> {
  if (isBrowserDevPreview()) return !document.hidden;
  try {
    const visible = await getCurrentWindow().isVisible();
    return visible && !document.hidden;
  } catch {
    return !document.hidden;
  }
}

export function useAppUpdater({
  autoCheckUpdates,
  skippedUpdateVersion,
  ghostMode,
  ready,
  onSkipVersion,
}: UseAppUpdaterOptions): AppUpdaterState {
  const [currentVersion, setCurrentVersion] = useState<string>("1.0.0");
  const [status, setStatus] = useState<UpdateStatus>("idle");
  const [availableUpdate, setAvailableUpdate] =
    useState<AvailableUpdateInfo | null>(null);
  const [downloadProgress, setDownloadProgress] =
    useState<UpdateDownloadProgress>({
      downloadedBytes: 0,
      totalBytes: null,
      percent: null,
    });
  const [lastCheckedAt, setLastCheckedAt] = useState<string | null>(null);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [modalOpen, setModalOpen] = useState(false);
  const [activeWorkWarning, setActiveWorkWarning] =
    useState<ActiveWorkStatus | null>(null);

  const updateHandleRef = useRef<Update | null>(null);
  const checkingRef = useRef(false);
  const busyInstallingRef = useRef(false);
  const pendingModalOnShowRef = useRef(false);
  const skippedVersionRef = useRef(skippedUpdateVersion);
  const ghostModeRef = useRef(ghostMode);

  useEffect(() => {
    skippedVersionRef.current = skippedUpdateVersion;
    ghostModeRef.current = ghostMode;
  }, [skippedUpdateVersion, ghostMode]);

  useEffect(() => {
    if (isBrowserDevPreview()) return;
    getVersion()
      .then((v) => setCurrentVersion(v))
      .catch(() => {});
  }, []);

  const releasePreviousHandle = useCallback(async () => {
    const prev = updateHandleRef.current;
    updateHandleRef.current = null;
    if (prev) {
      try {
        await prev.close();
      } catch {
        // Ignore cleanup errors
      }
    }
  }, []);

  const mountedRef = useRef(true);
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      const prev = updateHandleRef.current;
      updateHandleRef.current = null;
      if (prev) {
        prev.close().catch(() => {});
      }
    };
  }, []);

  const checkForUpdates = useCallback(
    async (manual = false) => {
      if (checkingRef.current || busyInstallingRef.current) return;
      if (isBrowserDevPreview()) {
        setLastCheckedAt(new Date().toISOString());
        if (manual) {
          setStatus("upToDate");
          setErrorMessage(null);
        }
        return;
      }

      checkingRef.current = true;
      setStatus("checking");
      setErrorMessage(null);

      try {
        const update = await check();
        if (!mountedRef.current) {
          if (update) {
            update.close().catch(() => {});
          }
          return;
        }
        setLastCheckedAt(new Date().toISOString());

        if (!update) {
          await releasePreviousHandle();
          setAvailableUpdate(null);
          pendingModalOnShowRef.current = false;
          setStatus("upToDate");
          return;
        }

        await releasePreviousHandle();
        updateHandleRef.current = update;

        const info: AvailableUpdateInfo = {
          version: update.version,
          currentVersion: update.currentVersion,
          date: update.date ?? null,
          body: update.body ?? null,
        };
        setAvailableUpdate(info);
        setStatus("available");

        const isSkipped =
          !manual &&
          skippedVersionRef.current !== null &&
          skippedVersionRef.current === update.version;

        if (isSkipped) {
          pendingModalOnShowRef.current = false;
          return;
        }

        if (manual) {
          pendingModalOnShowRef.current = false;
          setModalOpen(true);
          return;
        }

        const visible = await isMainWindowCurrentlyVisible();
        if (visible && !ghostModeRef.current) {
          pendingModalOnShowRef.current = false;
          setModalOpen(true);
        } else {
          // App is hidden in tray or in Ghost Mode: wait until user opens main window
          pendingModalOnShowRef.current = true;
        }
      } catch (err) {
        const raw = formatError(err);
        if (manual) {
          setStatus("error");
          setErrorMessage(raw);
        } else {
          // Silent failure on automatic background checks; preserve "available" if we already found one.
          setStatus((prev) =>
            prev === "checking" ? (updateHandleRef.current ? "available" : "idle") : prev
          );
        }
      } finally {
        checkingRef.current = false;
      }
    },
    [releasePreviousHandle]
  );

  // Show deferred update modal as soon as the user opens the main window
  useEffect(() => {
    const maybeOpenPending = async () => {
      if (!pendingModalOnShowRef.current || !updateHandleRef.current) return;
      const visible = await isMainWindowCurrentlyVisible();
      if (visible) {
        pendingModalOnShowRef.current = false;
        setModalOpen(true);
      }
    };

    const onVisibility = () => {
      if (!document.hidden) {
        void maybeOpenPending();
      }
    };

    document.addEventListener("visibilitychange", onVisibility);
    const unlistenPromise = api.onMainWindowShown(() => {
      void maybeOpenPending();
    });

    return () => {
      document.removeEventListener("visibilitychange", onVisibility);
      unlistenPromise.then((u) => u()).catch(() => {});
    };
  }, []);

  // Startup delayed check + 6-hour periodic background check
  useEffect(() => {
    if (!ready || !autoCheckUpdates) return;

    const startupTimer = window.setTimeout(() => {
      void checkForUpdates(false);
    }, STARTUP_CHECK_DELAY_MS);

    const periodicTimer = window.setInterval(() => {
      void checkForUpdates(false);
    }, PERIODIC_CHECK_INTERVAL_MS);

    return () => {
      window.clearTimeout(startupTimer);
      window.clearInterval(periodicTimer);
    };
  }, [ready, autoCheckUpdates, checkForUpdates]);

  const startUpdate = useCallback(
    async (forceStopActiveWork = false) => {
      const update = updateHandleRef.current;
      if (!update || busyInstallingRef.current) return;

      busyInstallingRef.current = true;
      setErrorMessage(null);

      try {
        const work = await api.getActiveWorkStatus();
        const hasActiveWork =
          work.activeRecordings > 0 ||
          work.activeEditorExport ||
          Boolean(work.activeCloudUploads) ||
          Boolean(work.activeVodDownloads);

        if (hasActiveWork && !forceStopActiveWork) {
          busyInstallingRef.current = false;
          setActiveWorkWarning(work);
          return;
        }

        setActiveWorkWarning(null);
        // Download the update package FIRST while monitoring/recording continues uninterrupted.
        // Only shut down background workers once the download succeeds and we are ready to install.
        setStatus("downloading");
        let downloaded = 0;
        let total: number | null = null;
        setDownloadProgress({
          downloadedBytes: 0,
          totalBytes: null,
          percent: 0,
        });

        await update.download((event) => {
          if (event.event === "Started") {
            total = event.data.contentLength ?? null;
            downloaded = 0;
            setDownloadProgress({
              downloadedBytes: 0,
              totalBytes: total,
              percent: total && total > 0 ? 0 : null,
            });
          } else if (event.event === "Progress") {
            downloaded += event.data.chunkLength;
            const pct =
              total && total > 0
                ? Math.min(100, Math.round((downloaded / total) * 100))
                : null;
            setDownloadProgress({
              downloadedBytes: downloaded,
              totalBytes: total,
              percent: pct,
            });
          } else if (event.event === "Finished") {
            setDownloadProgress({
              downloadedBytes: total ?? downloaded,
              totalBytes: total,
              percent: 100,
            });
          }
        });

        setStatus("preparing");
        await api.prepareForUpdate();

        setStatus("installing");
        await update.install();
        await relaunch();
      } catch (err) {
        busyInstallingRef.current = false;
        setStatus("error");
        setErrorMessage(formatError(err));
      }
    },
    []
  );

  const deferUpdate = useCallback(() => {
    if (busyInstallingRef.current) return;
    pendingModalOnShowRef.current = false;
    setActiveWorkWarning(null);
    setModalOpen(false);
  }, []);

  const skipCurrentUpdate = useCallback(async () => {
    if (busyInstallingRef.current || !availableUpdate) return;
    pendingModalOnShowRef.current = false;
    setActiveWorkWarning(null);
    setModalOpen(false);
    await onSkipVersion(availableUpdate.version);
  }, [availableUpdate, onSkipVersion]);

  const openUpdateModal = useCallback(() => {
    if (!availableUpdate) return;
    pendingModalOnShowRef.current = false;
    setActiveWorkWarning(null);
    setErrorMessage(null);
    setModalOpen(true);
  }, [availableUpdate]);

  const dismissActiveWorkWarning = useCallback(() => {
    setActiveWorkWarning(null);
  }, []);

  return useMemo(
    () => ({
      currentVersion,
      status,
      availableUpdate,
      downloadProgress,
      lastCheckedAt,
      errorMessage,
      modalOpen,
      activeWorkWarning,
      checkForUpdates,
      startUpdate,
      deferUpdate,
      skipCurrentUpdate,
      openUpdateModal,
      dismissActiveWorkWarning,
    }),
    [
      currentVersion,
      status,
      availableUpdate,
      downloadProgress,
      lastCheckedAt,
      errorMessage,
      modalOpen,
      activeWorkWarning,
      checkForUpdates,
      startUpdate,
      deferUpdate,
      skipCurrentUpdate,
      openUpdateModal,
      dismissActiveWorkWarning,
    ]
  );
}
