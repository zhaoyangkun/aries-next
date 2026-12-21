<script setup lang="ts">
/** 认证页双栏外壳：左侧主题自适应品牌展示面板 + 右侧表单工作区，移动端收束为居中卡片。Props: title/description/wide。 */
import type { PublicSite } from '@aries/api-client'
import {
  ArrowUpRightIcon,
  ClockIcon,
  FileTextIcon,
  LockIcon,
  SparklesIcon,
} from '@lucide/vue'

import ToggleTheme from '@/components/toggle-theme.vue'
import { api } from '@/shared/api/client'

withDefaults(defineProps<{
  title: string
  description?: string
  wide?: boolean
}>(), {
  wide: false,
  description: '',
})

const siteName = ref('Aries Next')
const siteDescription = ref('')
const siteUrl = ref('')

const safeSiteUrl = computed(() => {
  const raw = siteUrl.value.trim()
  if (raw.startsWith('https://') || raw.startsWith('http://'))
    return raw
  return ''
})

// 匿名读取公开站点元数据用于展示品牌名称与「访问公开站」入口；失败时静默回退默认值。
onMounted(async () => {
  try {
    const { data } = await api.get<PublicSite>('/api/public/site')
    if (data.site_name?.trim())
      siteName.value = data.site_name.trim()
    if (data.site_description?.trim())
      siteDescription.value = data.site_description.trim()
    if (data.site_url?.trim())
      siteUrl.value = data.site_url.trim()
  }
  catch {
    // 保持默认品牌文案，不阻塞认证流程
  }
})

const previewRows = [
  { title: '现代博客系统的排版与内容架构', meta: '专栏 · 架构笔记', status: '已发布', tone: 'published' },
  { title: 'Rust 异步运行时性能剖析', meta: '草稿 · 预计 8 分钟', status: '定时发布', tone: 'scheduled' },
  { title: '设计令牌在双端的一致性实践', meta: '更新于 2 小时前', status: '审核中', tone: 'draft' },
] as const

const previewBars = [34, 52, 44, 68, 58, 76, 62, 88, 72, 94, 81, 100] as const
</script>

