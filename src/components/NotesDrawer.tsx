import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import {
  Check,
  CheckSquare,
  Copy,
  Download,
  Loader2,
  Maximize2,
  Minimize2,
  Pin,
  PinOff,
  Plus,
  Search,
  StickyNote,
  Trash2,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import { formatDateTime, formatError } from "../lib/format";
import { useEscapeKey } from "../hooks/useEscapeKey";
import type { NoteTag, QuickNote } from "../types";

interface NotesDrawerProps {
  open: boolean;
  onClose: () => void;
  onNotesCountChange?: (count: number) => void;
}

const TAG_META: {
  id: NoteTag;
  label: string;
  pillClass: string;
  activeClass: string;
}[] = [
  {
    id: "idea",
    label: "Ý tưởng",
    pillClass: "bg-[var(--sv-tag-bg)] text-[var(--sv-ink-2)] border-[var(--sv-border)]",
    activeClass: "sv-chip-selected",
  },
  {
    id: "bugfix",
    label: "Sửa lỗi",
    pillClass: "bg-[var(--sv-tag-bg)] text-[var(--sv-ink-2)] border-[var(--sv-border)]",
    activeClass: "sv-chip-selected",
  },
  {
    id: "channel",
    label: "Kênh",
    pillClass: "bg-[var(--sv-tag-bg)] text-[var(--sv-ink-2)] border-[var(--sv-border)]",
    activeClass: "sv-chip-selected",
  },
  {
    id: "general",
    label: "Chung",
    pillClass: "bg-zinc-500/12 text-[var(--sv-ink-2)] border-zinc-500/30",
    activeClass: "bg-zinc-500/25 text-[var(--sv-ink)] border-zinc-400/50",
  },
];

function getTagMeta(tag: NoteTag) {
  return TAG_META.find((t) => t.id === tag) ?? TAG_META[0];
}

interface ParsedTodoLine {
  lineIndex: number;
  checked: boolean;
  text: string;
}

function parseTodoLines(content: string): ParsedTodoLine[] {
  const lines = content.split("\n");
  const todos: ParsedTodoLine[] = [];
  lines.forEach((line, idx) => {
    const match = /^\s*-\s*\[([ xX])\]\s*(.*)$/.exec(line);
    if (match) {
      todos.push({
        lineIndex: idx,
        checked: match[1].toLowerCase() === "x",
        text: match[2],
      });
    }
  });
  return todos;
}

function toggleTodoLine(content: string, lineIndex: number): string {
  const lines = content.split("\n");
  const target = lines[lineIndex];
  if (target === undefined) return content;
  lines[lineIndex] = target.replace(
    /^(\s*-\s*\[)([ xX])(\]\s*.*)$/,
    (_m, pre, state, post) => `${pre}${state === " " ? "x" : " "}${post}`
  );
  return lines.join("\n");
}

function sortNotes(list: QuickNote[]): QuickNote[] {
  return [...list].sort((a, b) => {
    if (a.pinned !== b.pinned) return a.pinned ? -1 : 1;
    return b.updatedAt.localeCompare(a.updatedAt);
  });
}

export function NotesDrawer({
  open,
  onClose,
  onNotesCountChange,
}: NotesDrawerProps) {
  const [notes, setNotes] = useState<QuickNote[]>([]);
  const [loading, setLoading] = useState(false);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [draftTitle, setDraftTitle] = useState("");
  const [draftContent, setDraftContent] = useState("");
  const [draftTag, setDraftTag] = useState<NoteTag>("idea");
  const [draftPinned, setDraftPinned] = useState(false);
  const [dirty, setDirty] = useState(false);
  const [saving, setSaving] = useState(false);
  const [savedNotice, setSavedNotice] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [wide, setWide] = useState(false);
  const [search, setSearch] = useState("");
  const [tagFilter, setTagFilter] = useState<NoteTag | "all">("all");
  const [exported, setExported] = useState(false);
  const [copiedNote, setCopiedNote] = useState(false);

  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const saveTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const savedNoticeTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const exportedTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const copiedNoteTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const focusTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const closingRef = useRef(false);
  const notesLoadedRef = useRef(false);
  const notesRef = useRef<QuickNote[]>([]);
  useEffect(() => {
    notesRef.current = notes;
  }, [notes]);
  const saveInFlightRef = useRef<Promise<QuickNote | null> | null>(null);
  const draftVersionRef = useRef(0);
  const activeIdRef = useRef<string | null>(activeId);
  useEffect(() => {
    activeIdRef.current = activeId;
  }, [activeId]);
  useEffect(() => {
    draftVersionRef.current += 1;
  }, [draftTitle, draftContent, draftTag, draftPinned]);
  useEffect(() => {
    if (open) closingRef.current = false;
  }, [open]);
  useEffect(() => {
    return () => {
      if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
      if (savedNoticeTimerRef.current) clearTimeout(savedNoticeTimerRef.current);
      if (exportedTimerRef.current) clearTimeout(exportedTimerRef.current);
      if (copiedNoteTimerRef.current) clearTimeout(copiedNoteTimerRef.current);
      if (focusTimerRef.current) clearTimeout(focusTimerRef.current);
    };
  }, []);
  useEffect(() => {
    if (notesLoadedRef.current) {
      onNotesCountChange?.(notes.length);
    }
  }, [notes.length, onNotesCountChange]);

  const hydrateDraft = useCallback((note: QuickNote | null) => {
    const nextId = note?.id ?? null;
    activeIdRef.current = nextId;
    setActiveId(nextId);
    setDraftTitle(note?.title ?? "");
    setDraftContent(note?.content ?? "");
    setDraftTag(note?.tag ?? "idea");
    setDraftPinned(note?.pinned ?? false);
    setDirty(false);
  }, []);

  const loadNotes = useCallback(
    async (selectId?: string | null) => {
      setLoading(true);
      setError(null);
      try {
        const list = sortNotes(await api.listNotes());
        notesLoadedRef.current = true;
        setNotes(list);
        const targetId = selectId ?? activeIdRef.current;
        const found = targetId ? list.find((n) => n.id === targetId) : undefined;
        hydrateDraft(found ?? list[0] ?? null);
      } catch (err) {
        setError(formatError(err));
      } finally {
        setLoading(false);
      }
    },
    [hydrateDraft]
  );

  useEffect(() => {
    if (open) {
      void loadNotes();
    }
  }, [open, loadNotes]);

  const persistDraft = useCallback(
    async (override?: {
      id?: string | null;
      title?: string;
      content?: string;
      tag?: NoteTag;
      pinned?: boolean;
    }) => {
      if (saveTimerRef.current) {
        clearTimeout(saveTimerRef.current);
        saveTimerRef.current = null;
      }
      if (saveInFlightRef.current) {
        await saveInFlightRef.current.catch(() => null);
      }
      const targetId = override?.id !== undefined ? override.id : activeIdRef.current;
      const title = (override?.title ?? draftTitle).trim();
      const content = override?.content ?? draftContent;
      const tag = override?.tag ?? draftTag;
      const pinned = override?.pinned ?? draftPinned;

      if (!targetId && !title && !content.trim()) {
        setDirty(false);
        return null;
      }

      const versionAtStart = draftVersionRef.current;
      setSaving(true);
      setError(null);
      const task = (async () => {
        try {
          const saved = await api.saveNote({
            id: targetId,
            title: title || "Ghi chú không tiêu đề",
            content,
            tag,
            pinned,
          });
          setNotes((prev) => {
            const exists = prev.some((n) => n.id === saved.id);
            return sortNotes(
              exists
                ? prev.map((n) => (n.id === saved.id ? saved : n))
                : [saved, ...prev]
            );
          });
          notesLoadedRef.current = true;
          if (!targetId) {
            activeIdRef.current = saved.id;
            setActiveId(saved.id);
          }
          if (draftVersionRef.current === versionAtStart) {
            setDirty(false);
          }
          setSavedNotice(true);
          if (savedNoticeTimerRef.current) clearTimeout(savedNoticeTimerRef.current);
          savedNoticeTimerRef.current = setTimeout(() => setSavedNotice(false), 1400);
          return saved;
        } catch (err) {
          setError(formatError(err));
          return null;
        } finally {
          setSaving(false);
          saveInFlightRef.current = null;
        }
      })();
      saveInFlightRef.current = task;
      return task;
    },
    [
      draftTitle,
      draftContent,
      draftTag,
      draftPinned,
    ]
  );

  // Debounced auto-save
  useEffect(() => {
    if (!open || !dirty) return;
    if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
    saveTimerRef.current = setTimeout(() => {
      void persistDraft();
    }, 380);
    return () => {
      if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
    };
  }, [open, dirty, draftTitle, draftContent, draftTag, draftPinned, persistDraft]);

  const handleClose = useCallback(async () => {
    if (closingRef.current) return;
    closingRef.current = true;
    try {
      if (dirty) {
        await persistDraft();
      }
      onClose();
    } finally {
      closingRef.current = false;
    }
  }, [dirty, persistDraft, onClose]);

  useEscapeKey(open, () => {
    void handleClose();
  });

  const handleSelectNote = async (note: QuickNote) => {
    if (note.id === activeId) return;
    if (dirty) {
      await persistDraft();
    }
    hydrateDraft(note);
  };

  const handleCreateNote = async () => {
    if (dirty) {
      await persistDraft();
    }
    try {
      const created = await api.saveNote({
        title: "Ý tưởng mới",
        content: "",
        tag: tagFilter === "all" ? "idea" : tagFilter,
        pinned: false,
      });
      notesLoadedRef.current = true;
      setNotes((prev) => sortNotes([created, ...prev]));
      hydrateDraft(created);
      if (focusTimerRef.current) clearTimeout(focusTimerRef.current);
      focusTimerRef.current = setTimeout(() => textareaRef.current?.focus(), 20);
    } catch (err) {
      setError(formatError(err));
    }
  };

  const handleDeleteNote = async (id: string) => {
    if (saveTimerRef.current) {
      clearTimeout(saveTimerRef.current);
      saveTimerRef.current = null;
    }
    if (saveInFlightRef.current) {
      await saveInFlightRef.current.catch(() => null);
    }
    try {
      await api.deleteNote(id);
      const remaining = notesRef.current.filter((n) => n.id !== id);
      notesLoadedRef.current = true;
      setNotes(remaining);
      if (activeIdRef.current === id) {
        hydrateDraft(remaining[0] ?? null);
      }
    } catch (err) {
      setError(formatError(err));
    }
  };

  const handleInsertTodo = () => {
    const prefix =
      draftContent.length > 0 && !draftContent.endsWith("\n") ? "\n" : "";
    const nextContent = `${draftContent}${prefix}- [ ] `;
    setDraftContent(nextContent);
    setDirty(true);
    if (focusTimerRef.current) clearTimeout(focusTimerRef.current);
    focusTimerRef.current = setTimeout(() => {
      if (textareaRef.current) {
        textareaRef.current.focus();
        textareaRef.current.selectionStart = nextContent.length;
        textareaRef.current.selectionEnd = nextContent.length;
      }
    }, 10);
  };

  const handleExportMarkdown = async () => {
    const lines: string[] = ["# StreamVault — Ghi chú & Ý tưởng\n"];
    const source =
      notes.length > 0
        ? notes
        : [
            {
              id: "draft",
              title: draftTitle || "Ghi chú nhanh",
              content: draftContent,
              tag: draftTag,
              pinned: draftPinned,
              createdAt: new Date().toISOString(),
              updatedAt: new Date().toISOString(),
            },
          ];

    for (const n of source) {
      const tagLabel = getTagMeta(n.tag).label;
      lines.push(
        `## ${n.pinned ? "📌 " : ""}${n.title || "Không tiêu đề"} [${tagLabel}]`
      );
      lines.push(`_Cập nhật: ${n.updatedAt}_\n`);
      lines.push(n.content || "_Trống_");
      lines.push("\n---\n");
    }
    const md = lines.join("\n");

    try {
      const today = new Date().toISOString().slice(0, 10);
      const chosen = await saveDialog({
        defaultPath: `streamvault-notes-${today}.md`,
        filters: [{ name: "Markdown Notes", extensions: ["md"] }],
      });
      if (!chosen || Array.isArray(chosen)) {
        // User cancelled save dialog — do not overwrite their clipboard.
        return;
      }
      await api.exportNotesToFile(chosen, md);
      setExported(true);
      if (exportedTimerRef.current) clearTimeout(exportedTimerRef.current);
      exportedTimerRef.current = setTimeout(() => setExported(false), 1600);
      return;
    } catch (err) {
      setError(formatError(err));
    }
  };

  const filteredNotes = useMemo(() => {
    const q = search.trim().toLowerCase();
    return notes.filter((n) => {
      if (tagFilter !== "all" && n.tag !== tagFilter) return false;
      if (!q) return true;
      return (
        n.title.toLowerCase().includes(q) ||
        n.content.toLowerCase().includes(q)
      );
    });
  }, [notes, search, tagFilter]);

  const todoLines = useMemo(() => parseTodoLines(draftContent), [draftContent]);
  const activeNote = notes.find((n) => n.id === activeId) ?? null;

  if (!open) return null;

  return (
    <div
      onClick={() => void handleClose()}
      className="fixed inset-0 z-50 bg-[var(--sv-overlay)] flex justify-end sv-backdrop-in"
    >
      <aside
        role="dialog"
        aria-modal="true"
        aria-label="Ghi chú nhanh"
        onClick={(e) => e.stopPropagation()}
        className={`h-full sv-glass-float border-l border-[var(--sv-border-strong)] shadow-2xl flex flex-col transition-[width] duration-200 ease-[cubic-bezier(0.23,1,0.32,1)] max-w-full sv-drawer-in ${
          wide ? "w-[760px]" : "w-[460px]"
        }`}
      >
        {/* Header */}
        <div className="px-4 py-3 border-b border-[var(--sv-border)] bg-[var(--sv-bg-well)] flex items-center justify-between gap-2 shrink-0">
          <div className="flex items-center gap-2 min-w-0">
            <StickyNote className="w-4 h-4 text-[var(--sv-accent)] shrink-0" />
            <h2 className="text-sm font-semibold text-[var(--sv-ink)] truncate">
              Ghi chú & Ý tưởng
            </h2>
            <span className="text-[10px] font-num text-[var(--sv-ink-3)] px-1.5 py-0.5 rounded bg-[var(--sv-glass-card)] tabular-nums">
              {notes.length}
            </span>
            {saving ? (
              <span className="inline-flex items-center gap-1 text-[11px] text-[var(--sv-ink-3)]">
                <Loader2 className="w-3 h-3 animate-spin" />
                <span>Đang lưu...</span>
              </span>
            ) : savedNotice ? (
              <span className="inline-flex items-center gap-1 text-[11px] text-[var(--sv-ok)]">
                <Check className="w-3 h-3" />
                <span>Đã lưu</span>
              </span>
            ) : null}
          </div>

          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={handleCreateNote}
              className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg sv-btn-primary text-xs font-semibold text-white cursor-pointer"
            >
              <Plus className="w-3.5 h-3.5" />
              <span>Mới</span>
            </button>
            <button
              type="button"
              onClick={handleExportMarkdown}
              title="Xuất toàn bộ ghi chú ra file Markdown (.md)"
              className="p-1.5 rounded-lg text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] hover:bg-[var(--sv-glass-card-hover)] cursor-pointer"
            >
              {exported ? (
                <Check className="w-4 h-4 text-[var(--sv-ok)]" />
              ) : (
                <Download className="w-4 h-4" />
              )}
            </button>
            <button
              type="button"
              onClick={() => setWide((w) => !w)}
              title={wide ? "Thu gọn ngăn" : "Mở rộng ngăn ghi chú"}
              aria-label={wide ? "Thu gọn ngăn" : "Mở rộng ngăn ghi chú"}
              className="p-1.5 rounded-lg text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] hover:bg-[var(--sv-glass-card-hover)] cursor-pointer"
            >
              {wide ? (
                <Minimize2 className="w-4 h-4" />
              ) : (
                <Maximize2 className="w-4 h-4" />
              )}
            </button>
            <button
              type="button"
              onClick={() => void handleClose()}
              aria-label="Đóng ghi chú"
              className="p-1.5 rounded-lg text-[var(--sv-ink-3)] hover:text-[var(--sv-ink)] hover:bg-[var(--sv-glass-card-hover)] cursor-pointer"
            >
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        {error && (
          <div className="mx-3 mt-2.5 rounded-lg sv-banner sv-banner-rec px-3 py-2 text-xs">
            {error}
          </div>
        )}

        {/* Search + Tag filter */}
        <div className="p-3 border-b border-[var(--sv-border)] space-y-2 shrink-0">
          <div className="relative">
            <Search className="w-3.5 h-3.5 text-[var(--sv-ink-3)] absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
            <input
              type="text"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Tìm trong ghi chú..."
              className="w-full pl-8 pr-7 py-1.5 rounded-lg sv-input text-xs placeholder:text-[var(--sv-ink-3)]"
            />
            {search && (
              <button
                type="button"
                onClick={() => setSearch("")}
                aria-label="Xóa tìm kiếm ghi chú"
                className="absolute right-2 top-1/2 -translate-y-1/2 text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)] cursor-pointer"
              >
                <X className="w-3 h-3" />
              </button>
            )}
          </div>

          <div className="flex items-center gap-1 flex-wrap">
            <button
              type="button"
              onClick={() => setTagFilter("all")}
              className={`px-2 py-0.5 rounded-md text-[11px] font-medium border cursor-pointer ${
                tagFilter === "all"
                  ? "bg-white/[0.1] border-white/[0.2] text-[var(--sv-ink)]"
                  : "bg-transparent border-[var(--sv-border)] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)]"
              }`}
            >
              Tất cả
            </button>
            {TAG_META.map((t) => (
              <button
                key={t.id}
                type="button"
                onClick={() => setTagFilter(t.id)}
                className={`px-2 py-0.5 rounded-md text-[11px] font-medium border cursor-pointer ${
                  tagFilter === t.id
                    ? t.activeClass
                    : "bg-transparent border-[var(--sv-border)] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)]"
                }`}
              >
                {t.label}
              </button>
            ))}
          </div>
        </div>

        {/* Notes List Strip */}
        <div className="max-h-48 overflow-y-auto border-b border-[var(--sv-border)] divide-y divide-[var(--sv-border)] shrink-0">
          {loading && notes.length === 0 ? (
            <div className="py-6 text-center text-xs text-[var(--sv-ink-3)]">
              Đang tải ghi chú...
            </div>
          ) : filteredNotes.length === 0 ? (
            <div className="py-6 px-4 text-center text-xs text-[var(--sv-ink-3)]">
              {notes.length === 0
                ? "Chưa có ghi chú nào. Gõ thẳng ở khung dưới hoặc bấm '+ Mới' để bắt đầu!"
                : "Không có ghi chú nào khớp bộ lọc."}
            </div>
          ) : (
            filteredNotes.map((n) => {
              const selected = n.id === activeId;
              const tm = getTagMeta(n.tag);
              return (
                <div
                  key={n.id}
                  onClick={() => void handleSelectNote(n)}
                  className={`px-3.5 py-2 flex items-start justify-between gap-2 cursor-pointer transition-colors ${
                    selected
                      ? "bg-[var(--sv-glass-card-hover)]"
                      : "hover:bg-[var(--sv-bg-well)]"
                  }`}
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-1.5">
                      {n.pinned && (
                        <Pin className="w-3 h-3 text-[var(--sv-pend)] shrink-0" />
                      )}
                      <span className="text-xs font-semibold text-[var(--sv-ink)] truncate">
                        {n.title || "Ghi chú không tiêu đề"}
                      </span>
                      <span
                        className={`text-[9px] px-1.5 py-px rounded border shrink-0 ${tm.pillClass}`}
                      >
                        {tm.label}
                      </span>
                    </div>
                    <div className="text-[11px] text-[var(--sv-ink-3)] truncate mt-0.5">
                      {n.content.replace(/\n+/g, " ") || "Chưa có nội dung"}
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      void handleDeleteNote(n.id);
                    }}
                    aria-label={`Xóa ghi chú ${n.title}`}
                    className="p-1 rounded text-[var(--sv-ink-3)] hover:text-[var(--sv-rec)] hover:bg-[var(--sv-glass-card-hover)] shrink-0 cursor-pointer"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </div>
              );
            })
          )}
        </div>

        {/* Active Note Editor */}
        <div className="flex-1 min-h-0 flex flex-col p-3.5 gap-2.5 overflow-y-auto">
          <div className="flex items-center gap-2">
            <input
              type="text"
              value={draftTitle}
              onChange={(e) => {
                setDraftTitle(e.target.value);
                setDirty(true);
              }}
              placeholder="Tiêu đề ý tưởng / kế hoạch..."
              aria-label="Tiêu đề ghi chú"
              className="flex-1 min-w-0 px-2.5 py-1.5 rounded-lg sv-input text-sm font-semibold text-[var(--sv-ink)] placeholder:text-[var(--sv-ink-3)]"
            />
            <button
              type="button"
              onClick={() => {
                const nextPin = !draftPinned;
                setDraftPinned(nextPin);
                void persistDraft({ pinned: nextPin });
              }}
              title={draftPinned ? "Bỏ ghim" : "Ghim lên đầu"}
              aria-label={draftPinned ? "Bỏ ghim" : "Ghim lên đầu"}
              className={`p-2 rounded-lg border transition-colors cursor-pointer ${
                draftPinned
                  ? "sv-chip-selected"
                  : "bg-[var(--sv-glass-card)] border-[var(--sv-border)] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)]"
              }`}
            >
              {draftPinned ? (
                <Pin className="w-3.5 h-3.5" />
              ) : (
                <PinOff className="w-3.5 h-3.5" />
              )}
            </button>
          </div>

          <div className="flex items-center justify-between gap-2 flex-wrap">
            <div className="flex items-center gap-1">
              {TAG_META.map((t) => (
                <button
                  key={t.id}
                  type="button"
                  onClick={() => {
                    setDraftTag(t.id);
                    void persistDraft({ tag: t.id });
                  }}
                  className={`px-2 py-0.5 rounded-md text-[11px] font-medium border cursor-pointer ${
                    draftTag === t.id
                      ? t.activeClass
                      : "bg-[var(--sv-bg-well)] border-[var(--sv-border)] text-[var(--sv-ink-3)] hover:text-[var(--sv-ink-2)]"
                  }`}
                >
                  {t.label}
                </button>
              ))}
            </div>

            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={handleInsertTodo}
                className="inline-flex items-center gap-1 px-2 py-1 rounded-md bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-[11px] text-[var(--sv-ink-2)] cursor-pointer"
              >
                <CheckSquare className="w-3 h-3 text-[var(--sv-accent)]" />
                <span>+ Mục tick</span>
              </button>
              <button
                type="button"
                onClick={() => {
                  const text = `${draftTitle ? `# ${draftTitle}\n\n` : ""}${draftContent}`;
                  void navigator.clipboard
                    .writeText(text)
                    .then(() => {
                      setCopiedNote(true);
                      if (copiedNoteTimerRef.current) clearTimeout(copiedNoteTimerRef.current);
                      copiedNoteTimerRef.current = setTimeout(() => setCopiedNote(false), 1400);
                    })
                    .catch((err) => setError(formatError(err)));
                }}
                title="Copy ghi chú hiện tại"
                className="inline-flex items-center gap-1 px-2 py-1 rounded-md bg-[var(--sv-glass-card)] hover:bg-[var(--sv-glass-card-hover)] border border-[var(--sv-border)] text-[11px] text-[var(--sv-ink-2)] cursor-pointer"
              >
                {copiedNote ? (
                  <Check className="w-3 h-3 text-[var(--sv-ok)]" />
                ) : (
                  <Copy className="w-3 h-3 text-[var(--sv-ink-3)]" />
                )}
                <span>{copiedNote ? "Đã copy" : "Copy"}</span>
              </button>
            </div>
          </div>

          <textarea
            ref={textareaRef}
            value={draftContent}
            onChange={(e) => {
              setDraftContent(e.target.value);
              setDirty(true);
            }}
            placeholder="Ghi lại ý tưởng, lỗi cần sửa, hoặc các việc cần làm... (Mẹo: dùng '- [ ] nội dung' để tạo mục tick)"
            aria-label="Nội dung ghi chú"
            className="w-full flex-1 min-h-[190px] rounded-xl bg-[var(--sv-bg-well)] border border-[var(--sv-border)] focus:border-teal-500/50 focus:outline-none p-3 text-xs leading-relaxed text-[var(--sv-ink)] placeholder:text-[var(--sv-ink-3)] resize-none font-sans"
          />

          {todoLines.length > 0 && (
            <div className="rounded-xl bg-[var(--sv-bg-well)] border border-[var(--sv-border)] p-2.5 space-y-1.5">
              <div className="text-[10px] font-semibold uppercase tracking-wider text-[var(--sv-ink-3)]">
                Checklist nhanh ({todoLines.filter((t) => t.checked).length}/{todoLines.length})
              </div>
              <div className="space-y-1 max-h-32 overflow-y-auto">
                {todoLines.map((todo) => (
                  <button
                    key={todo.lineIndex}
                    type="button"
                    onClick={() => {
                      const nextContent = toggleTodoLine(
                        draftContent,
                        todo.lineIndex
                      );
                      setDraftContent(nextContent);
                      void persistDraft({ content: nextContent });
                    }}
                    className="w-full text-left flex items-center gap-2 px-1.5 py-1 rounded hover:bg-[var(--sv-glass-card)] cursor-pointer"
                  >
                    <span
                      className={`w-3.5 h-3.5 rounded border flex items-center justify-center shrink-0 ${
                        todo.checked
                          ? "bg-teal-500 border-teal-400 text-zinc-950"
                          : "border-white/[0.25]"
                      }`}
                    >
                      {todo.checked && <Check className="w-2.5 h-2.5 stroke-[3]" />}
                    </span>
                    <span
                      className={`text-xs truncate ${
                        todo.checked
                          ? "line-through text-[var(--sv-ink-3)]"
                          : "text-[var(--sv-ink-2)]"
                      }`}
                    >
                      {todo.text || "(Trống)"}
                    </span>
                  </button>
                ))}
              </div>
            </div>
          )}

          {activeNote && (
            <div className="text-[10px] font-mono text-[var(--sv-ink-3)] flex items-center justify-between pt-0.5">
              <span>Cập nhật: {formatDateTime(activeNote.updatedAt)}</span>
              <span>Phím tắt: Ctrl+Shift+N</span>
            </div>
          )}
        </div>
      </aside>
    </div>
  );
}
