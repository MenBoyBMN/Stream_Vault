import type { SVGProps } from "react";

export type SvIconProps = SVGProps<SVGSVGElement>;

function IconBase({
  className = "w-4 h-4",
  children,
  ...props
}: SvIconProps) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      aria-hidden={props["aria-label"] ? undefined : true}
      className={`shrink-0 ${className}`}
      {...props}
    >
      {children}
    </svg>
  );
}

export function SvLogoIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <rect x="3.5" y="3.5" width="17" height="17" rx="5" fill="currentColor" fillOpacity="0.16" />
      <circle cx="12" cy="12" r="5" stroke="currentColor" strokeWidth="1.8" />
      <circle cx="12" cy="12" r="2.2" fill="currentColor" />
    </IconBase>
  );
}

export function SvRadarIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <circle cx="12" cy="12" r="3.2" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
      <path d="M7.4 7.4a6.6 6.6 0 0 0 0 9.2M16.6 7.4a6.6 6.6 0 0 1 0 9.2" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
      <path d="M4.6 4.6a10.5 10.5 0 0 0 0 14.8M19.4 4.6a10.5 10.5 0 0 1 0 14.8" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeOpacity="0.52" />
    </IconBase>
  );
}

export function SvVaultIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <rect x="3.5" y="5" width="17" height="14" rx="3" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
      <circle cx="8.8" cy="12" r="2.2" stroke="currentColor" strokeWidth="1.5" />
      <circle cx="15.2" cy="12" r="2.2" stroke="currentColor" strokeWidth="1.5" />
      <path d="M8.8 14.2h6.4" stroke="currentColor" strokeWidth="1.5" />
    </IconBase>
  );
}

export function SvEditorIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <rect x="3.5" y="8" width="17" height="8" rx="2.4" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
      <path d="M12 4v16" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" />
    </IconBase>
  );
}

export function SvLogsIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <rect x="3.5" y="4.5" width="17" height="15" rx="3" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
      <path d="M7 12h2.2l1.6-3 2.4 6 1.7-3H17" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
    </IconBase>
  );
}

export function SvSettingsIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M6.5 4.5v15M12 4.5v15M17.5 4.5v15" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeOpacity="0.45" />
      <circle cx="6.5" cy="9" r="2.4" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
      <circle cx="12" cy="14.5" r="2.4" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
      <circle cx="17.5" cy="8" r="2.4" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
    </IconBase>
  );
}

export function SvNotesIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M5.5 3.5h9.5l3.5 3.5v11.5a2 2 0 0 1-2 2h-11a2 2 0 0 1-2-2v-13a2 2 0 0 1 2-2z" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
      <path d="M8.5 11.5h7M8.5 15h4.5" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
    </IconBase>
  );
}

export function SvSunIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <circle cx="12" cy="12" r="4.2" fill="currentColor" fillOpacity="0.16" stroke="currentColor" strokeWidth="1.6" />
      <path d="M12 3.5v2M12 18.5v2M3.5 12h2M18.5 12h2M6 6l1.4 1.4M16.6 16.6L18 18M18 6l-1.4 1.4M7.4 16.6L6 18" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
    </IconBase>
  );
}

export function SvMoonIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M19 14.5A7.5 7.5 0 0 1 9.5 5a7.5 7.5 0 1 0 9.5 9.5z" fill="currentColor" fillOpacity="0.16" stroke="currentColor" strokeWidth="1.6" strokeLinejoin="round" />
    </IconBase>
  );
}

export function SvPlayIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M7.5 6l10.5 6-10.5 6z" fill="currentColor" fillOpacity="0.18" stroke="currentColor" strokeWidth="1.6" strokeLinejoin="round" />
    </IconBase>
  );
}

export function SvPauseIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <rect x="6.5" y="5.5" width="4" height="13" rx="1.2" fill="currentColor" fillOpacity="0.18" stroke="currentColor" strokeWidth="1.6" />
      <rect x="13.5" y="5.5" width="4" height="13" rx="1.2" fill="currentColor" fillOpacity="0.18" stroke="currentColor" strokeWidth="1.6" />
    </IconBase>
  );
}

export function SvStopIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <rect x="6" y="6" width="12" height="12" rx="3" fill="currentColor" fillOpacity="0.18" stroke="currentColor" strokeWidth="1.6" />
    </IconBase>
  );
}

export function SvRecIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <circle cx="12" cy="12" r="7.5" fill="currentColor" fillOpacity="0.16" stroke="currentColor" strokeWidth="1.6" />
      <circle cx="12" cy="12" r="3.2" fill="currentColor" />
    </IconBase>
  );
}

