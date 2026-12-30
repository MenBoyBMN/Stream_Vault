interface ToggleSwitchProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  ariaLabel?: string;
}

export function ToggleSwitch({
  checked,
  onChange,
  disabled = false,
  ariaLabel,
}: ToggleSwitchProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={ariaLabel}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`group relative inline-flex h-[22px] w-[40px] shrink-0 items-center rounded-full border transition-[background-color,border-color] duration-[180ms] ease-[cubic-bezier(0.23,1,0.32,1)] cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed ${
        checked
          ? "bg-[var(--sv-accent)] border-transparent"
          : "bg-[var(--sv-bg-well)] border-[var(--sv-border-strong)] hover:border-[var(--sv-accent-line)]"
      }`}
    >
      <span
        className={`pointer-events-none inline-block h-[16px] w-[16px] rounded-full shadow-sm transition-transform duration-[180ms] ease-[cubic-bezier(0.23,1,0.32,1)] group-active:scale-x-[1.14] ${
          checked
            ? "translate-x-[20px] bg-[var(--sv-ink-inv)]"
            : "translate-x-[2px] bg-[var(--sv-ink)]/80"
        }`}
      />
    </button>
  );
}
