import { useEffect, type ReactNode } from "react";

interface ModalShellProps {
  children: ReactNode;
  onClose?: () => void;
  ariaLabel?: string;
  ariaLabelledBy?: string;
  className?: string;
}

/**
 * Accessible modal backdrop wrapper providing dialog ARIA semantics and Escape-to-close.
 */
export function ModalShell({
  children,
  onClose,
  ariaLabel,
  ariaLabelledBy,
  className = "fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm",
}: ModalShellProps) {
  useEffect(() => {
    if (!onClose) return;
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [onClose]);

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={ariaLabel}
      aria-labelledby={ariaLabelledBy}
      className={className}
    >
      {children}
    </div>
  );
}
