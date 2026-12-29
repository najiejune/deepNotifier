import { useEffect, type ReactNode } from "react";
import { X } from "lucide-react";

interface DialogProps {
  title: string;
  children: ReactNode;
  onClose: () => void;
  closeDisabled?: boolean;
  wide?: boolean;
  large?: boolean;
}

export function Dialog({ title, children, onClose, closeDisabled = false, wide = false, large = false }: DialogProps) {
  const sizeClass = large
    ? "max-h-[calc(100dvh-1rem)] max-w-[760px]"
    : `max-h-[85dvh] ${wide ? "max-w-[680px]" : "max-w-[480px]"}`;
  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !closeDisabled) onClose();
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [onClose, closeDisabled]);

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center max-sm:items-end">
      <button
        type="button"
        aria-label="Close"
        className="absolute inset-0 bg-black/40"
        disabled={closeDisabled}
        onClick={onClose}
      />
      <section
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className={`relative flex w-full flex-col rounded-lg border border-border-default bg-bg-base shadow-lg max-sm:max-w-full max-sm:rounded-b-none ${sizeClass}`}
      >
        <header className={`flex shrink-0 items-center justify-between gap-3 border-b border-border-subtle px-5 ${large ? "py-3" : "py-4"}`}>
          <h2 className="text-sm font-semibold">{title}</h2>
          <button
            type="button"
            aria-label="Close"
            className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full text-text-muted outline-none hover:bg-bg-layer focus-visible:ring-2 focus-visible:ring-accent disabled:opacity-40"
            disabled={closeDisabled}
            onClick={onClose}
          >
            <X size={16} />
          </button>
        </header>
        <div className={`min-h-0 overflow-y-auto max-sm:pb-[calc(1.25rem+env(safe-area-inset-bottom))] ${large ? "p-4" : "p-5"}`}>
          {children}
        </div>
      </section>
    </div>
  );
}
