<script setup lang="ts">
/** 分类管理页：文章分类的增删改。 */
import { computed, onMounted, ref, watch } from 'vue'
import type { ColumnDef } from '@tanstack/vue-table'
import {
  EllipsisIcon,
  FolderTreeIcon,
  PencilIcon,
  PlusIcon,
  SearchIcon,
  Trash2Icon,
} from '@lucide/vue'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardFooter, CardHeader } from '@/components/ui/card'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { useDebouncedWatch } from '@/composables/use-debounced-watch'
import { articlesApi, type ArticleCategory } from '@/modules/articles/api/articles'
import { getApiError } from '@/shared/api/client'
import { toast } from 'vue-sonner'
import { BasicPage } from '@/components/global-layout'
import AppConfirmDialog from '@/shared/components/AppConfirmDialog.vue'
import { AppDataTable, AppDataTablePagination } from '@/shared/components/data-table'

const categoryColumns: ColumnDef<ArticleCategory, unknown>[] = [
  { id: 'name', header: '名称', meta: { cellClass: 'font-medium', skeletonClass: 'h-4 w-32' } },
  { id: 'slug', header: 'Slug', meta: { headerClass: 'w-48', skeletonClass: 'h-5 w-24 rounded-full' } },
  { id: 'description', header: '描述', meta: { cellClass: 'max-w-xs text-muted-foreground', skeletonClass: 'h-4 w-48' } },
  { id: 'actions', header: '操作', meta: { headerClass: 'w-16 text-right', cellClass: 'text-right', skeletonClass: 'ml-auto size-7 rounded-md' } },
]

const categories = ref<ArticleCategory[]>([])
const total = ref(0)
const page = ref(1)
const pageSize = ref(20)
const keyword = ref('')
const hasActiveFilter = computed(() => keyword.value.trim().length > 0)
const loading = ref(true)
const error = ref('')

// 创建/编辑 Dialog 状态
const dialogOpen = ref(false)
const editing = ref<ArticleCategory | null>(null)
const formName = ref('')
const formSlug = ref('')
const saving = ref(false)
const formError = ref('')

// 删除确认状态
const deleteConfirmOpen = ref(false)
const pendingDelete = ref<ArticleCategory | null>(null)
const deleting = ref(false)

async function loadCategories() {
  loading.value = true
  error.value = ''
  try {
    const result = await articlesApi.listCategories({
      page: page.value,
      page_size: pageSize.value,
      keyword: keyword.value.trim() || undefined,
    })
    categories.value = result.items
    total.value = result.total
  }
  catch (e) {
    error.value = getApiError(e, '加载分类失败')
  }
  finally {
    loading.value = false
  }
}

function openCreate() {
  editing.value = null
  formName.value = ''
  formSlug.value = ''
  formError.value = ''
  dialogOpen.value = true
}

function openEdit(category: ArticleCategory) {
  editing.value = category
  formName.value = category.name
  formSlug.value = category.slug
  formError.value = ''
  dialogOpen.value = true
}

function handleDialogClose(open: boolean) {
  if (!saving.value) dialogOpen.value = open
}

async function handleSave() {
  const name = formName.value.trim()
  if (!name) {
    formError.value = '分类名称不能为空'
    return
  }
  saving.value = true
  formError.value = ''
  try {
    if (editing.value) {
      await articlesApi.updateCategory(editing.value.id, {
        name,
        slug: formSlug.value.trim() || undefined,
      })
    }
    else {
      await articlesApi.createCategory(name)
    }
    dialogOpen.value = false
    toast.success(editing.value ? '分类已更新' : '分类已创建')
    await loadCategories()
  }
  catch (e) {
    formError.value = getApiError(e, '保存失败')
  }
  finally {
    saving.value = false
  }
}

function confirmDelete(category: ArticleCategory) {
  pendingDelete.value = category
  deleteConfirmOpen.value = true
}

async function handleDelete() {
  if (!pendingDelete.value) return
  deleting.value = true
  try {
    await articlesApi.deleteCategory(pendingDelete.value.id)
    deleteConfirmOpen.value = false
    pendingDelete.value = null
    toast.success('分类已删除')
    if (categories.value.length === 1 && page.value > 1) {
      page.value -= 1
      return
    }
    await loadCategories()
  }
  catch (e) {
    toast.error(getApiError(e, '删除失败'))
  }
  finally {
    deleting.value = false
  }
}

useDebouncedWatch(keyword, () => {
  if (page.value !== 1) page.value = 1
  else loadCategories()
}, 250)

watch([page, pageSize], ([_currentPage, currentSize], [_previousPage, previousSize]) => {
  if (currentSize !== previousSize && page.value !== 1) {
    page.value = 1
    return
  }
  loadCategories()
})

