import { memo, useEffect, useRef, useState, type CSSProperties, type PointerEvent } from "react";
import {
  ArchiveIcon,
  BookIcon,
  BoxIcon,
  BranchIcon,
  ChangesIcon,
  GitEasyLogo,
  HistoryIcon,
  HomeIcon,
  IssueIcon,
  PlayIcon,
  PlusIcon,
  PullRequestIcon,
  SearchIcon,
  SettingsIcon,
  SyncIcon,
} from "./Icons";
import type { View } from "@/types/navigation";

interface NavItem {
  id: View;
  label: string;
  Icon: typeof HomeIcon;
  /** Which count from `counts` to show on the right, if any. */
  badge?: keyof NavCounts;
  /** Needs a GitHub remote to be useful. */
  needsRemote?: boolean;
}

export interface NavCounts {
  changes: number;
  shelf: number;
  sync: number;
  pullRequests: number;
  issues: number;
  failingChecks: number;
}

/**
 * Grouped rather than flat.
 *
 * The split is the one that matters conceptually: the first group is your
 * computer, the second is GitHub. A user who understands only that much
 * already understands the thing beginners get wrong most often.
 */
const GROUPS: { title: string | null; items: NavItem[] }[] = [
  {
    title: null,
    items: [{ id: "home", label: "Overview", Icon: HomeIcon }],
  },
  {
    title: "This computer",
    items: [
      { id: "changes", label: "Changes", Icon: ChangesIcon, badge: "changes" },
      { id: "history", label: "History", Icon: HistoryIcon },
      { id: "branches", label: "Branches", Icon: BranchIcon },
      { id: "shelf", label: "Shelf", Icon: ArchiveIcon, badge: "shelf" },
    ],
  },
  {
    title: "GitHub",
    items: [
      { id: "sync", label: "Sync", Icon: SyncIcon, badge: "sync" },
      {
        id: "pull-requests",
        label: "Pull requests",
        Icon: PullRequestIcon,
        badge: "pullRequests",
        needsRemote: true,
      },
      { id: "issues", label: "Issues", Icon: IssueIcon, badge: "issues", needsRemote: true },
      { id: "checks", label: "Checks", Icon: PlayIcon, badge: "failingChecks", needsRemote: true },
      { id: "releases", label: "Releases", Icon: BoxIcon, needsRemote: true },
    ],
  },
  {
    title: null,
    items: [
      { id: "learn", label: "Learn Git", Icon: BookIcon },
      { id: "settings", label: "Settings", Icon: SettingsIcon },
    ],
  },
];

interface SidebarProps {
  view: View;
  onNavigate: (view: View) => void;
  counts: NavCounts;
  hasRemote: boolean;
  onOpenPalette: () => void;
  onNewProject: () => void;
  /**
   * Marks Settings with a dot when an update is waiting.
   *
   * A count would be wrong here — "1 update" is not a quantity anybody needs.
   * What it has to say is only "there is something for you in here", which is
   * exactly what a dot says and a number does not.
   */
  settingsDot?: boolean;
}

/* --- Width: dragged by its right edge, remembered ------------------------ */

const WIDTH_KEY = "giteasy.sidebarWidth";
const MIN_WIDTH = 188;
const MAX_WIDTH = 340;
const DEFAULT_WIDTH = 236;

const clampWidth = (width: number) => Math.round(Math.min(MAX_WIDTH, Math.max(MIN_WIDTH, width)));

function savedWidth(): number {
  try {
    const value = Number(localStorage.getItem(WIDTH_KEY));
    return Number.isFinite(value) && value > 0 ? clampWidth(value) : DEFAULT_WIDTH;
  } catch {
    return DEFAULT_WIDTH;
  }
}

/**
 * Text and icon sizes that follow the width: a narrow sidebar stays tidy, a
 * wide one gets comfortably larger type, with no jumps in between.
 */
function sizesFor(width: number): CSSProperties {
  const t = (width - MIN_WIDTH) / (MAX_WIDTH - MIN_WIDTH);
  const px = (from: number, to: number) => `${(from + (to - from) * t).toFixed(2)}px`;
  return {
    width,
    "--sb-text": px(14.5, 17.5),
    "--sb-icon": px(17.5, 22),
    "--sb-meta": px(13.5, 15.5),
    "--sb-small": px(11.5, 13),
    "--sb-title": px(18.5, 22),
  } as CSSProperties;
}

