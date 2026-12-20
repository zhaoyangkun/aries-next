import { describe, expect, it } from 'vitest'
import {
  buildFailedJobLogsLocation,
  failedJobTraceId,
  formatFailedJobFullTime,
  formatFailedJobShortTime,
  parseJobTimestamp,
} from '../failed-jobs'

describe('failed-jobs utils', () => {
  it('parses RFC 3339 strings and legacy time serde tuples', () => {
    const fromIso = parseJobTimestamp('2026-10-05T07:37:20.77617Z')
    expect(fromIso).not.toBeNull()
    expect(fromIso?.toISOString()).toBe('2026-10-05T07:37:20.776Z')

    // 2026-10-05 是 2026 年第 278 天（非闰年：31+28+31+30+31+30+31+31+30+5 = 278）。
    const fromTuple = parseJobTimestamp([2026, 278, 7, 37, 20, 776_170_000, 0, 0, 0])
    expect(fromTuple).not.toBeNull()
    expect(fromTuple?.toISOString()).toBe('2026-10-05T07:37:20.776Z')

    expect(parseJobTimestamp('')).toBeNull()
    expect(parseJobTimestamp('not-a-date')).toBeNull()
  })

  it('formats short and full timestamps cleanly', () => {
    const iso = '2026-10-05T07:37:20Z'
    expect(formatFailedJobFullTime(iso)).toMatch(/^2026-10-05 \d{2}:37:20$/)
    expect(formatFailedJobShortTime(iso, new Date('2026-12-20T00:00:00Z'))).toMatch(/^10-05 \d{2}:37:20$/)
    expect(formatFailedJobShortTime(iso, new Date('2027-01-01T00:00:00Z'))).toMatch(/^2026-10-05 \d{2}:37$/)
    expect(formatFailedJobFullTime('')).toBe('-')
  })

  it('builds trace link with job request_id and padded custom time window', () => {
    expect(failedJobTraceId(42)).toBe('job-42')

    const loc = buildFailedJobLogsLocation({
      id: 4,
      created_at: '2026-10-05T07:36:08Z',
      updated_at: '2026-10-05T07:37:20Z',
    })
    expect(loc).toEqual({
      path: '/logs',
      query: {
        request_id: 'job-4',
        range: 'custom',
        start: '2026-10-05T07:34:08Z',
        end: '2026-10-05T07:39:20Z',
      },
    })
  })

  it('falls back to range=all when timestamps are unavailable', () => {
    const loc = buildFailedJobLogsLocation({
      id: 9,
      created_at: '',
      updated_at: '',
    })
    expect(loc).toEqual({
      path: '/logs',
      query: {
        request_id: 'job-9',
        range: 'all',
      },
    })
  })
})
