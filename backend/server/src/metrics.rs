//! 服务器系统指标采集：主机 CPU / 内存 / 磁盘 / 网络 / 负载 / 进程数，
//! 外加 aries-server 进程自身（CPU / RSS / HTTP 实时统计）与 PostgreSQL 侧运维指标。
//!
//! 采集基于 `sysinfo` 用户态采样，无需特殊权限；CPU 使用率与网络速率依赖
//! 相邻两次 refresh 的差值，由 `MetricsCollector` 统一持有并合并（coalesce）采样状态：
//! 后台唯一采样循环每 2s 更新一次并经 `watch` 广播，HTTP 快照与多路 SSE 共享
//! 同一份权威采样结果，彻底消除并发调用争抢差值导致的速率失真与 CPU 归零。
//! 历史趋势由 `MetricsHistory` 内存环形缓冲承载（10s 采样、保留 24h），重启即清空。

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sqlx::PgPool;
use sysinfo::{
    CpuRefreshKind, Disks, MemoryRefreshKind, Networks, Pid, ProcessRefreshKind, RefreshKind,
    System, UpdateKind,
};
use time::OffsetDateTime;
use tokio::sync::watch;
use tracing::Instrument;

use crate::log_store::QUIET_INTERNAL_SPAN;

/// 实时采样周期：后台循环每 2s 采样并广播，兼顾流畅度与极低 CPU 开销。
pub const LIVE_SAMPLE_INTERVAL: Duration = Duration::from_secs(2);
/// 历史采样周期：10s（每 5 轮实时采样落一次历史环形缓冲）。
pub const HISTORY_SAMPLE_INTERVAL: Duration = Duration::from_secs(10);
/// 最小刷新间隔：短于该窗口的并发 `collect()` 直接复用最新快照，避免多路争抢 sysinfo 差值。
const MIN_COLLECT_INTERVAL: Duration = Duration::from_millis(1_500);
/// 磁盘容量刷新间隔：30s 刷新一次挂载点容量，避免启动后冻结不变。
const DISK_REFRESH_INTERVAL: Duration = Duration::from_secs(30);
/// PostgreSQL 快照缓存有效期。
const PG_CACHE_TTL: Duration = Duration::from_secs(30);
/// 进程列表缓存有效期。
const PROCESS_CACHE_TTL: Duration = Duration::from_secs(10);
/// 单个进程组最多携带的子进程明细条数。
const MAX_GROUP_INSTANCES: usize = 20;
/// 进程命令行摘要最大字符数。
const MAX_PROCESS_CMD_CHARS: usize = 200;

/// HTTP 滑动窗口大小（秒）。
const HTTP_WINDOW_SECS: usize = 60;
/// P95 延迟采样蓄水池容量（最近 60s 内最多保留 2048 条样本）。
const HTTP_LATENCY_RESERVOIR: usize = 2048;

/// PostgreSQL 侧运维指标快照；查询失败时不阻塞主机指标，整段置空。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PgSnapshot {
    /// 当前数据库磁盘占用（`pg_database_size`）。
    pub database_size_bytes: i64,
    /// 当前数据库处于 `active` 状态的活跃连接数（`pg_stat_activity`）。
    pub active_connections: i64,
    /// 当前数据库处于 `idle` 状态的空闲连接数。
    pub idle_connections: i64,
    /// 当前数据库全部连接数（含 active / idle / idle in transaction）。
    pub total_connections: i64,
    /// PostgreSQL 实例 `max_connections` 上限。
    pub max_connections: i64,
    /// 共享缓冲缓存命中率（0–100，冷库无读写时为 None）。
    pub cache_hit_ratio: Option<f64>,
    /// `server_logs` 表（含索引）磁盘占用，表不存在时为 None。
    pub logs_table_bytes: Option<i64>,
    /// 服务端 SQLx 连接池当前连接总数。
    pub pool_size: u32,
    /// 服务端 SQLx 连接池当前空闲连接数。
    pub pool_idle: u32,
}

/// 进程自身最近 60 秒 HTTP 运行时统计（轻量内存滑动窗口，不含监控/日志/健康检查路径）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HttpRuntimeSnapshot {
    /// 近 60 秒请求速率（req/s）。
    pub rps: f64,
    /// 近 60 秒请求总数。
    pub requests_1m: u64,
    /// 近 60 秒 4xx 响应数。
    pub errors_4xx_1m: u64,
    /// 近 60 秒 5xx 响应数。
    pub errors_5xx_1m: u64,
    /// 近 60 秒平均耗时（ms）。
    pub avg_latency_ms: f64,
    /// 近 60 秒 P95 耗时（ms）。
    pub p95_latency_ms: f64,
}

#[derive(Debug, Clone, Copy, Default)]
struct HttpSecondBucket {
    epoch_sec: u64,
    requests: u64,
    errors_4xx: u64,
    errors_5xx: u64,
    latency_sum_ms: u64,
}

struct HttpMetricsState {
    buckets: [HttpSecondBucket; HTTP_WINDOW_SECS],
    latencies: VecDeque<(u64, u64)>,
}

impl Default for HttpMetricsState {
    fn default() -> Self {
        Self {
            buckets: [HttpSecondBucket::default(); HTTP_WINDOW_SECS],
            latencies: VecDeque::with_capacity(256),
        }
    }
}

/// 轻量 HTTP 请求指标记录器（60 秒环形桶 + 最近延迟样本），供中间件写入与监控快照读取。
pub struct HttpMetricsRecorder {
    started_at: Instant,
    state: Mutex<HttpMetricsState>,
}

impl Default for HttpMetricsRecorder {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpMetricsRecorder {
    /// 新建记录器。
    pub fn new() -> Self {
        Self {
            started_at: Instant::now(),
            state: Mutex::new(HttpMetricsState::default()),
        }
    }

    /// 记录一次 HTTP 响应状态码与耗时（毫秒）。
    pub fn record(&self, status: u16, latency_ms: u64) {
        let now = unix_now_secs();
        let idx = (now as usize) % HTTP_WINDOW_SECS;
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let bucket = &mut state.buckets[idx];
        if bucket.epoch_sec != now {
            *bucket = HttpSecondBucket {
                epoch_sec: now,
                ..HttpSecondBucket::default()
            };
        }
        bucket.requests = bucket.requests.saturating_add(1);
        if (400..500).contains(&status) {
            bucket.errors_4xx = bucket.errors_4xx.saturating_add(1);
        } else if status >= 500 {
            bucket.errors_5xx = bucket.errors_5xx.saturating_add(1);
        }
        bucket.latency_sum_ms = bucket.latency_sum_ms.saturating_add(latency_ms);

        // 清理过期延迟样本并维护容量上限。
        let cutoff = now.saturating_sub(HTTP_WINDOW_SECS as u64 - 1);
        while let Some(&(ts, _)) = state.latencies.front() {
            if ts < cutoff {
                state.latencies.pop_front();
            } else {
                break;
            }
        }
        if state.latencies.len() >= HTTP_LATENCY_RESERVOIR {
            state.latencies.pop_front();
        }
        state.latencies.push_back((now, latency_ms));
    }

