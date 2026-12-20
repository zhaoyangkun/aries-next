<script setup lang="ts">
/** 邮件投递记录页：投递状态筛选与重试观察。 */
import { onMounted, ref, watch } from 'vue'
import type { ColumnDef } from '@tanstack/vue-table'
import dayjs from 'dayjs'
import { InboxIcon } from '@lucide/vue'
import { Badge } from '@/components/ui/badge'
import { Card, CardContent, CardFooter, CardHeader } from '@/components/ui/card'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { AppDataTable, AppDataTablePagination } from '@/shared/components/data-table'
import { emailDeliveryApi, type EmailDelivery, type EmailDeliveryStatus } from '@/modules/settings/api/settings'
import { getApiError } from '@/shared/api/client'

import SettingsLayout from './components/settings-layout.vue'

const statusOptions: { value: '' | EmailDeliveryStatus; label: string }[] = [
  { value: '', label: '全部' },
  { value: 'pending', label: '待投递' },
  { value: 'sent', label: '已投递' },
  { value: 'failed', label: '失败' },
  { value: 'bounced', label: '退信' },
]

const statusBadgeVariant: Record<EmailDeliveryStatus, 'secondary' | 'success' | 'destructive' | 'warning'> = {
  pending: 'secondary',
  sent: 'success',
  failed: 'destructive',
  bounced: 'warning',
}

const deliveryColumns: ColumnDef<EmailDelivery, unknown>[] = [
  {
    id: 'recipient',
    header: '收件人',
    meta: { cellClass: 'text-sm', skeletonClass: 'h-4 w-40' },
  },
  {
    id: 'subject',
    header: '主题',
    meta: { cellClass: 'max-w-56 text-sm', skeletonClass: 'h-4 w-44' },
  },
  {
    id: 'template',
    header: '模板',
    meta: { headerClass: 'w-28', skeletonClass: 'h-5 w-20 rounded' },
  },
  {
    id: 'status',
    header: '状态',
    meta: { headerClass: 'w-24', skeletonClass: 'h-5 w-14 rounded-full' },
  },
  {
    id: 'attempts',
    header: '尝试次数',
    meta: { headerClass: 'w-24 text-right', cellClass: 'text-right text-xs tabular-nums text-muted-foreground', skeletonClass: 'ml-auto h-4 w-10' },
  },
  {
    id: 'error',
    header: '最近错误',
    meta: { cellClass: 'max-w-48', skeletonClass: 'h-4 w-24' },
  },
  {
    id: 'created_at',
    header: '创建时间',
    meta: { headerClass: 'w-44 text-right', cellClass: 'whitespace-nowrap text-right text-xs tabular-nums text-muted-foreground', skeletonClass: 'ml-auto h-4 w-32' },
  },
]

const statusLabel: Record<EmailDeliveryStatus, string> = {
  pending: '待投递',
  sent: '已投递',
  failed: '失败',
  bounced: '退信',
}

const page = ref(1)
const pageSize = ref(20)
const status = ref<'' | EmailDeliveryStatus>('')
const deliveries = ref<EmailDelivery[]>([])
const total = ref(0)
const loading = ref(true)
const error = ref('')

async function loadDeliveries() {
  loading.value = true
  error.value = ''
  try {
    const result = await emailDeliveryApi.list({
      page: page.value,
      page_size: pageSize.value,
      status: status.value || undefined,
    })
    deliveries.value = result.items
    total.value = result.total
  }
  catch (requestError) {
    error.value = getApiError(requestError, '加载邮件投递记录失败')
  }
  finally {
    loading.value = false
  }
}

function applyFilter(next: '' | EmailDeliveryStatus) {
  status.value = next
  // page 非 1 时由下方 watch 触发加载，避免重复请求。
  if (page.value !== 1) {
    page.value = 1
    return
  }
  loadDeliveries()
}

function formatTime(value: string) {
  const parsed = dayjs(value)
  return parsed.isValid() ? parsed.format('YYYY-MM-DD HH:mm:ss') : '-'
}

watch([page, pageSize], ([currentPage, currentSize], [_previousPage, previousSize]) => {
  if (currentSize !== previousSize && currentPage !== 1) {
    page.value = 1
    return
  }
  loadDeliveries()
})

onMounted(loadDeliveries)
</script>

<template>
  <SettingsLayout title="邮件投递" description="查看评论通知等邮件的投递记录与失败原因。">
    <Card class="gap-0 overflow-hidden py-0 shadow-2xs">
      <CardHeader class="gap-3 border-b p-3 sm:p-4">
        <Tabs
          :model-value="status || '__all__'"
          class="overflow-x-auto"
          @update:model-value="(val) => applyFilter(val === '__all__' ? '' : (String(val) as EmailDeliveryStatus))"
        >
          <TabsList>
            <TabsTrigger
              v-for="option in statusOptions"
              :key="option.value || '__all__'"
              :value="option.value || '__all__'"
            >
              {{ option.label }}
            </TabsTrigger>
          </TabsList>
        </Tabs>
      </CardHeader>
      <CardContent class="p-0">
        <AppDataTable
          :data="deliveries"
          :columns="deliveryColumns"
          :loading="loading"
          :error="error"
          :row-key="(row: EmailDelivery) => row.id"
          :skeleton-rows="6"
          :empty-icon="InboxIcon"
          empty-title="没有邮件投递记录"
          empty-description="发送测试邮件或产生评论回复后，这里会显示投递记录。"
          @retry="loadDeliveries"
        >
          <template #cell-recipient="{ row }">{{ row.recipient_email }}</template>
          <template #cell-subject="{ row }">
            <span class="block truncate" :title="row.subject">{{ row.subject }}</span>
          </template>
          <template #cell-template="{ row }">
            <code class="rounded bg-muted px-1.5 py-0.5 font-mono text-xs">{{ row.template }}</code>
          </template>
          <template #cell-status="{ row }">
            <Badge :variant="statusBadgeVariant[row.status]">{{ statusLabel[row.status] }}</Badge>
          </template>
          <template #cell-attempts="{ row }">{{ row.attempts }}/{{ row.max_attempts }}</template>
          <template #cell-error="{ row }">
            <span
              v-if="row.last_error"
              class="block truncate text-xs text-destructive"
              :title="row.last_error"
            >
              {{ row.last_error }}
            </span>
            <span v-else class="text-xs text-muted-foreground">-</span>
          </template>
          <template #cell-created_at="{ row }">{{ formatTime(row.created_at) }}</template>
        </AppDataTable>
      </CardContent>
      <CardFooter class="h-auto border-t px-4 py-3">
        <AppDataTablePagination
          v-model:page="page"
          v-model:page-size="pageSize"
          :total="total"
          :loading="loading"
          unit="条记录"
        />
      </CardFooter>
    </Card>
  </SettingsLayout>
</template>

<route lang="yaml">
meta:
  permission: settings:manage
</route>
