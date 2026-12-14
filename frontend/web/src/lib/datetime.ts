/** Format an ISO datetime string into the user's locale and local timezone (e.g. "Senin, 14 Des 2026, 16:46:12 WIB"). */
export function formatUserDateTime(
  value: string | null | undefined,
  fallback = '—',
  timeZone?: string,
  locale?: string
): string {
  const raw = value?.trim();
  if (!raw) return fallback;
  if (/^\d{4}-\d{2}-\d{2}$/.test(raw)) return raw;
  const parsed = new Date(raw);
  if (Number.isNaN(parsed.getTime())) return raw;

  const parts = new Intl.DateTimeFormat(locale, {
    ...(timeZone ? { timeZone } : {}),
    weekday: 'long',
    day: 'numeric',
    month: 'short',
    year: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
    hourCycle: 'h23',
    timeZoneName: 'short'
  }).formatToParts(parsed);

  const map = Object.fromEntries(parts.map((p) => [p.type, p.value]));
  const tz = map.timeZoneName ? ` ${map.timeZoneName}` : '';
  return `${map.weekday}, ${map.day} ${map.month} ${map.year}, ${map.hour}:${map.minute}:${map.second}${tz}`;
}

/** Format an ISO datetime string into a user-local date (YYYY-MM-DD). */
export function formatUserDate(
  value: string | null | undefined,
  fallback = '-',
  timeZone?: string
): string {
  const raw = value?.trim();
  if (!raw) return fallback;
  if (/^\d{4}-\d{2}-\d{2}$/.test(raw)) return raw;
  const parsed = new Date(raw);
  if (Number.isNaN(parsed.getTime())) return raw;

  const parts = new Intl.DateTimeFormat('en-CA', {
    ...(timeZone ? { timeZone } : {}),
    year: 'numeric',
    month: '2-digit',
    day: '2-digit'
  }).formatToParts(parsed);

  const map = Object.fromEntries(parts.map((p) => [p.type, p.value]));
  return `${map.year}-${map.month}-${map.day}`;
}

/** Return the user's current IANA timezone or fallback label for tooltips. */
export function formatUserTimeZoneLabel(timeZone?: string): string {
  try {
    return new Intl.DateTimeFormat(undefined, {
      ...(timeZone ? { timeZone } : {}),
      timeZoneName: 'short'
    }).resolvedOptions().timeZone;
  } catch {
    return 'Local';
  }
}
