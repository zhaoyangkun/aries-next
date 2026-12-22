<script setup lang="ts">
/** 隐私友好阅读趋势、热门文章、来源域名与搜索热词/零结果词看板卡片。 */
import { BarChart3Icon, ExternalLinkIcon, RotateCwIcon, SearchXIcon, TrendingUpIcon } from '@lucide/vue'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import DailyTrendChart from '@/components/DailyTrendChart.vue'
import { api } from '@/shared/api/client'

interface DailyPoint {
  day: string
  views: number
}

interface TopArticle {
  article_id: number
  slug: string
  title: string
  views: number
}

interface Referrer {
  host: string
  hits: number
}

interface SearchTerm {
  query: string
  count: number
  avg_results: number
}

interface AnalyticsOverview {
  days: number
  total_views: number
  daily_views: DailyPoint[]
  top_articles: TopArticle[]
  top_referrers: Referrer[]
  top_searches: SearchTerm[]
  zero_result_searches: SearchTerm[]
}

const days = ref<7 | 30 | 90>(30)
const chartMode = ref<'area' | 'bar'>('area')
const loading = ref(true)
const overview = ref<AnalyticsOverview | null>(null)

async function load() {
  loading.value = true
  try {
    const { data } = await api.get<AnalyticsOverview>('/api/admin/analytics/overview', {
      params: { days: days.value },
    })
    overview.value = data
  }
  catch {
    overview.value = null
  }
  finally {
    loading.value = false
  }
}

watch(days, load)
onMounted(load)

const maxDailyViews = computed(() =>
  Math.max(0, ...(overview.value?.daily_views.map(p => p.views) ?? [0])),
)

const avgDailyViews = computed(() => {
  const list = overview.value?.daily_views ?? []
  if (list.length === 0) return '0.0'
  const total = list.reduce((sum, p) => sum + p.views, 0)
  return (total / list.length).toFixed(1)
})

const peakDay = computed(() => {
  const list = overview.value?.daily_views ?? []
  if (list.length === 0) return null
  return list.reduce((best, item) => (item.views > best.views ? item : best), list[0]!)
})
</script>