export function SvShutterIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M3.5 8.5a2.4 2.4 0 0 1 2.4-2.4h2l1.3-1.8h5.6l1.3 1.8h2a2.4 2.4 0 0 1 2.4 2.4v7.6a2.4 2.4 0 0 1-2.4 2.4H5.9a2.4 2.4 0 0 1-2.4-2.4z" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
      <circle cx="12" cy="12.3" r="3" stroke="currentColor" strokeWidth="1.5" />
    </IconBase>
  );
}

export function SvCameraOffIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M3.5 8.5a2.4 2.4 0 0 1 2.4-2.4h1.5m5-1.8h2.4l1.3 1.8h2a2.4 2.4 0 0 1 2.4 2.4v6.5m-2.4 3.5H5.9a2.4 2.4 0 0 1-2.4-2.4V8.5" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
      <path d="M4 4l16 16" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
    </IconBase>
  );
}

export function SvRefreshIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M19 12a7 7 0 1 1-2.1-5" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
      <path d="M19 5.5v3.8h-3.8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
    </IconBase>
  );
}

export function SvSearchIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <circle cx="10.8" cy="10.8" r="5.8" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
      <path d="M15.2 15.2L19.5 19.5" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" />
    </IconBase>
  );
}

export function SvPlusIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M12 5.5v13M5.5 12h13" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" />
    </IconBase>
  );
}

export function SvCheckIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M5.5 12.5l4.2 4.2L18.5 7.5" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" />
    </IconBase>
  );
}

export function SvCloseIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M6.5 6.5l11 11M17.5 6.5l-11 11" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" />
    </IconBase>
  );
}

export function SvChevronIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M6.5 9.5l5.5 5 5.5-5" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" />
    </IconBase>
  );
}

export function SvStarIcon({ filled, ...props }: SvIconProps & { filled?: boolean }) {
  return (
    <IconBase {...props}>
      <path
        d="M12 3.8l2.5 5.2 5.7.8-4.1 4 1 5.7L12 16.8l-5.1 2.7 1-5.7-4.1-4 5.7-.8z"
        fill="currentColor"
        fillOpacity={filled ? 0.92 : 0.12}
        stroke="currentColor"
        strokeWidth="1.5"
        strokeLinejoin="round"
      />
    </IconBase>
  );
}

export function SvTrashIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M6.5 7.5h11l-1 11.2a1.8 1.8 0 0 1-1.8 1.8H9.3a1.8 1.8 0 0 1-1.8-1.8z" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
      <path d="M4.5 7.5h15M9.5 7.5V5h5v2.5" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
    </IconBase>
  );
}

export function SvShieldIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M12 3.5l7 2.6v5.8c0 4.3-3 7.3-7 8.6-4-1.3-7-4.3-7-8.6V6.1z" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
    </IconBase>
  );
}

export function SvDiskIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <rect x="4" y="4" width="16" height="16" rx="3.5" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
      <circle cx="12" cy="10.5" r="2.8" stroke="currentColor" strokeWidth="1.5" />
      <path d="M8 17h8" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
    </IconBase>
  );
}

export function SvGlobeIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <circle cx="12" cy="12" r="8" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
      <ellipse cx="12" cy="12" rx="3.4" ry="8" stroke="currentColor" strokeWidth="1.4" />
      <path d="M4.5 12h15" stroke="currentColor" strokeWidth="1.4" />
    </IconBase>
  );
}

export function SvFolderIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M3.5 7.5a2.4 2.4 0 0 1 2.4-2.4h3.6l2 2h6.6a2.4 2.4 0 0 1 2.4 2.4v7.6a2.4 2.4 0 0 1-2.4 2.4H5.9a2.4 2.4 0 0 1-2.4-2.4z" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
    </IconBase>
  );
}

export function SvFolderPlusIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M3.5 7.5a2.4 2.4 0 0 1 2.4-2.4h3.6l2 2h6.6a2.4 2.4 0 0 1 2.4 2.4v7.6a2.4 2.4 0 0 1-2.4 2.4H5.9a2.4 2.4 0 0 1-2.4-2.4z" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
      <path d="M12 10.5v5.5M9.2 13.2h5.6" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
    </IconBase>
  );
}

export function SvImportIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M4.5 15v2.8a2.2 2.2 0 0 0 2.2 2.2h10.6a2.2 2.2 0 0 0 2.2-2.2V15M12 4.5v10M8.5 11l3.5 3.5 3.5-3.5" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
    </IconBase>
  );
}

export function SvExportIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M4.5 15v2.8a2.2 2.2 0 0 0 2.2 2.2h10.6a2.2 2.2 0 0 0 2.2-2.2V15M12 14.5V4.5M8.5 8L12 4.5 15.5 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
    </IconBase>
  );
}

