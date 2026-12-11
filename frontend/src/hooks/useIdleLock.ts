import { useEffect, useRef } from "react";

const LAST_ACTIVE_STORAGE_KEY = "otdb.lastActiveAt";
const IDLE_CHANNEL_NAME = "otdb-idle-sync";

interface UseIdleLockOptions {
  enabled: boolean;
  timeoutSecs: number;
  isLocked: boolean;
  warningBeforeSecs?: number;
  onWarningChange?: (secondsRemaining: number | null) => void;
  onLock: () => void;
}

export function useIdleLock({
  enabled,
  timeoutSecs,
  isLocked,
  warningBeforeSecs = 60,
  onWarningChange,
  onLock,
}: UseIdleLockOptions) {
  const lastActiveRef = useRef<number>(Date.now());
  const lastThrottleRef = useRef<number>(0);
  const onLockRef = useRef(onLock);
  const onWarningRef = useRef(onWarningChange);
  onLockRef.current = onLock;
  onWarningRef.current = onWarningChange;

  useEffect(() => {
    if (!enabled || timeoutSecs <= 0 || isLocked) {
      onWarningRef.current?.(null);
      return;
    }

    const timeoutMs = timeoutSecs * 1000;
    const now = Date.now();
    lastActiveRef.current = now;
    try {
      localStorage.setItem(LAST_ACTIVE_STORAGE_KEY, String(now));
    } catch {
      // ignore storage errors
    }

    let channel: BroadcastChannel | null = null;
    try {
      if (typeof BroadcastChannel !== "undefined") {
        channel = new BroadcastChannel(IDLE_CHANNEL_NAME);
        channel.onmessage = (ev) => {
          if (ev.data?.type === "activity" && typeof ev.data.ts === "number") {
            if (ev.data.ts > lastActiveRef.current) {
              lastActiveRef.current = ev.data.ts;
              onWarningRef.current?.(null);
            }
          }
        };
      }
    } catch {
      channel = null;
    }

    const recordActivity = () => {
      const ts = Date.now();
      if (ts - lastThrottleRef.current < 1000) {
        return;
      }
      lastThrottleRef.current = ts;
      lastActiveRef.current = ts;
      onWarningRef.current?.(null);
      try {
        localStorage.setItem(LAST_ACTIVE_STORAGE_KEY, String(ts));
      } catch {
        // ignore storage errors
      }
      channel?.postMessage({ type: "activity", ts });
    };

    const checkExpiry = () => {
      let latest = lastActiveRef.current;
      try {
        const stored = Number(localStorage.getItem(LAST_ACTIVE_STORAGE_KEY) || "0");
        if (Number.isFinite(stored) && stored > latest) {
          latest = stored;
          lastActiveRef.current = stored;
        }
      } catch {
        // ignore
      }
      const remainingMs = timeoutMs - (Date.now() - latest);
      if (remainingMs <= 0) {
        onWarningRef.current?.(null);
        onLockRef.current();
        return;
      }
      const remainingSecs = Math.ceil(remainingMs / 1000);
      const effectiveWarningSecs =
        timeoutSecs > warningBeforeSecs
          ? warningBeforeSecs
          : Math.max(10, Math.floor(timeoutSecs / 2));
      if (remainingSecs <= effectiveWarningSecs) {
        onWarningRef.current?.(remainingSecs);
      } else {
        onWarningRef.current?.(null);
      }
    };

    const handleVisibilityOrFocus = () => {
      if (document.visibilityState === "hidden") {
        // Do not update activity when hiding; just let elapsed time accumulate
        return;
      }
      checkExpiry();
    };

    const events: (keyof WindowEventMap)[] = [
      "mousemove",
      "mousedown",
      "keydown",
      "wheel",
      "touchstart",
      "scroll",
    ];

    for (const evt of events) {
      window.addEventListener(evt, recordActivity, { passive: true });
    }
    document.addEventListener("visibilitychange", handleVisibilityOrFocus);
    window.addEventListener("focus", handleVisibilityOrFocus);

    const intervalId = window.setInterval(checkExpiry, 1000);

    return () => {
      window.clearInterval(intervalId);
      onWarningRef.current?.(null);
      for (const evt of events) {
        window.removeEventListener(evt, recordActivity);
      }
      document.removeEventListener("visibilitychange", handleVisibilityOrFocus);
      window.removeEventListener("focus", handleVisibilityOrFocus);
      channel?.close();
    };
  }, [enabled, timeoutSecs, isLocked, warningBeforeSecs]);
}
