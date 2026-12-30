import type { ReactNode } from "react";
import { Check, ChevronRight, ChevronsDownUp, ChevronsUpDown, Minus } from "lucide-react";

interface DateGroupSectionProps {
  label: string;
  count: number;
  expanded: boolean;
  onToggle: () => void;
  compact?: boolean;
  selectionMode?: boolean;
  allSelected?: boolean;
  someSelected?: boolean;
  onToggleSelectAll?: () => void;
  children: ReactNode;
}

/**
 * Slim File Explorer-inspired collapsible date bar styled for StreamVault.
 */
export function DateGroupSection({
  label,
  count,
  expanded,
  onToggle,
  compact = false,
  selectionMode = false,
  allSelected = false,
  someSelected = false,
  onToggleSelectAll,
  children,
}: DateGroupSectionProps) {
  return (
    <section aria-label={label}>
      <div className="w-full h-7 px-1.5 rounded-md flex items-center gap-2 select-none group/datebar transition-colors hover:bg-white/[0.035]">
        {selectionMode && onToggleSelectAll && (
          <button
            type="button"
            role="checkbox"
            aria-checked={allSelected ? true : someSelected ? "mixed" : false}
            aria-label={`Chọn tất cả trong ${label}`}
            onClick={(e) => {
              e.stopPropagation();
              onToggleSelectAll();
            }}
            className={`w-4 h-4 rounded border flex items-center justify-center shrink-0 transition-colors cursor-pointer ${
              allSelected || someSelected
                ? "bg-teal-500 border-teal-400 text-zinc-950"
                : "bg-[var(--sv-glass-card)] border-white/[0.25] hover:border-teal-400/70"
            }`}
          >
            {allSelected ? (
              <Check className="w-3 h-3 stroke-[3]" />
            ) : someSelected ? (
              <Minus className="w-3 h-3 stroke-[3]" />
            ) : null}
          </button>
        )}
        <button
          type="button"
          aria-expanded={expanded}
          onClick={onToggle}
          className="flex-1 h-full flex items-center gap-2 text-left cursor-pointer min-w-0"
        >
          <ChevronRight
            className={`w-3.5 h-3.5 shrink-0 transition-transform duration-150 ${
              expanded
                ? "rotate-90 text-[var(--sv-accent)]"
                : "text-[var(--sv-ink-3)] group-hover/datebar:text-[var(--sv-ink-2)]"
            }`}
          />
          <span
            className={`text-xs font-medium tracking-tight shrink-0 transition-colors ${
              expanded
                ? "text-[var(--sv-ink)]"
                : "text-[var(--sv-ink-3)] group-hover/datebar:text-[var(--sv-ink-2)]"
            }`}
          >
            {label}
          </span>
          <span
            className={`text-[10px] font-num tabular-nums px-1.5 py-px rounded border shrink-0 transition-colors ${
              expanded
                ? "bg-[var(--sv-accent-soft)] text-[var(--sv-accent)] border-teal-500/25"
                : "bg-[var(--sv-glass-card)] text-[var(--sv-ink-3)] border-[var(--sv-border)] group-hover/datebar:text-[var(--sv-ink-2)] group-hover/datebar:border-[var(--sv-border-strong)]"
            }`}
          >
            {count}
          </span>
          <span
            aria-hidden="true"
            className={`h-px flex-1 transition-colors ${
              expanded
                ? "bg-teal-500/20 group-hover/datebar:bg-teal-500/35"
                : "bg-white/[0.07] group-hover/datebar:bg-white/[0.14]"
            }`}
          />
        </button>
      </div>

      {expanded && (
        <div className={compact ? "mt-1.5 space-y-1.5" : "mt-2 space-y-2.5"}>
          {children}
        </div>
      )}
    </section>
  );
}

interface DateGroupToggleAllButtonProps {
  allExpanded: boolean;
  onToggle: () => void;
  compact?: boolean;
}

export function DateGroupToggleAllButton({
  allExpanded,
  onToggle,
  compact = false,
}: DateGroupToggleAllButtonProps) {
  return (
    <button
      type="button"
      onClick={onToggle}
      title={allExpanded ? "Thu gọn tất cả các ngày" : "Mở rộng tất cả các ngày"}
      className={`inline-flex items-center gap-1.5 rounded-lg bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-xs font-medium text-[var(--sv-ink-2)] hover:text-[var(--sv-ink)] transition-colors shrink-0 cursor-pointer ${
        compact ? "px-2.5 py-1.5" : "px-2.5 py-1.5"
      }`}
    >
      {allExpanded ? (
        <ChevronsDownUp className="w-3.5 h-3.5 text-[var(--sv-ink-3)]" />
      ) : (
        <ChevronsUpDown className="w-3.5 h-3.5 text-[var(--sv-accent)]" />
      )}
      <span>{allExpanded ? "Thu gọn tất cả" : "Mở tất cả"}</span>
    </button>
  );
}
