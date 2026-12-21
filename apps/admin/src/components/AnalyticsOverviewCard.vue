<script setup lang="ts">
/** 隐私友好阅读趋势、热门文章、来源域名与搜索热词/零结果词看板卡片。 */
import { BarChart3Icon, ExternalLinkIcon, SearchXIcon, TrendingUpIcon } from '@lucide/vue'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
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
  Math.max(1, ...(overview.value?.daily_views.map(p => p.views) ?? [1])),
)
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
      <div class="inline-flex rounded-lg border bg-muted/40 p-0.5">
        <Button
          v-for="opt in ([7, 30, 90] as const)"
          :key="opt"
          size="sm"
          :variant="days === opt ? 'default' : 'ghost'"
          class="h-7 px-2.5 text-xs"
          @click="days = opt"
        >近 {{ opt }} 天</Button>
      </div>
    </CardHeader>
    <CardContent class="space-y-6">
      <div v-if="loading" class="py-10 text-center text-sm text-muted-foreground">正在加载分析数据...</div>
      <div v-else-if="!overview" class="py-8 text-center text-sm text-muted-foreground">暂无法加载分析数据</div>
      <template v-else>
        <!-- 每日阅读趋势柱图 -->
        <div>
          <div class="mb-2 flex items-center justify-between text-xs text-muted-foreground">
            <span>每日阅读趋势</span>
            <span class="tabular-nums">峰值 {{ maxDailyViews }}</span>
          </div>
          <div class="flex h-28 items-end gap-1 rounded-lg border bg-muted/20 p-3">
            <div
              v-for="point in overview.daily_views"
              :key="point.day"
              class="group relative flex h-full flex-1 items-end"
              :title="`${point.day}: ${point.views} 次阅读`"
            >
              <div
                class="w-full rounded-t bg-primary/75 transition-all group-hover:bg-primary"
                :style="{ height: `${Math.max(point.views > 0 ? 6 : 2, (point.views / maxDailyViews) * 100)}%` }"
              />
            </div>
          </div>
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
