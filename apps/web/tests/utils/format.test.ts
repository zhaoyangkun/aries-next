import { describe, expect, it } from 'vitest'

import {
  formatDate,
  formatDateParts,
  formatDateShort,
  formatDateTime,
  getDisplayYear,
  siteRunDays,
  thumbSrcset,
  thumbUrl,
} from '../../app/utils/format'

// 显式携带时区（Z / +08:00），验证任意运行环境 TZ 下都固定按东八区输出
describe('formatDate', () => {
  it('should format a valid ISO date as 年月日 in UTC+8', () => {
    expect(formatDate('2026-09-05T02:30:00Z')).toBe('2026年9月5日')
    expect(formatDate('2026-12-23T16:30:00Z')).toBe('2026年12月24日')
  })

  it('should not pad single-digit month and day', () => {
    expect(formatDate('2026-01-01T16:00:00Z')).toBe('2026年1月2日')
    expect(formatDate('2026-01-02T00:00:00+08:00')).toBe('2026年1月2日')
  })

  it('should return empty string for null / undefined / empty input', () => {
    expect(formatDate(null)).toBe('')
    expect(formatDate(undefined)).toBe('')
    expect(formatDate('')).toBe('')
  })

  it('should return empty string for an invalid date string', () => {
    expect(formatDate('not-a-date')).toBe('')
  })
})

describe('formatDateShort', () => {
  it('should format a valid ISO date as YYYY-MM-DD with zero padding in UTC+8', () => {
    expect(formatDateShort('2026-09-05T02:30:00Z')).toBe('2026-09-05')
    expect(formatDateShort('2026-01-01T16:00:00Z')).toBe('2026-01-02')
  })

  it('should return empty string for null / undefined / empty input', () => {
    expect(formatDateShort(null)).toBe('')
    expect(formatDateShort(undefined)).toBe('')
    expect(formatDateShort('')).toBe('')
  })

  it('should return empty string for an invalid date string', () => {
    expect(formatDateShort('not-a-date')).toBe('')
  })
})

describe('formatDateTime', () => {
  it('should format UTC RFC 3339 timestamps deterministically in UTC+8', () => {
    expect(formatDateTime('2026-12-23T15:18:34.541061Z')).toBe('2026-12-23 23:18')
    expect(formatDateTime('2026-12-23T16:05:00Z')).toBe('2026-12-24 00:05')
    expect(formatDateTime('2026-12-24T01:02:00+08:00')).toBe('2026-12-24 01:02')
  })

  it('should return empty string for null / undefined / empty / invalid input', () => {
    expect(formatDateTime(null)).toBe('')
    expect(formatDateTime(undefined)).toBe('')
    expect(formatDateTime('')).toBe('')
    expect(formatDateTime('not-a-date')).toBe('')
  })
})

describe('formatDateParts', () => {
  it('should split the date into padded day and year-month parts in UTC+8', () => {
    expect(formatDateParts('2026-09-05T02:30:00Z')).toEqual({ day: '05', yearMonth: '2026年09月' })
    expect(formatDateParts('2026-12-23T16:00:00Z')).toEqual({ day: '24', yearMonth: '2026年12月' })
  })

  it('should pad two-digit values without change', () => {
    expect(formatDateParts('2026-12-24T16:00:00Z')).toEqual({ day: '25', yearMonth: '2026年12月' })
  })

  it('should return null for null / undefined / empty input', () => {
    expect(formatDateParts(null)).toBeNull()
    expect(formatDateParts(undefined)).toBeNull()
    expect(formatDateParts('')).toBeNull()
  })

  it('should return null for an invalid date string', () => {
    expect(formatDateParts('not-a-date')).toBeNull()
  })
})

describe('getDisplayYear', () => {
  it('should compute the year in UTC+8 across New Year boundaries', () => {
    expect(getDisplayYear(new Date('2026-12-31T15:59:59Z'))).toBe(2026)
    expect(getDisplayYear(new Date('2026-12-31T16:00:00Z'))).toBe(2027)
  })
})

describe('siteRunDays', () => {
  const now = new Date('2026-10-02T12:00:00Z')

  it('computes whole days between created_at and now', () => {
    expect(siteRunDays('2026-10-01T00:00:00Z', now)).toBe(1)
    expect(siteRunDays('2026-09-02T12:00:00Z', now)).toBe(30)
    expect(siteRunDays('2025-10-02T12:00:00Z', now)).toBe(365)
  })

  it('floors partial days', () => {
    // 1 天 23 小时 → 1 天
    expect(siteRunDays('2026-09-30T13:00:00Z', now)).toBe(1)
  })

  it('returns at least 1 day even for a brand-new site', () => {
    expect(siteRunDays('2026-10-02T11:59:59Z', now)).toBe(1)
    // 未来时间同样兜底为 1 天，避免出现「0 天 / 负数天」
    expect(siteRunDays('2027-01-01T00:00:00Z', now)).toBe(1)
  })

  it('returns 0 for missing / invalid created_at', () => {
    expect(siteRunDays(null, now)).toBe(0)
    expect(siteRunDays(undefined, now)).toBe(0)
    expect(siteRunDays('', now)).toBe(0)
    expect(siteRunDays('not-a-date', now)).toBe(0)
  })
})

describe('thumbUrl', () => {
  it('appends w param to locally hosted media urls', () => {
    expect(thumbUrl('/api/media/files/2026/10/cover.png', 480)).toBe(
      '/api/media/files/2026/10/cover.png?w=480',
    )
  })

  it('keeps external and absolute urls untouched', () => {
    expect(thumbUrl('https://cdn.example.com/cover.png', 480)).toBe('https://cdn.example.com/cover.png')
    expect(thumbUrl('/other/path.png', 480)).toBe('/other/path.png')
  })

  it('returns empty string for null / undefined', () => {
    expect(thumbUrl(null, 480)).toBe('')
    expect(thumbUrl(undefined, 480)).toBe('')
  })
})

describe('thumbSrcset', () => {
  it('builds width descriptors for locally hosted media urls', () => {
    expect(thumbSrcset('/api/media/files/2026/10/cover.png', [480, 768, 1200])).toBe(
      '/api/media/files/2026/10/cover.png?w=480 480w, '
      + '/api/media/files/2026/10/cover.png?w=768 768w, '
      + '/api/media/files/2026/10/cover.png?w=1200 1200w',
    )
  })

  it('returns undefined for external urls and empty input', () => {
    expect(thumbSrcset('https://cdn.example.com/cover.png', [480])).toBeUndefined()
    expect(thumbSrcset('/other/path.png', [480])).toBeUndefined()
    expect(thumbSrcset(null, [480])).toBeUndefined()
    expect(thumbSrcset(undefined, [480])).toBeUndefined()
  })
})
