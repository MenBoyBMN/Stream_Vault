import { useRef, type HTMLAttributes, type PointerEvent } from "react";

interface SpotlightCardProps extends HTMLAttributes<HTMLDivElement> {
  active?: boolean;
}

/**
 * Updates radial specular spotlight sheen directly via GPU transform without React re-renders
 * or inherited CSS custom properties.
 */
export function SpotlightCard({
  active: _active,
  className = "",
  onPointerEnter,
  onPointerMove,
  onPointerLeave,
  children,
  ...props
}: SpotlightCardProps) {
  void _active;
  const rectRef = useRef<DOMRect | null>(null);
  const orbRef = useRef<HTMLSpanElement | null>(null);
  const rafRef = useRef<number | null>(null);

  const handleEnter = (e: PointerEvent<HTMLDivElement>) => {
    rectRef.current = e.currentTarget.getBoundingClientRect();
    onPointerEnter?.(e);
  };

  const handleMove = (e: PointerEvent<HTMLDivElement>) => {
    const orb = orbRef.current;
    const target = e.currentTarget;
    const cx = e.clientX;
    const cy = e.clientY;
    if (orb && rafRef.current === null) {
      rafRef.current = window.requestAnimationFrame(() => {
        rafRef.current = null;
        const rect = target.getBoundingClientRect();
        rectRef.current = rect;
        orb.style.transform = `translate3d(${cx - rect.left}px, ${cy - rect.top}px, 0)`;
      });
    }
    onPointerMove?.(e);
  };

  const handleLeave = (e: PointerEvent<HTMLDivElement>) => {
    if (rafRef.current !== null) {
      window.cancelAnimationFrame(rafRef.current);
      rafRef.current = null;
    }
    rectRef.current = null;
    onPointerLeave?.(e);
  };

  return (
    <div
      onPointerEnter={handleEnter}
      onPointerMove={handleMove}
      onPointerLeave={handleLeave}
      className={`sv-spotlight ${className}`}
      {...props}
    >
      <span ref={orbRef} aria-hidden="true" className="sv-spotlight-orb" />
      {children}
    </div>
  );
}
