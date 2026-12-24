<script setup lang="ts" generic="TData extends RowData">
/** 数据表：列定义渲染、排序、逐列骨架加载、错误重试与空态（泛型 TData）。 */
import { computed, h, ref, watch } from 'vue'
import {
  FlexRender,
  useTable,
  type ColumnVisibilityState,
  type RowData,
  type RowSelectionState,
} from '@tanstack/vue-table'
import {
  AlertCircleIcon,
  ArrowDownIcon,
  ArrowUpDownIcon,
  ArrowUpIcon,
  FileQuestionIcon,
  RefreshCwIcon,
} from '@lucide/vue'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Skeleton } from '@/components/ui/skeleton'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import AppEmptyState from '../AppEmptyState.vue'
import { appTableFeatures, type AppColumnDef } from './types'

const props = withDefaults(
  defineProps<{
    data: TData[]
    columns: AppColumnDef<TData>[]
    loading?: boolean
    error?: string
    /** 当前排序字段与方向（后端排序）；表头点击通过 update:sort 通知父级。 */
    sortField?: string
    sortOrder?: 'asc' | 'desc'
    /** 行选择状态（Record<rowKey, true>），配合 update:selection 支持 v-model:selection。 */
    selection?: RowSelectionState
    selectable?: boolean
    /** 行可点击时打开，统一行 hover/cursor 语义；点击通过 row-click 抛出。 */
    clickable?: boolean
    /** 行唯一标识；行选择状态以它为 key。 */
    rowKey?: (row: TData) => string | number
    emptyTitle?: string
    emptyDescription?: string
    emptyIcon?: typeof FileQuestionIcon
    /** 排序模式：整行可拖拽（仅建议排序场景开启，会禁用行内文本选择），事件经 row-drag* 透传父级。 */
    rowDraggable?: boolean
    /** 附加行 class（如拖拽高亮），由父级按行数据返回。 */
    rowClass?: (row: TData) => string
    /** 列显隐持久化键（写入 localStorage `aries:table-cols:<key>`）。 */
    storageKey?: string
    /** 紧凑密度（适合日志/监控等高频浏览表格）。 */
    dense?: boolean
    /** 表头吸顶（适合限高可滚动表格）。 */
    stickyHeader?: boolean
    /** 首次加载时渲染的骨架行数。 */
    skeletonRows?: number
  }>(),
  {
    loading: false,
    error: '',
    sortOrder: 'desc',
    selectable: false,
    clickable: false,
    rowDraggable: false,
    dense: false,
    stickyHeader: false,
    skeletonRows: 5,
  },
)

const emit = defineEmits<{
  'update:sort': [field: string]
  'update:selection': [selection: RowSelectionState]
  'row-click': [row: TData]
  'row-dragstart': [row: TData, event: DragEvent]
  'row-dragover': [row: TData, event: DragEvent]
  'row-drop': [row: TData, event: DragEvent]
  'row-dragend': [event: DragEvent]
  retry: []
}>()

function readStoredVisibility(key?: string): ColumnVisibilityState {
  if (!key || typeof localStorage === 'undefined') return {}
  try {
    const raw = localStorage.getItem(`aries:table-cols:${key}`)
    if (!raw) return {}
    const parsed = JSON.parse(raw)
    return parsed && typeof parsed === 'object' ? (parsed as ColumnVisibilityState) : {}
  } catch {
    return {}
  }
}

const columnVisibility = ref<ColumnVisibilityState>(readStoredVisibility(props.storageKey))

watch(
  columnVisibility,
  (value) => {
    if (!props.storageKey || typeof localStorage === 'undefined') return
    try {
      localStorage.setItem(`aries:table-cols:${props.storageKey}`, JSON.stringify(value))
    } catch {
      // 隐私模式或配额不足时静默忽略。
    }
  },
  { deep: true },
)

