import type { ReactNode } from "react";
import { PanelLeftOpen, type LucideIcon } from "lucide-react";
import { useSidebar } from "./AppShell";

interface PageHeaderProps {
  title: string;
  subtitle?: string;
  icon: LucideIcon;
  children?: ReactNode;
  actions?: ReactNode;
}

export function PageHeader({
  title,
  subtitle,
  icon: Icon,
  children,
  actions,
}: PageHeaderProps) {
  const { collapsed, expandSidebar } = useSidebar();

  return (
    <header className="flex min-h-[69px] shrink-0 flex-wrap items-center justify-between gap-3 border-b border-slate-800 bg-slate-900/70 px-3 py-3 sm:px-5">
      <div className="flex min-w-0 max-w-full flex-wrap items-center gap-x-2.5 gap-y-2">
        {collapsed && (
          <button
            type="button"
            onClick={expandSidebar}
            title="Expand sidebar"
            aria-label="Expand sidebar"
            className="hidden rounded-md p-1.5 text-slate-400 transition-colors hover:bg-slate-800 hover:text-slate-100 md:inline-flex"
          >
            <PanelLeftOpen className="h-4 w-4" />
          </button>
        )}
        <div className="flex min-w-0 items-center gap-2.5">
          <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-indigo-500/15 text-indigo-300 ring-1 ring-inset ring-indigo-500/30">
            <Icon className="h-4 w-4" />
          </div>
          <div className="min-w-0">
            <h1 className="text-sm font-semibold leading-tight text-white">
              {title}
            </h1>
            {subtitle && (
              <p className="break-words text-[11px] leading-tight text-slate-400">
                {subtitle}
              </p>
            )}
          </div>
        </div>

        {children && (
          <>
            <div className="hidden h-5 w-px bg-slate-800 sm:block" />
            {children}
          </>
        )}
      </div>

      {actions && (
        <div className="flex flex-wrap items-center gap-2">{actions}</div>
      )}
    </header>
  );
}