    /// 汇总最近 60 秒的 HTTP 统计快照。
    pub fn snapshot(&self) -> HttpRuntimeSnapshot {
        let now = unix_now_secs();
        let cutoff = now.saturating_sub(HTTP_WINDOW_SECS as u64 - 1);
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());

        let mut requests = 0_u64;
        let mut errors_4xx = 0_u64;
        let mut errors_5xx = 0_u64;
        let mut latency_sum = 0_u64;
        for bucket in &state.buckets {
            if bucket.epoch_sec >= cutoff && bucket.epoch_sec <= now {
                requests = requests.saturating_add(bucket.requests);
                errors_4xx = errors_4xx.saturating_add(bucket.errors_4xx);
                errors_5xx = errors_5xx.saturating_add(bucket.errors_5xx);
                latency_sum = latency_sum.saturating_add(bucket.latency_sum_ms);
            }
        }

        let mut recent_latencies: Vec<u64> = state
            .latencies
            .iter()
            .filter(|(ts, _)| *ts >= cutoff && *ts <= now)
            .map(|(_, ms)| *ms)
            .collect();
        let p95_latency_ms = if recent_latencies.is_empty() {
            0.0
        } else {
            recent_latencies.sort_unstable();
            let idx = ((recent_latencies.len() as f64 * 0.95).ceil() as usize)
                .saturating_sub(1)
                .min(recent_latencies.len() - 1);
            recent_latencies[idx] as f64
        };

        let avg_latency_ms = if requests > 0 {
            latency_sum as f64 / requests as f64
        } else {
            0.0
        };
        let window_secs = self
            .started_at
            .elapsed()
            .as_secs_f64()
            .clamp(1.0, HTTP_WINDOW_SECS as f64);

        HttpRuntimeSnapshot {
            rps: requests as f64 / window_secs,
            requests_1m: requests,
            errors_4xx_1m: errors_4xx,
            errors_5xx_1m: errors_5xx,
            avg_latency_ms,
            p95_latency_ms,
        }
    }
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 单个磁盘挂载点指标。
#[derive(Debug, Clone, PartialEq)]
pub struct DiskSnapshot {
    /// 挂载路径（Windows 为盘符根路径）。
    pub mount_point: String,
    /// 设备名。
    pub name: String,
    /// 文件系统类型（NTFS / ext4 / overlay …）。
    pub file_system: String,
    /// 分区总容量。
    pub total_bytes: u64,
    /// 已用容量（total - available，与 df 口径一致）。
    pub used_bytes: u64,
}

/// 单网卡网络指标（合计值的明细拆解）。
#[derive(Debug, Clone, PartialEq)]
pub struct NetworkInterfaceSnapshot {
    pub name: String,
    /// 是否为回环或虚拟/容器网卡（默认不计入主机物理总吞吐，避免重复计数）。
    pub is_virtual: bool,
    /// 接收速率（B/s，按真实采样间隔换算）。
    pub rx_bytes_per_sec: u64,
    /// 发送速率（B/s，按真实采样间隔换算）。
    pub tx_bytes_per_sec: u64,
    pub total_received_bytes: u64,
    pub total_transmitted_bytes: u64,
}

/// 单个进程的资源占用（进程 Top 列表元素）。
#[derive(Debug, Clone, PartialEq)]
pub struct ProcessSnapshot {
    pub pid: u32,
    /// 进程名（sysinfo 可执行文件名；匿名/内核线程可能为空串）。
    pub name: String,
    /// CPU 使用率（单核口径：100 = 打满一个核，多核进程可超过 100）。
    pub cpu_percent: f32,
    /// 常驻内存（RSS）。
    pub memory_bytes: u64,
    /// 进程状态（如 `Run` / `Sleep`）。
    pub status: String,
    /// 截断后的命令行摘要（无权限或内核进程时为 None）。
    pub cmd: Option<String>,
}

/// 服务端全量聚合后的进程组（避免先截断再聚合导致同名 worker 计数不全）。
#[derive(Debug, Clone, PartialEq)]
pub struct ProcessGroupSnapshot {
    pub name: String,
    pub count: usize,
    /// 组内全部进程 CPU 合计（单核口径）。
    pub cpu_percent: f32,
    /// 组内最大 RSS（近似物理占用，规避 fork 共享内存重复计数）。
    pub memory_bytes: u64,
    /// 组内全部进程 RSS 简单求和（辅助参考）。
    pub memory_sum_bytes: u64,
    /// 组内明细实例（按当前排序维度取前 `MAX_GROUP_INSTANCES` 个）。
    pub instances: Vec<ProcessSnapshot>,
}

/// 温度传感器读数（主板 / CPU 温度等；容器与部分虚拟机没有传感器时为空表）。
#[derive(Debug, Clone, PartialEq)]
pub struct TempSensorSnapshot {
    /// 传感器标签（如 "coretemp Package id 0"）。
    pub label: String,
    /// 摄氏温度。
    pub celsius: f32,
}

/// 系统指标单次快照（纯数据；响应 DTO 与 SSE 事件在 `http::system` 定义）。
#[derive(Debug, Clone, PartialEq)]
pub struct SystemSnapshot {
    /// 采样时刻（UTC）。
    pub ts: OffsetDateTime,
    /// 全局 CPU 使用率（0–100）。
    pub cpu_percent: f32,
    /// 每核使用率（顺序与系统枚举一致），供前端画核占用格。
    /// 注意 `cpus()` 枚举的是**逻辑处理器**（含超线程），即 8 核 16 线程为 16 项。
    pub per_core_percent: Vec<f32>,
    /// 物理核心数（超线程不计；拿不到为 None，回退逻辑核数展示）。
    pub cpu_physical_cores: Option<usize>,
    /// CPU 型号名（多核相同，取首核；拿不到为 None）。
    pub cpu_brand: Option<String>,
    /// 当前频率（各核 MHz 的平均值，取整；拿不到为 None）。
    pub cpu_frequency_mhz: Option<u64>,
    /// 已用内存（不含 Page Cache 等可回收部分，与 free 口径一致）。
    pub memory_used_bytes: u64,
    /// 可用内存（不触发交换的前提下可立即分配的量）。
    pub memory_available_bytes: u64,
    /// 物理内存总量。
    pub memory_total_bytes: u64,
    pub swap_used_bytes: u64,
    pub swap_total_bytes: u64,
    /// 各挂载点（已过滤伪文件系统并按设备去重）。
    pub disks: Vec<DiskSnapshot>,
    /// 物理网卡合计收发速率（B/s，按真实采样间隔换算；全虚拟环境下回退全部网卡）。
    pub network_rx_bytes_per_sec: u64,
    pub network_tx_bytes_per_sec: u64,
    /// 物理网卡累计收发字节数（计数器）。
    pub network_total_received_bytes: u64,
    pub network_total_transmitted_bytes: u64,
    /// 各网卡明细（物理网卡在前，虚拟/回环网卡标 `is_virtual = true`）。
    pub network_interfaces: Vec<NetworkInterfaceSnapshot>,
    /// 系统负载均值（Windows 恒为 0，无 loadavg 概念）。
    pub load_avg_one: f64,
    pub load_avg_five: f64,
    pub load_avg_fifteen: f64,
    /// 系统进程总数（不含内核/用户态子线程，与进程表口径一致）。
    pub process_count: usize,
    /// 温度传感器读数（无传感器环境为空表）。
    pub sensors: Vec<TempSensorSnapshot>,
    /// 主机已运行秒数（系统级 uptime）。
    pub uptime_seconds: u64,
    pub host_name: Option<String>,
    pub os_version: Option<String>,
    pub kernel_version: Option<String>,
    /// aries-server 进程自身 CPU 使用率（单核口径）。
    pub server_cpu_percent: f32,
    /// aries-server 进程自身常驻内存（RSS）。
    pub server_rss_bytes: u64,
    /// aries-server 进程已运行秒数（进程级 uptime）。
    pub server_uptime_seconds: u64,
    /// aries-server 近 60s HTTP 运行时指标。
    pub http: HttpRuntimeSnapshot,
    pub pg: Option<PgSnapshot>,
}

/// 进程 Top 排序维度。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessSort {
    /// 按 CPU 使用率降序。
    Cpu,
    /// 按 RSS 降序。
    Memory,
}

