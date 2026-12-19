<script setup lang="ts">
/** 命令面板「跳转到页面」分组：按模块分组并按权限过滤可跳转页面。 */
import { CommandGroup, CommandItem } from '@/components/ui/command'
import { navData } from '@/constants/sidebar-data'
import { useSessionStore } from '@/modules/auth/stores/session'

import CommandItemHasIcon from './command-item-has-icon.vue'
import { buildCommandPageGroups, normalizeCommandPath } from './command-pages'

const emit = defineEmits<{
  select: []
}>()

const session = useSessionStore()
const router = useRouter()
const route = useRoute()

// 与侧边栏同一数据源；按权限过滤，外部链接不进命令面板。
const groups = computed(() =>
  buildCommandPageGroups(navData, permission => !permission || session.hasPermission(permission)),
)

const currentPath = computed(() => normalizeCommandPath(route.path))

function isCurrentRoute(url: string): boolean {
  return currentPath.value === normalizeCommandPath(url)
}

function handleSelect(url: string) {
  emit('select')
  if (normalizeCommandPath(route.path) !== normalizeCommandPath(url)) {
    router.push(url)
  }
}
</script>

<template>
  <CommandGroup v-for="group in groups" :key="group.title" :heading="group.title">
    <CommandItem
      v-for="command in group.items"
      :key="command.url"
      :value="command.searchValue"
      @select="handleSelect(command.url)"
    >
      <CommandItemHasIcon
        :name="command.title"
        :icon="command.icon"
        :description="command.parentTitle"
        :tone="command.tone"
        :active="isCurrentRoute(command.url)"
        active-label="当前"
      />
    </CommandItem>
  </CommandGroup>
</template>
