<script setup lang="ts">
/** 主题切换按钮（tweakcn 主题体系）。 */
import { MonitorIcon, MoonIcon, SunIcon } from '@lucide/vue'
import { useColorMode } from '@vueuse/core'

import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'

const mode = useColorMode()
</script>

<template>
  <DropdownMenu>
    <DropdownMenuTrigger as-child>
      <Button
        variant="outline"
        size="icon-sm"
        aria-label="切换明暗主题"
        title="切换明暗主题"
      >
        <SunIcon :stroke-width="1.75" class="rotate-0 scale-100 transition-all dark:-rotate-90 dark:scale-0" />
        <MoonIcon :stroke-width="1.75" class="absolute rotate-90 scale-0 transition-all dark:rotate-0 dark:scale-100" />
        <span class="sr-only">切换明暗主题</span>
      </Button>
    </DropdownMenuTrigger>
    <DropdownMenuContent align="end">
      <DropdownMenuItem @click="mode = 'light'">
        <SunIcon :stroke-width="1.75" />
        浅色
      </DropdownMenuItem>
      <DropdownMenuItem @click="mode = 'dark'">
        <MoonIcon :stroke-width="1.75" />
        深色
      </DropdownMenuItem>
      <DropdownMenuItem @click="mode = 'auto'">
        <MonitorIcon :stroke-width="1.75" />
        跟随系统
      </DropdownMenuItem>
    </DropdownMenuContent>
  </DropdownMenu>
</template>
