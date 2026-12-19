import { api } from '@/shared/api/client'

export type LogLevel = 'ERROR' | 'WARN' | 'INFO' | 'DEBUG' | 'TRACE'

export interface LogEntry {
  id: number
  // RFC 3339 时间戳（UTC），展示时转本地时区。
  ts: string
  level: LogLevel
  target: string
  message: string
  span_name: string | null
  request_id: string | null
  fields: Record<string, unknown>
}

export interface LogLevelCounts {
  ERROR: number
  WARN: number
  INFO: number
  DEBUG: number
  TRACE: number
}

export interface LogPage {
  items: LogEntry[]
  total: number
  page: number
  page_size: number
  // keyset 下一页游标：满页时非空，末页为 null；asc（链路视图）与上下文模式恒为 null。
  next_cursor: string | null
  // 最近 24h 各级别条数，与当前筛选无关。
  level_counts: LogLevelCounts
}

// 趋势分桶：bucket 为 RFC 3339 起点；五个级别键恒在。
export interface LogStatsBucket {
  bucket: string
  ERROR: number
  WARN: number
  INFO: number
  DEBUG: number
  TRACE: number
}

// 运行时级别覆盖（tracing directives）状态；restore_seconds_remaining 为到自动复位的剩余秒数，null 表示不复位。
export interface LogFilterOverride {
  directives: string
  restore_seconds_remaining: number | null
}

export interface LogStatsResponse {
  hours: number
  bucket_seconds: number
  buckets: LogStatsBucket[]
  level_counts: LogLevelCounts
  channel_dropped: number
}

export interface LogFilterParams {
  level?: LogLevel
  /** 精确多选级别（逗号分隔，如 `ERROR,WARN`）；优先于 `level`。 */
  levels?: string
  target?: string
  target_prefix?: string
  keyword?: string
  request_id?: string
  exclude_target?: string
  slow_only?: boolean
  http_status?: string
  start?: string
  end?: string
}

/** 运行日志查询、分桶统计、实时跟踪、导出与采集开关 API。 */
export const logsApi = {
  /**
   * 分页查询运行日志：支持精确多选级别/时间范围/target/前缀/关键字/状态码/慢请求/链路追踪/上下文锚点等组合筛选；
   * desc 分页用 keyset 游标，asc 与上下文模式禁用游标。
   */
  async list(params: LogFilterParams & {
    page: number
    page_size: number
    order?: 'asc' | 'desc'
    cursor?: string
    around_id?: number
    context?: number
  }) {
    const { data } = await api.get<LogPage>('/api/admin/logs', { params })
    return data
  },

  // 日志来源模块列表，供筛选下拉。
  async targets() {
    const { data } = await api.get<{ items: string[] }>('/api/admin/logs/targets')
    return data
  },

  /** 级别趋势分桶：支持传小时数（兼容旧调用）或完整筛选条件；连续补零并附分面级别计数。 */
  async stats(hoursOrParams: number | (LogFilterParams & { hours?: number }) = 24) {
    const params = typeof hoursOrParams === 'number' ? { hours: hoursOrParams } : hoursOrParams
    const { data } = await api.get<LogStatsResponse>('/api/admin/logs/stats', { params })
    return data
  },

  // 运行时级别覆盖（tracing directives）：directives 为空串表示清除覆盖，restore_minutes 省略表示不复位。
  async getFilterOverride(): Promise<LogFilterOverride> {
    const { data } = await api.get<LogFilterOverride>('/api/admin/logs/filter')
    return data
  },

  /** 设置运行时级别覆盖（tracing directives；空串表示清除），可带自动复位时间；返回覆盖状态。 */
  async setFilterOverride(input: { directives: string, restore_minutes?: number }): Promise<LogFilterOverride> {
    const { data } = await api.put<LogFilterOverride>('/api/admin/logs/filter', input)
    return data
  },

  // 实时跟踪 SSE：返回完整 URL（含查询串），用原生 EventSource 消费（同域自动带 cookie）。
  buildTailUrl(params: Omit<LogFilterParams, 'start' | 'end'>) {
    const query = new URLSearchParams()
    for (const [key, value] of Object.entries(params)) {
      if (value !== undefined && value !== '' && value !== false)
        query.set(key, String(value))
    }
    const search = query.toString()
    return `/api/admin/logs/tail${search ? `?${search}` : ''}`
  },

  /** 构造运行日志导出下载 URL（同域自动携带认证 Cookie，支持 jsonl / csv / text）。 */
  buildExportUrl(params: LogFilterParams & {
    format?: 'jsonl' | 'csv' | 'text'
    limit?: number
    order?: 'asc' | 'desc'
  }) {
    const query = new URLSearchParams()
    for (const [key, value] of Object.entries(params)) {
      if (value !== undefined && value !== '' && value !== false)
        query.set(key, String(value))
    }
    const search = query.toString()
    return `/api/admin/logs/export${search ? `?${search}` : ''}`
  },

  /** 查询 SQL 语句日志的运行时开关状态。 */
  async getSqlLog() {
    const { data } = await api.get<{ enabled: boolean }>('/api/admin/logs/sql')
    return data
  },

  // SQL 日志运行时开关：输出 DEBUG 级 SQL 语句，量大时影响性能。
  async setSqlLog(enabled: boolean) {
    const { data } = await api.put<{ enabled: boolean }>('/api/admin/logs/sql', { enabled })
    return data
  },
}
