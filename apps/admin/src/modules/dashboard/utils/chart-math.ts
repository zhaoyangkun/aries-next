/** Pure layout and scaling helpers for SVG trend charts. */

export interface ChartPoint {
  day: string
  views: number
}

export interface ScreenPoint {
  x: number
  y: number
}

/**
 * Computes evenly spaced, human-readable Y-axis ticks starting at 0.
 * Always yields at least `[0, 1]` when all values are zero so the grid stays legible.
 */
export function computeNiceYTicks(maxValue: number, targetIntervals = 4): number[] {
  const safeMax = Number.isFinite(maxValue) && maxValue > 0 ? maxValue : 0
  if (safeMax === 0) return [0, 1]

  const roughStep = safeMax / Math.max(1, targetIntervals)
  const magnitude = 10 ** Math.floor(Math.log10(roughStep))
  const residual = roughStep / magnitude

  let niceStep = 1
  if (residual > 5) niceStep = 10
  else if (residual > 2.5) niceStep = 5
  else if (residual > 2 && magnitude >= 10) niceStep = 2.5
  else if (residual > 1) niceStep = 2

  const step = Math.max(1, Math.round(niceStep * magnitude))
  const niceMax = Math.ceil(safeMax / step) * step
  const ticks: number[] = []
  for (let value = 0; value <= niceMax; value += step) {
    ticks.push(value)
  }
  return ticks
}

/** Picks evenly distributed X-axis label indices, always preserving the first and last items. */
export function pickXAxisLabelIndices(length: number, maxLabels = 7): number[] {
  if (length <= 0) return []
  if (length <= maxLabels) return Array.from({ length }, (_, idx) => idx)

  const count = Math.max(2, maxLabels)
  const indices = new Set<number>()
  for (let i = 0; i < count; i++) {
    indices.add(Math.round((i * (length - 1)) / (count - 1)))
  }
  return Array.from(indices).sort((a, b) => a - b)
}

/**
 * Builds a smooth cubic Bezier SVG path whose control points share adjacent Y levels
 * (Fritsch-Carlson-inspired horizontal tangents), preventing overshoot below zero.
 */
export function buildSmoothLinePath(points: ScreenPoint[]): string {
  if (points.length === 0) return ''
  if (points.length === 1) return `M ${points[0]!.x.toFixed(2)} ${points[0]!.y.toFixed(2)}`

  const commands: string[] = [`M ${points[0]!.x.toFixed(2)} ${points[0]!.y.toFixed(2)}`]
  for (let i = 1; i < points.length; i++) {
    const prev = points[i - 1]!
    const curr = points[i]!
    const midX = (prev.x + curr.x) / 2
    commands.push(
      `C ${midX.toFixed(2)} ${prev.y.toFixed(2)}, ${midX.toFixed(2)} ${curr.y.toFixed(2)}, ${curr.x.toFixed(2)} ${curr.y.toFixed(2)}`,
    )
  }
  return commands.join(' ')
}

/** Closes a smooth line path down to `baselineY` for vertical gradient area fills. */
export function buildAreaPath(points: ScreenPoint[], baselineY: number): string {
  if (points.length === 0) return ''
  const line = buildSmoothLinePath(points)
  const first = points[0]!
  const last = points[points.length - 1]!
  return `${line} L ${last.x.toFixed(2)} ${baselineY.toFixed(2)} L ${first.x.toFixed(2)} ${baselineY.toFixed(2)} Z`
}

/** Formats an ISO calendar day (`YYYY-MM-DD`) into compact `MM/DD` axis label form. */
export function formatShortDay(isoDay: string): string {
  const match = isoDay.match(/^\d{4}-(\d{2})-(\d{2})/)
  return match ? `${match[1]}/${match[2]}` : isoDay
}

/** Computes a human-readable delta against the preceding day (`null` for index 0). */
export function computeDayDelta(points: ChartPoint[], index: number): string | null {
  if (index <= 0 || index >= points.length) return null
  const diff = points[index]!.views - points[index - 1]!.views
  if (diff === 0) return '持平'
  return diff > 0 ? `+${diff}` : String(diff)
}
