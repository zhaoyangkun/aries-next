<script setup lang="ts">
/** Webhook 管理页：配置出站通知（强制 SSRF 防护与 write-only Secret）。 */
import { HistoryIcon, LoaderCircleIcon, PencilIcon, PlusIcon, SendIcon, Trash2Icon } from '@lucide/vue'
import { toast } from 'vue-sonner'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import AppConfirmDialog from '@/shared/components/AppConfirmDialog.vue'
import { api, getApiError } from '@/shared/api/client'
import SettingsLayout from './components/settings-layout.vue'

type Provider = 'generic' | 'telegram' | 'feishu' | 'discord' | 'bark'

interface WebhookItem {
  id: number
  name: string
  provider: Provider
  url: string
  secret_set: boolean
  events: string[]
  enabled: boolean
}

interface DeliveryItem {
  id: number
  event_type: string
  status: string
  http_status: number | null
  attempts: number
  last_error: string | null
  created_at: string
}

const EVENT_OPTIONS = [
  { key: 'article.published', label: '文章发布' },
  { key: 'comment.created', label: '新评论' },
  { key: 'link.applied', label: '友链申请' },
  { key: 'system.error_spike', label: 'ERROR 日志尖峰' },
]

const hooks = ref<WebhookItem[]>([])
const loading = ref(true)
const dialogOpen = ref(false)
const editing = ref<WebhookItem | null>(null)
const saving = ref(false)
const form = reactive({
  name: '',
  provider: 'generic' as Provider,
  url: '',
  secret: '',
  events: ['article.published', 'comment.created'] as string[],
  enabled: true,
})

const deleteOpen = ref(false)
const deleteTarget = ref<WebhookItem | null>(null)
const deliveryOpen = ref(false)
const deliveryHook = ref<WebhookItem | null>(null)
const deliveries = ref<DeliveryItem[]>([])

async function load() {
  loading.value = true
  try {
    const { data } = await api.get<WebhookItem[]>('/api/admin/webhooks')
    hooks.value = data
  }
  catch (err) {
    toast.error(getApiError(err, '加载 Webhooks 失败'))
  }
  finally {
    loading.value = false
  }
}

onMounted(load)

function openCreate() {
  editing.value = null
  Object.assign(form, {
    name: '',
    provider: 'generic',
    url: '',
    secret: '',
    events: ['article.published', 'comment.created'],
    enabled: true,
  })
  dialogOpen.value = true
}

function openEdit(item: WebhookItem) {
  editing.value = item
  Object.assign(form, {
    name: item.name,
    provider: item.provider,
    url: item.url,
    secret: '',
    events: [...item.events],
    enabled: item.enabled,
  })
  dialogOpen.value = true
}

function toggleEvent(key: string) {
  if (form.events.includes(key)) {
    form.events = form.events.filter(k => k !== key)
  }
  else {
    form.events = [...form.events, key]
  }
}

async function save() {
  saving.value = true
  try {
    const payload: Record<string, unknown> = {
      name: form.name.trim(),
      provider: form.provider,
      url: form.url.trim(),
      events: form.events,
      enabled: form.enabled,
    }
    if (form.secret.trim()) {
      payload.secret = form.secret.trim()
    }
    if (editing.value) {
      await api.put(`/api/admin/webhooks/${editing.value.id}`, payload)
      toast.success('Webhook 已更新')
    }
    else {
      await api.post('/api/admin/webhooks', payload)
      toast.success('Webhook 已创建')
    }
    dialogOpen.value = false
    await load()
  }
  catch (err) {
    toast.error(getApiError(err, '保存失败'))
  }
  finally {
    saving.value = false
  }
}

async function confirmDelete() {
  if (!deleteTarget.value) return
  try {
    await api.delete(`/api/admin/webhooks/${deleteTarget.value.id}`)
    toast.success('已删除')
    deleteOpen.value = false
    await load()
  }
  catch (err) {
    toast.error(getApiError(err, '删除失败'))
  }
}

async function sendTest(item: WebhookItem) {
  try {
    const { data } = await api.post<DeliveryItem>(`/api/admin/webhooks/${item.id}/test`)
    if (data.status === 'sent') {
      toast.success(`测试投递成功（HTTP ${data.http_status ?? 200}）`)
    }
    else {
      toast.error(`测试投递失败：${data.last_error || '未知错误'}`)
    }
  }
  catch (err) {
    toast.error(getApiError(err, '测试发送失败'))
  }
}

async function openDeliveries(item: WebhookItem) {
  deliveryHook.value = item
  deliveryOpen.value = true
  try {
    const { data } = await api.get<DeliveryItem[]>(`/api/admin/webhooks/${item.id}/deliveries`)
    deliveries.value = data
  }
  catch (err) {
    toast.error(getApiError(err, '加载投递日志失败'))
  }
}
</script>

