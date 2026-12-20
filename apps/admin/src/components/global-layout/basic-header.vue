<script setup lang="ts">
/** 页头布局：标题/描述区与右侧操作区插槽。Props 见 LayoutHeaderProps。 */
import { cn } from '@/lib/utils'

import type { LayoutHeaderProps } from './types'

defineProps<LayoutHeaderProps>()
</script>

<template>
  <!-- 吸顶时用 -mx-4 px-4 抵消外层 <main class="p-4"> 左右留白，避免滚动内容从页头两侧缝隙漏出 -->
  <header
    :class="cn(
      'flex flex-col justify-between gap-3 py-2 md:flex-row md:items-center',
      sticky
        ? 'sticky top-14 z-10 -mx-4 border-b border-border/80 bg-background/90 px-4 py-3 backdrop-blur-md supports-[backdrop-filter]:bg-background/80'
        : '',
    )"
  >
    <div class="min-w-0">
      <h1 class="truncate text-xl font-semibold tracking-tight sm:text-2xl">
        {{ title }}
      </h1>
      <p v-if="description" class="mt-0.5 text-sm text-muted-foreground">
        {{ description }}
      </p>
    </div>

    <aside class="flex shrink-0 flex-wrap items-center gap-2">
      <slot name="actions" />
    </aside>
  </header>
</template>