<template>
  <div class="auth-root relative grid min-h-screen bg-background lg:grid-cols-[1.08fr_1fr]">
    <!-- 左侧品牌展示面板（桌面端显示） -->
    <aside
      class="auth-showcase relative hidden flex-col justify-between overflow-hidden border-r border-border/70 p-10 xl:p-14 lg:flex [--showcase-a:color-mix(in_oklch,var(--primary)_7%,var(--sidebar))] [--showcase-b:var(--sidebar)] [--showcase-c:color-mix(in_oklch,var(--primary)_4%,var(--background))] dark:[--showcase-a:color-mix(in_oklch,var(--primary)_13%,var(--background))] dark:[--showcase-b:color-mix(in_oklch,var(--card)_75%,var(--background))] dark:[--showcase-c:color-mix(in_oklch,var(--primary)_7%,var(--background))]"
      aria-label="Aries 品牌展示"
    >
      <!-- 主题自适应微光与建筑感细网格背景 -->
      <div class="auth-aura auth-aura-a pointer-events-none absolute -top-28 -left-24 size-[28rem] rounded-full" aria-hidden="true" />
      <div class="auth-aura auth-aura-b pointer-events-none absolute -right-24 -bottom-24 size-[24rem] rounded-full" aria-hidden="true" />
      <div class="auth-grid pointer-events-none absolute inset-0 opacity-[0.55] dark:opacity-[0.3]" aria-hidden="true" />

      <!-- 顶部品牌标识 -->
      <div class="relative z-10 flex items-center justify-between gap-4">
        <div class="flex items-center gap-3">
          <div class="flex size-10 items-center justify-center rounded-xl bg-gradient-to-br from-primary to-primary/80 text-primary-foreground shadow-md shadow-primary/25 ring-1 ring-white/20">
            <svg viewBox="0 0 24 24" fill="none" class="size-5" aria-hidden="true">
              <path d="M12 3.5L5.2 19.5M12 3.5L18.8 19.5" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
              <path d="M7.8 14.2H16.2" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" />
              <circle cx="12" cy="3.5" r="1.6" fill="currentColor" />
            </svg>
          </div>
          <div class="leading-tight">
            <p class="text-[15px] font-semibold tracking-tight text-foreground">{{ siteName }}</p>
            <p class="text-xs text-muted-foreground">内容管理控制台</p>
          </div>
        </div>
        <span class="rounded-full border border-border/80 bg-card/65 px-2.5 py-0.5 text-[11px] font-medium tracking-wide text-muted-foreground backdrop-blur-sm">
          ADMIN
        </span>
      </div>

      <!-- 中部主视觉：编辑感标题 + 极简工作台微缩预览 -->
      <div class="relative z-10 my-10 flex max-w-lg flex-col gap-8">
        <div class="space-y-3.5">
          <h2 class="text-3xl leading-[1.2] font-semibold tracking-tight text-foreground xl:text-[2.25rem]">
            专注写作，从容管理
          </h2>
          <p class="line-clamp-2 max-w-md text-[15px] leading-7 text-muted-foreground">
            {{ siteDescription || '面向现代独立博客的一体化写作、专栏编排、定时发布与内容治理工作台。' }}
          </p>
        </div>

        <!-- 装饰性工作台微缩卡片（纯语义 Token 驱动，明暗与多主题自动协调） -->
        <div class="relative" aria-hidden="true">
          <div class="rounded-2xl border border-border/80 bg-card/80 p-5 shadow-2xl shadow-primary/[0.07] backdrop-blur-md dark:bg-card/65 dark:shadow-black/40">
            <div class="mb-4 flex items-center justify-between gap-3">
              <div class="flex items-center gap-1.5">
                <span class="size-2.5 rounded-full bg-border" />
                <span class="size-2.5 rounded-full bg-border" />
                <span class="size-2.5 rounded-full bg-border" />
              </div>
              <div class="flex h-6 items-center gap-1.5 rounded-md border border-border/80 bg-background/70 px-2.5 text-[11px] text-muted-foreground">
                <span>搜索文章或指令</span>
                <kbd class="rounded border border-border/80 bg-muted/80 px-1 font-mono text-[9px]">⌘K</kbd>
              </div>
            </div>

            <!-- 迷你内容列表 -->
            <div class="space-y-2">
              <div
                v-for="row in previewRows"
                :key="row.title"
                class="flex items-center justify-between gap-3 rounded-xl border border-border/60 bg-background/60 px-3 py-2.5"
              >
                <div class="flex min-w-0 items-center gap-2.5">
                  <span class="flex size-7 shrink-0 items-center justify-center rounded-lg bg-primary/10 text-primary">
                    <ClockIcon v-if="row.tone === 'scheduled'" class="size-3.5" />
                    <FileTextIcon v-else class="size-3.5" />
                  </span>
                  <div class="min-w-0">
                    <p class="truncate text-xs font-medium text-foreground">{{ row.title }}</p>
                    <p class="truncate text-[11px] text-muted-foreground">{{ row.meta }}</p>
                  </div>
                </div>
                <span
                  class="shrink-0 rounded-full px-2 py-0.5 text-[10px] font-medium"
                  :class="[
                    row.tone === 'published' && 'bg-success/12 text-success',
                    row.tone === 'scheduled' && 'bg-primary/12 text-primary',
                    row.tone === 'draft' && 'bg-muted text-muted-foreground',
                  ]"
                >
                  {{ row.status }}
                </span>
              </div>
            </div>

            <!-- 迷你趋势条 -->
            <div class="mt-4 flex items-end justify-between gap-4 border-t border-border/60 pt-4">
              <div>
                <p class="text-[10px] font-medium tracking-wider text-muted-foreground uppercase">近 12 日阅读趋势</p>
                <p class="mt-0.5 text-xs font-medium text-foreground">持续稳定增长</p>
              </div>
              <div class="flex h-8 items-end gap-1">
                <span
                  v-for="(height, index) in previewBars"
                  :key="index"
                  class="w-1.5 rounded-t-sm transition-all"
                  :class="index >= previewBars.length - 3 ? 'bg-primary' : 'bg-primary/25'"
                  :style="{ height: `${height}%` }"
                />
              </div>
            </div>
          </div>

          <!-- 角落悬浮徽章 -->
          <div class="absolute -right-3 -bottom-3.5 inline-flex items-center gap-1.5 rounded-full border border-border/80 bg-popover/95 px-3 py-1.5 text-[11px] font-medium text-foreground shadow-lg shadow-black/[0.06] backdrop-blur-md dark:shadow-black/35">
            <SparklesIcon class="size-3.5 text-primary" />
            <span>Markdown · AI 创作助手</span>
          </div>
        </div>
      </div>

      <!-- 底部元信息 -->
      <div class="relative z-10 flex items-center justify-between gap-4 text-xs text-muted-foreground">
        <p>专栏系列 · 定时发布 · RSS / Atom / JSON Feed</p>
        <p class="shrink-0">© {{ new Date().getFullYear() }} {{ siteName }}</p>
      </div>
    </aside>

    <!-- 右侧认证表单工作区 -->
    <div class="relative flex min-h-screen flex-col justify-between overflow-hidden px-5 py-6 sm:px-8 lg:px-12">
      <!-- 移动端专属柔和氛围背景 -->
      <div class="auth-mobile-glow pointer-events-none absolute inset-0 lg:hidden" aria-hidden="true" />
      <div class="auth-grid pointer-events-none absolute inset-0 opacity-[0.35] dark:opacity-[0.22] lg:hidden" aria-hidden="true" />

      <!-- 顶部工具栏 -->
      <header class="relative z-10 flex items-center justify-between gap-4">
        <div class="flex items-center gap-2.5 lg:invisible">
          <div class="flex size-8 items-center justify-center rounded-lg bg-gradient-to-br from-primary to-primary/80 text-primary-foreground shadow-sm shadow-primary/20">
            <svg viewBox="0 0 24 24" fill="none" class="size-4" aria-hidden="true">
              <path d="M12 3.5L5.2 19.5M12 3.5L18.8 19.5" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" />
              <path d="M7.8 14.2H16.2" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
              <circle cx="12" cy="3.5" r="1.6" fill="currentColor" />
            </svg>
          </div>
          <span class="text-sm font-semibold tracking-tight">{{ siteName }}</span>
        </div>

        <div class="flex items-center gap-2">
          <a
            v-if="safeSiteUrl"
            :href="safeSiteUrl"
            target="_blank"
            rel="noopener noreferrer"
            class="inline-flex h-8 items-center gap-1 rounded-md px-2.5 text-xs font-medium text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
          >
            访问站点
            <ArrowUpRightIcon class="size-3.5" />
          </a>
          <ToggleTheme />
        </div>
      </header>

      <!-- 居中表单容器 -->
      <main
        class="auth-rise relative z-10 mx-auto my-8 w-full"
        :class="wide ? 'max-w-[460px]' : 'max-w-[380px]'"
      >
        <div class="rounded-2xl border border-border/75 bg-card/90 p-6 shadow-xl shadow-black/[0.04] backdrop-blur-md dark:shadow-black/30 sm:p-8 lg:rounded-none lg:border-0 lg:bg-transparent lg:p-0 lg:shadow-none lg:backdrop-blur-none">
          <div class="mb-7 space-y-2 text-center lg:text-left">
            <slot name="eyebrow" />
            <h1 class="text-2xl font-semibold tracking-tight text-foreground sm:text-[1.65rem]">
              {{ title }}
            </h1>
            <p v-if="description" class="text-sm leading-6 text-muted-foreground">
              {{ description }}
            </p>
          </div>
          <slot />
        </div>
      </main>

      <!-- 底部安全提示 -->
      <footer class="relative z-10 flex items-center justify-center gap-1.5 text-xs text-muted-foreground/80 lg:justify-between">
        <span class="inline-flex items-center gap-1.5">
          <LockIcon class="size-3" />
          HttpOnly 会话保护
        </span>
        <span class="hidden lg:inline">Aries Next</span>
      </footer>
    </div>
  </div>
