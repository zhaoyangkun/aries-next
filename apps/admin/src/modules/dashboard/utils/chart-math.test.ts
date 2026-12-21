import { describe, expect, it } from 'vitest'
import {
  buildAreaPath,
  buildSmoothLinePath,
  computeDayDelta,
  computeNiceYTicks,
  formatShortDay,
  pickXAxisLabelIndices,
} from './chart-math'

describe('chart-math helpers', () => {
  it('computes clean integer Y-axis ticks including zero fallback', () => {
    expect(computeNiceYTicks(0)).toEqual([0, 1])
    expect(computeNiceYTicks(3, 4)).toEqual([0, 1, 2, 3])
    expect(computeNiceYTicks(18, 4)).toEqual([0, 5, 10, 15, 20])
    expect(computeNiceYTicks(95, 4)).toEqual([0, 25, 50, 75, 100])
  })

  it('picks evenly distributed X-axis label indices keeping endpoints', () => {
    expect(pickXAxisLabelIndices(0)).toEqual([])
    expect(pickXAxisLabelIndices(4, 7)).toEqual([0, 1, 2, 3])
    const picked = pickXAxisLabelIndices(30, 6)
    expect(picked[0]).toBe(0)
    expect(picked[picked.length - 1]).toBe(29)
    expect(picked).toHaveLength(6)
  })

  it('builds smooth line and closed area SVG paths', () => {
    const pts = [
      { x: 0, y: 100 },
      { x: 50, y: 40 },
      { x: 100, y: 60 },
    ]
    const line = buildSmoothLinePath(pts)
    expect(line).toContain('M 0.00 100.00')
    expect(line).toContain('C 25.00 100.00, 25.00 40.00, 50.00 40.00')

    const area = buildAreaPath(pts, 120)
    expect(area.endsWith('L 100.00 120.00 L 0.00 120.00 Z')).toBe(true)
    expect(buildSmoothLinePath([])).toBe('')
    expect(buildAreaPath([], 120)).toBe('')
  })

  it('formats short calendar days and day-over-day deltas', () => {
    expect(formatShortDay('2026-12-21')).toBe('12/21')
    expect(formatShortDay('custom')).toBe('custom')

    const pts = [
      { day: '2026-12-19', views: 10 },
      { day: '2026-12-20', views: 15 },
      { day: '2026-12-21', views: 15 },
      { day: '2026-12-22', views: 8 },
    ]
    expect(computeDayDelta(pts, 0)).toBeNull()
    expect(computeDayDelta(pts, 1)).toBe('+5')
    expect(computeDayDelta(pts, 2)).toBe('持平')
    expect(computeDayDelta(pts, 3)).toBe('-7')
  })
})
