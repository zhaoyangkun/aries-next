<script setup lang="ts">
/** 页头布局：标题/面包屑区与右侧操作区插槽。Props 见 LayoutHeaderProps。 */
import { cn } from '@/lib/utils'

import type { LayoutHeaderProps } from './types'

defineProps<LayoutHeaderProps>()
</script>

<template>
  <header
    :class="cn(
      'flex flex-col md:flex-row gap-2 justify-between py-2',
      sticky ? 'sticky top-14 z-10 border-b bg-background/95 backdrop-blur' : '',
    )"
  >
    <div>
      <h1 class="text-2xl font-bold">
        {{ title }}
      </h1>
      <p v-if="description" class="text-muted-foreground">
        {{ description }}
      </p>
    </div>

    <aside class="flex items-center gap-2 flex-wrap">
      <slot name="actions" />
    </aside>
  </header>
</template>
