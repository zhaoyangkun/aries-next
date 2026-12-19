<script setup lang="ts">
/**
 * 日志采集与运行时开关抽屉（收纳 SQL 日志开关、可视化级别覆盖规则与通道丢弃健康度），
 * 让运行日志主界面聚焦查询与排障，同时保留完整的运行时动态调级能力。
 */
import { computed, ref, watch } from 'vue'
import {
  ActivityIcon,
  DatabaseIcon,
  PlusIcon,
  SlidersHorizontalIcon,
  Trash2Icon,
} from '@lucide/vue'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { Separator } from '@/components/ui/separator'
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from '@/components/ui/sheet'
import { Switch } from '@/components/ui/switch'
import type { LogFilterOverride, LogLevel } from '@/modules/logs/api/logs'

const props = defineProps<{
  open: boolean
  targets: string[]
  sqlLogEnabled: boolean
  sqlLogLoading: boolean
  sqlLogSaving: boolean
  sqlLogError: string
  filterOverride: LogFilterOverride | null
  filterSaving: boolean
  filterError: string
  filterCountdown: number | null
  channelDropped: number
}>()

const emit = defineEmits<{
  'update:open': [value: boolean]
  'toggleSql': [enabled: boolean]
  'applyOverride': [payload: { directives: string, restoreMinutes: string }]
  'clearOverride': []
}>()

const LEVELS: LogLevel[] = ['ERROR', 'WARN', 'INFO', 'DEBUG', 'TRACE']

interface VisualRule {
  target: string
  level: string
}

const rawMode = ref(false)
const rawDirectives = ref('')
const restoreMinutes = ref('30')
const rules = ref<VisualRule[]>([])
const newRuleTarget = ref('aries_server')
const newRuleLevel = ref<LogLevel>('DEBUG')

// 抽屉打开或当前覆盖变化时，把后端 directives 同步回可视化规则与原文。
watch(
  [() => props.open, () => props.filterOverride?.directives],
  ([isOpen, directives]) => {
    if (!isOpen)
      return
    const text = directives ?? ''
    rawDirectives.value = text
    if (!text) {
      rules.value = []
      return
    }
    const parsed: VisualRule[] = []
    for (const part of text.split(',').map(s => s.trim()).filter(Boolean)) {
      const [target, lvl] = part.split('=')
      if (target && lvl)
        parsed.push({ target: target.trim(), level: lvl.trim().toUpperCase() })
    }
    rules.value = parsed
  },
  { immediate: true },
)

const knownTargetOptions = computed(() => {
  const defaults = ['aries_server', 'aries_infra', 'tower_http', 'sqlx::query']
  const merged = new Set([...defaults, ...props.targets])
  return [...merged]
})

function addVisualRule() {
  const target = newRuleTarget.value.trim()
  if (!target)
    return
  const level = newRuleLevel.value.toUpperCase()
  const existing = rules.value.find(r => r.target === target)
  if (existing) {
    existing.level = level
  }
  else {
    rules.value.push({ target, level })
  }
  syncRawFromRules()
}

function removeVisualRule(index: number) {
  rules.value.splice(index, 1)
  syncRawFromRules()
}

function syncRawFromRules() {
  rawDirectives.value = rules.value
    .map(r => `${r.target}=${r.level.toLowerCase()}`)
    .join(', ')
}

function applyPreset(directives: string, minutes = '15') {
  rawDirectives.value = directives
  restoreMinutes.value = minutes
  emit('applyOverride', { directives, restoreMinutes: minutes })
}

function handleApply() {
  const directives = rawMode.value
    ? rawDirectives.value.trim()
    : rules.value.map(r => `${r.target}=${r.level.toLowerCase()}`).join(', ')
  emit('applyOverride', { directives, restoreMinutes: restoreMinutes.value })
}

function formatCountdown(seconds: number): string {
  const m = Math.floor(seconds / 60)
  const s = seconds % 60
  return m > 0 ? `${m} 分 ${s} 秒` : `${s} 秒`
}
</script>

