<script setup lang="ts">
/** 审计日志页：操作记录的多条件筛选、动作语义着色与详情抽屉查看。 */
import { computed, onMounted, ref, watch } from 'vue'
import type { ColumnDef } from '@tanstack/vue-table'
import dayjs from 'dayjs'
import { ScrollTextIcon, SearchIcon } from '@lucide/vue'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardFooter, CardHeader } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from '@/components/ui/sheet'
import { AppDataTable, AppDataTablePagination } from '@/shared/components/data-table'
import { BasicPage } from '@/components/global-layout'
import { auditApi, type AuditLog } from '@/modules/audit/api/audit'
import { getApiError } from '@/shared/api/client'
import { toRfc3339 } from '@/utils/to-rfc3339'

const page = ref(1)
const pageSize = ref(20)
const action = ref('')
const targetType = ref('')
const targetId = ref('')
const start = ref('')
const end = ref('')
const logs = ref<AuditLog[]>([])
const total = ref(0)
const loading = ref(true)
const error = ref('')

// 点击任意行展开右侧详情抽屉，展示格式化后的完整 metadata JSON
const activeLog = ref<AuditLogRow | null>(null)
const detailOpen = computed({
  get: () => activeLog.value !== null,
  set: (value: boolean) => {
    if (!value) activeLog.value = null
  },
})

async function loadLogs() {
  loading.value = true
  error.value = ''
  try {
    const result = await auditApi.list({
      page: page.value,
      page_size: pageSize.value,
      action: action.value.trim() || undefined,
      target_type: targetType.value.trim() || undefined,
      target_id: targetId.value.trim() || undefined,
      start: toRfc3339(start.value),
      end: toRfc3339(end.value),
    })
    logs.value = result.items
    total.value = result.total
  }
  catch (e) {
    error.value = getApiError(e, '加载审计日志失败')
  }
  finally {
    loading.value = false
  }
}

function applyFilter() {
  // page 非 1 时由下方 watch 触发加载，避免重复请求。
  if (page.value !== 1) {
    page.value = 1
    return
  }
  loadLogs()
}

function resetFilter() {
  action.value = ''
  targetType.value = ''
  targetId.value = ''
  start.value = ''
  end.value = ''
  if (page.value !== 1) {
    page.value = 1
    return
  }
  loadLogs()
}

function formatTime(value: string) {
  const parsed = dayjs(value)
  return parsed.isValid() ? parsed.format('YYYY-MM-DD HH:mm:ss') : '-'
}

function targetLabel(log: AuditLog) {
  if (!log.target_id)
    return '-'
  return `${log.target_type} #${log.target_id}`
}

/** 按审计动作动词归类徽章语义色，便于快速识别高危删除与常规变更。 */
function actionBadgeVariant(actionName: string): 'success' | 'destructive' | 'secondary' | 'outline' {
  const lower = actionName.toLowerCase()
  if (/(delete|remove|revoke|reject|spam|recycle|disable|purge)/.test(lower))
    return 'destructive'
  if (/(create|publish|approve|restore|recover|enable|bootstrap)/.test(lower))
    return 'success'
  if (/(update|edit|login|password|reorder|import)/.test(lower))
    return 'secondary'
  return 'outline'
}

interface AuditLogRow {
  id: number
  timeText: string
  actorText: string
  action: string
  targetText: string
  metadataText: string
  metadataPretty: string
}

const auditRows = computed<AuditLogRow[]>(() =>
  logs.value.map((log) => ({
    id: log.id,
    timeText: formatTime(log.created_at),
    actorText: log.actor_username ?? (log.actor_user_id ? `用户 #${log.actor_user_id}` : '系统'),
    action: log.action,
    targetText: targetLabel(log),
    metadataText: JSON.stringify(log.metadata),
    metadataPretty: JSON.stringify(log.metadata, null, 2),
  })),
)

const auditColumns: ColumnDef<AuditLogRow, unknown>[] = [
  {
    id: 'time',
    header: '时间',
    meta: { headerClass: 'w-44', cellClass: 'whitespace-nowrap text-xs tabular-nums text-muted-foreground', skeletonClass: 'h-4 w-32' },
  },
  {
    id: 'actor',
    header: '操作人',
    meta: { headerClass: 'w-28', cellClass: 'text-sm', skeletonClass: 'h-4 w-16' },
  },
  {
    id: 'action',
    header: '动作',
    meta: { headerClass: 'w-48', skeletonClass: 'h-5 w-32 rounded' },
  },
  {
    id: 'target',
    header: '目标',
    meta: { headerClass: 'w-32', cellClass: 'text-xs text-muted-foreground', skeletonClass: 'h-4 w-20' },
  },
  {
    id: 'metadata',
    header: '详情',
    meta: { cellClass: 'max-w-md', skeletonClass: 'h-4 w-3/4 max-w-80' },
  },
]

// 翻页与每页数量变化时重新请求；pageSize 变化且不在第一页时先回到第一页（由 page 变化触发加载）。
watch([page, pageSize], ([currentPage, currentSize], [_previousPage, previousSize]) => {
  if (currentSize !== previousSize && currentPage !== 1) {
    page.value = 1
    return
  }
  loadLogs()
})

