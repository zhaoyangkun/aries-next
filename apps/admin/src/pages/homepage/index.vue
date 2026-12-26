<script setup lang="ts">
/** 首页策划：受约束区块的增删改、选文、启停和可访问的上下排序。 */
import { ArrowDownIcon, ArrowUpIcon, LayoutGridIcon, LoaderCircleIcon, PencilIcon, PlusIcon, Trash2Icon } from '@lucide/vue'
import { toast } from 'vue-sonner'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Switch } from '@/components/ui/switch'
import { BasicPage } from '@/components/global-layout'
import { homepageApi, type HomepageSection, type HomepageSectionKind, type HomepageSectionPayload } from '@/modules/homepage/api'
import { articlesApi, type AdminArticle, type ArticleCategory } from '@/modules/articles/api/articles'
import { getApiError } from '@/shared/api/client'
import AppConfirmDialog from '@/shared/components/AppConfirmDialog.vue'
import AppEmptyState from '@/shared/components/AppEmptyState.vue'

const sections = ref<HomepageSection[]>([])
const articles = ref<AdminArticle[]>([])
const categories = ref<ArticleCategory[]>([])
const loading = ref(true)
const saving = ref(false)
const dialogOpen = ref(false)
const editingId = ref<number | null>(null)
const pendingDelete = ref<HomepageSection | null>(null)
const form = reactive<HomepageSectionPayload>({
  kind: 'latest_articles', title: '最新文章', subtitle: '', article_ids: [], category_id: null,
  item_count: 6, enabled: true,
})
const kindLabels: Record<HomepageSectionKind, string> = {
  manual_articles: '手动选文', latest_articles: '最新文章', category_articles: '分类文章',
}

async function load() {
  loading.value = true
  try {
    const [sectionData, articleData, categoryData] = await Promise.all([
      homepageApi.list(), articlesApi.list({ page: 1, page_size: 100 }), articlesApi.listAllCategories(),
    ])
    sections.value = sectionData
    articles.value = articleData.items
    categories.value = categoryData
  }
  catch (error) { toast.error(getApiError(error, '首页配置加载失败')) }
  finally { loading.value = false }
}

function openEditor(section?: HomepageSection) {
  editingId.value = section?.id ?? null
  Object.assign(form, section ? {
    kind: section.kind as HomepageSectionKind, title: section.title, subtitle: section.subtitle,
    article_ids: [...section.article_ids], category_id: section.category_id,
    item_count: section.item_count, enabled: section.enabled,
  } : { kind: 'latest_articles', title: '最新文章', subtitle: '', article_ids: [], category_id: null, item_count: 6, enabled: true })
  dialogOpen.value = true
}

async function save() {
  saving.value = true
  try {
    const payload = { ...form, article_ids: [...form.article_ids] }
    if (editingId.value) await homepageApi.update(editingId.value, payload)
    else await homepageApi.create(payload)
    dialogOpen.value = false
    await load()
    toast.success('首页区块已保存')
  }
  catch (error) { toast.error(getApiError(error, '保存失败')) }
  finally { saving.value = false }
}

async function move(index: number, offset: number) {
  const target = index + offset
  if (target < 0 || target >= sections.value.length) return
  const next = [...sections.value]
  ;[next[index], next[target]] = [next[target]!, next[index]!]
  try {
    await homepageApi.reorder(next.map(section => section.id))
    sections.value = next
  }
  catch (error) { toast.error(getApiError(error, '排序失败')) }
}

async function remove() {
  if (!pendingDelete.value) return
  try {
    await homepageApi.remove(pendingDelete.value.id)
    pendingDelete.value = null
    await load()
    toast.success('区块已删除')
  }
  catch (error) { toast.error(getApiError(error, '删除失败')) }
}

onMounted(() => void load())
</script>

