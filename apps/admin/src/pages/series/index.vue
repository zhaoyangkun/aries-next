<script setup lang="ts">
/** 专栏（Series）管理页：CRUD 与专栏内文章有序编排。 */
import { ArrowDownIcon, ArrowUpIcon, LayersIcon, ListOrderedIcon, LoaderCircleIcon, PencilIcon, PlusIcon, Trash2Icon } from '@lucide/vue'
import { toast } from 'vue-sonner'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Textarea } from '@/components/ui/textarea'
import { BasicPage } from '@/components/global-layout'
import AppConfirmDialog from '@/shared/components/AppConfirmDialog.vue'
import AppEmptyState from '@/shared/components/AppEmptyState.vue'
import { api, getApiError } from '@/shared/api/client'
import { articlesApi, type AdminArticle } from '@/modules/articles/api/articles'

interface SeriesItem {
  id: number
  slug: string
  title: string
  description: string
  cover_url: string | null
  status: 'draft' | 'published'
  sort_order: number
  article_count: number
}

interface SeriesArticleRef {
  article_id: number
  slug: string
  title: string
  status: string
  position: number
}

const list = ref<SeriesItem[]>([])
const loading = ref(true)
const dialogOpen = ref(false)
const editing = ref<SeriesItem | null>(null)
const saving = ref(false)
const form = reactive({
  title: '',
  slug: '',
  description: '',
  cover_url: '',
  status: 'published' as 'draft' | 'published',
  sort_order: 0,
})

const deleteTarget = ref<SeriesItem | null>(null)
const deleteOpen = ref(false)

// 文章编排弹窗
const manageOpen = ref(false)
const manageSeries = ref<SeriesItem | null>(null)
const selectedArticles = ref<SeriesArticleRef[]>([])
const allArticles = ref<AdminArticle[]>([])
const pickArticleId = ref('')
const savingArticles = ref(false)

async function load() {
  loading.value = true
  try {
    const { data } = await api.get<SeriesItem[]>('/api/admin/series')
    list.value = data
  }
  catch (err) {
    toast.error(getApiError(err, '加载专栏失败'))
  }
  finally {
    loading.value = false
  }
}

onMounted(load)

function openCreate() {
  editing.value = null
  Object.assign(form, { title: '', slug: '', description: '', cover_url: '', status: 'published', sort_order: 0 })
  dialogOpen.value = true
}

function openEdit(item: SeriesItem) {
  editing.value = item
  Object.assign(form, {
    title: item.title,
    slug: item.slug,
    description: item.description,
    cover_url: item.cover_url ?? '',
    status: item.status,
    sort_order: item.sort_order,
  })
  dialogOpen.value = true
}

