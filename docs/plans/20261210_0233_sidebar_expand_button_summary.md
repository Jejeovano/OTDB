# Summary: Move Collapsed Sidebar Expand Button to Page Header

## Change Matrix
| File | Change Type | Impact Analysis |
| --- | --- | --- |
| `frontend/src/components/layout/AppShell.tsx` | Modified | Added `SidebarContext` (`collapsed`, `expandSidebar`) and `useSidebar` hook; hid the sidebar header's desktop toggle button when collapsed and centered the `OT` badge. |
| `frontend/src/components/layout/PageHeader.tsx` | Modified | Consumed `useSidebar()` and rendered the desktop-only `PanelLeftOpen` expand button on the left side of the title header when `collapsed` is `true`. |

## Technical Breakdown
- **`SidebarContext` in `AppShell.tsx`**: Provides `collapsed` and `expandSidebar` (which updates state and `localStorage` key `otdb.sidebarCollapsed`) to `<Outlet />` routes without prop-drilling.
- **Collapsed Sidebar Header**: When `collapsed` is `true`, the sidebar header only displays the `OT` badge centered on `md+` screens instead of stacking the expand button below it.
- **`PageHeader.tsx`**: Conditionally renders the `PanelLeftOpen` button (`hidden md:inline-flex`) immediately to the left of the page icon and title when `collapsed` is `true`, and matches the sidebar header's `min-h-[69px]` height (`py-3`) so both bottom borders align on a single row.

## Verification & Quality Checks
- `npm run lint` (`eslint src`): **Passed** (exit code `0`).
- `npm run typecheck` (`tsc --noEmit`) & `npm run build` (`tsc -b && vite build`): Zero errors in `AppShell.tsx` and `PageHeader.tsx`; failed on 2 pre-existing TypeScript errors in `src/features/lock/LockScreenModal.tsx` (lines 23 and 86).