/// 系统指标采集器：统一持有 `sysinfo` 刷新状态、最新快照广播通道与 PostgreSQL/进程缓存。
pub struct MetricsCollector {
    system: Mutex<System>,
    networks: Mutex<Networks>,
    last_net_refresh: Mutex<Instant>,
    disks: Mutex<Disks>,
    last_disk_refresh: Mutex<Instant>,
    /// 温度传感器；随 collect 周期刷新（读取 hwmon 开销小）。
    components: Mutex<sysinfo::Components>,
    /// 最新一次完整快照（多路 GET 与 SSE 共享，短窗口内不重复 refresh）。
    latest: watch::Sender<Option<SystemSnapshot>>,
    last_sample_at: Mutex<Option<Instant>>,
    /// 最近一次全量进程扫描得到的真实进程数（不含线程）。
    cached_process_count: AtomicUsize,
    /// 近 60s HTTP 实时统计记录器。
    http_metrics: HttpMetricsRecorder,
    server_pid: Pid,
    server_started_at: Instant,
    pg_pool: PgPool,
    /// PostgreSQL 快照缓存：30s TTL。
    pg_cache: Mutex<Option<(Instant, PgSnapshot)>>,
    /// 进程全量快照缓存：10s TTL。
    process_cache: Mutex<Option<(Instant, Vec<ProcessSnapshot>)>>,
}

