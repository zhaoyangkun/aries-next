<script setup lang="ts">
/** 表单字段下方的提示/错误文案；variant="alert" 时渲染为带边框的表单级提示框。Props: id/message/error/variant。 */
import { CircleAlertIcon, InfoIcon } from '@lucide/vue'

withDefaults(
  defineProps<{
    id?: string
    message?: string
    error?: boolean
    variant?: 'inline' | 'alert'
  }>(),
  {
    id: undefined,
    message: '',
    error: false,
    variant: 'inline',
  },
)
</script>

<template>
  <p
    v-if="message"
    :id="id"
    :role="error ? 'alert' : undefined"
    :class="[
      'flex items-start gap-2 text-xs leading-5',
      variant === 'alert'
        ? error
          ? 'rounded-lg border border-destructive/25 bg-destructive/8 px-3.5 py-2.5 font-medium text-destructive dark:border-destructive/35 dark:bg-destructive/12'
          : 'rounded-lg border border-border bg-muted/60 px-3.5 py-2.5 text-muted-foreground'
        : error
          ? 'font-medium text-destructive'
          : 'text-muted-foreground',
    ]"
  >
    <CircleAlertIcon v-if="error" class="mt-0.5 size-3.5 shrink-0" />
    <InfoIcon v-else-if="variant === 'alert'" class="mt-0.5 size-3.5 shrink-0" />
    <span>{{ message }}</span>
  </p>
</template>
