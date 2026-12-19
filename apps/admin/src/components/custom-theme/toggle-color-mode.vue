<script setup lang="ts">
/** 明暗模式切换按钮。 */
import type { BasicColorSchema } from '@vueuse/core'
import type { Component } from 'vue'

import { MonitorIcon, MoonIcon, SunIcon } from '@lucide/vue'
import { useColorMode } from '@vueuse/core'

import { Button } from '@/components/ui/button'

const mode = useColorMode()
const colorModeStore = mode.store

const colorModes: {
  colorMode: BasicColorSchema
  label: string
  icon: Component
}[] = [
  { colorMode: 'light', label: '浅色', icon: SunIcon },
  { colorMode: 'dark', label: '深色', icon: MoonIcon },
  { colorMode: 'auto', label: '系统', icon: MonitorIcon },
]

function setColorMode(colorMode: BasicColorSchema) {
  mode.value = colorMode
}
</script>

<template>
  <div class="space-y-1.5 pt-5">
    <p class="text-xs font-medium leading-none">
      明暗模式
    </p>
    <div class="grid grid-cols-3 gap-2 py-1.5">
      <Button
        v-for="item in colorModes" :key="item.colorMode"
        variant="outline"
        class="justify-center items-center h-8 px-3"
        :class="item.colorMode === colorModeStore ? 'border-primary ring-1 ring-primary' : ''"
        @click="setColorMode(item.colorMode)"
      >
        <component :is="item.icon" :stroke-width="1.75" />
        <span class="text-xs">{{ item.label }}</span>
      </Button>
    </div>
  </div>
</template>