impl MetricsCollector {
    /// 新建采集器并做一次预热 refresh：为 CPU、网络与全量进程表建立差值基线，
    /// 保证首屏打开即有准确的 CPU / 网络速率与进程 CPU 读数。
    pub fn new(pg_pool: PgPool) -> Self {
        let kind = RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::everything())
            .with_memory(MemoryRefreshKind::everything())
            .with_processes(
                ProcessRefreshKind::nothing()
                    .with_cpu()
                    .with_memory()
                    // 使用 Always 确保进程 execve() 后（如 runc:[2:INIT] → node）命令行能及时更新。
                    .with_cmd(UpdateKind::Always),
            );
        let mut system =
            System::new_with_specifics(kind).expect("sysinfo system initialization failed");
        system.refresh_cpu_specifics(CpuRefreshKind::everything());
        let initial_process_count = system
            .processes()
            .values()
            .filter(|process| process.thread_kind().is_none())
            .count();
        let networks =
            Networks::new_with_refreshed_list().expect("sysinfo networks initialization failed");
        let disks = Disks::new_with_refreshed_list().expect("sysinfo disks initialization failed");
        let components = sysinfo::Components::new_with_refreshed_list()
            .expect("sysinfo components initialization failed");
        let (latest, _) = watch::channel(None);
        let now = Instant::now();
        Self {
            system: Mutex::new(system),
            networks: Mutex::new(networks),
            last_net_refresh: Mutex::new(now),
            disks: Mutex::new(disks),
            last_disk_refresh: Mutex::new(now),
            components: Mutex::new(components),
            latest,
            last_sample_at: Mutex::new(None),
            cached_process_count: AtomicUsize::new(initial_process_count),
            http_metrics: HttpMetricsRecorder::new(),
            server_pid: Pid::from_u32(std::process::id()),
            server_started_at: now,
            pg_pool,
            pg_cache: Mutex::new(None),
            process_cache: Mutex::new(None),
        }
    }

    /// 记录一次业务 HTTP 响应（状态码 + 耗时毫秒），供 `TraceLayer::on_response` 调用。
    pub fn record_http_request(&self, status: u16, latency_ms: u64) {
        self.http_metrics.record(status, latency_ms);
    }

    /// 订阅最新系统指标快照通道（SSE 客户端共用后台采样结果，不额外触发 `sysinfo` 刷新）。
    pub fn subscribe(&self) -> watch::Receiver<Option<SystemSnapshot>> {
        self.latest.subscribe()
    }

    /// 返回当前最新快照；若在 `MIN_COLLECT_INTERVAL` 内已采集过则直接复用，
    /// 否则执行一次权威采样并广播给所有订阅者。
    pub async fn collect(&self) -> SystemSnapshot {
        {
            let last = self
                .last_sample_at
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(instant) = *last
                && instant.elapsed() < MIN_COLLECT_INTERVAL
                && let Some(snapshot) = self.latest.borrow().clone()
            {
                return snapshot;
            }
        }
        self.collect_fresh().await
    }

    /// 执行一次完整刷新并更新广播快照（由后台采样循环或首帧按需调用）。
    pub async fn collect_fresh(&self) -> SystemSnapshot {
        let (
            cpu_percent,
            per_core_percent,
            cpu_physical_cores,
            cpu_brand,
            cpu_frequency_mhz,
            memory,
            swap,
            server_cpu_percent,
            server_rss_bytes,
        ) = {
            let mut system = self.system.lock().unwrap_or_else(|e| e.into_inner());
            // 同时刷新 CPU 使用率与实时频率（避免频率停留在启动初始值）。
            system.refresh_cpu_specifics(CpuRefreshKind::everything());
            system.refresh_memory();
            // 刷新本进程 CPU 与内存，保证服务端自身指标实时准确。
            system.refresh_processes_specifics(
                sysinfo::ProcessesToUpdate::Some(&[self.server_pid]),
                false,
                ProcessRefreshKind::nothing().with_cpu().with_memory(),
            );
            let cpu_percent = system.global_cpu_usage();
            let cpus = system.cpus();
            let per_core_percent = cpus.iter().map(|cpu| cpu.usage()).collect();
            let cpu_physical_cores = System::physical_core_count().ok();
            let cpu_brand = cpus
                .first()
                .map(|cpu| cpu.brand().trim().to_owned())
                .filter(|brand| !brand.is_empty());
            let cpu_frequency_mhz = (!cpus.is_empty())
                .then(|| cpus.iter().map(|cpu| cpu.frequency()).sum::<u64>() / cpus.len() as u64)
                .filter(|&mhz| mhz > 0);
            let (server_cpu_percent, server_rss_bytes) = system
                .process(self.server_pid)
                .map(|process| (process.cpu_usage(), process.memory()))
                .unwrap_or((0.0, 0));
            (
                cpu_percent,
                per_core_percent,
                cpu_physical_cores,
                cpu_brand,
                cpu_frequency_mhz,
                (
                    system.used_memory(),
                    system.available_memory(),
                    system.total_memory(),
                ),
                (system.used_swap(), system.total_swap()),
                server_cpu_percent,
                server_rss_bytes,
            )
        };

        let (network_rx, network_tx, network_total_rx, network_total_tx, interfaces) = {
            let mut networks = self.networks.lock().unwrap_or_else(|e| e.into_inner());
            let mut last_net = self
                .last_net_refresh
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            // sysinfo 的 received()/transmitted() 是自上次 refresh 的累计字节差，
            // 必须除以真实采样间隔（秒）才能得到准确的 B/s。
            let elapsed_secs = last_net.elapsed().as_secs_f64().max(0.05);
            networks.refresh(true);
            *last_net = Instant::now();

            let mut interfaces = Vec::with_capacity(networks.len());
            for (name, network) in networks.iter() {
                let name_str = name.to_string_lossy().into_owned();
                let is_virtual = is_virtual_interface(&name_str);
                let rx_bps = bytes_per_sec(network.received(), elapsed_secs);
                let tx_bps = bytes_per_sec(network.transmitted(), elapsed_secs);
                interfaces.push(NetworkInterfaceSnapshot {
                    name: name_str,
                    is_virtual,
                    rx_bytes_per_sec: rx_bps,
                    tx_bytes_per_sec: tx_bps,
                    total_received_bytes: network.total_received(),
                    total_transmitted_bytes: network.total_transmitted(),
                });
            }
            // 物理网卡优先，其次按总速率降序、名称升序。
            interfaces.sort_by(|a, b| {
                a.is_virtual
                    .cmp(&b.is_virtual)
                    .then_with(|| {
                        (b.rx_bytes_per_sec.saturating_add(b.tx_bytes_per_sec))
                            .cmp(&(a.rx_bytes_per_sec.saturating_add(a.tx_bytes_per_sec)))
                    })
                    .then_with(|| a.name.cmp(&b.name))
            });
            let (rx, tx, total_rx, total_tx) = aggregate_network_totals(&interfaces);
            (rx, tx, total_rx, total_tx, interfaces)
        };

        let disks = self.disk_snapshots();
        let load = System::load_average().unwrap_or(sysinfo::LoadAvg {
            one: 0.0,
            five: 0.0,
            fifteen: 0.0,
        });
        let process_count = self.cached_process_count.load(Ordering::Relaxed);

        let snapshot = SystemSnapshot {
            ts: OffsetDateTime::now_utc(),
            cpu_percent,
            per_core_percent,
            cpu_physical_cores,
            cpu_brand,
            cpu_frequency_mhz,
            memory_used_bytes: memory.0,
            memory_available_bytes: memory.1,
            memory_total_bytes: memory.2,
            swap_used_bytes: swap.0,
            swap_total_bytes: swap.1,
            disks,
            network_rx_bytes_per_sec: network_rx,
            network_tx_bytes_per_sec: network_tx,
            network_total_received_bytes: network_total_rx,
            network_total_transmitted_bytes: network_total_tx,
            network_interfaces: interfaces,
            load_avg_one: load.one,
            load_avg_five: load.five,
            load_avg_fifteen: load.fifteen,
            process_count,
            sensors: self.temp_sensors(),
            uptime_seconds: System::uptime().unwrap_or(0),
            host_name: System::host_name().ok(),
            os_version: System::long_os_version().ok(),
            kernel_version: System::kernel_version().ok(),
            server_cpu_percent,
            server_rss_bytes,
            server_uptime_seconds: self.server_started_at.elapsed().as_secs(),
            http: self.http_metrics.snapshot(),
            pg: self.pg_snapshot().await,
        };

        *self
            .last_sample_at
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        let _ = self.latest.send_replace(Some(snapshot.clone()));
        snapshot
    }

    /// 磁盘挂载点快照：按 `DISK_REFRESH_INTERVAL`（30s）定期刷新，过滤伪文件系统并按设备去重。
    fn disk_snapshots(&self) -> Vec<DiskSnapshot> {
        let mut disks = self.disks.lock().unwrap_or_else(|e| e.into_inner());
        let mut last_refresh = self
            .last_disk_refresh
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if last_refresh.elapsed() >= DISK_REFRESH_INTERVAL {
            disks.refresh(true);
            *last_refresh = Instant::now();
        }
        filter_valid_disks(disks.iter().map(|disk| {
            let total = disk.total_space();
            DiskSnapshot {
                mount_point: disk.mount_point().to_string_lossy().into_owned(),
                name: disk.name().to_string_lossy().into_owned(),
                file_system: disk.file_system().to_string_lossy().into_owned(),
                total_bytes: total,
                used_bytes: total.saturating_sub(disk.available_space()),
            }
        }))
    }

    /// 温度传感器读数：随 collect 周期刷新（读取 hwmon/sysfs，开销小）；
    /// 无传感器的环境（多数容器/虚拟机）返回空表。
    fn temp_sensors(&self) -> Vec<TempSensorSnapshot> {
        let mut components = self.components.lock().unwrap_or_else(|e| e.into_inner());
        components.refresh(true);
        components
            .iter()
            .filter_map(|component| {
                component.temperature().map(|celsius| TempSensorSnapshot {
                    label: component.label().to_owned(),
                    celsius,
                })
            })
            .collect()
    }

    /// 刷新全量进程表快照（10s 缓存，同时同步 `cached_process_count`）。
    pub fn refresh_processes_cached(&self) -> Vec<ProcessSnapshot> {
        let cached = {
            let cache = self.process_cache.lock().unwrap_or_else(|e| e.into_inner());
            cache
                .as_ref()
                .filter(|(fetched_at, _)| fetched_at.elapsed() < PROCESS_CACHE_TTL)
                .map(|(_, processes)| processes.clone())
        };
        if let Some(processes) = cached {
            return processes;
        }
        let kind = ProcessRefreshKind::nothing()
            .with_cpu()
            .with_memory()
            // 避免 PID 在 execve() 前被捕获（如 runc:[2:INIT] → 实际容器进程）后命令行永久冻结。
            .with_cmd(UpdateKind::Always);
        let fresh = {
            let mut system = self.system.lock().unwrap_or_else(|e| e.into_inner());
            system.refresh_processes_specifics(sysinfo::ProcessesToUpdate::All, true, kind);
            system
                .processes()
                .values()
                // Linux /proc 顶层会为每个线程建条目（top 默认隐藏线程），
                // 监控列表只保留真正的进程：thread_kind 为 Some 的是线程。
                .filter(|process| process.thread_kind().is_none())
                .map(|process| {
                    let cmd = format_process_cmd(process.cmd());
                    ProcessSnapshot {
                        pid: process.pid().as_u32(),
                        name: process.name().to_string_lossy().into_owned(),
                        cpu_percent: process.cpu_usage(),
                        memory_bytes: process.memory(),
                        status: process.status().to_string(),
                        cmd,
                    }
                })
                .collect::<Vec<_>>()
        };
        // sysinfo 在 Linux 上仅在首次发现 PID 或 start_time 变化时写入 name；
        // execve()（如 runc:[2:INIT] → node、entrypoint → aries-server）不改变 PID 与 start_time，
        // 需在锁外从 /proc/<pid>/comm 刷新实时进程名。
        #[cfg(target_os = "linux")]
        let fresh = {
            let mut list = fresh;
            for process in &mut list {
                if let Some(comm) = read_linux_proc_comm(process.pid) {
                    process.name = comm;
                }
            }
            list
        };
        self.cached_process_count
            .store(fresh.len(), Ordering::Relaxed);
        *self.process_cache.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((Instant::now(), fresh.clone()));
        fresh
    }

    /// 资源占用 Top 单进程（在全量进程快照上按 `keyword` 过滤与 `sort` 排序后取前 `limit` 个）。
    pub async fn top_processes(
        &self,
        sort: ProcessSort,
        descending: bool,
        limit: usize,
        keyword: Option<&str>,
    ) -> (OffsetDateTime, usize, Vec<ProcessSnapshot>) {
        let all = self.refresh_processes_cached();
        let total_processes = all.len();
        let needle = keyword
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase);
        let mut filtered: Vec<ProcessSnapshot> = match needle.as_deref() {
            Some(kw) => all.into_iter().filter(|p| process_matches(p, kw)).collect(),
            None => all,
        };
        sort_process_slice(&mut filtered, sort, descending);
        (
            OffsetDateTime::now_utc(),
            total_processes,
            filtered.into_iter().take(limit).collect(),
        )
    }

    /// 资源占用 Top 进程组：在**全量**进程快照上先按进程名完整聚合，再筛选与排序，
    /// 彻底避免先截断 50 条再前端聚合导致的同名进程数量与 CPU 合计不完整问题。
    pub async fn top_process_groups(
        &self,
        sort: ProcessSort,
        descending: bool,
        limit: usize,
        keyword: Option<&str>,
    ) -> (OffsetDateTime, usize, usize, Vec<ProcessGroupSnapshot>) {
        let all = self.refresh_processes_cached();
        let total_processes = all.len();
        let mut grouped = build_process_groups(all, sort, descending);
        let needle = keyword
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase);
        if let Some(kw) = needle.as_deref() {
            grouped.retain(|group| {
                group.name.to_ascii_lowercase().contains(kw)
                    || group.instances.iter().any(|p| process_matches(p, kw))
            });
        }
        let total_groups = grouped.len();
        (
            OffsetDateTime::now_utc(),
            total_processes,
            total_groups,
            grouped.into_iter().take(limit).collect(),
        )
    }

    /// PostgreSQL 快照（30s 缓存，在静默 Span 中单次查询完成）：
    /// 库大小、active/idle/total/max 连接数、缓冲命中率、`server_logs` 表体积及 SQLx 连接池状态。
    async fn pg_snapshot(&self) -> Option<PgSnapshot> {
        if let Some((fetched_at, snapshot)) = self
            .pg_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            && fetched_at.elapsed() < PG_CACHE_TTL
        {
            return Some(PgSnapshot {
                pool_size: self.pg_pool.size(),
                pool_idle: self.pg_pool.num_idle() as u32,
                ..*snapshot
            });
        }
        type PgStatsRow = (i64, i64, i64, i64, i64, Option<f64>, Option<i64>);
        let result = sqlx::query_as::<_, PgStatsRow>(
            "SELECT \
                pg_database_size(current_database())::bigint, \
                (SELECT COUNT(*) FILTER (WHERE state = 'active') FROM pg_stat_activity WHERE datname = current_database())::bigint, \
                (SELECT COUNT(*) FILTER (WHERE state = 'idle') FROM pg_stat_activity WHERE datname = current_database())::bigint, \
                (SELECT COUNT(*) FROM pg_stat_activity WHERE datname = current_database())::bigint, \
                current_setting('max_connections')::bigint, \
                (SELECT CASE WHEN blks_hit + blks_read > 0 \
                             THEN (blks_hit::double precision / (blks_hit + blks_read)::double precision) * 100.0 \
                             ELSE NULL END \
                 FROM pg_stat_database WHERE datname = current_database()), \
                pg_total_relation_size(to_regclass('server_logs'))::bigint",
        )
        .fetch_one(&self.pg_pool)
        .instrument(tracing::info_span!(QUIET_INTERNAL_SPAN))
        .await;

        match result {
            Ok((
                database_size_bytes,
                active_connections,
                idle_connections,
                total_connections,
                max_connections,
                cache_hit_ratio,
                logs_table_bytes,
            )) => {
                let snapshot = PgSnapshot {
                    database_size_bytes,
                    active_connections,
                    idle_connections,
                    total_connections,
                    max_connections,
                    cache_hit_ratio,
                    logs_table_bytes,
                    pool_size: self.pg_pool.size(),
                    pool_idle: self.pg_pool.num_idle() as u32,
                };
                *self.pg_cache.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some((Instant::now(), snapshot));
                Some(snapshot)
            }
            Err(error) => {
                tracing::warn!(error = %error, "failed to collect postgres metrics snapshot");
                self.pg_cache
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take();
                None
            }
        }
    }
}

