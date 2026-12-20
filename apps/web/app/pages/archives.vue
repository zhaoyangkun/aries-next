<script setup lang="ts">
/** 归档页：按月份分组的文章时间线。 */
import type { PublicArchiveMonth } from '~/composables/usePublicApi'

const { data: archives, status } = await usePublicApi<PublicArchiveMonth[]>(
  'archive-list',
  '/archives',
)

// 后端返回按 year/month 倒序的分组，这里再按年份聚合成时间线
const years = computed(() => {
  const map = new Map<number, PublicArchiveMonth[]>()
  for (const month of archives.value ?? []) {
    const list = map.get(month.year) ?? []
    list.push(month)
    map.set(month.year, list)
  }
  return Array.from(map.entries()).map(([year, months]) => ({ year, months }))
})

// 月度条按全站最大月文章数归一化；年份总数即该年各月之和
const maxMonthCount = computed(() =>
  Math.max(1, ...years.value.flatMap(group => group.months.map(month => month.count))),
)

function yearCount(group: { months: PublicArchiveMonth[] }): number {
  return group.months.reduce((sum, month) => sum + month.count, 0)
}

usePageSeo({
  title: '归档',
  description: '按时间浏览全部文章',
})
useCanonical('/archives')
</script>

<template>
  <PageHero title="归档" label="按时间浏览" />

  <div v-if="status === 'pending'" class="mx-auto mt-10 max-w-3xl space-y-5" role="status" aria-label="正在加载归档">
    <div v-for="i in 4" :key="i" class="h-10 w-full animate-pulse rounded-lg bg-muted" aria-hidden="true" />
  </div>
  <AppEmptyState v-else-if="years.length === 0" icon="article" message="暂无归档" />

  <div v-else class="mx-auto mt-10 max-w-3xl space-y-12">
    <section v-for="group in years" :key="group.year" :aria-label="`${group.year} 年`">
      <h2 class="m-0 flex items-baseline gap-3 text-2xl font-semibold tabular-nums">
        {{ group.year }}
        <span class="rounded-full bg-muted px-2.5 py-0.5 text-xs font-normal text-muted-foreground">
          共 {{ yearCount(group) }} 篇
        </span>
      </h2>
      <div v-for="month in group.months" :key="month.month" class="mt-6">
        <h3 class="archive-month tabular-nums">
          <span class="shrink-0">{{ month.month }} 月（{{ month.count }} 篇）</span>
          <span class="archive-bar-track" aria-hidden="true">
            <span
              class="archive-bar"
              :style="{ width: `${(month.count / maxMonthCount) * 100}%` }"
            />
          </span>
        </h3>
        <ul class="mt-3 space-y-1 border-l border-border pl-4">
          <li v-for="item in month.articles" :key="item.slug" class="group relative list-none">
            <span
              class="absolute -left-[21px] top-3 size-2 rounded-full border-2 border-background bg-muted-foreground/50 transition-all duration-200 group-hover:scale-125 group-hover:bg-primary"
              aria-hidden="true"
            />
            <NuxtLink
              :to="`/articles/${item.slug}`"
              class="flex items-baseline gap-3 rounded-lg px-2.5 py-1.5 no-underline transition-colors hover:bg-muted/60"
            >
              <time
                class="shrink-0 text-xs tabular-nums text-muted-foreground"
                :datetime="item.published_at"
              >{{ formatDateShort(item.published_at) }}</time>
              <span class="min-w-0 flex-1 truncate text-sm text-foreground transition-colors group-hover:text-primary">
                {{ item.title }}
              </span>
            </NuxtLink>
          </li>
        </ul>
      </div>
    </section>
  </div>
</template>
