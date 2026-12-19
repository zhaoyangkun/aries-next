<script setup lang="ts">
/** 侧边栏菜单风格切换（collapsible/vercel）。 */
import { ChevronRightIcon, LayoutListIcon } from '@lucide/vue'
import { storeToRefs } from 'pinia'

import type { NavigationMode } from '@/stores/sidebar-config'

import { Button } from '@/components/ui/button'
import { useSidebarConfigStore } from '@/stores/sidebar-config'

const sidebarConfigStore = useSidebarConfigStore()
const { navigationMode } = storeToRefs(sidebarConfigStore)

const menuStyles: Array<{
  value: NavigationMode
  label: string
  icon: any
  description: string
}> = [
  {
    value: 'collapsible',
    label: '折叠菜单',
    icon: LayoutListIcon,
    description: '传统可展开折叠侧边栏菜单',
  },
  {
    value: 'vercel',
    label: '层级跳转',
    icon: ChevronRightIcon,
    description: '点击进入下一级菜单视图',
  },
]

function handleMenuStyleChange(style: NavigationMode) {
  sidebarConfigStore.setNavigationMode(style)
}
</script>

<template>
  <div class="space-y-1.5 pt-5">
    <p class="text-xs font-medium leading-none">
      菜单风格
    </p>
    <div class="grid grid-cols-2 gap-2 py-1.5">
      <Button
        v-for="style in menuStyles"
        :key="style.value"
        variant="outline"
        class="justify-center h-8 px-3"
        :class="navigationMode === style.value ? 'border-primary ring-1 ring-primary' : ''"
        :title="style.description"
        @click="handleMenuStyleChange(style.value)"
      >
        <component :is="style.icon" class="w-4 h-4" />
        <span class="text-xs">{{ style.label }}</span>
      </Button>
    </div>
  </div>
</template>
