import { describe, expect, it } from 'vitest'

import { rfc3339ToLocalInput, toRfc3339 } from '../to-rfc3339'

describe('toRfc3339', () => {
  it('returns undefined for empty or invalid value', () => {
    expect(toRfc3339('')).toBeUndefined()
    expect(toRfc3339('   ')).toBeUndefined()
    expect(toRfc3339('not-a-date')).toBeUndefined()
  })

  it('converts local datetime-local without seconds to UTC RFC 3339', () => {
    const expected = new Date(2026, 8, 12, 8, 30, 0).toISOString().replace('.000Z', 'Z')
    expect(toRfc3339('2026-09-12T08:30')).toBe(expected)
  })

  it('converts local datetime-local with seconds to UTC RFC 3339', () => {
    const expected = new Date(2026, 8, 12, 8, 30, 45).toISOString().replace('.000Z', 'Z')
    expect(toRfc3339('2026-09-12T08:30:45')).toBe(expected)
  })

  it('passes through timestamps that already include a timezone suffix', () => {
    expect(toRfc3339('2026-09-12T08:30:45Z')).toBe('2026-09-12T08:30:45Z')
    expect(toRfc3339('2026-09-12T08:30:45+08:00')).toBe('2026-09-12T08:30:45+08:00')
  })

  it('round-trips via rfc3339ToLocalInput', () => {
    const iso = toRfc3339('2026-09-12T08:30:45')!
    expect(rfc3339ToLocalInput(iso)).toBe('2026-09-12T08:30:45')
  })
})
