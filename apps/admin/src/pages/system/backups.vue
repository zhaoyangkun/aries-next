<script setup lang="ts">
/** 整站备份页：手动/定时备份、S3 异地同步策略、连通性测试与归档下载删除。 */
import {
  ArchiveIcon,
  CloudUploadIcon,
  DownloadIcon,
  LoaderCircleIcon,
  PlusIcon,
  Trash2Icon,
} from '@lucide/vue'
import { toast } from 'vue-sonner'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Switch } from '@/components/ui/switch'
import { BasicPage } from '@/components/global-layout'
import { backupsApi, type SiteBackup } from '@/modules/backups/api'
import { settingsGroupApi } from '@/modules/settings/api/settings'
import { getApiError } from '@/shared/api/client'
import AppConfirmDialog from '@/shared/components/AppConfirmDialog.vue'
import AppEmptyState from '@/shared/components/AppEmptyState.vue'

const backups = ref<SiteBackup[]>([])
const loading = ref(true)
const creating = ref(false)
const syncingId = ref<number | null>(null)
const pendingDelete = ref<SiteBackup | null>(null)

const settingsVersion = ref(0)
const settingsLoading = ref(true)
const savingSettings = ref(false)
const testingS3 = ref(false)
const secretKeySet = ref(false)
const newSecretKey = ref('')
const clearSecretKey = ref(false)

const form = reactive({
  schedule_enabled: false,
  schedule_interval_hours: 24,
  schedule_hour_utc: 2,
  retention_count: 5,
  s3_enabled: false,
  s3_endpoint: '',
  s3_bucket: '',
  s3_region: 'us-east-1',
  s3_prefix: 'aries-backups',
  s3_access_key: '',
  s3_path_style: true,
  s3_retention_count: 10,
})

let timer: ReturnType<typeof setTimeout> | undefined
const statusLabels: Record<string, string> = { running: '正在生成', ready: '可下载', failed: '失败' }
const triggerLabels: Record<string, string> = { manual: '手动', scheduled: '定时' }
const remoteLabels: Record<string, string> = {
  none: '未同步',
  pending: '同步中',
  synced: '已同步 S3',
  failed: 'S3 同步失败',
}

async function load() {
  try {
    backups.value = await backupsApi.list()
    schedulePoll()
  }
  catch (error) { toast.error(getApiError(error, '备份列表加载失败')) }
  finally { loading.value = false }
}

async function loadSettings() {
  settingsLoading.value = true
  try {
    const record = await settingsGroupApi.getBackup()
    settingsVersion.value = record.version
    secretKeySet.value = record.settings.s3_secret_key_set
    form.schedule_enabled = record.settings.schedule_enabled
    form.schedule_interval_hours = record.settings.schedule_interval_hours
    form.schedule_hour_utc = record.settings.schedule_hour_utc
    form.retention_count = record.settings.retention_count
    form.s3_enabled = record.settings.s3_enabled
    form.s3_endpoint = record.settings.s3_endpoint ?? ''
    form.s3_bucket = record.settings.s3_bucket ?? ''
    form.s3_region = record.settings.s3_region
    form.s3_prefix = record.settings.s3_prefix
    form.s3_access_key = record.settings.s3_access_key ?? ''
    form.s3_path_style = record.settings.s3_path_style
    form.s3_retention_count = record.settings.s3_retention_count
  }
  catch (error) {
    toast.error(getApiError(error, '备份策略加载失败'))
  }
  finally {
    settingsLoading.value = false
  }
}

