import {
  columnVisibilityFeature,
  rowSelectionFeature,
  tableFeatures,
  type ColumnDef,
  type RowData,
  type Table,
} from '@tanstack/vue-table'

/** 后台数据表自定义列元信息：表头排序按钮、样式、列显隐名称与骨架样式。 */
export interface AppColumnMeta {
  /** 表头渲染为排序按钮，点击通过 update:sort 事件交给父级走后端排序。 */
  sortable?: boolean
  headerClass?: string
  cellClass?: string
  /** 列显示控制里展示的名称；缺省用列 id。 */
  toggleLabel?: string
  /** 骨架屏占位条样式（如宽度/圆角/对齐），缺省用通用占位条。 */
  skeletonClass?: string
}

/** 列表排序与分页由后端完成（manual 模式），TanStack Table v9 在这里仅启用行选择与列显隐。 */
export const appTableFeatures = tableFeatures({
  rowSelectionFeature,
  columnVisibilityFeature,
  columnMeta: {} as AppColumnMeta,
})

/** 后台数据表统一 Feature 集合类型。 */
export type AppTableFeatures = typeof appTableFeatures
/** 后台数据表列定义类型别名，内置自定义 `AppColumnMeta` 与启用的 Feature 集合。 */
export type AppColumnDef<TData extends RowData, TValue = unknown> = ColumnDef<
  AppTableFeatures,
  TData,
  TValue
>
/** 后台数据表实例类型别名。 */
export type AppTable<TData extends RowData> = Table<AppTableFeatures, TData>
