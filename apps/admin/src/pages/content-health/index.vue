<script setup lang="ts">
/** 内容健康页：确定性/AI 巡检入口与建议的筛选、接受和忽略。 */
import { HeartPulseIcon, LoaderCircleIcon, ScanSearchIcon } from '@lucide/vue'
import { toast } from 'vue-sonner'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardFooter, CardHeader } from '@/components/ui/card'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Switch } from '@/components/ui/switch'
import { BasicPage } from '@/components/global-layout'
import { contentMaintenanceApi, type ContentSuggestion } from '@/modules/content-maintenance/api'
import { getApiError } from '@/shared/api/client'
import AppEmptyState from '@/shared/components/AppEmptyState.vue'

const items = ref<ContentSuggestion[]>([])
const loading = ref(true)
const scanning = ref(false)
const includeAi = ref(false)
const kind = ref('all')
const status = ref('pending')
const page = ref(1)
const pageSize = ref(20)
const total = ref(0)
const kindLabels: Record<string, string> = { internal_link: '内链建议', stale_content: '时效与语义', broken_link: '失效内链', missing_metadata: '元数据缺失', missing_alt: '图片 Alt' }
const statusLabels: Record<string, string> = { pending: '待处理', accepted: '已接受', dismissed: '已忽略', resolved: '已解决' }

async function load() {
  loading.value = true
  try {
    const result = await contentMaintenanceApi.listSuggestions({
      page: page.value, page_size: pageSize.value,
      kind: kind.value === 'all' ? undefined : kind.value,
      status: status.value === 'all' ? undefined : status.value,
    })
    items.value = result.items
    total.value = result.total
  }
  catch (error) { toast.error(getApiError(error, '巡检结果加载失败')) }
  finally { loading.value = false }
}

async function scan() {
  scanning.value = true
  try {
    await contentMaintenanceApi.createAudit(null, includeAi.value)
    toast.success('巡检任务已创建，可在任务中心查看进度')
    setTimeout(load, 1500)
  }
  catch (error) { toast.error(getApiError(error, '创建巡检任务失败')) }
  finally { scanning.value = false }
}

async function setStatus(item: ContentSuggestion, action: 'accept' | 'dismiss') {
  try {
    if (action === 'accept') await contentMaintenanceApi.accept(item.id)
    else await contentMaintenanceApi.dismiss(item.id)
    await load()
  }
  catch (error) { toast.error(getApiError(error, '更新建议状态失败')) }
}

watch([page, pageSize], load)
onMounted(load)
</script>

<template>
  <BasicPage title="内容健康" description="检查过期内容、SEO 元数据、图片 Alt 和站内链接。AI 发现始终需要人工确认。">
    <template #actions><div class="flex items-center gap-3"><label class="flex items-center gap-2 text-xs text-muted-foreground">包含 AI 语义巡检<Switch v-model="includeAi" /></label><Button :disabled="scanning" @click="scan"><LoaderCircleIcon v-if="scanning" class="animate-spin" /><ScanSearchIcon v-else />开始巡检</Button></div></template>
    <Card>
      <CardHeader class="flex flex-col gap-3 sm:flex-row">
        <Select v-model="kind" @update:model-value="page = 1; load()"><SelectTrigger class="sm:w-48"><SelectValue /></SelectTrigger><SelectContent><SelectItem value="all">全部类型</SelectItem><SelectItem v-for="(label, value) in kindLabels" :key="value" :value="value">{{ label }}</SelectItem></SelectContent></Select>
        <Select v-model="status" @update:model-value="page = 1; load()"><SelectTrigger class="sm:w-40"><SelectValue /></SelectTrigger><SelectContent><SelectItem value="all">全部状态</SelectItem><SelectItem v-for="(label, value) in statusLabels" :key="value" :value="value">{{ label }}</SelectItem></SelectContent></Select>
      </CardHeader>
      <CardContent class="p-0">
        <div v-if="loading" class="p-6 text-sm text-muted-foreground">正在加载…</div>
        <AppEmptyState v-else-if="items.length === 0" :icon="HeartPulseIcon" title="没有匹配的巡检发现" description="可以运行一次全站巡检，或调整筛选条件。" />
        <div v-else class="divide-y">
          <div v-for="item in items" :key="item.id" class="p-4">
            <div class="flex flex-wrap items-center gap-2"><RouterLink :to="`/articles/${item.article_id}`" class="font-medium hover:text-primary">{{ item.article_title }}</RouterLink><Badge variant="secondary">{{ kindLabels[item.kind] ?? item.kind }}</Badge><Badge variant="outline">{{ statusLabels[item.status] }}</Badge></div>
            <p class="mt-2 text-sm">{{ item.message }}</p><p v-if="item.reason" class="mt-1 text-xs text-muted-foreground">{{ item.reason }}</p>
            <blockquote v-if="item.source_excerpt" class="mt-2 border-l-2 pl-3 text-xs text-muted-foreground">{{ item.source_excerpt }}</blockquote>
            <div v-if="item.status === 'pending'" class="mt-3 flex gap-2"><Button variant="outline" size="sm" @click="setStatus(item, 'accept')">接受</Button><Button variant="ghost" size="sm" @click="setStatus(item, 'dismiss')">忽略</Button></div>
          </div>
        </div>
      </CardContent>
      <CardFooter v-if="total > 0" class="border-t p-4"><AppDataTablePagination v-model:page="page" v-model:page-size="pageSize" :total="total" /></CardFooter>
    </Card>
  </BasicPage>
</template>

<route lang="yaml">
meta:
  title: 内容健康
  permission: content:manage
</route>
