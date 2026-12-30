import type { HTMLAttributes, PointerEvent } from "react";

interface SpotlightCardProps extends HTMLAttributes<HTMLDivElement> {
  active?: boolean;
}

/**
 * Updates radial specular spotlight sheen via CSS custom properties without React re-renders.
 */
export function SpotlightCard({
  className = "",
  onPointerMove,
  children,
  ...props
}: SpotlightCardProps) {
  const handleMove = (e: PointerEvent<HTMLDivElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    e.currentTarget.style.setProperty("--mx", `${e.clientX - rect.left}px`);
    e.currentTarget.style.setProperty("--my", `${e.clientY - rect.top}px`);
    onPointerMove?.(e);
  };

  return (
    <div
      onPointerMove={handleMove}
      className={`sv-spotlight ${className}`}
      {...props}
    >
      {children}
    </div>
  );
}