<template>
  <Card class="mt-6 shadow-none">
    <CardHeader class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
      <div>
        <CardTitle class="flex items-center gap-2 text-base">
          <BarChart3Icon class="size-4 text-primary" />
          阅读与搜索分析
        </CardTitle>
        <CardDescription>
          隐私友好聚合统计（不存储原始 IP 或 Cookie）。
          <template v-if="overview">区间累计阅读 <strong class="text-foreground tabular-nums">{{ overview.total_views }}</strong> 次。</template>
        </CardDescription>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <div class="inline-flex rounded-lg border bg-muted/40 p-0.5" role="group" aria-label="图表类型">
          <Button
            size="sm"
            :variant="chartMode === 'area' ? 'default' : 'ghost'"
            :aria-pressed="chartMode === 'area'"
            class="h-7 px-2.5 text-xs"
            @click="chartMode = 'area'"
          >面积图</Button>
          <Button
            size="sm"
            :variant="chartMode === 'bar' ? 'default' : 'ghost'"
            :aria-pressed="chartMode === 'bar'"
            class="h-7 px-2.5 text-xs"
            @click="chartMode = 'bar'"
          >柱状图</Button>
        </div>
        <div class="inline-flex rounded-lg border bg-muted/40 p-0.5" role="group" aria-label="时间范围">
          <Button
            v-for="opt in ([7, 30, 90] as const)"
            :key="opt"
            size="sm"
            :variant="days === opt ? 'default' : 'ghost'"
            :aria-pressed="days === opt"
            class="h-7 px-2.5 text-xs"
            @click="days = opt"
          >近 {{ opt }} 天</Button>
        </div>
      </div>
    </CardHeader>
    <CardContent class="space-y-6">
      <div v-if="loading" class="space-y-4">
        <Skeleton class="h-[220px] w-full rounded-lg" />
        <div class="grid gap-4 lg:grid-cols-2">
          <Skeleton v-for="i in 4" :key="i" class="h-28 w-full rounded-lg" />
        </div>
      </div>
      <div v-else-if="!overview" class="flex flex-col items-center justify-center gap-3 py-8 text-center">
        <p class="text-sm text-muted-foreground">暂无法加载分析数据</p>
        <Button variant="outline" size="sm" class="h-8 gap-1.5 text-xs" @click="load">
          <RotateCwIcon :stroke-width="1.75" class="size-3.5" />
          重试
        </Button>
      </div>
      <template v-else>
        <!-- 每日阅读趋势交互图表 -->
        <div class="space-y-2.5">
          <div class="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
            <span class="font-medium text-foreground">每日阅读趋势</span>
            <div class="flex flex-wrap items-center gap-3 tabular-nums">
              <span>日均 <strong class="font-medium text-foreground">{{ avgDailyViews }}</strong></span>
              <span>
                峰值 <strong class="font-medium text-foreground">{{ maxDailyViews }}</strong>
                <template v-if="peakDay && peakDay.views > 0">（{{ peakDay.day }}）</template>
              </span>
            </div>
          </div>
          <DailyTrendChart :points="overview.daily_views" :mode="chartMode" />
        </div>

        <div class="grid gap-4 lg:grid-cols-2">
          <!-- 热门文章 -->
          <div class="rounded-lg border p-4">
            <h3 class="mb-3 flex items-center gap-1.5 text-sm font-medium">
              <TrendingUpIcon class="size-4 text-primary" />
              热门文章
            </h3>
            <p v-if="overview.top_articles.length === 0" class="text-xs text-muted-foreground">区间内暂无阅读数据</p>
            <ul v-else class="space-y-2 text-xs">
              <li v-for="item in overview.top_articles" :key="item.article_id" class="flex items-center justify-between gap-2">
                <RouterLink :to="`/articles/${item.article_id}`" class="min-w-0 flex-1 truncate hover:text-primary hover:underline">
                  {{ item.title }}
                </RouterLink>
                <span class="shrink-0 tabular-nums text-muted-foreground">{{ item.views }} 次</span>
              </li>
            </ul>
          </div>

          <!-- 来源域名 -->
          <div class="rounded-lg border p-4">
            <h3 class="mb-3 flex items-center gap-1.5 text-sm font-medium">
              <ExternalLinkIcon class="size-4 text-primary" />
              外站来源域名
            </h3>
            <p v-if="overview.top_referrers.length === 0" class="text-xs text-muted-foreground">区间内暂无外站来源记录</p>
            <ul v-else class="space-y-2 text-xs">
              <li v-for="item in overview.top_referrers" :key="item.host" class="flex items-center justify-between gap-2">
                <span class="min-w-0 flex-1 truncate">{{ item.host }}</span>
                <span class="shrink-0 tabular-nums text-muted-foreground">{{ item.hits }}</span>
              </li>
            </ul>
          </div>

          <!-- 热搜词 -->
          <div class="rounded-lg border p-4">
            <h3 class="mb-3 text-sm font-medium">热搜关键词</h3>
            <p v-if="overview.top_searches.length === 0" class="text-xs text-muted-foreground">暂无搜索记录</p>
            <div v-else class="flex flex-wrap gap-1.5">
              <Badge v-for="term in overview.top_searches" :key="term.query" variant="secondary" class="text-xs">
                {{ term.query }} · {{ term.count }}
              </Badge>
            </div>
          </div>

          <!-- 零结果搜索词 -->
          <div class="rounded-lg border p-4">
            <h3 class="mb-3 flex items-center gap-1.5 text-sm font-medium">
              <SearchXIcon class="size-4 text-amber-500" />
              零结果搜索词（选题灵感）
            </h3>
            <p v-if="overview.zero_result_searches.length === 0" class="text-xs text-muted-foreground">暂无零结果搜索词</p>
            <div v-else class="flex flex-wrap gap-1.5">
              <Badge v-for="term in overview.zero_result_searches" :key="term.query" variant="outline" class="text-xs">
                {{ term.query }} · {{ term.count }}
              </Badge>
            </div>
          </div>
        </div>
      </template>
    </CardContent>
  </Card>
</template>