const SidebarImpl = ({
  view,
  onNavigate,
  counts,
  hasRemote,
  onOpenPalette,
  onNewProject,
  settingsDot = false,
}: SidebarProps) => {
  const [width, setWidth] = useState(savedWidth);
  const widthRef = useRef(width);
  widthRef.current = width;

  const save = () => {
    try {
      localStorage.setItem(WIDTH_KEY, String(widthRef.current));
    } catch {
      // Remembering the width is a convenience; never block on it.
    }
  };

  // Stop a drag cleanly if the window closes mid-way.
  const stopDrag = useRef<(() => void) | null>(null);
  useEffect(() => () => stopDrag.current?.(), []);

  function startDrag(event: PointerEvent<HTMLDivElement>) {
    event.preventDefault();
    const startX = event.clientX;
    const startWidth = widthRef.current;
    // Under the app's CSS zoom a pointer pixel is not a layout pixel.
    const zoom = Number.parseFloat(getComputedStyle(document.documentElement).zoom || "1") || 1;

    const move = (e: globalThis.PointerEvent) => setWidth(clampWidth(startWidth + (e.clientX - startX) / zoom));
    const end = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", end);
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      stopDrag.current = null;
      save();
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", end);
    document.body.style.cursor = "col-resize";
    document.body.style.userSelect = "none";
    stopDrag.current = end;
  }

  return (
    // z-30: the drag edge straddles the border, and its outer half must sit
    // above the main content, which is painted after the sidebar.
    <div className="relative z-30 flex-none" style={sizesFor(width)}>
    <aside className="flex h-full w-full flex-col gap-4 overflow-y-auto border-r border-line bg-surface/70 px-3 py-[18px] backdrop-blur-xl">
      <div className="flex items-center justify-between gap-[9px] px-2">
        <div className="flex min-w-0 items-center gap-[9px]">
          <GitEasyLogo className="h-[calc(var(--sb-icon)+6px)] w-[calc(var(--sb-icon)+6px)] flex-none text-accent" />
          <span className="display truncate text-[length:var(--sb-title)] font-semibold">GitEasy</span>
        </div>

        <button
          type="button"
          onClick={onNewProject}
          title="Start a new project in a folder"
          aria-label="New project"
          className="flex-none rounded-md p-1 text-faint transition-colors hover:bg-surface-alt hover:text-content"
        >
          <PlusIcon className="h-[calc(var(--sb-icon)-2px)] w-[calc(var(--sb-icon)-2px)]" />
        </button>
      </div>

      {/* The palette is the fastest route to anything, so it sits above the nav. */}
      <button
        type="button"
        onClick={onOpenPalette}
        className="flex items-center gap-[8px] rounded-md border border-line-soft bg-ground/60 px-[10px] py-[7px] text-left text-[length:var(--sb-meta)] text-faint transition-colors hover:border-line hover:text-muted"
      >
        <SearchIcon className="h-[calc(var(--sb-icon)-3px)] w-[calc(var(--sb-icon)-3px)] flex-none" />
        <span className="flex-1">Search…</span>
        <kbd className="font-mono text-[length:var(--sb-small)]">Ctrl K</kbd>
      </button>

      <nav className="flex flex-col gap-4" aria-label="Main">
        {GROUPS.map((group, groupIndex) => (
          <div key={group.title ?? `group-${groupIndex}`} className="flex flex-col gap-[2px]">
            {group.title && (
              <div className="px-2 pb-1 text-[length:var(--sb-small)] font-semibold uppercase tracking-[0.08em] text-faint">
                {group.title}
              </div>
            )}

            {group.items.map(({ id, label, Icon, badge, needsRemote }) => {
              const active = view === id;
              const count = badge ? counts[badge] : 0;
              const dimmed = needsRemote && !hasRemote;

              return (
                <button
                  key={id}
                  type="button"
                  onClick={() => onNavigate(id)}
                  aria-current={active ? "page" : undefined}
                  className={`flex w-full items-center gap-[10px] rounded-md px-2 py-[7px] text-left text-[length:var(--sb-text)] transition-colors duration-150 ${
                    active
                      ? "bg-surface-alt font-medium text-content"
                      : "text-muted hover:bg-surface-alt hover:text-content"
                  } ${dimmed ? "opacity-45" : ""}`}
                >
                  <Icon className="h-[var(--sb-icon)] w-[var(--sb-icon)] flex-none opacity-85" />
                  <span className="min-w-0 flex-1 truncate">{label}</span>

                  {count > 0 && (
                    <span
                      className={`ml-auto flex-none rounded-full px-[6px] py-[1px] font-mono text-[length:var(--sb-small)] tabular-nums ${
                        badge === "failingChecks"
                          ? "bg-deleted/15 text-deleted"
                          : active
                            ? "bg-accent/15 text-accent"
                            : "bg-line/60 text-faint"
                      }`}
                    >
                      {count}
                    </span>
                  )}

                  {id === "settings" && settingsDot && count === 0 && (
                    <span
                      title="An update is ready"
                      className="ml-auto h-[7px] w-[7px] flex-none rounded-full bg-accent shadow-[0_0_0_3px_rgb(var(--accent)/0.18)]"
                    />
                  )}
                </button>
              );
            })}
          </div>
        ))}
      </nav>
    </aside>

      {/* Drag to resize; double-click to reset; arrow keys when focused. */}
      <div
        role="separator"
        aria-orientation="vertical"
        aria-label="Resize the sidebar"
        aria-valuemin={MIN_WIDTH}
        aria-valuemax={MAX_WIDTH}
        aria-valuenow={width}
        tabIndex={0}
        title="Drag to resize. Double-click to reset."
        onPointerDown={startDrag}
        onDoubleClick={() => {
          setWidth(DEFAULT_WIDTH);
          widthRef.current = DEFAULT_WIDTH;
          save();
        }}
        onKeyDown={(e) => {
          if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
          e.preventDefault();
          const next = clampWidth(width + (e.key === "ArrowRight" ? 12 : -12));
          setWidth(next);
          widthRef.current = next;
          save();
        }}
        className="group absolute inset-y-0 -right-[3px] z-20 w-[6px] cursor-col-resize focus-visible:ring-0 focus-visible:ring-offset-0"
      >
        <span className="absolute inset-y-0 left-1/2 w-[2px] -translate-x-1/2 bg-transparent transition-colors group-hover:bg-accent/60 group-focus-visible:bg-accent" />
      </div>
    </div>
  );
}

/** Memoised: the parent re-renders on every keystroke in the commit box. */
export const Sidebar = memo(SidebarImpl);
