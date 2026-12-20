<script setup lang="ts">
/** 主题设置弹层：颜色/圆角/布局/菜单风格与一键恢复默认。 */
import { PaintbrushIcon, RotateCcwIcon } from '@lucide/vue'
import { useColorMode } from '@vueuse/core'

import { Button } from '@/components/ui/button'
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from '@/components/ui/popover'
import { useThemeStore } from '@/stores/theme'

import ContentLayout from './content-layout.vue'
import CustomColor from './custom-color.vue'
import CustomRadius from './custom-radius.vue'
import CustomThemeTitle from './custom-theme-title.vue'
import MenuStyle from './menu-style.vue'
import ToggleColorMode from './toggle-color-mode.vue'

const themeStore = useThemeStore()
const colorMode = useColorMode()

function resetDefaults() {
  themeStore.setTheme('blue')
  themeStore.setRadius(0.5)
  themeStore.setContentLayout('centered')
  colorMode.value = 'auto'
}
</script>

<template>
  <Popover>
    <PopoverTrigger as-child>
      <Button variant="outline" size="icon-sm" aria-label="自定义外观" title="自定义外观">
        <PaintbrushIcon :stroke-width="1.75" />
      </Button>
    </PopoverTrigger>
    <PopoverContent align="end" class="w-80">
      <div class="flex items-start justify-between gap-2">
        <CustomThemeTitle />
        <Button
          variant="ghost"
          size="sm"
          class="h-7 gap-1 px-2 text-xs text-muted-foreground hover:text-foreground"
          title="恢复默认外观"
          @click="resetDefaults"
        >
          <RotateCcwIcon :stroke-width="1.75" class="size-3" />
          重置
        </Button>
      </div>
      <CustomColor />
      <CustomRadius />
      <ToggleColorMode />
      <ContentLayout />
      <MenuStyle />
    </PopoverContent>
  </Popover>
</template>
