import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { FADE_DURATION_MS, FINISH_DURATION_MS, routeProgress, SHOW_DELAY_MS } from './useRouteProgress'

describe('routeProgress', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    routeProgress.reset()
  })

  afterEach(() => {
    routeProgress.reset()
    vi.useRealTimers()
  })

  it('fast navigation finishes before delay without flashing', () => {
    routeProgress.start()
    vi.advanceTimersByTime(SHOW_DELAY_MS - 10)
    expect(routeProgress.visible.value).toBe(false)

    routeProgress.done()
    vi.advanceTimersByTime(SHOW_DELAY_MS + 100)
    expect(routeProgress.visible.value).toBe(false)
    expect(routeProgress.progress.value).toBe(0)
  })

  it('slow navigation reveals bar, completes smoothly, then resets', () => {
    routeProgress.start()
    vi.advanceTimersByTime(SHOW_DELAY_MS)
    expect(routeProgress.visible.value).toBe(true)
    expect(routeProgress.progress.value).toBeGreaterThan(0)

    routeProgress.done()
    expect(routeProgress.finishing.value).toBe(true)
    expect(routeProgress.progress.value).toBe(1)

    vi.advanceTimersByTime(FINISH_DURATION_MS)
    expect(routeProgress.visible.value).toBe(false)

    vi.advanceTimersByTime(FADE_DURATION_MS)
    expect(routeProgress.progress.value).toBe(0)
    expect(routeProgress.finishing.value).toBe(false)
  })

  it('tracks overlapping navigations so early done does not hide bar', () => {
    routeProgress.start()
    routeProgress.start()
    vi.advanceTimersByTime(SHOW_DELAY_MS)
    expect(routeProgress.visible.value).toBe(true)

    routeProgress.done()
    expect(routeProgress.finishing.value).toBe(false)
    expect(routeProgress.visible.value).toBe(true)

    routeProgress.done()
    expect(routeProgress.finishing.value).toBe(true)
    expect(routeProgress.progress.value).toBe(1)
  })
})