onMounted(loadLogs)
</script>

<template>
  <BasicPage title="审计日志" description="查询管理端敏感操作记录，点击条目可查看完整 JSON 详情。" sticky>
    <Card class="gap-0 overflow-hidden py-0 shadow-2xs">
      <CardHeader class="gap-4 border-b p-4">
        <div class="flex flex-wrap items-end gap-3">
          <div class="grid w-40 gap-1.5">
            <Label for="audit-action" class="text-xs">动作</Label>
            <Input
              id="audit-action"
              v-model="action"
              placeholder="如 article.created"
              class="h-8 text-sm"
              @keyup.enter="applyFilter"
            />
          </div>
          <div class="grid w-36 gap-1.5">
            <Label for="audit-target-type" class="text-xs">目标类型</Label>
            <Input
              id="audit-target-type"
              v-model="targetType"
              placeholder="如 article"
              class="h-8 text-sm"
              @keyup.enter="applyFilter"
            />
          </div>
          <div class="grid w-32 gap-1.5">
            <Label for="audit-target-id" class="text-xs">目标 ID</Label>
            <Input
              id="audit-target-id"
              v-model="targetId"
              placeholder="123"
              class="h-8 text-sm"
              @keyup.enter="applyFilter"
            />
          </div>
          <div class="grid w-44 gap-1.5">
            <Label for="audit-start" class="text-xs">开始时间</Label>
            <Input
              id="audit-start"
              v-model="start"
              type="datetime-local"
              class="h-8 text-sm"
            />
          </div>
          <div class="grid w-44 gap-1.5">
            <Label for="audit-end" class="text-xs">结束时间</Label>
            <Input
              id="audit-end"
              v-model="end"
              type="datetime-local"
              class="h-8 text-sm"
            />
          </div>
          <Button variant="outline" size="sm" class="h-8" @click="applyFilter">
            <SearchIcon :stroke-width="1.75" />
            查询
          </Button>
          <Button variant="ghost" size="sm" class="h-8" @click="resetFilter">
            重置
          </Button>
        </div>
      </CardHeader>
      <CardContent class="p-0">
        <AppDataTable
          :data="auditRows"
          :columns="auditColumns"
          :loading="loading"
          :error="error"
          clickable
          :row-key="(row: AuditLogRow) => row.id"
          :skeleton-rows="6"
          :empty-icon="ScrollTextIcon"
          empty-title="没有匹配的审计记录"
          empty-description="调整筛选条件后重新查询。"
          @retry="loadLogs"
          @row-click="(row: AuditLogRow) => { activeLog = row }"
        >
          <template #cell-time="{ row }">{{ row.timeText }}</template>
          <template #cell-actor="{ row }">{{ row.actorText }}</template>
          <template #cell-action="{ row }">
            <Badge :variant="actionBadgeVariant(row.action)" class="font-mono text-[11px] font-normal">
              {{ row.action }}
            </Badge>
          </template>
          <template #cell-target="{ row }">{{ row.targetText }}</template>
          <template #cell-metadata="{ row }">
            <code class="block truncate font-mono text-xs text-muted-foreground">
              {{ row.metadataText }}
            </code>
          </template>
        </AppDataTable>
      </CardContent>
      <CardFooter class="justify-end border-t px-4 py-3">
        <AppDataTablePagination
          v-model:page="page"
          v-model:page-size="pageSize"
          :total="total"
          :loading="loading"
          unit="条记录"
        />
      </CardFooter>
    </Card>

    <Sheet v-model:open="detailOpen">
      <SheetContent class="sm:max-w-lg">
        <SheetHeader>
          <SheetTitle class="flex items-center gap-2 text-base">
            <span>审计记录 #{{ activeLog?.id }}</span>
          </SheetTitle>
          <SheetDescription class="tabular-nums">
            {{ activeLog?.timeText }} · {{ activeLog?.actorText }}
          </SheetDescription>
        </SheetHeader>
        <div v-if="activeLog" class="mt-4 space-y-4 px-4 pb-6 text-sm">
          <div class="grid grid-cols-2 gap-3 rounded-lg border bg-muted/30 p-3 text-xs">
            <div>
              <p class="text-muted-foreground">动作</p>
              <Badge :variant="actionBadgeVariant(activeLog.action)" class="mt-1 font-mono text-[11px] font-normal">
                {{ activeLog.action }}
              </Badge>
            </div>
            <div>
              <p class="text-muted-foreground">操作目标</p>
              <p class="mt-1 font-mono font-medium text-foreground">{{ activeLog.targetText }}</p>
            </div>
          </div>
          <div class="space-y-1.5">
            <p class="text-xs font-medium text-muted-foreground">Metadata JSON</p>
            <pre class="max-h-[60dvh] overflow-auto rounded-lg border bg-muted/40 p-3.5 font-mono text-xs leading-relaxed text-foreground">{{ activeLog.metadataPretty }}</pre>
          </div>
        </div>
      </SheetContent>
    </Sheet>
  </BasicPage>
</template>