<template>
  <BasicPage title="首页策划" description="组织公开首页的内容区块；草稿和回收站文章不会在公开端展示。">
    <template #actions><Button @click="openEditor()"><PlusIcon /> 新建区块</Button></template>
    <Card>
      <CardContent class="p-0">
        <div v-if="loading" class="p-6 text-sm text-muted-foreground"><LoaderCircleIcon class="inline animate-spin" /> 正在加载…</div>
        <AppEmptyState v-else-if="sections.length === 0" :icon="LayoutGridIcon" title="尚未配置首页区块" description="不配置时，首页继续展示现有 Hero 与最新文章列表。">
          <Button @click="openEditor()"><PlusIcon /> 创建第一个区块</Button>
        </AppEmptyState>
        <div v-else class="divide-y">
          <div v-for="(section, index) in sections" :key="section.id" class="flex flex-col gap-3 p-4 sm:flex-row sm:items-center">
            <div class="min-w-0 flex-1">
              <div class="flex flex-wrap items-center gap-2">
                <span class="font-medium">{{ section.title || kindLabels[section.kind as HomepageSectionKind] }}</span>
                <Badge variant="secondary">{{ kindLabels[section.kind as HomepageSectionKind] }}</Badge>
                <Badge :variant="section.enabled ? 'success' : 'outline'">{{ section.enabled ? '已启用' : '已停用' }}</Badge>
              </div>
              <p class="mt-1 text-xs text-muted-foreground">
                {{ section.subtitle || `展示 ${section.kind === 'manual_articles' ? section.article_ids.length : section.item_count} 篇文章` }}
              </p>
            </div>
            <div class="flex gap-1">
              <Button variant="ghost" size="icon-sm" :disabled="index === 0" aria-label="上移" @click="move(index, -1)"><ArrowUpIcon /></Button>
              <Button variant="ghost" size="icon-sm" :disabled="index === sections.length - 1" aria-label="下移" @click="move(index, 1)"><ArrowDownIcon /></Button>
              <Button variant="outline" size="sm" @click="openEditor(section)"><PencilIcon /> 编辑</Button>
              <Button variant="ghost" size="icon-sm" aria-label="删除区块" @click="pendingDelete = section"><Trash2Icon /></Button>
            </div>
          </div>
        </div>
      </CardContent>
    </Card>

    <Dialog v-model:open="dialogOpen">
      <DialogContent class="max-h-[90dvh] overflow-y-auto sm:max-w-2xl">
        <DialogHeader><DialogTitle>{{ editingId ? '编辑首页区块' : '新建首页区块' }}</DialogTitle></DialogHeader>
        <div class="grid gap-4 sm:grid-cols-2">
          <div class="space-y-2"><label class="text-sm font-medium">区块类型</label>
            <Select v-model="form.kind">
              <SelectTrigger><SelectValue /></SelectTrigger>
              <SelectContent><SelectItem v-for="(label, value) in kindLabels" :key="value" :value="value">{{ label }}</SelectItem></SelectContent>
            </Select>
          </div>
          <div class="space-y-2"><label class="text-sm font-medium">展示数量</label><Input v-model.number="form.item_count" type="number" min="1" max="12" /></div>
          <div class="space-y-2"><label class="text-sm font-medium">标题</label><Input v-model="form.title" maxlength="120" /></div>
          <div class="space-y-2"><label class="text-sm font-medium">副标题</label><Input v-model="form.subtitle" maxlength="300" /></div>
          <div v-if="form.kind === 'category_articles'" class="space-y-2 sm:col-span-2"><label class="text-sm font-medium">文章分类</label>
            <Select :model-value="form.category_id ? String(form.category_id) : 'none'" @update:model-value="form.category_id = $event === 'none' ? null : Number($event)">
              <SelectTrigger><SelectValue /></SelectTrigger><SelectContent><SelectItem value="none">请选择分类</SelectItem><SelectItem v-for="category in categories" :key="category.id" :value="String(category.id)">{{ category.name }}</SelectItem></SelectContent>
            </Select>
          </div>
          <div v-if="form.kind === 'manual_articles'" class="space-y-2 sm:col-span-2"><span class="text-sm font-medium">选择文章（最多 12 篇）</span>
            <div class="max-h-64 space-y-1 overflow-y-auto rounded-md border p-2">
              <label v-for="article in articles" :key="article.id" class="flex cursor-pointer items-center gap-2 rounded p-2 text-sm hover:bg-accent">
                <input v-model="form.article_ids" type="checkbox" :value="article.id" :disabled="form.article_ids.length >= 12 && !form.article_ids.includes(article.id)">
                <span class="flex-1">{{ article.title }}</span><Badge variant="outline">{{ article.status }}</Badge>
              </label>
            </div>
          </div>
          <label class="flex items-center justify-between sm:col-span-2"><span class="text-sm font-medium">启用区块</span><Switch v-model="form.enabled" /></label>
        </div>
        <DialogFooter><Button variant="outline" @click="dialogOpen = false">取消</Button><Button :disabled="saving" @click="save"><LoaderCircleIcon v-if="saving" class="animate-spin" />保存</Button></DialogFooter>
      </DialogContent>
    </Dialog>
    <AppConfirmDialog :open="pendingDelete !== null" title="删除首页区块" description="只删除首页策划配置，不会删除区块中的文章。" confirm-label="删除" destructive @update:open="(open) => { if (!open) pendingDelete = null }" @confirm="remove" />
  </BasicPage>
</template>

<route lang="yaml">
meta:
  title: 首页策划
  permission: content:manage
</route>