/// 历史采样点（环形缓冲元素）：只保留趋势图所需的精简字段。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MetricsSamplePoint {
    /// 采样时刻（UTC）。
    pub ts: OffsetDateTime,
    /// 全局 CPU 使用率（0–100）。
    pub cpu_percent: f32,
    pub memory_used_bytes: u64,
    pub memory_total_bytes: u64,
    /// 全部有效去重挂载点合计已用（total - available）。
    pub disk_used_bytes: u64,
    pub network_rx_bytes_per_sec: u64,
    pub network_tx_bytes_per_sec: u64,
    /// 1 分钟系统负载均值。
    pub load_avg_one: f64,
    /// 近 60s HTTP 请求速率（req/s）。
    pub http_rps: f64,
}

/// 环形缓冲容量：10s × 8640 = 24h。
const HISTORY_CAPACITY: usize = 24 * 60 * 60 / HISTORY_SAMPLE_INTERVAL.as_secs() as usize;
/// 历史查询单次返回的桶数上限：前端按桶画折线，>360 个点收益递减。
const HISTORY_MAX_POINTS: usize = 360;

/// 历史趋势环形缓冲（内存态，重启即清空，属可丢弃数据）。
pub struct MetricsHistory {
    points: Mutex<VecDeque<MetricsSamplePoint>>,
}