</template>

<style scoped>
.auth-showcase {
  background: linear-gradient(
    145deg,
    var(--showcase-a) 0%,
    var(--showcase-b) 54%,
    var(--showcase-c) 100%
  );
}

.auth-aura-a {
  background: radial-gradient(circle, color-mix(in oklch, var(--primary) 24%, transparent) 0%, transparent 70%);
  animation: auth-drift 16s ease-in-out infinite alternate;
}

.auth-aura-b {
  background: radial-gradient(circle, color-mix(in oklch, var(--chart-2) 18%, transparent) 0%, transparent 70%);
  animation: auth-drift 20s ease-in-out infinite alternate-reverse;
}

.auth-mobile-glow {
  background: radial-gradient(
    75% 42% at 50% 0%,
    color-mix(in oklch, var(--primary) 14%, transparent) 0%,
    transparent 74%
  );
}

.auth-grid {
  background-image:
    linear-gradient(to right, color-mix(in oklch, var(--border) 65%, transparent) 1px, transparent 1px),
    linear-gradient(to bottom, color-mix(in oklch, var(--border) 65%, transparent) 1px, transparent 1px);
  background-size: 36px 36px;
  mask-image: radial-gradient(85% 78% at 45% 45%, black 20%, transparent 100%);
}

.auth-rise {
  animation: auth-rise 0.45s cubic-bezier(0.22, 1, 0.36, 1) both;
}

@keyframes auth-drift {
  from {
    transform: translate3d(0, 0, 0) scale(1);
  }
  to {
    transform: translate3d(24px, 18px, 0) scale(1.06);
  }
}

@keyframes auth-rise {
  from {
    opacity: 0;
    transform: translate3d(0, 10px, 0);
  }
  to {
    opacity: 1;
    transform: translate3d(0, 0, 0);
  }
}

@media (prefers-reduced-motion: reduce) {
  .auth-aura-a,
  .auth-aura-b,
  .auth-rise {
    animation: none;
  }
}
</style>
