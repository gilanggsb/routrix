export interface UtcCalendarDay {
  dateKey: string;
  day: number;
  inMonth: boolean;
}

const MONTH_NAMES = [
  'January',
  'February',
  'March',
  'April',
  'May',
  'June',
  'July',
  'August',
  'September',
  'October',
  'November',
  'December'
] as const;

export const UTC_WEEKDAYS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'] as const;

/** Parse a strict YYYY-MM-DD UTC date string into zero-based month components. */
export function parseUtcDateKey(
  value: string | null | undefined
): { year: number; month: number; day: number } | null {
  if (!value) return null;
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value.trim());
  if (!match) return null;
  const year = Number(match[1]);
  const month = Number(match[2]) - 1;
  const day = Number(match[3]);
  const probe = new Date(Date.UTC(year, month, day));
  if (
    probe.getUTCFullYear() !== year ||
    probe.getUTCMonth() !== month ||
    probe.getUTCDate() !== day
  ) {
    return null;
  }
  return { year, month, day };
}

/** Format UTC year, 0-based month, and 1-based day to YYYY-MM-DD. */
export function formatUtcDateKey(year: number, month: number, day: number): string {
  const date = new Date(Date.UTC(year, month, day));
  const y = String(date.getUTCFullYear()).padStart(4, '0');
  const m = String(date.getUTCMonth() + 1).padStart(2, '0');
  const d = String(date.getUTCDate()).padStart(2, '0');
  return `${y}-${m}-${d}`;
}

/** Choose the initial calendar month from selected start/end dates or current UTC date. */
export function initialCalendarMonth(
  startDate?: string | null,
  endDate?: string | null,
  now = new Date()
): { year: number; month: number } {
  const parsed = parseUtcDateKey(startDate) ?? parseUtcDateKey(endDate);
  if (parsed) return { year: parsed.year, month: parsed.month };
  return { year: now.getUTCFullYear(), month: now.getUTCMonth() };
}

/** Shift a UTC year + 0-based month by delta months cleanly. */
export function shiftUtcMonth(
  year: number,
  month: number,
  delta: number
): { year: number; month: number } {
  const shifted = new Date(Date.UTC(year, month + delta, 1));
  return { year: shifted.getUTCFullYear(), month: shifted.getUTCMonth() };
}

/** Format month title such as "December 2026". */
export function formatUtcMonthTitle(year: number, month: number): string {
  const safeMonth = ((month % 12) + 12) % 12;
  return `${MONTH_NAMES[safeMonth]} ${year}`;
}

/** Build a 42-cell Monday-first UTC calendar grid for the given month. */
export function buildUtcCalendarDays(year: number, month: number): UtcCalendarDay[] {
  const firstOfMonth = new Date(Date.UTC(year, month, 1));
  const mondayBasedOffset = (firstOfMonth.getUTCDay() + 6) % 7;
  const cells: UtcCalendarDay[] = [];
  for (let i = 0; i < 42; i++) {
    const dayOffset = 1 - mondayBasedOffset + i;
    const cellDate = new Date(Date.UTC(year, month, dayOffset));
    const cellYear = cellDate.getUTCFullYear();
    const cellMonth = cellDate.getUTCMonth();
    const cellDay = cellDate.getUTCDate();
    cells.push({
      dateKey: formatUtcDateKey(cellYear, cellMonth, cellDay),
      day: cellDay,
      inMonth: cellYear === year && cellMonth === month
    });
  }
  return cells;
}

/** Advance range selection when clicking a date cell in the UTC calendar modal. */
export function nextRangeSelection(
  currentStart: string | null,
  currentEnd: string | null,
  clicked: string
): { startDate: string | null; endDate: string | null } {
  if (!currentStart || (currentStart && currentEnd)) {
    return { startDate: clicked, endDate: null };
  }
  if (clicked < currentStart) {
    return { startDate: clicked, endDate: currentStart };
  }
  return { startDate: currentStart, endDate: clicked };
}

/** Check whether dateKey falls strictly or inclusively inside the selected range. */
export function isDateInRange(
  dateKey: string,
  startDate: string | null,
  endDate: string | null
): boolean {
  if (startDate && endDate) {
    return dateKey >= startDate && dateKey <= endDate;
  }
  return dateKey === startDate || dateKey === endDate;
}
