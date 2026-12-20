<script setup lang="ts">
/** 空状态占位：层叠图标徽章 + 标题 + 描述 + 可选操作区。Props: title/description/icon。 */
import type { Component, HTMLAttributes } from 'vue'
import { cn } from '@/lib/utils'

const props = defineProps<{
  title: string
  description: string
  icon: Component
  class?: HTMLAttributes['class']
}>()
</script>

<template>
  <div
    data-slot="empty"
    :class="cn('flex min-h-56 flex-col items-center justify-center px-6 py-10 text-center', props.class)"
  >
    <div class="mb-4 flex size-12 items-center justify-center rounded-xl border border-border/80 bg-background text-muted-foreground shadow-xs ring-4 ring-muted/60">
      <component :is="icon" :stroke-width="1.75" class="size-5" />
    </div>
    <h3 class="text-sm font-medium">{{ title }}</h3>
    <p class="mt-1.5 max-w-sm text-xs leading-5 text-muted-foreground">{{ description }}</p>
    <div v-if="$slots.actions" class="mt-5 flex items-center gap-2">
      <slot name="actions" />
    </div>
    <div v-else-if="$slots.default" class="mt-5 flex items-center gap-2">
      <slot />
    </div>
  </div>
</template>