<template>
  <Sheet :open="open" @update:open="emit('update:open', $event)">
    <SheetContent class="flex w-full flex-col gap-0 overflow-y-auto sm:max-w-md">
      <SheetHeader class="border-b px-5 py-4">
        <SheetTitle class="flex items-center gap-2 text-base">
          <SlidersHorizontalIcon class="size-4 text-primary" />
          日志采集与级别设置
        </SheetTitle>
        <SheetDescription class="text-xs">
          运行时动态调整采集行为，无需重启服务；排查结束后建议及时关闭高噪声开关。
        </SheetDescription>
      </SheetHeader>

      <div class="space-y-6 p-5 text-xs">
        <!-- SQL 语句日志开关 -->
        <section class="space-y-3">
          <div class="flex items-center justify-between gap-3">
            <div class="space-y-0.5">
              <Label for="sheet-sql-toggle" class="flex items-center gap-1.5 text-sm font-medium">
                <DatabaseIcon class="size-3.5 text-muted-foreground" />
                SQL 语句日志（DEBUG）
              </Label>
              <p class="text-muted-foreground">
                记录所有 `sqlx::query` 执行语句与绑定参数；慢查询（WARN）无论是否开启均会记录。
              </p>
            </div>
            <Switch
              id="sheet-sql-toggle"
              :model-value="sqlLogEnabled"
              :disabled="sqlLogLoading || sqlLogSaving"
              @update:model-value="(val: boolean) => emit('toggleSql', val)"
            />
          </div>
          <p v-if="sqlLogError" role="alert" class="font-medium text-destructive">
            {{ sqlLogError }}
          </p>
        </section>

        <Separator />

        <!-- 运行时日志级别覆盖 -->
        <section class="space-y-3">
          <div class="flex items-center justify-between">
            <div class="space-y-0.5">
              <h3 class="text-sm font-medium text-foreground">
                运行时级别覆盖
              </h3>
              <p class="text-muted-foreground">
                临时提升特定模块的日志详细度，支持到期自动复位。
              </p>
            </div>
            <Button
              variant="ghost"
              size="sm"
              class="h-7 px-2 text-[11px]"
              @click="rawMode = !rawMode"
            >
              {{ rawMode ? '切回可视化' : '高级指令模式' }}
            </Button>
          </div>

          <!-- 当前生效状态 -->
          <div
            v-if="filterOverride"
            class="space-y-2 rounded-lg border border-emerald-500/30 bg-emerald-500/5 p-3"
          >
            <div class="flex items-center justify-between gap-2">
              <Badge class="border-transparent bg-emerald-500/15 text-[11px] text-emerald-700 dark:text-emerald-400">
                覆盖生效中
              </Badge>
              <span v-if="filterCountdown != null" class="tabular-nums text-muted-foreground">
                {{ formatCountdown(filterCountdown) }} 后自动复位
              </span>
              <span v-else class="text-muted-foreground">
                持续生效（不自动复位）
              </span>
            </div>
            <code class="block break-all rounded bg-background px-2 py-1 font-mono text-[11px]">
              {{ filterOverride.directives }}
            </code>
            <Button
              variant="outline"
              size="sm"
              class="h-7 w-full text-xs"
              :disabled="filterSaving"
              @click="emit('clearOverride')"
            >
              立即清除覆盖，恢复默认级别
            </Button>
          </div>

          <!-- 一键排障预设 -->
          <div class="space-y-1.5">
            <p class="text-[11px] font-medium text-muted-foreground">
              常用排障预设（15 分钟自动复位）
            </p>
            <div class="flex flex-wrap gap-1.5">
              <Button
                variant="outline"
                size="sm"
                class="h-7 px-2.5 text-[11px]"
                :disabled="filterSaving"
                @click="applyPreset('aries_server=debug', '15')"
              >
                业务调试（server=debug）
              </Button>
              <Button
                variant="outline"
                size="sm"
                class="h-7 px-2.5 text-[11px]"
                :disabled="filterSaving"
                @click="applyPreset('aries_server=debug,tower_http=debug', '15')"
              >
                HTTP + 业务调试
              </Button>
              <Button
                variant="outline"
                size="sm"
                class="h-7 px-2.5 text-[11px]"
                :disabled="filterSaving"
                @click="applyPreset('aries_infra=debug', '15')"
              >
                基础设施调试（infra=debug）
              </Button>
            </div>
          </div>

          <!-- 可视化规则编排 -->
          <div v-if="!rawMode" class="space-y-2.5 rounded-lg border bg-muted/20 p-3">
            <div class="flex items-center gap-2">
              <Select
                :model-value="newRuleTarget"
                @update:model-value="(val) => { if (val) newRuleTarget = String(val) }"
              >
                <SelectTrigger size="sm" class="min-w-0 flex-1 font-mono text-xs">
                  <SelectValue placeholder="选择模块" />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem v-for="t in knownTargetOptions" :key="t" :value="t">
                    {{ t }}
                  </SelectItem>
                </SelectContent>
              </Select>
              <Select
                :model-value="newRuleLevel"
                @update:model-value="(val) => { if (val) newRuleLevel = String(val) as LogLevel }"
              >
                <SelectTrigger size="sm" class="w-24 text-xs">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem v-for="lvl in LEVELS" :key="lvl" :value="lvl">
                    {{ lvl }}
                  </SelectItem>
                </SelectContent>
              </Select>
              <Button variant="outline" size="icon" class="size-8 shrink-0" title="添加规则" @click="addVisualRule">
                <PlusIcon class="size-3.5" />
              </Button>
            </div>

            <div v-if="rules.length > 0" class="space-y-1.5">
              <div
                v-for="(rule, index) in rules"
                :key="rule.target"
                class="flex items-center justify-between gap-2 rounded bg-background px-2.5 py-1.5 font-mono text-[11px]"
              >
                <span class="truncate">{{ rule.target }}</span>
                <div class="flex shrink-0 items-center gap-2">
                  <Badge variant="secondary" class="h-5 px-1.5 text-[10px]">
                    {{ rule.level }}
                  </Badge>
                  <button
                    type="button"
                    class="text-muted-foreground hover:text-destructive"
                    title="移除规则"
                    @click="removeVisualRule(index)"
                  >
                    <Trash2Icon class="size-3.5" />
                  </button>
                </div>
              </div>
            </div>
            <p v-else class="text-center text-[11px] text-muted-foreground">
              点击右侧「+」添加模块规则，或直接点上方预设
            </p>
          </div>

          <!-- 高级原指令输入 -->
          <div v-else class="space-y-1.5">
            <Label for="sheet-raw-directives" class="text-xs">EnvFilter Directives</Label>
            <Input
              id="sheet-raw-directives"
              v-model="rawDirectives"
              placeholder="aries_server=debug,tower_http=debug"
              class="h-8 font-mono text-xs"
              :disabled="filterSaving"
              @keyup.enter="handleApply"
            />
          </div>

          <div class="flex items-center gap-2">
            <Select
              :model-value="restoreMinutes || '__none__'"
              :disabled="filterSaving"
              @update:model-value="(val) => { restoreMinutes = val === '__none__' ? '' : String(val ?? '') }"
            >
              <SelectTrigger size="sm" aria-label="自动复位时间" class="flex-1 text-xs">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="15">15 分钟后自动复位</SelectItem>
                <SelectItem value="30">30 分钟后自动复位</SelectItem>
                <SelectItem value="60">60 分钟后自动复位</SelectItem>
                <SelectItem value="__none__">不自动复位</SelectItem>
              </SelectContent>
            </Select>
            <Button
              size="sm"
              class="h-8 px-4"
              :disabled="filterSaving || (!rawMode && rules.length === 0)"
              @click="handleApply"
            >
              应用覆盖
            </Button>
          </div>

          <p v-if="filterError" role="alert" class="font-medium text-destructive">
            {{ filterError }}
          </p>
        </section>

        <Separator />

        <!-- 日志写入通道健康度 -->
        <section class="space-y-2">
          <h3 class="flex items-center gap-1.5 text-sm font-medium text-foreground">
            <ActivityIcon class="size-3.5 text-muted-foreground" />
            落库通道状态
          </h3>
          <div class="flex items-center justify-between rounded-lg border bg-muted/20 px-3 py-2.5">
            <span class="text-muted-foreground">异步通道累计丢弃</span>
            <Badge
              :variant="channelDropped > 0 ? 'warning' : 'secondary'"
              class="tabular-nums"
            >
              {{ channelDropped }} 条
            </Badge>
          </div>
          <p class="text-[11px] text-muted-foreground">
            日志经有界内存队列（4096 条）批量写入数据库，突发洪峰时宁可丢弃日志也不阻塞业务请求。
          </p>
        </section>
      </div>
    </SheetContent>
  </Sheet>
</template>
