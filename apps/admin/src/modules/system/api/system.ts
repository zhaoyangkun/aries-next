import { api } from '@/shared/api/client'

export interface CpuMetrics {
  /** 全局使用率（0–100）。 */
  percent: number
  /** 每核使用率（枚举单位为逻辑处理器，8 核 16 线程为 16 项）。 */
  per_core: number[]
  /** 物理核心数（超线程不计；拿不到为 null）。 */
  physical_cores: number | null
  /** CPU 型号名（拿不到为 null）。 */
  brand: string | null
  /** 当前频率（各核 MHz 平均值；拿不到为 null）。 */
  frequency_mhz: number | null
}

export interface MemoryMetrics {
  used_bytes: number
  /** 可用内存（不触发交换的前提下可立即分配的量）。 */
  available_bytes: number
  total_bytes: number
  /** 服务端预计算的使用率（0–100）。 */
  percent: number
}

export interface SwapMetrics {
  used_bytes: number
  total_bytes: number
}

export interface DiskMetrics {
  mount_point: string
  name: string
  file_system: string
  total_bytes: number
  used_bytes: number
}

export interface NetworkMetrics {
  /** 接收速率（B/s）。 */
  rx_bytes_per_sec: number
  /** 发送速率（B/s）。 */
  tx_bytes_per_sec: number
  total_received_bytes: number
  total_transmitted_bytes: number
  /** 各网卡明细（名称升序）。 */
  interfaces: NetworkInterfaceMetrics[]
}

export interface NetworkInterfaceMetrics {
  name: string
  /** 是否为回环或容器/隧道虚拟网卡。 */
  is_virtual: boolean
  rx_bytes_per_sec: number
  tx_bytes_per_sec: number
  total_received_bytes: number
  total_transmitted_bytes: number
}

export interface ProcessMetrics {
  pid: number
  name: string
  /** CPU 使用率（单核口径：100 = 打满一个核，多核进程可 >100）。 */
  cpu_percent: number
  /** 常驻内存（RSS）。 */
  memory_bytes: number
  /** 进程状态（如 Run / Sleep）。 */
  status: string
  /** 截断后的命令行摘要。 */
  cmd: string | null
}

export interface ProcessGroupMetrics {
  name: string
  count: number
  /** 组内全部实例 CPU 合计（单核口径）。 */
  cpu_percent: number
  /** 组内最大 RSS（近似物理占用，避免 fork 共享页重复计数）。 */
  memory_bytes: number
  /** 组内全部实例 RSS 简单求和。 */
  memory_sum_bytes: number
  /** 组内明细实例（最多 20 条）。 */
  instances: ProcessMetrics[]
}

export interface TopProcessesResponse {
  /** 采样时刻，RFC 3339。 */
  ts: string
  total_processes: number
  total_groups: number
  /** 按排序返回的单进程列表（grouped=false 时填充）。 */
  processes: ProcessMetrics[]
  /** 服务端全量聚合的进程组列表（grouped=true 时填充）。 */
  groups: ProcessGroupMetrics[]
}

export interface LoadMetrics {
  one: number
  five: number
  fifteen: number
}

export interface ServerMetrics {
  /** 进程自身 CPU 使用率（单核口径）。 */
  cpu_percent: number
  /** 进程常驻内存（RSS）。 */
  rss_bytes: number
  uptime_seconds: number
  /** 近 60 秒业务 HTTP 请求速率（req/s）。 */
  http_rps: number
  http_requests_1m: number
  http_errors_4xx_1m: number
  http_errors_5xx_1m: number
  http_avg_latency_ms: number
  http_p95_latency_ms: number
  log_channel_dropped: number
}

export interface PgMetrics {
  database_size_bytes: number
  /** `state = 'active'` 活跃连接数。 */
  active_connections: number
  idle_connections: number
  total_connections: number
  max_connections: number
  cache_hit_ratio: number | null
  logs_table_bytes: number | null
  pool_size: number
  pool_idle: number
}

export interface TempSensor {
  /** 传感器标签（如 `coretemp Package id 0`）。 */
  label: string
  /** 摄氏温度。 */
  temperature_celsius: number
}

/** 系统指标快照（SSE 推送的 data 形状与本结构一致）。 */
export interface SystemMetrics {
  /** 采样时刻，RFC 3339。 */
  ts: string
  cpu: CpuMetrics
  memory: MemoryMetrics
  swap: SwapMetrics
  disks: DiskMetrics[]
  network: NetworkMetrics
  load: LoadMetrics
  process_count: number
  uptime_seconds: number
  host_name: string | null
  os_version: string | null
  kernel_version: string | null
  server: ServerMetrics
  /** PostgreSQL 指标（查询失败时为 null）。 */
  pg: PgMetrics | null
  /** 温度传感器读数（无传感器环境为空数组）。 */
  sensors: TempSensor[]
}

export interface HistoryBucket {
  /** 桶起点，RFC 3339。 */
  bucket: string
  cpu_percent: number
  memory_used_bytes: number
  memory_total_bytes: number
  disk_used_bytes: number
  network_rx_bytes_per_sec: number
  network_tx_bytes_per_sec: number
  load_avg_one: number
  http_rps: number
}

export interface SystemMetricsHistory {
  hours: number
  minutes: number
  /** 相邻数据点名义间隔秒数（聚合后为桶宽）。 */
  interval_seconds: number
  buckets: HistoryBucket[]
}

export const systemApi = {
  /** 当前系统指标快照：主机 + 进程自身 + PostgreSQL。 */
  async get(): Promise<SystemMetrics> {
    const { data } = await api.get<SystemMetrics>('/api/admin/system/metrics')
    return data
  },

  /** 历史趋势：支持传小时数或 `{ hours, minutes }`（`minutes` 优先，适合 10m 实时预填与 15m 窗口）。 */
  async history(window: number | { hours?: number, minutes?: number }): Promise<SystemMetricsHistory> {
    const params = typeof window === 'number' ? { hours: window } : window
    const { data } = await api.get<SystemMetricsHistory>('/api/admin/system/metrics/history', {
      params,
    })
    return data
  },

  /** 实时推送 SSE URL：可传 `interval` 秒数（2–30，默认 2）；事件名 `metrics`。 */
  buildStreamUrl(intervalSeconds = 2) {
    return `/api/admin/system/metrics/stream?interval=${intervalSeconds}`
  },

  /**
   * 资源占用 Top 进程 / 服务端全量聚合进程组（10 秒缓存）。
   * 传 `grouped: true` 时在全量进程表上先按名称完整聚合，再按排序维度与关键词返回 `groups`。
   */
  async processes(
    options: {
      limit?: number
      sort?: 'cpu' | 'memory'
      order?: 'asc' | 'desc'
      keyword?: string
      grouped?: boolean
    } = {},
  ): Promise<TopProcessesResponse> {
    const { data } = await api.get<TopProcessesResponse>('/api/admin/system/processes', {
      params: {
        limit: options.limit ?? (options.grouped ? 100 : 50),
        sort: options.sort ?? 'cpu',
        order: options.order ?? 'desc',
        keyword: options.keyword?.trim() || undefined,
        grouped: options.grouped || undefined,
      },
    })
    return data
  },
}
