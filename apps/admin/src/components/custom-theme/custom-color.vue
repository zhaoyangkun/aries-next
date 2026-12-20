<script setup lang="ts">
/** 主题色选择器：预设色板与选中态视觉反馈。 */
import { CheckIcon } from '@lucide/vue'
import { storeToRefs } from 'pinia'

import { Button } from '@/components/ui/button'
import { THEME_PRIMARY_COLORS } from '@/constants/themes'
import { useThemeStore } from '@/stores/theme'

const themeStore = useThemeStore()
const { setTheme } = themeStore
const { theme: t } = storeToRefs(themeStore)
const THEME_LABELS: Record<string, string> = {
  zinc: '锌灰',
  red: '正红',
  rose: '玫瑰',
  orange: '橙色',
  green: '翠绿',
  blue: '靛蓝',
  yellow: '琥珀',
  violet: '紫罗兰',
}
</script>

<template>
  <div class="space-y-1.5 pt-5">
    <p class="text-xs font-medium leading-none">
      主题色
    </p>
    <div class="grid grid-cols-2 gap-2 py-1.5">
      <Button
        v-for="theme in THEME_PRIMARY_COLORS" :key="theme.theme"
        variant="outline"
        class="h-8 justify-start gap-2 px-2.5"
        :class="t === theme.theme ? 'border-primary bg-primary/5 ring-1 ring-primary' : ''"
        @click="setTheme(theme.theme)"
      >
        <span
          :style="{ '--theme-primary': theme.primaryColor }"
          class="size-3 shrink-0 rounded-full bg-(--theme-primary) ring-1 ring-black/10 dark:ring-white/15"
        />
        <span class="flex-1 text-left text-xs">{{ THEME_LABELS[theme.theme] ?? theme.theme }}</span>
        <CheckIcon v-if="t === theme.theme" :stroke-width="2" class="size-3 shrink-0 text-primary" />
      </Button>
    </div>
  </div>
</template>
