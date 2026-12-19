<script setup lang="ts">
/** 命令面板条目（带圆角图标底托、副标题与当前态标识）。 */
import type { Component } from 'vue'

import { CheckIcon, CompassIcon, CornerDownLeftIcon } from '@lucide/vue'

import type { CommandIconTone } from './command-pages'

const props = withDefaults(defineProps<{
  name: string
  icon?: Component
  description?: string
  tone?: CommandIconTone
  active?: boolean
  activeLabel?: string
}>(), {
  tone: 'neutral',
  active: false,
})

const TONE_CLASSES: Record<CommandIconTone, string> = {
  primary: 'border-primary/20 bg-primary/10 text-primary',
  sky: 'border-sky-500/20 bg-sky-500/10 text-sky-600 dark:text-sky-400',
  emerald: 'border-emerald-500/20 bg-emerald-500/10 text-emerald-600 dark:text-emerald-400',
  amber: 'border-amber-500/20 bg-amber-500/10 text-amber-600 dark:text-amber-400',
  indigo: 'border-indigo-500/20 bg-indigo-500/10 text-indigo-600 dark:text-indigo-400',
  neutral: 'border-border/80 bg-muted/60 text-foreground/75',
}

const tileClass = computed(() => TONE_CLASSES[props.tone])
</script>

<template>
  <div class="flex w-full min-w-0 items-center gap-2.5">
    <span
      class="flex size-7 shrink-0 items-center justify-center rounded-md border transition-colors"
      :class="tileClass"
    >
      <component :is="icon" v-if="icon" :stroke-width="1.75" class="size-3.5 text-current" />
      <CompassIcon v-else :stroke-width="1.75" class="size-3.5 text-current" />
    </span>

    <div class="flex min-w-0 flex-1 items-center gap-2">
      <span class="truncate text-[13px] font-medium text-foreground">
        {{ name }}
      </span>
      <span v-if="description" class="truncate text-xs text-muted-foreground">
        {{ description }}
      </span>
    </div>

    <span v-if="active" class="ml-auto flex shrink-0 items-center gap-1 text-[11px] font-medium text-primary">
      <span v-if="activeLabel">{{ activeLabel }}</span>
      <CheckIcon :stroke-width="2" class="size-3.5 text-primary" />
    </span>
    <CornerDownLeftIcon
      v-else
      :stroke-width="1.75"
      class="ml-auto size-3.5 shrink-0 text-muted-foreground opacity-0 transition-opacity group-data-[highlighted]:opacity-100"
    />
  </div>
</template>
