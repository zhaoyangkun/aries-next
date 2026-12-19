<script setup lang="ts">
/** 命令面板「外观主题」分组：切换浅色/深色/跟随系统并标识当前选项。 */
import type { BasicColorSchema } from '@vueuse/core'
import type { Component } from 'vue'

import { MonitorIcon, MoonIcon, SunIcon } from '@lucide/vue'
import { useColorMode } from '@vueuse/core'

import { CommandGroup, CommandItem } from '@/components/ui/command'

import type { CommandIconTone } from './command-pages'

import CommandItemHasIcon from './command-item-has-icon.vue'

const emit = defineEmits<{
  select: []
}>()

const mode = useColorMode()
const colorModeStore = mode.store

const themeOptions: Array<{
  value: BasicColorSchema
  name: string
  description: string
  searchValue: string
  icon: Component
  tone: CommandIconTone
}> = [
  {
    value: 'light',
    name: '浅色',
    description: '明亮清爽界面',
    searchValue: 'light 浅色 亮色 主题 外观',
    icon: SunIcon,
    tone: 'amber',
  },
  {
    value: 'dark',
    name: '深色',
    description: '低眩光暗色界面',
    searchValue: 'dark 深色 暗色 夜间 主题 外观',
    icon: MoonIcon,
    tone: 'indigo',
  },
  {
    value: 'auto',
    name: '跟随系统',
    description: '自动同步系统外观',
    searchValue: 'system auto 跟随系统 自动 主题 外观',
    icon: MonitorIcon,
    tone: 'neutral',
  },
]

function selectTheme(value: BasicColorSchema) {
  mode.value = value
  emit('select')
}
</script>

<template>
  <CommandGroup heading="外观主题">
    <CommandItem
      v-for="option in themeOptions"
      :key="option.value"
      :value="option.searchValue"
      @select="selectTheme(option.value)"
    >
      <CommandItemHasIcon
        :name="option.name"
        :icon="option.icon"
        :description="option.description"
        :tone="option.tone"
        :active="colorModeStore === option.value"
      />
    </CommandItem>
  </CommandGroup>
</template>
