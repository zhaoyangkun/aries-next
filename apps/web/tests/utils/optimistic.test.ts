import { describe, expect, it, vi } from 'vitest'
import { computeOptimisticReaction, runOptimisticUpdate } from '../../app/utils/optimistic'

describe('optimistic updates', () => {
  it('applies optimistic state immediately and reconciles with server result', async () => {
    const seen: number[] = []
    let current = 0
    const result = await runOptimisticUpdate({
      previous: 0,
      optimistic: 1,
      apply: (value) => {
        current = value
        seen.push(value)
      },
      commit: async () => 5,
    })

    expect(result).toEqual({ value: 5, ok: true })
    expect(current).toBe(5)
    expect(seen).toEqual([1, 5])
  })

  it('rolls back to previous state when commit throws', async () => {
    const seen: number[] = []
    let current = 3
    const result = await runOptimisticUpdate({
      previous: 3,
      optimistic: 4,
      apply: (value) => {
        current = value
        seen.push(value)
      },
      commit: vi.fn().mockRejectedValue(new Error('network error')),
    })

    expect(result).toEqual({ value: 3, ok: false })
    expect(current).toBe(3)
    expect(seen).toEqual([4, 3])
  })

  it('toggles reaction counts up and down without going negative', () => {
    const added = computeOptimisticReaction({ like: 2 }, [], 'like')
    expect(added).toEqual({ counts: { like: 3 }, selected: ['like'] })

    const removed = computeOptimisticReaction(added.counts, added.selected, 'like')
    expect(removed).toEqual({ counts: { like: 2 }, selected: [] })

    const clamped = computeOptimisticReaction({ like: 0 }, ['like'], 'like')
    expect(clamped).toEqual({ counts: { like: 0 }, selected: [] })
  })
})
