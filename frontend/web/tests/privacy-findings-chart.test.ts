import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { dailyRows } from '../src/features/privacy/logic/findings.ts';
import {
  CHART_HEIGHT,
  MIN_SEGMENT,
  SEGMENT_GAP,
  buildDailyChart,
  formatDay,
  labelIndexes,
  niceScale,
  roundedTopPath
} from '../src/features/privacy/logic/findings-chart.ts';

const rows = (items: Array<{ day: string; blocked?: number; redacted?: number; logOnly?: number }>) =>
  dailyRows(items);

describe('niceScale', () => {
  it('gives 2 to 4 whole steps and covers the max', () => {
    for (const max of [0, 1, 2, 3, 5, 7, 10, 23, 40, 99, 101, 1284, 250000]) {
      const s = niceScale(max);
      assert.ok(s.top >= max, `top covers ${max}`);
      assert.ok(s.ticks.length >= 3 && s.ticks.length <= 5, `ticks for ${max}: ${s.ticks.length}`);
      assert.equal(s.ticks[0], 0);
      assert.equal(s.ticks[s.ticks.length - 1], s.top);
      assert.ok(s.ticks.every((t) => Number.isInteger(t)));
    }
  });

  it('uses round steps', () => {
    assert.deepEqual(niceScale(10).ticks, [0, 5, 10]);
    assert.deepEqual(niceScale(31).ticks, [0, 10, 20, 30, 40]);
    assert.deepEqual(niceScale(0).ticks, [0, 1, 2]);
  });

  it('ignores bad input', () => {
    assert.equal(niceScale(Number.NaN).top, 2);
    assert.equal(niceScale(-5).top, 2);
  });
});

describe('labelIndexes', () => {
  it('labels every day up to 8 days', () => {
    assert.deepEqual(labelIndexes(7), [0, 1, 2, 3, 4, 5, 6]);
    assert.deepEqual(labelIndexes(0), []);
  });

  it('thins 30 and 90 days and keeps the last day', () => {
    for (const count of [30, 90]) {
      const idx = labelIndexes(count);
      assert.ok(idx.length <= 8 && idx.length >= 3);
      assert.equal(idx[idx.length - 1], count - 1);
    }
  });
});

describe('formatDay', () => {
  it('formats dates and passes other text through', () => {
    assert.equal(formatDay('2026-12-05'), 'Dec 5');
    assert.equal(formatDay('nope'), 'nope');
  });
});

describe('buildDailyChart', () => {
  it('stacks log only, redacted, blocked from the bottom with a gap', () => {
    const chart = buildDailyChart(rows([{ day: '2026-12-01', logOnly: 2, redacted: 1, blocked: 1 }]));
    const bar = chart.bars[0];
    assert.deepEqual(bar.segments.map((s) => s.action), ['logOnly', 'redacted', 'blocked']);
    assert.deepEqual(bar.segments.map((s) => s.top), [false, false, true]);
    const [low, mid, high] = bar.segments;
    assert.equal(low.y + low.height, chart.plot.bottom);
    assert.equal(mid.y + mid.height, low.y - SEGMENT_GAP);
    assert.equal(high.y + high.height, mid.y - SEGMENT_GAP);
    assert.ok(high.y >= chart.plot.top);
  });

  it('keeps a slot for a zero day', () => {
    const chart = buildDailyChart(
      rows([{ day: '2026-12-01', redacted: 3 }, { day: '2026-12-02' }, { day: '2026-12-03', blocked: 3 }])
    );
    assert.equal(chart.bars.length, 3);
    assert.deepEqual(chart.bars[1].segments, []);
    assert.ok(chart.bars[1].slotWidth > 0);
    assert.ok(chart.bars[0].slotX < chart.bars[1].slotX && chart.bars[1].slotX < chart.bars[2].slotX);
  });

  it('keeps a tiny count visible next to one huge day', () => {
    const chart = buildDailyChart(
      rows([{ day: '2026-12-01', redacted: 100000 }, { day: '2026-12-02', blocked: 1 }])
    );
    const tiny = chart.bars[1].segments[0];
    assert.ok(tiny.height >= 1);
    assert.ok(tiny.y + tiny.height <= chart.plot.bottom);
    const huge = chart.bars[0].segments[0];
    assert.ok(Math.abs(huge.y - chart.plot.top) < 0.001, 'the busiest day fills the plot');
    assert.ok(huge.height > tiny.height * 50);
    assert.ok(MIN_SEGMENT >= 1);
  });

  it('draws an all-zero range with an axis and no segments', () => {
    const chart = buildDailyChart(rows([{ day: '2026-12-01' }, { day: '2026-12-02' }]));
    assert.deepEqual(chart.scale.ticks, [0, 1, 2]);
    assert.ok(chart.bars.every((b) => b.segments.length === 0));
    assert.equal(chart.ticks[0].y, chart.plot.bottom);
    assert.equal(chart.ticks[chart.ticks.length - 1].y, chart.plot.top);
    assert.ok(chart.height === CHART_HEIGHT);
  });

  it('handles an empty window', () => {
    const chart = buildDailyChart([]);
    assert.deepEqual(chart.bars, []);
    assert.deepEqual(chart.labels, []);
  });

  it('labels thin out for 90 days and bars stay inside the plot', () => {
    const days = Array.from({ length: 90 }, (_, i) => ({
      day: new Date(Date.UTC(2026, 9, 1 + i)).toISOString().slice(0, 10),
      redacted: i % 5
    }));
    const chart = buildDailyChart(rows(days));
    assert.ok(chart.labels.length <= 8);
    for (const bar of chart.bars) {
      assert.ok(bar.x >= chart.plot.left && bar.x + bar.width <= chart.plot.right + 0.001);
    }
  });
});

describe('roundedTopPath', () => {
  it('clamps the radius to the segment size', () => {
    assert.ok(roundedTopPath(0, 0, 10, 2).includes('q0,-2 2,-2'));
    assert.ok(roundedTopPath(0, 0, 3, 50).includes('q0,-1.5 1.5,-1.5'));
  });
});