<template>
  <SettingsLayout title="Webhooks" description="将文章发布、评论、友链申请与系统告警异步推送至外部服务（内置 SSRF 防护）。">
    <Card>
      <CardHeader class="flex-row items-center justify-between space-y-0">
        <div>
          <CardTitle class="text-base">出站通知列表</CardTitle>
          <CardDescription>支持 generic（HMAC-SHA256 签名）、Telegram、飞书、Discord、Bark。</CardDescription>
        </div>
        <Button size="sm" @click="openCreate">
          <PlusIcon />
          新建 Webhook
        </Button>
      </CardHeader>
      <CardContent>
        <div v-if="loading" class="py-8 text-center text-sm text-muted-foreground">加载中...</div>
        <div v-else-if="hooks.length === 0" class="py-8 text-center text-sm text-muted-foreground">暂无 Webhook 配置</div>
        <div v-else class="divide-y">
          <div v-for="item in hooks" :key="item.id" class="flex flex-wrap items-center justify-between gap-3 py-3.5">
            <div class="min-w-0 flex-1 space-y-1">
              <div class="flex items-center gap-2">
                <span class="font-medium">{{ item.name }}</span>
                <Badge variant="outline">{{ item.provider }}</Badge>
                <Badge :variant="item.enabled ? 'success' : 'secondary'">{{ item.enabled ? '启用' : '停用' }}</Badge>
                <Badge v-if="item.secret_set" variant="secondary">已配签名密钥</Badge>
              </div>
              <p class="truncate text-xs text-muted-foreground">{{ item.url }}</p>
              <div class="flex flex-wrap gap-1.5">
                <Badge v-for="ev in item.events" :key="ev" variant="outline" class="text-[11px]">{{ ev }}</Badge>
              </div>
            </div>
            <div class="flex shrink-0 items-center gap-1">
              <Button size="sm" variant="outline" @click="sendTest(item)">
                <SendIcon class="size-3.5" />
                测试
              </Button>
              <Button size="icon-sm" variant="ghost" aria-label="投递记录" @click="openDeliveries(item)">
                <HistoryIcon class="size-4" />
              </Button>
              <Button size="icon-sm" variant="ghost" aria-label="编辑" @click="openEdit(item)">
                <PencilIcon class="size-4" />
              </Button>
              <Button size="icon-sm" variant="ghost" aria-label="删除" @click="deleteTarget = item; deleteOpen = true">
                <Trash2Icon class="size-4 text-destructive" />
              </Button>
            </div>
          </div>
        </div>
      </CardContent>
    </Card>

    <Dialog v-model:open="dialogOpen">
      <DialogContent class="max-w-lg">
        <DialogHeader>
          <DialogTitle>{{ editing ? '编辑 Webhook' : '新建 Webhook' }}</DialogTitle>
          <DialogDescription>目标地址必须是公网 http/https URL（默认拒绝内网/环回地址）。</DialogDescription>
        </DialogHeader>
        <div class="grid gap-4">
          <div class="grid gap-4 sm:grid-cols-2">
            <div class="grid gap-2">
              <Label>名称</Label>
              <Input v-model="form.name" placeholder="飞书通知群" />
            </div>
            <div class="grid gap-2">
              <Label>适配器</Label>
              <Select :model-value="form.provider" @update:model-value="(v) => { form.provider = String(v) as Provider }">
                <SelectTrigger class="w-full"><SelectValue /></SelectTrigger>
                <SelectContent>
                  <SelectItem value="generic">Generic JSON</SelectItem>
                  <SelectItem value="feishu">飞书机器人</SelectItem>
                  <SelectItem value="discord">Discord</SelectItem>
                  <SelectItem value="telegram">Telegram Bot</SelectItem>
                  <SelectItem value="bark">Bark</SelectItem>
                </SelectContent>
              </Select>
            </div>
          </div>
          <div class="grid gap-2">
            <Label>Webhook URL</Label>
            <Input v-model="form.url" type="url" placeholder="https://..." />
          </div>
          <div v-if="form.provider === 'generic'" class="grid gap-2">
            <Label>签名 Secret（留空保持不变）</Label>
            <Input v-model="form.secret" type="password" placeholder="用于 X-Aries-Signature HMAC-SHA256" />
          </div>
          <div class="grid gap-2">
            <Label>订阅事件</Label>
            <div class="flex flex-wrap gap-3 text-sm">
              <label v-for="opt in EVENT_OPTIONS" :key="opt.key" class="flex items-center gap-1.5">
                <input type="checkbox" class="size-4 accent-primary" :checked="form.events.includes(opt.key)" @change="toggleEvent(opt.key)" />
                {{ opt.label }}
              </label>
            </div>
          </div>
          <label class="flex items-center gap-2 text-sm">
            <input v-model="form.enabled" type="checkbox" class="size-4 accent-primary" />
            启用该 Webhook
          </label>
        </div>
        <DialogFooter>
          <Button variant="outline" @click="dialogOpen = false">取消</Button>
          <Button :disabled="saving" @click="save">
            <LoaderCircleIcon v-if="saving" class="animate-spin" />
            保存
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <Dialog v-model:open="deliveryOpen">
      <DialogContent class="max-w-xl">
        <DialogHeader>
          <DialogTitle>投递日志：{{ deliveryHook?.name }}</DialogTitle>
          <DialogDescription>最近 50 条投递记录。</DialogDescription>
        </DialogHeader>
        <div v-if="deliveries.length === 0" class="py-6 text-center text-xs text-muted-foreground">暂无记录</div>
        <ul v-else class="max-h-80 space-y-2 overflow-y-auto pr-1 text-xs">
          <li v-for="d in deliveries" :key="d.id" class="rounded-lg border p-3">
            <div class="flex items-center justify-between gap-2">
              <span class="font-medium">{{ d.event_type }}</span>
              <Badge :variant="d.status === 'sent' ? 'success' : 'outline'">{{ d.status }}<template v-if="d.http_status"> · {{ d.http_status }}</template></Badge>
            </div>
            <p class="mt-1 text-muted-foreground">{{ new Date(d.created_at).toLocaleString('zh-CN') }} · 尝试 {{ d.attempts }} 次</p>
            <p v-if="d.last_error" class="mt-1 text-destructive">{{ d.last_error }}</p>
          </li>
        </ul>
      </DialogContent>
    </Dialog>

    <AppConfirmDialog
      v-model:open="deleteOpen"
      title="确认删除该 Webhook？"
      description="删除后不再推送事件，历史投递日志也会一并清除。"
      confirm-label="删除"
      destructive
      @confirm="confirmDelete"
    />
  </SettingsLayout>
</template>

<route lang="yaml">
meta:
  permission: settings:manage
</route>
