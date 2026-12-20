<script setup lang="ts">
/** 错误页展示组件：状态码、副标题、说明文案与快捷返回操作。Props: code/subtitle/error。 */
import { ArrowLeftIcon, HomeIcon } from '@lucide/vue'
import { Button } from '@/components/ui/button'

defineProps<{
  code: number
  subtitle: string
  error: string
}>()
</script>

<template>
  <div class="relative mx-auto flex max-w-lg flex-col items-center px-4 py-10 text-center">
    <div
      class="pointer-events-none absolute -top-12 inset-x-0 h-44 rounded-full blur-3xl"
      aria-hidden="true"
      style="background: radial-gradient(circle, color-mix(in oklch, var(--primary) 14%, transparent) 0%, transparent 70%);"
    />
    <span class="relative inline-flex items-center rounded-full border border-border/80 bg-muted/60 px-3 py-1 font-mono text-xs font-medium text-muted-foreground">
      HTTP {{ code }}
    </span>
    <h1 class="relative mt-4 bg-gradient-to-b from-foreground to-foreground/55 bg-clip-text text-7xl font-bold tracking-tight text-transparent tabular-nums sm:text-8xl">
      {{ code }}
    </h1>
    <h2 class="relative mt-3 text-xl font-semibold tracking-tight sm:text-2xl">
      {{ subtitle }}
    </h2>
    <p class="relative mt-2 max-w-md text-sm leading-relaxed text-muted-foreground">
      {{ error }}
    </p>

    <footer class="relative mt-7">
      <slot>
        <div class="flex flex-wrap justify-center gap-2.5">
          <Button variant="outline" @click="$router.back()">
            <ArrowLeftIcon :stroke-width="1.75" class="size-4" />
            返回上页
          </Button>
          <Button @click="$router.push('/')">
            <HomeIcon :stroke-width="1.75" class="size-4" />
            回到首页
          </Button>
        </div>
      </slot>
    </footer>
  </div>
</template>