const selectionColumn: AppColumnDef<TData> = {
  id: '__selection',
  enableHiding: false,
  meta: { headerClass: 'w-11', cellClass: 'w-11', skeletonClass: 'size-4 rounded-[4px]' },
  header: ({ table }) =>
    h(Checkbox, {
      'modelValue': table.getIsAllPageRowsSelected()
        ? true
        : table.getIsSomePageRowsSelected()
          ? 'indeterminate'
          : false,
      'onUpdate:modelValue': (value: boolean | 'indeterminate') =>
        table.toggleAllPageRowsSelected(value === true),
      'aria-label': '全选当前页',
      'onClick': (event: Event) => event.stopPropagation(),
    }),
  cell: ({ row }) =>
    h(Checkbox, {
      'modelValue': row.getIsSelected(),
      'onUpdate:modelValue': (value: boolean | 'indeterminate') => row.toggleSelected(value === true),
      'aria-label': '选择该行',
      'onClick': (event: Event) => event.stopPropagation(),
    }),
}

const tableColumns = computed(() =>
  props.selectable ? [selectionColumn, ...props.columns] : props.columns,
)

const table = useTable({
  features: appTableFeatures,
  get data() {
    return props.data
  },
  get columns() {
    return tableColumns.value
  },
  state: {
    get rowSelection() {
      return props.selection ?? {}
    },
    get columnVisibility() {
      return columnVisibility.value
    },
  },
  get enableRowSelection() {
    return props.selectable
  },
  getRowId: (row: TData, index: number) => (props.rowKey ? String(props.rowKey(row)) : String(index)),
  onRowSelectionChange: (updater) => {
    const next =
      typeof updater === 'function' ? updater(props.selection ?? {}) : updater
    emit('update:selection', next)
  },
  onColumnVisibilityChange: (updater) => {
    columnVisibility.value =
      typeof updater === 'function' ? updater(columnVisibility.value) : updater
  },
})

// 同字段再次点击交给父级翻转方向，父级决定 asc/desc 规则。
function toggleSort(field: string) {
  emit('update:sort', field)
}

function ariaSortFor(columnId: string, sortable?: boolean): 'ascending' | 'descending' | 'none' | undefined {
  if (!sortable) return undefined
  if (props.sortField !== columnId) return 'none'
  return props.sortOrder === 'asc' ? 'ascending' : 'descending'
}

const headerGroups = computed(() => table.getHeaderGroups())
const visibleColumns = computed(() => table.getVisibleLeafColumns())
const rows = computed(() => table.getRowModel().rows)
const columnCount = computed(() => visibleColumns.value.length || 1)
const isRefreshing = computed(() => props.loading && props.data.length > 0)

defineExpose({ table })
</script>

