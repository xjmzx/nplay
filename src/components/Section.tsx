import { ReactNode } from "react";
import { ChevronDown } from "lucide-react";
import { cn } from "../lib/cn";

interface SectionProps {
  title: ReactNode;
  icon?: ReactNode;
  children?: ReactNode;
  className?: string;
  // Optional click handler on the whole card — used for focus-routing
  // in multi-track layouts.
  onClick?: () => void;
  // Click handler on the header bar (title + icon). When provided,
  // the whole header reads as interactive (cursor + hover tint) and
  // triggers this callback. Used by collapsible panels — replaces
  // the per-panel chevron toggles.
  onTitleClick?: () => void;
  // A collapsible panel that can't collapse just now (it's the only one
  // open). The header keeps its bar, so it doesn't change height, but loses
  // the pointer and chevron.
  titleLocked?: boolean;
  // When true, the children wrapper becomes a flex column that fills
  // the section's remaining height (and gives child elastic-y kids
  // somewhere to grow into). Used by Library so its file list can
  // expand when adjacent panels are collapsed.
  elastic?: boolean;
  // Icon-only header: the title text is dropped from view (kept for
  // screen readers + a hover tooltip) so the header is just the glyph
  // and, when collapsible, the chevron. Requires a string title for the
  // tooltip to read.
  iconOnly?: boolean;
  // Controls shown at the right of the header, before the chevron. Their
  // clicks stop at the wrapper, so on a collapsible header they act without
  // collapsing the panel; the rest of the bar still toggles it.
  actions?: ReactNode;
  // No header bar at all: the panel is just its card. The header's panel
  // buttons open and close it, so a bar of its own would say it twice.
  headless?: boolean;
}

export function Section({
  title,
  icon,
  children,
  className,
  onClick,
  onTitleClick: onTitleClickProp,
  titleLocked,
  elastic,
  iconOnly,
  actions,
  headless,
}: SectionProps) {
  const onTitleClick = titleLocked ? undefined : onTitleClickProp;
  const titleText = typeof title === "string" ? title : undefined;
  return (
    <section
      onClick={onClick}
      className={cn(
        "rounded-xl bg-panel border border-surface/60 shadow-md",
        "p-4 flex flex-col gap-3",
        // min-h-0 lets a parent-flex layout shrink the section below
        // its content height when needed (e.g. when set to flex-1).
        elastic && "min-h-0",
        className,
      )}
    >
      {!headless && (
      <header
        onClick={onTitleClick}
        title={
          iconOnly
            ? onTitleClick
              ? `${titleText ?? ""} — click to expand or collapse`.trim()
              : titleText
            : onTitleClick
              ? "Click the header to expand or collapse"
              : undefined
        }
        className={cn(
          "flex items-center gap-2 text-accent font-semibold",
          (onTitleClick || titleLocked) &&
            "-mx-2 px-2 py-1 rounded-md select-none bg-fg/5 shadow-inner",
          onTitleClick && "cursor-pointer transition-colors hover:bg-fg/10",
        )}
      >
        {icon}
        <h2 className={cn("text-sm tracking-wide uppercase", iconOnly && "sr-only")}>
          {title}
        </h2>
        {actions && (
          <div
            className="ml-auto flex items-center cursor-default"
            onClick={(e) => e.stopPropagation()}
          >
            {actions}
          </div>
        )}
        {onTitleClick && (
          <ChevronDown
            size={14}
            className={cn("text-muted shrink-0", !actions && "ml-auto")}
          />
        )}
      </header>
      )}
      <div
        className={cn(
          "text-sm text-fg/90",
          elastic && "flex-1 min-h-0 flex flex-col",
        )}
      >
        {children}
      </div>
    </section>
  );
}
