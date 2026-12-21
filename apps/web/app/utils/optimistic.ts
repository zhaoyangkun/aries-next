/** Optimistic toggle helper for like/reaction interactions with automatic rollback on failure. */
export interface OptimisticToggleResult<T> {
  value: T
  ok: boolean
}

/**
 * Applies `optimistic` immediately, runs `commit`, and rolls back to `previous` on error.
 * Returns whether the remote update succeeded so callers can surface lightweight feedback.
 */
export async function runOptimisticUpdate<T>(options: {
  previous: T
  optimistic: T
  apply: (value: T) => void
  commit: () => Promise<T>
}): Promise<OptimisticToggleResult<T>> {
  options.apply(options.optimistic)
  try {
    const resolved = await options.commit()
    options.apply(resolved)
    return { value: resolved, ok: true }
  }
  catch {
    options.apply(options.previous)
    return { value: options.previous, ok: false }
  }
}

/** Computes the next local snapshot when toggling a reaction key before the server responds. */
export function computeOptimisticReaction(
  counts: Record<string, number>,
  selected: string[],
  key: string,
): { counts: Record<string, number>, selected: string[] } {
  const isSelected = selected.includes(key)
  const nextSelected = isSelected
    ? selected.filter(item => item !== key)
    : [...selected, key]
  const currentCount = counts[key] ?? 0
  const nextCount = isSelected ? Math.max(0, currentCount - 1) : currentCount + 1
  return {
    counts: { ...counts, [key]: nextCount },
    selected: nextSelected,
  }
}
