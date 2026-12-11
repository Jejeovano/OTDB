# Summary: Cancel Button on `/jobs` (Paused/Failed, Order Swap, Force Cancel)

## 1. Change Matrix

| File Path | Type of Change | Impact Analysis |
| --- | --- | --- |
| `frontend/src/features/jobs/JobsHistoryPage.tsx` | Modified | Displays the **Cancel** action button when `effectiveStatus` is `running`, `queued`, `paused_error`, or `failed`, and positions **Retry** before **Cancel** (order: Pause, Retry, Cancel, Resume). |
| `backend/src/jobs/manager.rs` | Modified | Updates `JobManager::cancel_job` to allow cancelling `JobStatus::Failed` jobs and force-aborts active worker Tokio tasks via `AbortHandle` (`JobControlEntry`), removing the entry from `tokens` and logging `"Job force-cancelled by operator"`. |

## 2. Technical Breakdown
- **Frontend (`JobsHistoryPage.tsx`)**: Separated the **Pause** and **Cancel** button visibility conditions so **Pause** remains gated on `running` / `queued`, while **Cancel** renders for `running`, `queued`, `paused_error`, and `failed`. Moved **Retry** ahead of **Cancel** in the action bar.
- **Backend (`manager.rs`)**:
  - Replaced `JobControlEntry` tuple with a struct holding `token`, `stop_reason`, and `abort_handle: Option<tokio::task::AbortHandle>`, populated when `spawn_worker` spawns the worker task.
  - Updated `cancel_job` (and `cancel_jobs_for_profile`) to call `abort_handle.abort()` in addition to `token.cancel()`, and `cancel_job` removes the control entry from `tokens` so aborted tasks do not leak entries.
  - Expanded the status guard in `cancel_job` to `!job.status.is_terminal() || job.status == JobStatus::Failed` so failed jobs also transition to `cancelled`, emit `JobSseEvent::Status`, and log `"Job force-cancelled by operator"`.

## 3. Verification & Quality Checks
- `cd frontend; npm run typecheck` — Passed (exit code 0).
- `cd frontend; npm run lint` — Passed (0 errors; 1 pre-existing warning in `SameEngineCloneWizard.tsx`).
- `cd frontend; npm run build` — Passed (exit code 0).
- `cd backend; cargo check` — Passed (exit code 0).