impl Default for MetricsHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl MetricsHistory {
    pub fn new() -> Self {
        Self {
            points: Mutex::new(VecDeque::with_capacity(HISTORY_CAPACITY)),
        }
    }

    /// 追加一个采样点；缓冲满时丢弃最旧点。
    pub fn push(&self, point: MetricsSamplePoint) {
        let mut points = self.points.lock().unwrap_or_else(|e| e.into_inner());
        if points.len() >= HISTORY_CAPACITY {
            points.pop_front();
        }
        points.push_back(point);
    }

    /// 最近 `hours` 小时的采样点；超过 `HISTORY_MAX_POINTS` 时按时间均匀分桶聚合为平均值。
    pub fn query(&self, hours: u32) -> Vec<MetricsSamplePoint> {
        self.query_minutes(hours.saturating_mul(60))
    }

    /// 最近 `minutes` 分钟的采样点（支持 10 分钟实时曲线首屏预填与 15m/1h/6h/24h 历史视图）。
    pub fn query_minutes(&self, minutes: u32) -> Vec<MetricsSamplePoint> {
        let cutoff = OffsetDateTime::now_utc() - time::Duration::minutes(i64::from(minutes));
        let points: Vec<MetricsSamplePoint> = self
            .points
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .copied()
            .filter(|point| point.ts >= cutoff)
            .collect();
        if points.len() <= HISTORY_MAX_POINTS {
            return points;
        }
        let bucket_count = HISTORY_MAX_POINTS.min(points.len());
        let bucket_size = points.len() as f64 / bucket_count as f64;
        let mut buckets = Vec::with_capacity(bucket_count);
        for index in 0..bucket_count {
            let start = (index as f64 * bucket_size) as usize;
            let end = (((index + 1) as f64) * bucket_size) as usize;
            let slice = &points[start..end.max(start + 1).min(points.len())];
            let Some(first) = slice.first() else {
                continue;
            };
            let len = slice.len() as f64;
            buckets.push(MetricsSamplePoint {
                ts: first.ts,
                cpu_percent: slice.iter().map(|p| p.cpu_percent).sum::<f32>() / len as f32,
                memory_used_bytes: avg_u64(slice.iter().map(|p| p.memory_used_bytes)),
                memory_total_bytes: first.memory_total_bytes,
                disk_used_bytes: avg_u64(slice.iter().map(|p| p.disk_used_bytes)),
                network_rx_bytes_per_sec: avg_u64(slice.iter().map(|p| p.network_rx_bytes_per_sec)),
                network_tx_bytes_per_sec: avg_u64(slice.iter().map(|p| p.network_tx_bytes_per_sec)),
                load_avg_one: slice.iter().map(|p| p.load_avg_one).sum::<f64>() / len,
                http_rps: slice.iter().map(|p| p.http_rps).sum::<f64>() / len,
            });
        }
        buckets
    }
}

/// 将 `sysinfo` 返回的周期累计字节数除以真实采样间隔，换算为 B/s。
fn bytes_per_sec(delta_bytes: u64, elapsed_secs: f64) -> u64 {
    if delta_bytes == 0 || !elapsed_secs.is_finite() || elapsed_secs <= 0.0 {
        return 0;
    }
    (delta_bytes as f64 / elapsed_secs)
        .round()
        .min(u64::MAX as f64) as u64
}

/// 判断网卡名是否属于回环、Docker/K8s 容器网桥或虚拟隧道接口。
pub(crate) fn is_virtual_interface(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "lo"
        || lower.starts_with("lo0")
        || lower.contains("loopback")
        || lower.starts_with("docker")
        || lower.starts_with("br-")
        || lower.starts_with("veth")
        || lower.starts_with("virbr")
        || lower.starts_with("cni")
        || lower.starts_with("flannel")
        || lower.starts_with("cali")
        || lower.starts_with("tun")
        || lower.starts_with("tap")
        || lower.starts_with("utun")
        || lower.starts_with("wg")
        || lower.starts_with("tailscale")
        || lower.starts_with("vethernet")
        || lower.starts_with("wsl")
}

/// 汇总主机网络吞吐与累计流量：优先只统计物理网卡（避免容器网桥与回环重复计数）；
/// 若主机全部接口均被识别为虚拟网卡（如极简容器环境），则回退统计全部接口。
fn aggregate_network_totals(interfaces: &[NetworkInterfaceSnapshot]) -> (u64, u64, u64, u64) {
    let has_physical = interfaces.iter().any(|iface| !iface.is_virtual);
    let mut rx = 0_u64;
    let mut tx = 0_u64;
    let mut total_rx = 0_u64;
    let mut total_tx = 0_u64;
    for iface in interfaces {
        if has_physical && iface.is_virtual {
            continue;
        }
        rx = rx.saturating_add(iface.rx_bytes_per_sec);
        tx = tx.saturating_add(iface.tx_bytes_per_sec);
        total_rx = total_rx.saturating_add(iface.total_received_bytes);
        total_tx = total_tx.saturating_add(iface.total_transmitted_bytes);
    }
    (rx, tx, total_rx, total_tx)
}

/// 伪/内存文件系统白名单：不代表物理持久化磁盘空间，应从磁盘监控中过滤。
fn is_pseudo_filesystem(fs: &str) -> bool {
    let lower = fs.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "tmpfs"
            | "devtmpfs"
            | "squashfs"
            | "nsfs"
            | "proc"
            | "sysfs"
            | "cgroup"
            | "cgroup2"
            | "autofs"
            | "tracefs"
            | "debugfs"
            | "pstore"
            | "mqueue"
            | "hugetlbfs"
            | "fusectl"
            | "configfs"
            | "efivarfs"
            | "ramfs"
            | "devpts"
            | "rpc_pipefs"
    )
}