async function save() {
  saving.value = true
  try {
    const payload = {
      title: form.title.trim(),
      slug: form.slug.trim() || null,
      description: form.description.trim(),
      cover_url: form.cover_url.trim() || null,
      status: form.status,
      sort_order: Number(form.sort_order) || 0,
    }
    if (editing.value) {
      await api.put(`/api/admin/series/${editing.value.id}`, payload)
      toast.success('专栏已更新')
    }
    else {
      await api.post('/api/admin/series', payload)
      toast.success('专栏已创建')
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
    await api.delete(`/api/admin/series/${deleteTarget.value.id}`)
    toast.success('专栏已删除')
    deleteOpen.value = false
    await load()
  }
  catch (err) {
    toast.error(getApiError(err, '删除失败'))
  }
}

async function openManageArticles(item: SeriesItem) {
  manageSeries.value = item
  manageOpen.value = true
  try {
    const [detail, articlesPage] = await Promise.all([
      api.get<{ articles: SeriesArticleRef[] }>(`/api/admin/series/${item.id}`),
      articlesApi.list({ page: 1, page_size: 100 }),
    ])
    selectedArticles.value = detail.data.articles
    allArticles.value = articlesPage.items
  }
  catch (err) {
    toast.error(getApiError(err, '加载专栏文章失败'))
  }
}

const availableArticles = computed(() => {
  const chosen = new Set(selectedArticles.value.map(a => a.article_id))
  return allArticles.value.filter(a => !chosen.has(a.id) && a.status !== 'recycled')
})

function addArticle() {
  const id = Number(pickArticleId.value)
  const target = allArticles.value.find(a => a.id === id)
  if (!target) return
  selectedArticles.value.push({
    article_id: target.id,
    slug: target.slug,
    title: target.title,
    status: target.status,
    position: selectedArticles.value.length,
  })
  pickArticleId.value = ''
}

function moveArticle(index: number, delta: number) {
  const next = index + delta
  if (next < 0 || next >= selectedArticles.value.length) return
  const copy = [...selectedArticles.value]
  const current = copy[index]!
  copy[index] = copy[next]!
  copy[next] = current
  selectedArticles.value = copy
}

function removeArticle(index: number) {
  selectedArticles.value.splice(index, 1)
}

async function saveArticles() {
  if (!manageSeries.value) return
  savingArticles.value = true
  try {
    await api.put(`/api/admin/series/${manageSeries.value.id}/articles`, {
      article_ids: selectedArticles.value.map(a => a.article_id),
    })
    toast.success('专栏文章顺序已保存')
    manageOpen.value = false
    await load()
  }
  catch (err) {
    toast.error(getApiError(err, '保存失败'))
  }
  finally {
    savingArticles.value = false
  }
}
</script>

<template>
  <BasicPage title="专栏系列" description="将相关文章组织为有序专栏，在详情页提供系列目录与上下篇导航。" sticky>
    <template #actions>
      <Button @click="openCreate">
        <PlusIcon />
        新建专栏
      </Button>
    </template>

    <Card class="shadow-none">
      <CardContent class="p-4">
        <div v-if="loading" class="py-10 text-center text-sm text-muted-foreground">加载中...</div>
        <AppEmptyState v-else-if="list.length === 0" :icon="LayersIcon" title="暂无专栏" description="点击右上角创建第一个专栏。" />
        <div v-else class="divide-y">
          <div v-for="item in list" :key="item.id" class="flex flex-wrap items-center justify-between gap-3 py-3.5">
            <div class="min-w-0 flex-1 space-y-0.5">
              <div class="flex items-center gap-2">
                <span class="font-medium">{{ item.title }}</span>
                <Badge :variant="item.status === 'published' ? 'success' : 'secondary'">
                  {{ item.status === 'published' ? '已发布' : '草稿' }}
                </Badge>
                <span class="text-xs text-muted-foreground">{{ item.article_count }} 篇</span>
              </div>
              <p class="truncate text-xs text-muted-foreground">/series/{{ item.slug }}<template v-if="item.description"> · {{ item.description }}</template></p>
            </div>
            <div class="flex shrink-0 items-center gap-1.5">
              <Button size="sm" variant="outline" @click="openManageArticles(item)">
                <ListOrderedIcon class="size-3.5" />
                编排文章
              </Button>
              <Button size="icon-sm" variant="ghost" aria-label="编辑专栏" @click="openEdit(item)">
                <PencilIcon class="size-4" />
              </Button>
              <Button size="icon-sm" variant="ghost" aria-label="删除专栏" @click="deleteTarget = item; deleteOpen = true">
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
          <DialogTitle>{{ editing ? '编辑专栏' : '新建专栏' }}</DialogTitle>
          <DialogDescription>Slug 留空时自动由标题生成。</DialogDescription>
        </DialogHeader>
        <div class="grid gap-4">
          <div class="grid gap-2">
            <Label>标题</Label>
            <Input v-model="form.title" />
          </div>
          <div class="grid gap-4 sm:grid-cols-2">
            <div class="grid gap-2">
              <Label>Slug</Label>
              <Input v-model="form.slug" placeholder="rust-backend-guide" />
            </div>
            <div class="grid gap-2">
              <Label>状态</Label>
              <Select :model-value="form.status" @update:model-value="(v) => { form.status = String(v) as 'draft' | 'published' }">
                <SelectTrigger class="w-full"><SelectValue /></SelectTrigger>
                <SelectContent>
                  <SelectItem value="published">已发布</SelectItem>
                  <SelectItem value="draft">草稿</SelectItem>
                </SelectContent>
              </Select>
            </div>
          </div>
          <div class="grid gap-2">
            <Label>简介</Label>
            <Textarea v-model="form.description" rows="2" />
          </div>
          <div class="grid gap-4 sm:grid-cols-2">
            <div class="grid gap-2">
              <Label>封面 URL</Label>
              <Input v-model="form.cover_url" />
            </div>
            <div class="grid gap-2">
              <Label>排序权重</Label>
              <Input v-model.number="form.sort_order" type="number" />
            </div>
          </div>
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

    <Dialog v-model:open="manageOpen">
      <DialogContent class="max-w-xl">
        <DialogHeader>
          <DialogTitle>编排专栏文章：{{ manageSeries?.title }}</DialogTitle>
          <DialogDescription>按顺序添加并调整文章排列。</DialogDescription>
        </DialogHeader>
        <div class="space-y-4">
          <div class="flex gap-2">
            <Select v-model="pickArticleId">
              <SelectTrigger class="flex-1"><SelectValue placeholder="选择要加入的文章" /></SelectTrigger>
              <SelectContent>
                <SelectItem v-for="a in availableArticles" :key="a.id" :value="String(a.id)">
                  {{ a.title }}
                </SelectItem>
              </SelectContent>
            </Select>
            <Button variant="outline" :disabled="!pickArticleId" @click="addArticle">加入</Button>
          </div>
          <div v-if="selectedArticles.length === 0" class="rounded-lg border border-dashed py-6 text-center text-xs text-muted-foreground">
            尚未加入文章
          </div>
          <ul v-else class="max-h-72 space-y-2 overflow-y-auto pr-1">
            <li v-for="(item, idx) in selectedArticles" :key="item.article_id" class="flex items-center gap-2 rounded-lg border px-3 py-2 text-sm">
              <span class="w-6 text-xs text-muted-foreground tabular-nums">{{ idx + 1 }}.</span>
              <span class="min-w-0 flex-1 truncate">{{ item.title }}</span>
              <Button size="icon-sm" variant="ghost" :disabled="idx === 0" @click="moveArticle(idx, -1)"><ArrowUpIcon class="size-3.5" /></Button>
              <Button size="icon-sm" variant="ghost" :disabled="idx === selectedArticles.length - 1" @click="moveArticle(idx, 1)"><ArrowDownIcon class="size-3.5" /></Button>
              <Button size="icon-sm" variant="ghost" @click="removeArticle(idx)"><Trash2Icon class="size-3.5 text-destructive" /></Button>
            </li>
          </ul>
        </div>
        <DialogFooter>
          <Button variant="outline" @click="manageOpen = false">取消</Button>
          <Button :disabled="savingArticles" @click="saveArticles">保存顺序</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <AppConfirmDialog
      v-model:open="deleteOpen"
      title="确认删除专栏？"
      description="仅软删除专栏本身，不会删除其中文章。"
      confirm-label="删除"
      destructive
      @confirm="confirmDelete"
    />
  </BasicPage>
</template>

<route lang="yaml">
meta:
  permission: content:manage
</route>
