import { describe, expect, it } from 'vitest'
import { createLatestRequestGuard } from './latest-request'

describe('createLatestRequestGuard', () => {
  it('accepts only the latest request after responses arrive out of order', () => {
    const guard = createLatestRequestGuard()
    const slowRequest = guard.next()
    const fastRequest = guard.next()

    expect(guard.isLatest(fastRequest)).toBe(true)
    expect(guard.isLatest(slowRequest)).toBe(false)
  })

  it('rejects pending responses after invalidation', () => {
    const guard = createLatestRequestGuard()
    const pendingRequest = guard.next()

    guard.invalidate()

    expect(guard.isLatest(pendingRequest)).toBe(false)
  })
})
