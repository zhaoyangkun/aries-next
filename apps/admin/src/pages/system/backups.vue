<script setup lang="ts">
/** 整站备份：Owner 创建、轮询、下载和删除包含敏感配置的 ZIP 归档。 */
import { ArchiveIcon, DownloadIcon, LoaderCircleIcon, PlusIcon, Trash2Icon } from '@lucide/vue'
import { toast } from 'vue-sonner'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { BasicPage } from '@/components/global-layout'
import { backupsApi, type SiteBackup } from '@/modules/backups/api'
import { getApiError } from '@/shared/api/client'
import AppConfirmDialog from '@/shared/components/AppConfirmDialog.vue'
import AppEmptyState from '@/shared/components/AppEmptyState.vue'

const backups = ref<SiteBackup[]>([])
const loading = ref(true)
const creating = ref(false)
const pendingDelete = ref<SiteBackup | null>(null)
let timer: ReturnType<typeof setTimeout> | undefined
const labels: Record<string, string> = { running: '正在生成', ready: '可下载', failed: '失败' }

async function load() {
  try {
    backups.value = await backupsApi.list()
    schedulePoll()
  }
  catch (error) { toast.error(getApiError(error, '备份列表加载失败')) }
  finally { loading.value = false }
}

function schedulePoll() {
  if (timer) clearTimeout(timer)
  if (!backups.value.some(backup => backup.status === 'running')) return
  timer = setTimeout(load, 3000)
}

async function create() {
  creating.value = true
  try {
    await backupsApi.create()
    await load()
    toast.success('备份任务已创建')
  }
  catch (error) { toast.error(getApiError(error, '创建备份失败')) }
  finally { creating.value = false }
}

async function remove() {
  if (!pendingDelete.value) return
  try {
    await backupsApi.remove(pendingDelete.value.id)
    pendingDelete.value = null
    await load()
    toast.success('备份已删除')
  }
  catch (error) { toast.error(getApiError(error, '删除失败')) }
}

function size(bytes: number) {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`
}

onMounted(load)
onBeforeUnmount(() => { if (timer) clearTimeout(timer) })
</script>

<template>
  <BasicPage title="整站备份" description="生成包含数据库、Migration 与媒体文件的 ZIP。归档包含 SMTP、AI 和个人数据，请妥善保管。">
    <template #actions><Button :disabled="creating || backups.some(backup => backup.status === 'running')" @click="create"><LoaderCircleIcon v-if="creating" class="animate-spin" /><PlusIcon v-else />创建备份</Button></template>
    <Card><CardContent class="p-0">
      <div v-if="loading" class="p-6 text-sm text-muted-foreground">正在加载…</div>
      <AppEmptyState v-else-if="backups.length === 0" :icon="ArchiveIcon" title="还没有整站备份" description="点击“创建备份”生成第一份完整归档。" />
      <div v-else class="divide-y">
        <div v-for="backup in backups" :key="backup.id" class="flex flex-col gap-3 p-4 sm:flex-row sm:items-center">
          <div class="min-w-0 flex-1">
            <div class="flex flex-wrap items-center gap-2"><span class="truncate font-mono text-sm">{{ backup.file_name }}</span><Badge :variant="backup.status === 'ready' ? 'success' : backup.status === 'failed' ? 'destructive' : 'secondary'">{{ labels[backup.status] }}</Badge></div>
            <p class="mt-1 text-xs text-muted-foreground">{{ new Date(backup.created_at).toLocaleString('zh-CN') }} · {{ size(backup.size_bytes) }} · {{ backup.table_count }} 张表 · {{ backup.media_count }} 个媒体文件</p>
            <p v-if="backup.error" class="mt-1 text-xs text-destructive">{{ backup.error }}</p>
            <p v-if="backup.sha256" class="mt-1 truncate font-mono text-[11px] text-muted-foreground">SHA-256: {{ backup.sha256 }}</p>
          </div>
          <div class="flex gap-2">
            <Button v-if="backup.status === 'ready'" as-child size="sm"><a :href="backupsApi.downloadUrl(backup.id)"><DownloadIcon />下载</a></Button>
            <Button v-if="backup.status !== 'running'" variant="ghost" size="icon-sm" aria-label="删除备份" @click="pendingDelete = backup"><Trash2Icon /></Button>
          </div>
        </div>
      </div>
    </CardContent></Card>
    <AppConfirmDialog :open="pendingDelete !== null" title="删除整站备份" description="备份元数据和 ZIP 文件都会被删除，此操作无法撤销。" confirm-label="永久删除" destructive @update:open="(open) => { if (!open) pendingDelete = null }" @confirm="remove" />
  </BasicPage>
</template>

<route lang="yaml">
meta:
  title: 整站备份
  permission: settings:manage
</route>
