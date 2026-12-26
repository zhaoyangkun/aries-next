<script setup lang="ts">
/** 邮件订阅设置与订阅者管理：功能开关、发布通知、状态筛选和隐私删除。 */
import { LoaderCircleIcon, MailIcon, Trash2Icon } from '@lucide/vue'
import { toast } from 'vue-sonner'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardFooter, CardHeader, CardTitle } from '@/components/ui/card'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Switch } from '@/components/ui/switch'
import { settingsGroupApi } from '@/modules/settings/api/settings'
import { subscribersApi, type Subscriber } from '@/modules/subscriptions/api'
import { getApiError } from '@/shared/api/client'
import AppConfirmDialog from '@/shared/components/AppConfirmDialog.vue'
import AppEmptyState from '@/shared/components/AppEmptyState.vue'
import SettingsLayout from './components/settings-layout.vue'

const form = reactive({ enabled: false, notify_on_publish: true })
const version = ref(0)
const saving = ref(false)
const subscribers = ref<Subscriber[]>([])
const page = ref(1)
const pageSize = ref(20)
const total = ref(0)
const active = ref(0)
const status = ref('all')
const loading = ref(true)
const pendingDelete = ref<Subscriber | null>(null)
const statusLabels: Record<string, string> = { pending: '待确认', active: '已订阅', unsubscribed: '已退订' }

async function load() {
  loading.value = true
  try {
    const [settingRecord, list] = await Promise.all([
      settingsGroupApi.getSubscriptions(),
      subscribersApi.list({ page: page.value, page_size: pageSize.value, status: status.value === 'all' ? undefined : status.value }),
    ])
    form.enabled = settingRecord.settings.enabled
    form.notify_on_publish = settingRecord.settings.notify_on_publish
    version.value = settingRecord.version
    subscribers.value = list.items
    total.value = list.total
    active.value = list.active
  }
  catch (error) { toast.error(getApiError(error, '订阅数据加载失败')) }
  finally { loading.value = false }
}

async function save() {
  saving.value = true
  try {
    const record = await settingsGroupApi.updateSubscriptions(version.value, { ...form })
    version.value = record.version
    toast.success('订阅设置已保存')
  }
  catch (error) { toast.error(getApiError(error, '保存失败')) }
  finally { saving.value = false }
}

async function remove() {
  if (!pendingDelete.value) return
  try {
    await subscribersApi.remove(pendingDelete.value.id)
    pendingDelete.value = null
    await load()
    toast.success('订阅者已删除')
  }
  catch (error) { toast.error(getApiError(error, '删除失败')) }
}

watch([page, pageSize], () => void load())
onMounted(() => void load())
</script>

<template>
  <SettingsLayout title="邮件订阅" description="配置 Double Opt-in 订阅和新文章通知，并管理订阅者隐私数据。">
    <div class="space-y-6">
      <Card>
        <CardHeader><CardTitle>订阅设置</CardTitle></CardHeader>
        <CardContent class="space-y-4">
          <label class="flex items-center justify-between gap-4"><span><span class="block text-sm font-medium">开放邮件订阅</span><span class="text-xs text-muted-foreground">启用前请先完成 SMTP 与站点 URL 配置。</span></span><Switch v-model="form.enabled" /></label>
          <label class="flex items-center justify-between gap-4"><span class="text-sm font-medium">新文章发布时通知订阅者</span><Switch v-model="form.notify_on_publish" /></label>
          <Button :disabled="saving" @click="save"><LoaderCircleIcon v-if="saving" class="animate-spin" />保存设置</Button>
        </CardContent>
      </Card>
      <Card>
        <CardHeader class="flex flex-row items-center justify-between"><CardTitle>订阅者 <span class="text-sm font-normal text-muted-foreground">共 {{ total }} 条 · 活跃 {{ active }}</span></CardTitle>
          <Select v-model="status" @update:model-value="page = 1; load()"><SelectTrigger class="w-36"><SelectValue /></SelectTrigger><SelectContent><SelectItem value="all">全部状态</SelectItem><SelectItem v-for="(label, value) in statusLabels" :key="value" :value="value">{{ label }}</SelectItem></SelectContent></Select>
        </CardHeader>
        <CardContent class="p-0">
          <div v-if="loading" class="p-6 text-sm text-muted-foreground">正在加载…</div>
          <AppEmptyState v-else-if="subscribers.length === 0" :icon="MailIcon" title="暂无订阅者" description="公开站启用订阅表单后，订阅者会显示在这里。" />
          <div v-else class="divide-y">
            <div v-for="subscriber in subscribers" :key="subscriber.id" class="flex items-center gap-3 p-4">
              <div class="min-w-0 flex-1"><p class="truncate text-sm font-medium">{{ subscriber.email }}</p><p class="text-xs text-muted-foreground">{{ new Date(subscriber.created_at).toLocaleString('zh-CN') }}</p></div>
              <Badge :variant="subscriber.status === 'active' ? 'success' : subscriber.status === 'pending' ? 'warning' : 'outline'">{{ statusLabels[subscriber.status] }}</Badge>
              <Button variant="ghost" size="icon-sm" aria-label="删除订阅者" @click="pendingDelete = subscriber"><Trash2Icon /></Button>
            </div>
          </div>
        </CardContent>
        <CardFooter v-if="total > 0" class="border-t p-4"><AppDataTablePagination v-model:page="page" v-model:page-size="pageSize" :total="total" /></CardFooter>
      </Card>
    </div>
    <AppConfirmDialog :open="pendingDelete !== null" title="删除订阅者" description="将永久删除该订阅地址及关联投递关系，用于隐私删除请求。" confirm-label="永久删除" destructive @update:open="(open) => { if (!open) pendingDelete = null }" @confirm="remove" />
  </SettingsLayout>
</template>

<route lang="yaml">
meta:
  title: 邮件订阅
  permission: settings:manage
</route>
