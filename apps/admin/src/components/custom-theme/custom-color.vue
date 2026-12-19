<script setup lang="ts">
/** 主题色选择器：预设色板与自定义色值。 */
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
        class="justify-center h-8 px-3"
        :class="t === theme.theme ? 'border-primary ring-1 ring-primary' : ''"
        @click="setTheme(theme.theme)"
      >
        <span
          :style="{
            '--theme-primary': theme.primaryColor,
          }"
          class="size-2 rounded-full bg-(--theme-primary)"
        />
        <span class="text-xs">{{ THEME_LABELS[theme.theme] ?? theme.theme }}</span>
      </Button>
    </div>
  </div>
</template>
