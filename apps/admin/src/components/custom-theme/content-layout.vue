<script setup lang="ts">
/** 主题设置「内容布局」选择。 */
import { storeToRefs } from 'pinia'

import { Button } from '@/components/ui/button'
import { CONTENT_LAYOUTS } from '@/constants/themes'
import { useThemeStore } from '@/stores/theme'

const themeStore = useThemeStore()
const { setContentLayout } = themeStore
const { contentLayout } = storeToRefs(themeStore)
</script>

<template>
  <div class="space-y-1.5 pt-5">
    <p class="text-xs font-medium leading-none">
      内容布局
    </p>
    <div class="grid grid-cols-2 gap-2 py-1.5">
      <Button
        v-for="layout in CONTENT_LAYOUTS" :key="layout.label"
        variant="outline"
        class="justify-center h-8 px-3"
        :class="contentLayout === layout.value ? 'border-primary ring-1 ring-primary' : ''"
        @click="setContentLayout(layout.value)"
      >
        <component :is="layout.icon" />
        <span class="text-xs">{{ layout.label }}</span>
      </Button>
    </div>
  </div>
</template>
