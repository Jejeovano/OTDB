const numberFormatter = new Intl.NumberFormat("en-US");

/**
 * Formats a finite number with thousand separators (e.g. 1,234 or 1,234.56).
 * Returns "0" for null, undefined, or non-finite values.
 */
export function formatNumber(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return "0";
  }
  return numberFormatter.format(value);
}

/**
 * Rounds a number to the nearest integer and formats it with thousand separators.
 */
export function formatInteger(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return "0";
  }
  return numberFormatter.format(Math.round(value));
}

const BYTE_UNITS = ["B", "KB", "MB", "GB", "TB"] as const;

/**
 * Formats a byte count into a human-readable size (e.g. 1.24 MB).
 * Returns "—" for null, undefined, or negative/non-finite values.
 */
export function formatBytes(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined || !Number.isFinite(bytes) || bytes < 0) {
    return "—";
  }
  if (bytes === 0) {
    return "0 B";
  }
  const unitIdx = Math.min(
    Math.floor(Math.log(bytes) / Math.log(1024)),
    BYTE_UNITS.length - 1
  );
  const value = bytes / 1024 ** unitIdx;
  const formatted =
    unitIdx === 0
      ? numberFormatter.format(value)
      : value.toLocaleString("en-US", {
          minimumFractionDigits: 0,
          maximumFractionDigits: value >= 100 ? 1 : 2,
        });
  return `${formatted} ${BYTE_UNITS[unitIdx]}`;
}
