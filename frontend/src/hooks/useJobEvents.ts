import { useEffect, useState } from "react";
import type { CheckpointStatus, JobLogRecord, JobSseEvent, JobStatus } from "../types/api";

export interface TableLiveProgress {
  table_name: string;
  status: CheckpointStatus;
  rows_processed: number;
  rows_total_estimate: number | null;
  rows_per_sec: number;
  eta_seconds: number | null;
}

export function useJobEvents(jobId: string | null) {
  const [status, setStatus] = useState<JobStatus | null>(null);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [logs, setLogs] = useState<JobLogRecord[]>([]);
  const [progressByTable, setProgressByTable] = useState<
    Record<string, TableLiveProgress>
  >({});
  const [connected, setConnected] = useState(false);

  useEffect(() => {
    if (!jobId) {
      setStatus(null);
      setErrorMessage(null);
      setLogs([]);
      setProgressByTable({});
      setConnected(false);
      return;
    }

    setStatus(null);
    setErrorMessage(null);
    setLogs([]);
    setProgressByTable({});

    const es = new EventSource(`/api/jobs/${encodeURIComponent(jobId)}/events`, {
      withCredentials: true,
    });
    es.onopen = () => setConnected(true);
    es.onerror = () => setConnected(false);

    es.onmessage = (ev) => {
      try {
        const data = JSON.parse(ev.data) as JobSseEvent;
        if (data.event === "status") {
          setStatus(data.status);
          setErrorMessage(data.error_message);
        } else if (data.event === "progress") {
          setProgressByTable((prev) => ({
            ...prev,
            [data.table_name]: {
              table_name: data.table_name,
              status: data.status,
              rows_processed: data.rows_processed,
              rows_total_estimate: data.rows_total_estimate,
              rows_per_sec: data.rows_per_sec,
              eta_seconds: data.eta_seconds,
            },
          }));
        } else if (data.event === "log") {
          setLogs((prev) => {
            if (prev.some((l) => l.id === data.id)) return prev;
            return [...prev.slice(-499), data];
          });
        }
      } catch {
        // Ignore malformed SSE frames
      }
    };

    return () => {
      es.close();
      setConnected(false);
    };
  }, [jobId]);

  return { status, errorMessage, logs, progressByTable, connected };
}