async function saveSettings() {
  savingSettings.value = true
  try {
    const record = await settingsGroupApi.updateBackup(settingsVersion.value, {
      schedule_enabled: form.schedule_enabled,
      schedule_interval_hours: Number(form.schedule_interval_hours),
      schedule_hour_utc: Number(form.schedule_hour_utc),
      retention_count: Number(form.retention_count),
      s3_enabled: form.s3_enabled,
      s3_endpoint: form.s3_endpoint.trim() || null,
      s3_bucket: form.s3_bucket.trim() || null,
      s3_region: form.s3_region.trim() || 'us-east-1',
      s3_prefix: form.s3_prefix.trim(),
      s3_access_key: form.s3_access_key.trim() || null,
      ...(newSecretKey.value
        ? { s3_secret_key: newSecretKey.value }
        : clearSecretKey.value
          ? { s3_secret_key: '' }
          : {}),
      s3_path_style: form.s3_path_style,
      s3_retention_count: Number(form.s3_retention_count),
    })
    settingsVersion.value = record.version
    secretKeySet.value = record.settings.s3_secret_key_set
    newSecretKey.value = ''
    clearSecretKey.value = false
    toast.success('备份策略已保存')
  }
  catch (error) {
    toast.error(getApiError(error, '保存备份策略失败'))
  }
  finally {
    savingSettings.value = false
  }
}

async function testS3() {
  testingS3.value = true
  try {
    await backupsApi.testS3()
    toast.success('S3 异地存储连通性测试成功')
  }
  catch (error) {
    toast.error(getApiError(error, 'S3 连通性测试失败，请先保存有效配置'))
  }
  finally {
    testingS3.value = false
  }
}