<template>
  <div class="relative">
    <!-- 翻页/筛选刷新态的细进度条，不引发表格闪烁或高度跳动。 -->
    <div
      v-if="isRefreshing"
      aria-hidden="true"
      class="pointer-events-none absolute inset-x-0 top-0 z-20 h-0.5 overflow-hidden bg-primary/15"
    >
      <div class="h-full w-1/3 animate-pulse rounded-full bg-primary/70" />
    </div>

    <Table>
      <TableHeader :class="stickyHeader ? 'sticky top-0 z-10 bg-muted/85 backdrop-blur-sm' : undefined">
        <TableRow v-for="headerGroup in headerGroups" :key="headerGroup.id" class="hover:bg-transparent">
          <TableHead
            v-for="header in headerGroup.headers"
            :key="header.id"
            :aria-sort="ariaSortFor(header.column.id, header.column.columnDef.meta?.sortable)"
            :class="[dense ? 'h-9' : undefined, header.column.columnDef.meta?.headerClass]"
          >
            <template v-if="!header.isPlaceholder">
              <button
                v-if="header.column.columnDef.meta?.sortable"
                type="button"
                class="-mx-1.5 inline-flex items-center gap-1 rounded px-1.5 py-0.5 transition-colors hover:bg-muted hover:text-foreground"
                :class="sortField === header.column.id ? 'text-foreground' : undefined"
                :aria-label="`按${header.column.columnDef.meta?.toggleLabel ?? header.column.id}排序`"
                @click="toggleSort(header.column.id)"
              >
                <FlexRender :render="header.column.columnDef.header" :props="header.getContext()" />
                <ArrowUpIcon v-if="sortField === header.column.id && sortOrder === 'asc'" class="size-3.5 text-primary" />
                <ArrowDownIcon v-else-if="sortField === header.column.id && sortOrder === 'desc'" class="size-3.5 text-primary" />
                <ArrowUpDownIcon v-else class="size-3.5 text-muted-foreground/50" />
              </button>
              <FlexRender v-else :render="header.column.columnDef.header" :props="header.getContext()" />
            </template>
          </TableHead>
        </TableRow>
      </TableHeader>
      <TableBody :class="isRefreshing ? 'pointer-events-none opacity-60 transition-opacity duration-150' : undefined">
        <template v-if="loading && data.length === 0">
          <TableRow v-for="rowIndex in skeletonRows" :key="rowIndex" aria-hidden="true" class="hover:bg-transparent">
            <TableCell
              v-for="column in visibleColumns"
              :key="column.id"
              :class="[dense ? 'py-2' : undefined, column.columnDef.meta?.cellClass]"
            >
              <Skeleton :class="column.columnDef.meta?.skeletonClass ?? 'h-4 w-3/4 max-w-44'" />
            </TableCell>
          </TableRow>
        </template>
        <TableRow v-else-if="error" class="hover:bg-transparent">
          <TableCell :colspan="columnCount" class="h-52 text-center">
            <div class="mx-auto flex max-w-sm flex-col items-center gap-2.5">
              <div class="flex size-10 items-center justify-center rounded-full bg-destructive/10 text-destructive">
                <AlertCircleIcon class="size-5" />
              </div>
              <p class="text-sm font-medium text-foreground">{{ error }}</p>
              <Button variant="outline" size="sm" @click="emit('retry')">
                <RefreshCwIcon class="size-3.5" />
                重试
              </Button>
            </div>
          </TableCell>
        </TableRow>
        <template v-else-if="rows.length">
          <TableRow
            v-for="row in rows"
            :key="row.id"
            :data-state="row.getIsSelected() ? 'selected' : undefined"
            :class="[
              clickable ? 'cursor-pointer' : '',
              rowClass?.(row.original) ?? '',
            ]"
            :draggable="rowDraggable || undefined"
            @click="clickable && emit('row-click', row.original)"
            @dragstart="rowDraggable && emit('row-dragstart', row.original, $event)"
            @dragover="rowDraggable && emit('row-dragover', row.original, $event)"
            @drop="rowDraggable && emit('row-drop', row.original, $event)"
            @dragend="rowDraggable && emit('row-dragend', $event)"
          >
            <TableCell
              v-for="cell in row.getVisibleCells()"
              :key="cell.id"
              :class="[dense ? 'py-2' : undefined, cell.column.columnDef.meta?.cellClass]"
            >
              <slot :name="`cell-${cell.column.id}`" :row="row.original" :value="cell.getValue()" :index="row.index">
                <FlexRender :render="cell.column.columnDef.cell" :props="cell.getContext()" />
              </slot>
            </TableCell>
          </TableRow>
        </template>
        <TableRow v-else class="hover:bg-transparent">
          <TableCell :colspan="columnCount" class="p-0">
            <slot name="empty">
              <AppEmptyState
                :title="emptyTitle ?? '暂无数据'"
                :description="emptyDescription ?? '调整筛选条件，或稍后再试。'"
                :icon="emptyIcon ?? FileQuestionIcon"
                class="min-h-56"
              >
                <template v-if="$slots['empty-actions']" #actions>
                  <slot name="empty-actions" />
                </template>
              </AppEmptyState>
            </slot>
          </TableCell>
        </TableRow>
      </TableBody>
    </Table>
  </div>
</template>
