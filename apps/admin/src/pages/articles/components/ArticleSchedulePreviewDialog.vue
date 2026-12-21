<script setup lang="ts">
/** 文章定时发布与临时预览分享链接弹窗。 */
import { CalendarClockIcon, CopyIcon, Link2Icon, LoaderCircleIcon, Trash2Icon } from '@lucide/vue'
import { toast } from 'vue-sonner'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import {
  articlesApi,
  type AdminArticle,
  type ArticlePreviewLink,
} from '@/modules/articles/api/articles'
import { siteSettingsApi } from '@/modules/settings/api/settings'
import { getApiError } from '@/shared/api/client'

const open = defineModel<boolean>('open', { required: true })

const props = defineProps<{
  article: AdminArticle
}>()

const emit = defineEmits<{
  updated: [article: AdminArticle]
}>()

const scheduledInput = ref('')
const scheduling = ref(false)
const links = ref<ArticlePreviewLink[]>([])
const loadingLinks = ref(false)
const creatingLink = ref(false)
const linkLabel = ref('')
const linkHours = ref(168)
const lastCreatedUrl = ref('')
const publicSiteUrl = ref('')

const canSchedule = computed(() => props.article.status === 'draft' || props.article.status === 'scheduled')

function toDatetimeLocalValue(iso?: string | null): string {
  const date = iso ? new Date(iso) : new Date(Date.now() + 60 * 60 * 1000)
  if (!Number.isFinite(date.getTime())) return ''
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`
}

async function loadData() {
  loadingLinks.value = true
  lastCreatedUrl.value = ''
  scheduledInput.value = toDatetimeLocalValue(props.article.scheduled_at)
  try {
    const [list, site] = await Promise.all([
      articlesApi.listPreviewLinks(props.article.id),
      siteSettingsApi.get().catch(() => null),
    ])
    links.value = list
    publicSiteUrl.value = (site?.site_url || '').replace(/\/+$/, '')
  }
  catch (err) {
    toast.error(getApiError(err, '加载预览链接失败'))
  }
  finally {
    loadingLinks.value = false
  }
}

watch(open, (value) => {
  if (value) loadData()
})

async function handleSchedule() {
  if (!scheduledInput.value) {
    toast.warning('请选择计划发布时间')
    return
  }
  const date = new Date(scheduledInput.value)
  if (!Number.isFinite(date.getTime())) {
    toast.warning('时间格式无效')
    return
  }
  scheduling.value = true
  try {
    const updated = await articlesApi.schedule(props.article.id, date.toISOString(), props.article.version)
    emit('updated', updated)
    toast.success('已设置定时发布')
  }
  catch (err) {
    toast.error(getApiError(err, '设置定时发布失败'))
  }
  finally {
    scheduling.value = false
  }
}

async function handleUnschedule() {
  scheduling.value = true
  try {
    const updated = await articlesApi.unschedule(props.article.id, props.article.version)
    emit('updated', updated)
    toast.success('已取消定时发布，退回草稿')
  }
  catch (err) {
    toast.error(getApiError(err, '取消定时失败'))
  }
  finally {
    scheduling.value = false
  }
}

async function handleCreateLink() {
  creatingLink.value = true
  try {
    const created = await articlesApi.createPreviewLink(props.article.id, {
      label: linkLabel.value.trim(),
      expires_in_hours: Math.max(1, Math.min(720, Number(linkHours.value) || 168)),
    })
    lastCreatedUrl.value = publicSiteUrl.value ? `${publicSiteUrl.value}${created.preview_path}` : created.preview_path
    linkLabel.value = ''
    links.value = [created, ...links.value]
    toast.success('预览链接已生成，请立即复制保存（明文仅展示一次）')
  }
  catch (err) {
    toast.error(getApiError(err, '生成预览链接失败'))
  }
  finally {
    creatingLink.value = false
  }
}

async function handleRevoke(linkId: number) {
  try {
    await articlesApi.revokePreviewLink(props.article.id, linkId)
    links.value = links.value.map(item =>
      item.id === linkId ? { ...item, revoked_at: new Date().toISOString() } : item,
    )
    toast.success('预览链接已撤销')
  }
  catch (err) {
    toast.error(getApiError(err, '撤销失败'))
  }
}

async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text)
    toast.success('已复制到剪贴板')
  }
  catch {
    toast.warning('复制失败，请手动复制')
  }
}

function linkStatus(link: ArticlePreviewLink): { text: string; variant: 'success' | 'outline' | 'secondary' } {
  if (link.revoked_at) return { text: '已撤销', variant: 'outline' }
  if (new Date(link.expires_at).getTime() <= Date.now()) return { text: '已过期', variant: 'secondary' }
  return { text: '有效', variant: 'success' }
}
</script>

<template>
  <Dialog v-model:open="open">
    <DialogContent class="max-w-xl">
      <DialogHeader>
        <DialogTitle>定时发布与草稿预览</DialogTitle>
        <DialogDescription>设定自动发布时间，或生成带有效期的只读预览链接发给协作者审阅。</DialogDescription>
      </DialogHeader>

      <div class="space-y-6">
        <!-- 定时发布 -->
        <section class="space-y-3 rounded-lg border p-4">
          <div class="flex items-center gap-2 text-sm font-medium">
            <CalendarClockIcon class="size-4 text-primary" />
            <span>定时发布</span>
          </div>
          <template v-if="canSchedule">
            <div class="flex flex-wrap items-center gap-2">
              <Input v-model="scheduledInput" type="datetime-local" class="flex-1" :disabled="scheduling" />
              <Button size="sm" :disabled="scheduling" @click="handleSchedule">
                <LoaderCircleIcon v-if="scheduling" class="animate-spin" />
                {{ article.status === 'scheduled' ? '更新时间' : '设为定时' }}
              </Button>
              <Button
                v-if="article.status === 'scheduled'"
                size="sm"
                variant="outline"
                :disabled="scheduling"
                @click="handleUnschedule"
              >取消定时</Button>
            </div>
            <p class="text-xs text-muted-foreground">到点后由后台 Worker 自动发布为公开文章。</p>
          </template>
          <p v-else class="text-xs text-muted-foreground">仅「草稿」或「定时发布」状态的文章可设置定时发布。</p>
        </section>

        <!-- 临时预览链接 -->
        <section class="space-y-3 rounded-lg border p-4">
          <div class="flex items-center gap-2 text-sm font-medium">
            <Link2Icon class="size-4 text-primary" />
            <span>临时分享预览链接</span>
          </div>
          <div class="grid gap-2 sm:grid-cols-[1fr_110px_auto]">
            <Input v-model="linkLabel" placeholder="备注（如：发给朋友审阅）" :disabled="creatingLink" />
            <Input v-model.number="linkHours" type="number" min="1" max="720" placeholder="小时" :disabled="creatingLink" />
            <Button size="sm" :disabled="creatingLink" @click="handleCreateLink">
              <LoaderCircleIcon v-if="creatingLink" class="animate-spin" />
              生成链接
            </Button>
          </div>
          <div v-if="lastCreatedUrl" class="flex items-center gap-2 rounded-md border border-primary/30 bg-primary/5 p-2.5 text-xs">
            <code class="min-w-0 flex-1 truncate">{{ lastCreatedUrl }}</code>
            <Button size="sm" variant="outline" class="h-7 gap-1" @click="copyText(lastCreatedUrl)">
              <CopyIcon class="size-3.5" />
              复制
            </Button>
          </div>
          <div v-if="loadingLinks" class="py-3 text-center text-xs text-muted-foreground">加载中...</div>
          <div v-else-if="links.length === 0" class="py-2 text-xs text-muted-foreground">暂无预览链接</div>
          <ul v-else class="max-h-48 space-y-2 overflow-y-auto pr-1">
            <li
              v-for="item in links"
              :key="item.id"
              class="flex items-center justify-between gap-2 rounded-md border bg-muted/30 px-3 py-2 text-xs"
            >
              <div class="min-w-0 space-y-0.5">
                <div class="flex items-center gap-2">
                  <span class="truncate font-medium">{{ item.label || `链接 #${item.id}` }}</span>
                  <Badge :variant="linkStatus(item).variant">{{ linkStatus(item).text }}</Badge>
                </div>
                <p class="text-muted-foreground">
                  访问 {{ item.access_count }} 次 · 过期：{{ new Date(item.expires_at).toLocaleString('zh-CN') }}
                </p>
              </div>
              <Button
                v-if="!item.revoked_at"
                size="icon-sm"
                variant="ghost"
                aria-label="撤销链接"
                @click="handleRevoke(item.id)"
              >
                <Trash2Icon class="size-3.5 text-destructive" />
              </Button>
            </li>
          </ul>
        </section>
      </div>
    </DialogContent>
  </Dialog>
</template>
