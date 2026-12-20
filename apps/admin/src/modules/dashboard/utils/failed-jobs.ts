import dayjs from 'dayjs'
import type { RouteLocationRaw } from 'vue-router'
import type { FailedJob } from '../api/dashboard'

/** 后台任务链路追踪前缀，与后端 Worker Span 的 `request_id = job-<id>` 保持一致。 */
export const JOB_TRACE_PREFIX = 'job-'

/** 跳转运行日志时在任务执行时间区间前后各留的缓冲分钟数（覆盖入队前后的关联 SQL/业务日志）。 */
const LOG_WINDOW_PADDING_MS = 2 * 60 * 1000

/**
 * 解析后台任务时间戳为 `Date`：正常为 RFC 3339 字符串；
 * 兼容旧版未加 `rfc3339` 注解时 `time::OffsetDateTime` 默认序列化的元组数组
 * `[year, ordinal, hour, minute, second, nanosecond, offset_h, offset_m, offset_s]`。
 */
export function parseJobTimestamp(value: unknown): Date | null {
  if (typeof value === 'string') {
    const trimmed = value.trim()
    if (!trimmed)
      return null
    const parsed = dayjs(trimmed)
    return parsed.isValid() ? parsed.toDate() : null
  }
  if (Array.isArray(value) && value.length >= 6) {
    const [year, ordinal, hour, minute, second, nanosecond = 0, offH = 0, offM = 0, offS = 0] = value.map(Number)
    if ([year, ordinal, hour, minute, second, nanosecond, offH, offM, offS].some(n => !Number.isFinite(n)))
      return null
    if (ordinal < 1 || ordinal > 366)
      return null
    const offsetMs = ((offH * 3600) + (offM * 60) + offS) * 1000
    const utcMs = Date.UTC(year, 0, ordinal, hour, minute, second, Math.floor(nanosecond / 1_000_000)) - offsetMs
    const date = new Date(utcMs)
    return Number.isNaN(date.getTime()) ? null : date
  }
  return null
}

/** 格式化失败任务的完整本地时间（`YYYY-MM-DD HH:mm:ss`），用于悬停提示与详情展示。 */
export function formatFailedJobFullTime(value: unknown): string {
  const date = parseJobTimestamp(value)
  return date ? dayjs(date).format('YYYY-MM-DD HH:mm:ss') : '-'
}

/** 格式化失败任务的紧凑本地时间：当年显示 `MM-DD HH:mm:ss`，跨年带年份。 */
export function formatFailedJobShortTime(value: unknown, now = new Date()): string {
  const date = parseJobTimestamp(value)
  if (!date)
    return '-'
  const format = date.getFullYear() === now.getFullYear() ? 'MM-DD HH:mm:ss' : 'YYYY-MM-DD HH:mm'
  return dayjs(date).format(format)
}

/** 生成指定后台任务对应的运行日志 `request_id` 追踪标识（`job-<id>`）。 */
export function failedJobTraceId(jobId: number): string {
  return `${JOB_TRACE_PREFIX}${jobId}`
}

/**
 * 构造从首页失败任务跳转到运行日志页的路由位置：
 * - 携带 `request_id=job-<id>` 直接命中 `server_logs_request_id_idx` 链路追踪视图；
 * - 同时携带以 `[created_at - 2m, updated_at + 2m]` 界定的自定义时间窗，
 *   兼容历史任务（无 `job-<id>` 标识时在日志页一键退出链路即可落回精确时段）。
 */
export function buildFailedJobLogsLocation(
  job: Pick<FailedJob, 'id' | 'created_at' | 'updated_at'>,
): RouteLocationRaw {
  const requestId = failedJobTraceId(job.id)
  const created = parseJobTimestamp(job.created_at)
  const updated = parseJobTimestamp(job.updated_at)
  const points = [created, updated].filter((d): d is Date => d !== null).map(d => d.getTime())

  if (points.length === 0) {
    return {
      path: '/logs',
      query: {
        request_id: requestId,
        range: 'all',
      },
    }
  }

  const startIso = new Date(Math.min(...points) - LOG_WINDOW_PADDING_MS)
    .toISOString()
    .replace(/\.\d{3}Z$/, 'Z')
  const endIso = new Date(Math.max(...points) + LOG_WINDOW_PADDING_MS)
    .toISOString()
    .replace(/\.\d{3}Z$/, 'Z')

  return {
    path: '/logs',
    query: {
      request_id: requestId,
      range: 'custom',
      start: startIso,
      end: endIso,
    },
  }
}
