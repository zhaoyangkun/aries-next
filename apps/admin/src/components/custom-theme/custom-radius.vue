<script setup lang="ts">
/** 圆角设置：预设档位写入 --radius，附直观转角示意图。 */
import { storeToRefs } from 'pinia'

import { Button } from '@/components/ui/button'
import { RADIUS } from '@/constants/themes'
import { useThemeStore } from '@/stores/theme'

const themeStore = useThemeStore()
const { setRadius } = themeStore
const { radius } = storeToRefs(themeStore)
const RADIUS_LABELS: Record<number, string> = {
  0: '直角',
  0.25: '极小',
  0.5: '适中',
  0.75: '偏大',
  1: '圆润',
}
</script>

<template>
  <div class="space-y-1.5 pt-5">
    <p class="text-xs font-medium leading-none">
      圆角
    </p>
    <div class="grid grid-cols-5 gap-1.5 py-1.5">
      <Button
        v-for="rayon in RADIUS" :key="rayon"
        variant="outline"
        class="h-9 flex-col justify-center gap-0.5 px-1"
        :class="rayon === radius ? 'border-primary bg-primary/5 ring-1 ring-primary' : ''"
        @click="setRadius(rayon)"
      >
        <span
          class="block size-2.5 border-t-2 border-l-2 border-current opacity-65"
          :style="{ borderTopLeftRadius: `${Math.min(rayon * 8, 8)}px` }"
          aria-hidden="true"
        />
        <span class="text-[11px] leading-none">{{ RADIUS_LABELS[rayon] ?? rayon }}</span>
      </Button>
    </div>
  </div>
</template>
