<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import { ChevronLeft, ChevronRight } from '@lucide/svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import {
    buildUtcCalendarDays,
    initialCalendarMonth,
    isDateInRange,
    nextRangeSelection,
    shiftUtcMonth,
    UTC_WEEKDAYS
  } from '../logic/calendar';

  interface Props {
    open: boolean;
    target: 'start' | 'end';
    startDate: string | null;
    endDate: string | null;
    onapply: (startDate: string | null, endDate: string | null) => void;
    onclear: () => void;
    onclose: () => void;
  }

  let { open, target, startDate, endDate, onapply, onclear, onclose }: Props = $props();

  const CALENDAR_MONTHS = [
    'January', 'February', 'March', 'April', 'May', 'June',
    'July', 'August', 'September', 'October', 'November', 'December'
  ] as const;

  let draftStart = $state<string | null>(null);
  let draftEnd = $state<string | null>(null);
  let calMonth = $state(initialCalendarMonth());

  $effect(() => {
    if (!open) return;
    draftStart = startDate;
    draftEnd = endDate;
    calMonth = target === 'end' && endDate
      ? initialCalendarMonth(endDate, startDate)
      : initialCalendarMonth(startDate, endDate);
  });

  let calendarYearOptions = $derived.by(() => {
    const center = calMonth.year;
    const years: number[] = [];
    for (let y = Math.min(2024, center - 2); y <= Math.max(center + 2, new Date().getUTCFullYear() + 1); y++) {
      years.push(y);
    }
    return years;
  });

  let calendarDays = $derived(buildUtcCalendarDays(calMonth.year, calMonth.month));
  let gridTitle = $derived(`${CALENDAR_MONTHS[calMonth.month]} ${calMonth.year}`);

  function selectCalendarDay(dateKey: string) {
    if (target === 'end' && !draftStart && !draftEnd) {
      draftEnd = dateKey;
      return;
    }
    const next = nextRangeSelection(draftStart, draftEnd, dateKey);
    draftStart = next.startDate;
    draftEnd = next.endDate;
  }
</script>

<ModalDialog {open} title="Select UTC Date Range" {onclose}>
  <div class="utc-calendar-modal">
    <div class="utc-calendar-summary">
      <div class="utc-range-pill" class:active={target === 'start'}>
        <span>Start (UTC)</span>
        <strong class="rx-mono">{draftStart ?? '—'}</strong>
      </div>
      <div class="utc-range-pill" class:active={target === 'end'}>
        <span>End (UTC)</span>
        <strong class="rx-mono">{draftEnd ?? '—'}</strong>
      </div>
    </div>

    <div class="utc-calendar-nav">
      <Button
        unstyled
        type="button"
        class="rx-icon-btn"
        aria-label="Previous month"
        onclick={() => (calMonth = shiftUtcMonth(calMonth.year, calMonth.month, -1))}
      >
        <ChevronLeft size={16} />
      </Button>
      <div class="utc-calendar-selects">
        <select
          class="utc-calendar-select"
          aria-label="UTC month"
          value={calMonth.month}
          onchange={(event) => {
            calMonth = { year: calMonth.year, month: Number((event.currentTarget as HTMLSelectElement).value) };
          }}
        >
          {#each CALENDAR_MONTHS as label, idx}
            <option value={idx}>{label}</option>
          {/each}
        </select>
        <select
          class="utc-calendar-select"
          aria-label="UTC year"
          value={calMonth.year}
          onchange={(event) => {
            calMonth = { year: Number((event.currentTarget as HTMLSelectElement).value), month: calMonth.month };
          }}
        >
          {#each calendarYearOptions as y}
            <option value={y}>{y}</option>
          {/each}
        </select>
      </div>
      <Button
        unstyled
        type="button"
        class="rx-icon-btn"
        aria-label="Next month"
        onclick={() => (calMonth = shiftUtcMonth(calMonth.year, calMonth.month, 1))}
      >
        <ChevronRight size={16} />
      </Button>
    </div>

    <div class="utc-calendar-grid" role="grid" aria-label={gridTitle}>
      {#each UTC_WEEKDAYS as dayLabel}
        <div class="utc-weekday" role="columnheader">{dayLabel}</div>
      {/each}
      {#each calendarDays as cell (cell.dateKey)}
        {@const isEdge = cell.dateKey === draftStart || cell.dateKey === draftEnd}
        {@const inRange = isDateInRange(cell.dateKey, draftStart, draftEnd)}
        <Button
          unstyled
          type="button"
          class={`utc-day-btn${!cell.inMonth ? ' outside' : ''}${inRange ? ' in-range' : ''}${isEdge ? ' selected' : ''}`}
          data-date={cell.dateKey}
          aria-label={cell.dateKey}
          aria-pressed={isEdge}
          onclick={() => selectCalendarDay(cell.dateKey)}
        >
          {cell.day}
        </Button>
      {/each}
    </div>

    <div class="utc-calendar-actions">
      <Button type="button" variant="secondary" size="sm" onclick={onclear}>Clear</Button>
      <div class="utc-calendar-actions-right">
        <Button type="button" variant="secondary" size="sm" onclick={onclose}>Cancel</Button>
        <Button type="button" size="sm" onclick={() => onapply(draftStart, draftEnd)}>Apply</Button>
      </div>
    </div>
  </div>
</ModalDialog>
