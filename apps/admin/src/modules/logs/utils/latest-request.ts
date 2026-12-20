/**
 * 为同一数据源生成单调递增的请求序号，仅最新序号允许提交响应状态。
 */
export function createLatestRequestGuard() {
  let current = 0

  return {
    next(): number {
      current += 1
      return current
    },
    isLatest(sequence: number): boolean {
      return sequence === current
    },
    invalidate(): void {
      current += 1
    },
  }
}