/// 过滤掉容量为 0、伪文件系统及 Linux bind mount 导致的重复物理设备挂载（保留路径最短的挂载点）。
fn filter_valid_disks(disks: impl IntoIterator<Item = DiskSnapshot>) -> Vec<DiskSnapshot> {
    let mut candidates: Vec<DiskSnapshot> = disks
        .into_iter()
        .filter(|disk| disk.total_bytes > 0 && !is_pseudo_filesystem(&disk.file_system))
        .collect();
    // 按挂载点长度升序、字典序升序排序：同设备 bind mount 时优先保留 `/` 或最短根挂载点。
    candidates.sort_by(|a, b| {
        a.mount_point
            .len()
            .cmp(&b.mount_point.len())
            .then_with(|| a.mount_point.cmp(&b.mount_point))
    });

    let mut seen_devices: HashMap<(String, u64), ()> = HashMap::new();
    let mut result = Vec::with_capacity(candidates.len());
    for disk in candidates {
        let dev_lower = disk.name.to_ascii_lowercase();
        let dedup_by_device = !disk.name.is_empty()
            && dev_lower != "overlay"
            && dev_lower != "none"
            && !disk.mount_point.ends_with(":\\");
        if dedup_by_device {
            let key = (disk.name.clone(), disk.total_bytes);
            if seen_devices.contains_key(&key) {
                continue;
            }
            seen_devices.insert(key, ());
        }
        result.push(disk);
    }
    result
}

