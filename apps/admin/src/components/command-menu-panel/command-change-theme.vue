<script setup lang="ts">
/** 命令面板「切换主题」项：循环切换浅色/深色/跟随系统。 */
import { MoonIcon, SunIcon, SunMoonIcon } from '@lucide/vue'
import { useColorMode } from '@vueuse/core'

import { CommandGroup, CommandItem } from '@/components/ui/command'

import CommandItemHasIcon from './command-item-has-icon.vue'

defineEmits<{
  click: []
}>()

const mode = useColorMode()
</script>

<template>
  <CommandGroup heading="外观主题">
    <CommandItem value="light 浅色" @click="mode = 'light', $emit('click')">
      <CommandItemHasIcon name="浅色" :icon="SunIcon" />
    </CommandItem>
    <CommandItem value="dark 深色" @click="mode = 'dark', $emit('click')">
      <CommandItemHasIcon name="深色" :icon="MoonIcon" />
    </CommandItem>
    <CommandItem value="system auto 跟随系统" @click="mode = 'auto', $emit('click')">
      <CommandItemHasIcon name="跟随系统" :icon="SunMoonIcon" />
    </CommandItem>
  </CommandGroup>
</template>
