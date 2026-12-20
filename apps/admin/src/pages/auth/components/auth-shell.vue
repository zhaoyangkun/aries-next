<script setup lang="ts">
/** 认证页外壳：氛围背景、品牌标识、明暗切换与居中卡片容器。Props: title/description/wide。 */
import ToggleTheme from '@/components/toggle-theme.vue'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'

withDefaults(defineProps<{
  title: string
  description?: string
  wide?: boolean
}>(), {
  wide: false,
  description: '',
})
</script>

<template>
  <div class="relative flex min-h-screen items-center justify-center overflow-hidden bg-background p-4">
    <!-- 主题自适应氛围背景：柔和主色径向微光 + 渐变消隐细点阵 -->
    <div
      class="pointer-events-none absolute inset-0"
      aria-hidden="true"
      style="background: radial-gradient(60% 45% at 50% 0%, color-mix(in oklch, var(--primary) 12%, transparent) 0%, transparent 72%);"
    />
    <div
      class="pointer-events-none absolute inset-0 opacity-[0.4] dark:opacity-[0.22]"
      aria-hidden="true"
      style="
        background-image: radial-gradient(color-mix(in oklch, var(--muted-foreground) 42%, transparent) 1px, transparent 1px);
        background-size: 22px 22px;
        mask-image: radial-gradient(70% 60% at 50% 42%, black 15%, transparent 80%);
      "
    />

    <div class="absolute top-4 right-4 z-10">
      <ToggleTheme />
    </div>

    <main class="relative z-10 flex w-full flex-col items-center gap-6" :class="wide ? 'max-w-lg' : 'max-w-sm'">
      <div class="flex items-center gap-2.5">
        <span class="flex size-9 items-center justify-center rounded-xl bg-gradient-to-br from-primary to-primary/80 text-sm font-bold text-primary-foreground shadow-sm ring-1 ring-primary/25">
          A
        </span>
        <div class="leading-tight">
          <p class="text-sm font-semibold tracking-tight">Aries 管理后台</p>
          <p class="text-[11px] text-muted-foreground">Content Management</p>
        </div>
      </div>
      <Card class="w-full border-border/70 bg-card/95 shadow-lg shadow-black/[0.04] backdrop-blur-sm dark:shadow-black/30">
        <CardHeader class="text-center">
          <CardTitle class="text-xl font-semibold tracking-tight">{{ title }}</CardTitle>
          <CardDescription v-if="description" class="text-sm leading-6">
            {{ description }}
          </CardDescription>
        </CardHeader>
        <CardContent>
          <slot />
        </CardContent>
      </Card>
      <p class="text-center text-xs text-muted-foreground/80">Aries Next</p>
    </main>
  </div>
</template>