export function SvSlidersIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M4 7.5h16M4 16.5h16" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeOpacity="0.5" />
      <circle cx="8.5" cy="7.5" r="2.6" fill="currentColor" fillOpacity="0.18" stroke="currentColor" strokeWidth="1.6" />
      <circle cx="15.5" cy="16.5" r="2.6" fill="currentColor" fillOpacity="0.18" stroke="currentColor" strokeWidth="1.6" />
    </IconBase>
  );
}

export function SvPowerIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M12 4.5v6.5" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" />
      <path d="M7.6 7a6.8 6.8 0 1 0 8.8 0" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
    </IconBase>
  );
}

export function SvPencilIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M5 19l4-.8 9.2-9.2a1.8 1.8 0 0 0 0-2.6l-.6-.6a1.8 1.8 0 0 0-2.6 0L5.8 15z" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" strokeLinejoin="round" />
    </IconBase>
  );
}

export function SvGripIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <circle cx="9.5" cy="7" r="1.3" fill="currentColor" />
      <circle cx="14.5" cy="7" r="1.3" fill="currentColor" />
      <circle cx="9.5" cy="12" r="1.3" fill="currentColor" />
      <circle cx="14.5" cy="12" r="1.3" fill="currentColor" />
      <circle cx="9.5" cy="17" r="1.3" fill="currentColor" />
      <circle cx="14.5" cy="17" r="1.3" fill="currentColor" />
    </IconBase>
  );
}

export function SvImagePlusIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <rect x="3.5" y="4.5" width="17" height="15" rx="3" fill="currentColor" fillOpacity="0.12" stroke="currentColor" strokeWidth="1.5" />
      <path d="M12 9.2v5.6M9.2 12h5.6" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
    </IconBase>
  );
}

export function SvCheckSquareIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <rect x="4" y="4" width="16" height="16" rx="3.5" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
      <path d="M8.3 12.3l2.5 2.5 4.9-5.1" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" />
    </IconBase>
  );
}

export function SvAlertIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M12 4L3.5 19h17z" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" strokeLinejoin="round" />
      <path d="M12 9.5v4.2" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" />
      <circle cx="12" cy="16.4" r="1" fill="currentColor" />
    </IconBase>
  );
}

export function SvBellIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M18 16v-5a6 6 0 1 0-12 0v5l-1.5 2h15z" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" strokeLinejoin="round" />
      <path d="M10 19.5a2.2 2.2 0 0 0 4 0" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
    </IconBase>
  );
}

export function SvPanelLeftIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <rect x="3.5" y="4.5" width="17" height="15" rx="3" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
      <path d="M9 4.5v15" stroke="currentColor" strokeWidth="1.6" />
    </IconBase>
  );
}

export function SvPanelRightIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <rect x="3.5" y="4.5" width="17" height="15" rx="3" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
      <path d="M15 4.5v15" stroke="currentColor" strokeWidth="1.6" />
    </IconBase>
  );
}

export function SvExpandStageIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M4.5 9.5v-4a1 1 0 0 1 1-1h4M19.5 9.5v-4a1 1 0 0 0-1-1h-4M4.5 14.5v4a1 1 0 0 0 1 1h4M19.5 14.5v4a1 1 0 0 1-1 1h-4" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
    </IconBase>
  );
}

export function SvKeyboardIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <rect x="3" y="6" width="18" height="12" rx="3" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
      <path d="M6.8 10h1.4M11.3 10h1.4M15.8 10h1.4M7.5 14h9" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
    </IconBase>
  );
}

export function SvScissorsIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <circle cx="7" cy="7.5" r="2.5" stroke="currentColor" strokeWidth="1.6" />
      <circle cx="7" cy="16.5" r="2.5" stroke="currentColor" strokeWidth="1.6" />
      <path d="M9.1 9L19 16M9.1 15L19 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
    </IconBase>
  );
}

export function SvLeaveGroupIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M3.5 7.5a2.4 2.4 0 0 1 2.4-2.4h3.6l2 2h6.6a2.4 2.4 0 0 1 2.4 2.4v7.6a2.4 2.4 0 0 1-2.4 2.4H5.9a2.4 2.4 0 0 1-2.4-2.4z" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
      <path d="M9.2 13.5h5.6" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
    </IconBase>
  );
}

export function SvWrenchIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <rect x="4" y="4" width="16" height="16" rx="3.5" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.6" />
      <path d="M8.5 12h7M12 8.5v7" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
    </IconBase>
  );
}

export function SvSparklesIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M12 4l1.6 4.8L18.5 10.5l-4.9 1.7L12 17l-1.6-4.8L5.5 10.5l4.9-1.7z" fill="currentColor" fillOpacity="0.16" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round" />
    </IconBase>
  );
}

export function SvExternalIcon(props: SvIconProps) {
  return (
    <IconBase {...props}>
      <path d="M14 5h5v5M19 5l-8.5 8.5M18 14v3.5a2 2 0 0 1-2 2H6.5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2H10" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
    </IconBase>
  );
}