/// 解析 Linux `/proc/<pid>/comm` 内容（去除首尾空白与换行，空串返回 None）。
#[cfg(any(target_os = "linux", test))]
fn parse_proc_comm(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// 读取 Linux `/proc/<pid>/comm` 获取实时进程名，规避 `sysinfo` 在 `execve()` 后缓存旧名称的问题。
#[cfg(target_os = "linux")]
fn read_linux_proc_comm(pid: u32) -> Option<String> {
    let raw = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    parse_proc_comm(&raw)
}

/// 格式化进程命令行摘要并截断至 `MAX_PROCESS_CMD_CHARS`。
fn format_process_cmd(args: &[std::ffi::OsString]) -> Option<String> {
    if args.is_empty() {
        return None;
    }
    let joined = args
        .iter()
        .map(|arg| arg.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ");
    let trimmed = joined.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.chars().count() > MAX_PROCESS_CMD_CHARS {
        let mut cut: String = trimmed.chars().take(MAX_PROCESS_CMD_CHARS).collect();
        cut.push('…');
        Some(cut)
    } else {
        Some(trimmed.to_owned())
    }
}

/// 进程关键词匹配（大小写不敏感，匹配进程名、PID 或命令行）。
fn process_matches(process: &ProcessSnapshot, needle_lower: &str) -> bool {
    process.name.to_ascii_lowercase().contains(needle_lower)
        || process.pid.to_string().contains(needle_lower)
        || process
            .cmd
            .as_deref()
            .is_some_and(|cmd| cmd.to_ascii_lowercase().contains(needle_lower))
}

/// 单进程排序比较器。
fn sort_process_slice(list: &mut [ProcessSnapshot], sort: ProcessSort, descending: bool) {
    list.sort_by(|a, b| {
        let ordering = match sort {
            ProcessSort::Cpu => b
                .cpu_percent
                .partial_cmp(&a.cpu_percent)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.memory_bytes.cmp(&a.memory_bytes)),
            ProcessSort::Memory => b.memory_bytes.cmp(&a.memory_bytes).then_with(|| {
                b.cpu_percent
                    .partial_cmp(&a.cpu_percent)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
        };
        if descending {
            ordering
        } else {
            ordering.reverse()
        }
    });
}

/// 在全量进程快照上按进程名聚合为进程组并排序。
fn build_process_groups(
    processes: Vec<ProcessSnapshot>,
    sort: ProcessSort,
    descending: bool,
) -> Vec<ProcessGroupSnapshot> {
    let mut map: HashMap<String, ProcessGroupSnapshot> = HashMap::new();
    for process in processes {
        let entry = map
            .entry(process.name.clone())
            .or_insert_with(|| ProcessGroupSnapshot {
                name: process.name.clone(),
                count: 0,
                cpu_percent: 0.0,
                memory_bytes: 0,
                memory_sum_bytes: 0,
                instances: Vec::new(),
            });
        entry.count += 1;
        entry.cpu_percent += process.cpu_percent;
        entry.memory_bytes = entry.memory_bytes.max(process.memory_bytes);
        entry.memory_sum_bytes = entry.memory_sum_bytes.saturating_add(process.memory_bytes);
        entry.instances.push(process);
    }

    let mut groups: Vec<ProcessGroupSnapshot> = map.into_values().collect();
    for group in &mut groups {
        sort_process_slice(&mut group.instances, sort, true);
        group.instances.truncate(MAX_GROUP_INSTANCES);
    }
    groups.sort_by(|a, b| {
        let ordering = match sort {
            ProcessSort::Cpu => b
                .cpu_percent
                .partial_cmp(&a.cpu_percent)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.memory_bytes.cmp(&a.memory_bytes)),
            ProcessSort::Memory => b.memory_bytes.cmp(&a.memory_bytes).then_with(|| {
                b.cpu_percent
                    .partial_cmp(&a.cpu_percent)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
        };
        if descending {
            ordering
        } else {
            ordering.reverse()
        }
    });
    groups
}

/// u64 字段的桶内平均（先求和再除，避免每点精度损失；饱和加法兜底异常值）。
fn avg_u64(values: impl Iterator<Item = u64>) -> u64 {
    let (sum, count) = values.fold((0_u128, 0_u64), |(sum, count), value| {
        (sum + u128::from(value), count + 1)
    });
    if count == 0 {
        return 0;
    }
    (sum / u128::from(count)).min(u128::from(u64::MAX)) as u64
}

/// 快照 → 历史采样点（历史只保留趋势所需字段）。
pub fn sample_point(snapshot: &SystemSnapshot) -> MetricsSamplePoint {
    MetricsSamplePoint {
        ts: snapshot.ts,
        cpu_percent: snapshot.cpu_percent,
        memory_used_bytes: snapshot.memory_used_bytes,
        memory_total_bytes: snapshot.memory_total_bytes,
        disk_used_bytes: snapshot
            .disks
            .iter()
            .map(|disk| disk.used_bytes)
            .fold(0_u64, u64::saturating_add),
        network_rx_bytes_per_sec: snapshot.network_rx_bytes_per_sec,
        network_tx_bytes_per_sec: snapshot.network_tx_bytes_per_sec,
        load_avg_one: snapshot.load_avg_one,
        http_rps: snapshot.http.rps,
    }
}

/// 启动统一指标采样循环：每 2s 执行一次权威采集并更新广播通道，
/// 每 10s（5 轮）落一条历史趋势点并顺带刷新全量进程缓存（保持进程数与进程 CPU 基线鲜活）。
/// 只在 `main.rs` 启动；集成测试不启动，按需直接调用 `collect()` 或 `push()`。
pub fn spawn_history_sampler(state: crate::state::AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(LIVE_SAMPLE_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let history_stride =
            (HISTORY_SAMPLE_INTERVAL.as_secs() / LIVE_SAMPLE_INTERVAL.as_secs()).max(1);
        let mut tick_count: u64 = 0;
        loop {
            ticker.tick().await;
            if tick_count.is_multiple_of(history_stride) {
                // 定期刷新全量进程缓存，既让 process_count 实时准确，也保证首屏进程 CPU 不为 0。
                let _ = state.metrics.refresh_processes_cached();
            }
            let snapshot = state.metrics.collect_fresh().await;
            if tick_count.is_multiple_of(history_stride) {
                state.metrics_history.push(sample_point(&snapshot));
            }
            tick_count = tick_count.wrapping_add(1);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(ts: OffsetDateTime, cpu: f32) -> MetricsSamplePoint {
        MetricsSamplePoint {
            ts,
            cpu_percent: cpu,
            memory_used_bytes: 1_000,
            memory_total_bytes: 2_000,
            disk_used_bytes: 500,
            network_rx_bytes_per_sec: 100,
            network_tx_bytes_per_sec: 200,
            load_avg_one: 0.5,
            http_rps: 2.0,
        }
    }

    #[test]
    fn parse_proc_comm_trims_newline_and_rejects_blank() {
        assert_eq!(
            parse_proc_comm("MainThread\n"),
            Some("MainThread".to_owned())
        );
        assert_eq!(
            parse_proc_comm("  aries-server\r\n"),
            Some("aries-server".to_owned())
        );
        assert_eq!(parse_proc_comm(" \n "), None);
        assert_eq!(parse_proc_comm(""), None);
    }

    #[test]
    fn bytes_per_sec_divides_delta_by_elapsed_interval() {
        assert_eq!(bytes_per_sec(10_000, 10.0), 1_000);
        assert_eq!(bytes_per_sec(5_000, 2.0), 2_500);
        assert_eq!(bytes_per_sec(0, 5.0), 0);
        assert_eq!(bytes_per_sec(1_000, 0.0), 0);
    }

    #[test]
    fn aggregate_network_totals_excludes_virtual_interfaces_when_physical_present() {
        let interfaces = vec![
            NetworkInterfaceSnapshot {
                name: "eth0".to_owned(),
                is_virtual: false,
                rx_bytes_per_sec: 1_000,
                tx_bytes_per_sec: 500,
                total_received_bytes: 10_000,
                total_transmitted_bytes: 5_000,
            },
            NetworkInterfaceSnapshot {
                name: "docker0".to_owned(),
                is_virtual: true,
                rx_bytes_per_sec: 900,
                tx_bytes_per_sec: 400,
                total_received_bytes: 9_000,
                total_transmitted_bytes: 4_000,
            },
            NetworkInterfaceSnapshot {
                name: "lo".to_owned(),
                is_virtual: true,
                rx_bytes_per_sec: 300,
                tx_bytes_per_sec: 300,
                total_received_bytes: 3_000,
                total_transmitted_bytes: 3_000,
            },
        ];
        assert_eq!(
            aggregate_network_totals(&interfaces),
            (1_000, 500, 10_000, 5_000)
        );
        // 纯虚拟接口环境（如无物理网卡的容器）回退合计全部接口。
        assert_eq!(
            aggregate_network_totals(&interfaces[1..]),
            (1_200, 700, 12_000, 7_000)
        );
    }

    #[test]
    fn filter_valid_disks_drops_zero_pseudo_and_duplicate_bind_mounts() {
        let disks = filter_valid_disks([
            DiskSnapshot {
                mount_point: "/var/lib/docker/volumes".to_owned(),
                name: "/dev/sda1".to_owned(),
                file_system: "ext4".to_owned(),
                total_bytes: 100_000,
                used_bytes: 40_000,
            },
            DiskSnapshot {
                mount_point: "/".to_owned(),
                name: "/dev/sda1".to_owned(),
                file_system: "ext4".to_owned(),
                total_bytes: 100_000,
                used_bytes: 40_000,
            },
            DiskSnapshot {
                mount_point: "/run".to_owned(),
                name: "tmpfs".to_owned(),
                file_system: "tmpfs".to_owned(),
                total_bytes: 10_000,
                used_bytes: 1_000,
            },
            DiskSnapshot {
                mount_point: "/run/docker/netns/default".to_owned(),
                name: "nsfs".to_owned(),
                file_system: "nsfs".to_owned(),
                total_bytes: 0,
                used_bytes: 0,
            },
        ]);
        assert_eq!(disks.len(), 1);
        assert_eq!(disks[0].mount_point, "/");
    }

    #[test]
    fn http_metrics_recorder_computes_counts_and_p95() {
        let recorder = HttpMetricsRecorder::new();
        for ms in 1..=20 {
            recorder.record(200, ms * 10);
        }
        recorder.record(404, 5);
        recorder.record(500, 500);
        let snap = recorder.snapshot();
        assert_eq!(snap.requests_1m, 22);
        assert_eq!(snap.errors_4xx_1m, 1);
        assert_eq!(snap.errors_5xx_1m, 1);
        assert!(snap.rps > 0.0);
        assert!(snap.p95_latency_ms >= 200.0);
    }

    #[test]
    fn history_keeps_capacity_and_drops_oldest() {
        let history = MetricsHistory::new();
        let base = OffsetDateTime::now_utc();
        for index in 0..(HISTORY_CAPACITY + 10) {
            history.push(sample(base + time::Duration::seconds(index as i64), 1.0));
        }
        assert_eq!(history.points.lock().unwrap().len(), HISTORY_CAPACITY);
        let points = history.query(24);
        assert_eq!(points.len(), HISTORY_MAX_POINTS);
        assert_eq!(
            points.first().unwrap().ts,
            base + time::Duration::seconds(10)
        );
        assert!(
            points.windows(2).all(|w| w[0].ts <= w[1].ts),
            "aggregated buckets stay time-ordered"
        );
    }

    #[test]
    fn history_query_filters_by_hours_and_minutes() {
        let history = MetricsHistory::new();
        let base = OffsetDateTime::now_utc() - time::Duration::hours(2);
        for index in 0..=120 {
            history.push(sample(
                base + time::Duration::minutes(index),
                f32::from(index as u16 % 100),
            ));
        }
        let ten_min = history.query_minutes(10);
        let hour = history.query(1);
        let all = history.query(24);
        assert!(ten_min.len() <= 11);
        assert!(ten_min.len() < hour.len());
        assert!(hour.len() < all.len());

        let constant = MetricsHistory::new();
        for index in 0..(HISTORY_MAX_POINTS as i64 * 2) {
            constant.push(sample(base + time::Duration::minutes(index), 50.0));
        }
        let aggregated = constant.query(24);
        assert_eq!(aggregated.len(), HISTORY_MAX_POINTS);
        assert_eq!(aggregated[0].cpu_percent, 50.0);
        assert_eq!(aggregated[0].memory_used_bytes, 1_000);
        assert_eq!(aggregated[0].network_tx_bytes_per_sec, 200);
    }
}