onMounted(loadCategories)
</script>

<template>
  <BasicPage title="分类管理" description="管理文章分类，支持创建、编辑和删除。">
    <template #actions>
      <Button @click="openCreate">
        <PlusIcon class="size-4" />
        新增分类
      </Button>
    </template>

    <Card class="gap-0 overflow-hidden py-0 shadow-none">
      <CardHeader class="gap-3 border-b p-3 sm:p-4">
        <div class="flex flex-wrap items-center gap-2">
          <div class="relative w-full sm:w-72">
            <SearchIcon class="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" />
            <Input
              v-model="keyword"
              type="search"
              placeholder="搜索分类名称或 Slug…"
              aria-label="搜索分类"
              class="h-9 pl-8"
            />
          </div>
          <Button v-if="hasActiveFilter" variant="ghost" size="sm" @click="keyword = ''">
            清除筛选
          </Button>
        </div>
      </CardHeader>
      <CardContent class="p-0">
        <AppDataTable
          :data="categories"
          :columns="categoryColumns"
          :loading="loading"
          :error="error"
          :row-key="(category: ArticleCategory) => category.id"
          :empty-icon="FolderTreeIcon"
          :empty-title="hasActiveFilter ? '没有匹配的分类' : '暂无分类'"
          :empty-description="hasActiveFilter ? '尝试更换关键词或清除筛选条件。' : '点击「新增分类」创建第一个分类。'"
          @retry="loadCategories"
        >
          <template #cell-name="{ row }">
            <div class="flex items-center gap-2">
              <FolderTreeIcon class="size-4 text-muted-foreground" />
              <span>{{ row.name }}</span>
            </div>
          </template>
          <template #cell-slug="{ row }">
            <Badge variant="outline">{{ row.slug }}</Badge>
          </template>
          <template #cell-description="{ row }">
            <span class="block truncate">{{ row.description || '—' }}</span>
          </template>
          <template #cell-actions="{ row }">
            <DropdownMenu>
              <DropdownMenuTrigger as-child>
                <Button variant="ghost" size="icon-sm" :aria-label="`操作分类：${row.name}`">
                  <EllipsisIcon class="size-4" />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                <DropdownMenuItem @click="openEdit(row)">
                  <PencilIcon class="size-4" />
                  编辑
                </DropdownMenuItem>
                <DropdownMenuItem
                  class="text-destructive focus:text-destructive"
                  @click="confirmDelete(row)"
                >
                  <Trash2Icon class="size-4" />
                  删除
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          </template>
          <template v-if="!hasActiveFilter" #empty-actions>
            <Button variant="outline" @click="openCreate">
              <PlusIcon class="size-4" />
              新增分类
            </Button>
          </template>
        </AppDataTable>
      </CardContent>
      <CardFooter class="h-auto border-t px-4 py-3">
        <AppDataTablePagination
          v-model:page="page"
          v-model:page-size="pageSize"
          :total="total"
          :loading="loading"
          unit="个分类"
        />
      </CardFooter>
    </Card>

    <!-- 创建/编辑 Dialog -->
    <Dialog :open="dialogOpen" @update:open="handleDialogClose">
      <DialogContent class="max-w-md">
        <DialogHeader>
          <DialogTitle>{{ editing ? '编辑分类' : '新增分类' }}</DialogTitle>
          <DialogDescription>
            {{ editing ? '修改分类名称和 Slug。' : '创建一个新的文章分类。' }}
          </DialogDescription>
        </DialogHeader>

        <div class="grid gap-4 py-4">
          <div class="grid gap-2">
            <Label for="cat-name">名称</Label>
            <Input id="cat-name" v-model="formName" placeholder="分类名称" maxlength="100" />
          </div>
          <div class="grid gap-2">
            <Label for="cat-slug">
              Slug
              <span class="text-xs text-muted-foreground">（留空则自动生成）</span>
            </Label>
            <Input id="cat-slug" v-model="formSlug" placeholder="category-slug" maxlength="160" />
          </div>
          <p v-if="formError" class="text-sm text-destructive">{{ formError }}</p>
        </div>

        <DialogFooter>
          <Button variant="outline" :disabled="saving" @click="dialogOpen = false">取消</Button>
          <Button :disabled="saving" @click="handleSave">
            {{ saving ? '保存中…' : '保存' }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <!-- 删除确认 Dialog -->
    <AppConfirmDialog
      v-model:open="deleteConfirmOpen"
      title="删除分类"
      :description="`确定要删除分类「${pendingDelete?.name}」吗？已关联的文章不会被删除。`"
      confirm-label="删除"
      destructive
      :busy="deleting"
      @confirm="handleDelete"
    />
  </BasicPage>
</template>