function schedulePoll() {
  if (timer) clearTimeout(timer)
  if (!backups.value.some(backup => backup.status === 'running' || backup.remote_status === 'pending')) return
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

async function syncRemote(backup: SiteBackup) {
  syncingId.value = backup.id
  try {
    await backupsApi.sync(backup.id)
    await load()
    toast.success('备份已同步到 S3')
  }
  catch (error) {
    await load()
    toast.error(getApiError(error, '同步到 S3 失败'))
  }
  finally {
    syncingId.value = null
  }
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

onMounted(() => {
  load()
  loadSettings()
})
onBeforeUnmount(() => { if (timer) clearTimeout(timer) })
</script>

<template>
  <BasicPage title="整站备份" description="生成包含数据库、Migration 与媒体文件的 ZIP，并支持定时计划与 S3 异地同步。归档含敏感配置，请妥善保管。">
    <template #actions>
      <Button :disabled="creating || backups.some(backup => backup.status === 'running')" @click="create">
        <LoaderCircleIcon v-if="creating" class="animate-spin" />
        <PlusIcon v-else />
        创建备份
      </Button>
    </template>

    <div class="space-y-6">
      <Card>
        <form class="contents" novalidate @submit.prevent="saveSettings">
          <CardHeader>
            <CardTitle class="text-base">定时备份与 S3 异地同步</CardTitle>
            <CardDescription>开启定时备份后由后台 Worker 自动触发；S3 同步失败不会影响本地 Ready 归档。</CardDescription>
          </CardHeader>
          <CardContent class="grid gap-6">
            <div v-if="settingsLoading" class="text-sm text-muted-foreground">正在加载策略…</div>
            <template v-else>
              <div class="flex items-start justify-between gap-4 rounded-lg border p-4">
                <div class="space-y-1">
                  <p class="text-sm font-medium leading-none">启用定时自动备份</p>
                  <p class="text-xs text-muted-foreground">按设定的间隔小时自动生成整站归档并按保留份数清理旧文件。</p>
                </div>
                <Switch v-model="form.schedule_enabled" :disabled="savingSettings" />
              </div>

              <div class="grid items-start gap-4 sm:grid-cols-3">
                <div class="grid gap-2">
                  <label for="backup-interval" class="text-sm font-medium leading-none">间隔（小时）</label>
                  <Input id="backup-interval" v-model.number="form.schedule_interval_hours" type="number" min="1" max="720" :disabled="savingSettings" />
                </div>
                <div class="grid gap-2">
                  <label for="backup-hour" class="text-sm font-medium leading-none">触发小时（UTC 0–23）</label>
                  <Input id="backup-hour" v-model.number="form.schedule_hour_utc" type="number" min="0" max="23" :disabled="savingSettings || form.schedule_interval_hours < 24" />
                  <p class="text-xs text-muted-foreground">仅间隔 ≥ 24 小时时生效。</p>
                </div>
                <div class="grid gap-2">
                  <label for="backup-retention" class="text-sm font-medium leading-none">本地保留份数</label>
                  <Input id="backup-retention" v-model.number="form.retention_count" type="number" min="1" max="50" :disabled="savingSettings" />
                </div>
              </div>

              <div class="space-y-4 rounded-lg border p-4">
                <div class="flex items-start justify-between gap-4">
                  <div class="space-y-1">
                    <p class="text-sm font-medium leading-none">启用 S3 异地同步</p>
                    <p class="text-xs text-muted-foreground">支持 AWS S3、Cloudflare R2、MinIO、阿里云 OSS 等 S3 兼容存储。</p>
                  </div>
                  <Switch v-model="form.s3_enabled" :disabled="savingSettings" />
                </div>

                <div class="grid gap-4 sm:grid-cols-2">
                  <div class="grid gap-2">
                    <label for="s3-endpoint" class="text-sm font-medium leading-none">Endpoint URL</label>
                    <Input id="s3-endpoint" v-model="form.s3_endpoint" placeholder="https://s3.amazonaws.com" :disabled="savingSettings" />
                  </div>
                  <div class="grid gap-2">
                    <label for="s3-bucket" class="text-sm font-medium leading-none">Bucket</label>
                    <Input id="s3-bucket" v-model="form.s3_bucket" placeholder="aries-backups" :disabled="savingSettings" />
                  </div>
                  <div class="grid gap-2">
                    <label for="s3-region" class="text-sm font-medium leading-none">Region</label>
                    <Input id="s3-region" v-model="form.s3_region" placeholder="us-east-1" :disabled="savingSettings" />
                  </div>
                  <div class="grid gap-2">
                    <label for="s3-prefix" class="text-sm font-medium leading-none">对象前缀</label>
                    <Input id="s3-prefix" v-model="form.s3_prefix" placeholder="aries-backups" :disabled="savingSettings" />
                  </div>
                  <div class="grid gap-2">
                    <label for="s3-ak" class="text-sm font-medium leading-none">Access Key</label>
                    <Input id="s3-ak" v-model="form.s3_access_key" autocomplete="off" :disabled="savingSettings" />
                  </div>
                  <div class="grid gap-2">
                    <div class="flex items-center justify-between gap-2">
                      <label for="s3-sk" class="text-sm font-medium leading-none">Secret Key</label>
                      <div class="flex items-center gap-2">
                        <Badge v-if="secretKeySet && !clearSecretKey" variant="secondary">已保存</Badge>
                        <button
                          v-if="secretKeySet"
                          type="button"
                          class="text-xs text-muted-foreground hover:text-destructive"
                          @click="clearSecretKey = !clearSecretKey; if (clearSecretKey) newSecretKey = ''"
                        >
                          {{ clearSecretKey ? '取消清除' : '清除密钥' }}
                        </button>
                      </div>
                    </div>
                    <Input
                      id="s3-sk"
                      v-model="newSecretKey"
                      type="password"
                      autocomplete="new-password"
                      :placeholder="secretKeySet ? '留空保持不变' : '输入 Secret Key'"
                      :disabled="savingSettings || clearSecretKey"
                    />
                  </div>
                  <div class="grid gap-2">
                    <label for="s3-retention" class="text-sm font-medium leading-none">远端保留份数</label>
                    <Input id="s3-retention" v-model.number="form.s3_retention_count" type="number" min="1" max="100" :disabled="savingSettings" />
                  </div>
                  <div class="flex items-center justify-between gap-4 rounded-md border px-3 py-2">
                    <span class="text-sm">使用 Path-Style（MinIO 推荐）</span>
                    <Switch v-model="form.s3_path_style" :disabled="savingSettings" />
                  </div>
                </div>
              </div>
            </template>
          </CardContent>
          <CardFooter class="flex flex-wrap justify-end gap-2 border-t pt-6">
            <Button type="button" variant="outline" :disabled="settingsLoading || testingS3" @click="testS3">
              <LoaderCircleIcon v-if="testingS3" class="animate-spin" />
              测试 S3 连接
            </Button>
            <Button type="submit" :disabled="settingsLoading || savingSettings">
              <LoaderCircleIcon v-if="savingSettings" class="animate-spin" />
              {{ savingSettings ? '保存中' : '保存策略' }}
            </Button>
          </CardFooter>
        </form>
      </Card>

      <Card>
        <CardContent class="p-0">
          <div v-if="loading" class="p-6 text-sm text-muted-foreground">正在加载…</div>
          <AppEmptyState v-else-if="backups.length === 0" :icon="ArchiveIcon" title="还没有整站备份" description="点击“创建备份”生成第一份完整归档。" />
          <div v-else class="divide-y">
            <div v-for="backup in backups" :key="backup.id" class="flex flex-col gap-3 p-4 sm:flex-row sm:items-center">
              <div class="min-w-0 flex-1">
                <div class="flex flex-wrap items-center gap-2">
                  <span class="truncate font-mono text-sm">{{ backup.file_name }}</span>
                  <Badge :variant="backup.status === 'ready' ? 'success' : backup.status === 'failed' ? 'destructive' : 'secondary'">
                    {{ statusLabels[backup.status] ?? backup.status }}
                  </Badge>
                  <Badge variant="outline">{{ triggerLabels[backup.trigger_source] ?? backup.trigger_source }}</Badge>
                  <Badge
                    v-if="backup.remote_status && backup.remote_status !== 'none'"
                    :variant="backup.remote_status === 'synced' ? 'success' : backup.remote_status === 'failed' ? 'destructive' : 'secondary'"
                  >
                    {{ remoteLabels[backup.remote_status] ?? backup.remote_status }}
                  </Badge>
                </div>
                <p class="mt-1 text-xs text-muted-foreground">
                  {{ new Date(backup.created_at).toLocaleString('zh-CN') }} · {{ size(backup.size_bytes) }} · {{ backup.table_count }} 张表 · {{ backup.media_count }} 个媒体文件
                </p>
                <p v-if="backup.remote_key" class="mt-1 truncate font-mono text-[11px] text-muted-foreground">S3 Key: {{ backup.remote_key }}</p>
                <p v-if="backup.error" class="mt-1 text-xs text-destructive">{{ backup.error }}</p>
                <p v-if="backup.remote_error" class="mt-1 text-xs text-destructive">S3: {{ backup.remote_error }}</p>
                <p v-if="backup.sha256" class="mt-1 truncate font-mono text-[11px] text-muted-foreground">SHA-256: {{ backup.sha256 }}</p>
              </div>
              <div class="flex flex-wrap gap-2">
                <Button
                  v-if="backup.status === 'ready' && backup.remote_status !== 'synced' && form.s3_enabled"
                  variant="outline"
                  size="sm"
                  :disabled="syncingId === backup.id"
                  @click="syncRemote(backup)"
                >
                  <LoaderCircleIcon v-if="syncingId === backup.id" class="animate-spin" />
                  <CloudUploadIcon v-else />
                  同步到 S3
                </Button>
                <Button v-if="backup.status === 'ready'" as-child size="sm">
                  <a :href="backupsApi.downloadUrl(backup.id)"><DownloadIcon />下载</a>
                </Button>
                <Button v-if="backup.status !== 'running'" variant="ghost" size="icon-sm" aria-label="删除备份" @click="pendingDelete = backup">
                  <Trash2Icon />
                </Button>
              </div>
            </div>
          </div>
        </CardContent>
      </Card>
    </div>

    <AppConfirmDialog
      :open="pendingDelete !== null"
      title="删除整站备份"
      description="备份元数据、本地 ZIP 文件以及对应的远端 S3 副本都会被删除，此操作无法撤销。"
      confirm-label="永久删除"
      destructive
      @update:open="(open) => { if (!open) pendingDelete = null }"
      @confirm="remove"
    />
  </BasicPage>
</template>

<route lang="yaml">
meta:
  title: 整站备份
  permission: settings:manage
</route>
