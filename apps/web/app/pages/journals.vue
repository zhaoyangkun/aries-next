<script setup lang="ts">
/** 日志（日记）页：按时间倒序的公开日志列表，支持点赞与按需展开评论。 */
import type { PublicJournalPage } from '~/composables/usePublicApi'

const route = useRoute()
const page = computed(() => Math.max(1, Number(route.query.page) || 1))

const { data, status } = await usePublicApi<PublicJournalPage>('journal-list', '/journals', {
  query: { page },
  watch: [page],
})

const likeOverrides = ref<Record<number, { liked: boolean, count: number }>>({})
const busyLikeIds = ref(new Set<number>())
const poppedLikeId = ref<number | null>(null)
const likeError = ref<{ id: number, message: string } | null>(null)
const openComments = ref(new Set<number>())
let popTimer: ReturnType<typeof setTimeout> | null = null
let errorTimer: ReturnType<typeof setTimeout> | null = null

function likeCountFor(journal: { id: number, like_count?: number }): number {
  return likeOverrides.value[journal.id]?.count ?? journal.like_count ?? 0
}

function isLiked(journalId: number): boolean {
  return Boolean(likeOverrides.value[journalId]?.liked)
}

function setLikeState(id: number, state: { liked: boolean, count: number } | undefined) {
  const next = { ...likeOverrides.value }
  if (state) next[id] = state
  else delete next[id]
  likeOverrides.value = next
}

async function toggleLike(journal: { id: number, like_count?: number }) {
  if (busyLikeIds.value.has(journal.id)) return
  const previous = likeOverrides.value[journal.id]
  const prevLiked = Boolean(previous?.liked)
  const prevCount = previous?.count ?? journal.like_count ?? 0
  const optimistic = {
    liked: !prevLiked,
    count: prevLiked ? Math.max(0, prevCount - 1) : prevCount + 1,
  }
  if (optimistic.liked) {
    poppedLikeId.value = journal.id
    if (popTimer) clearTimeout(popTimer)
    popTimer = setTimeout(() => {
      poppedLikeId.value = null
    }, 320)
  }

  const nextBusy = new Set(busyLikeIds.value)
  nextBusy.add(journal.id)
  busyLikeIds.value = nextBusy
  likeError.value = null

  const result = await runOptimisticUpdate<{ liked: boolean, count: number } | undefined>({
    previous,
    optimistic,
    apply: state => setLikeState(journal.id, state),
    commit: async () => {
      const res = await postPublicApi<{ liked: boolean, like_count: number }>(`/journals/${journal.id}/like`)
      return { liked: res.liked, count: res.like_count }
    },
  })
  if (!result.ok) {
    likeError.value = { id: journal.id, message: '点赞失败，请稍后重试' }
    if (errorTimer) clearTimeout(errorTimer)
    errorTimer = setTimeout(() => {
      likeError.value = null
    }, 2400)
  }

  const doneBusy = new Set(busyLikeIds.value)
  doneBusy.delete(journal.id)
  busyLikeIds.value = doneBusy
}

onBeforeUnmount(() => {
  if (popTimer) clearTimeout(popTimer)
  if (errorTimer) clearTimeout(errorTimer)
})

function toggleComments(id: number) {
  const next = new Set(openComments.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  openComments.value = next
}

// 分页页标题带上页码，保证各页 Title 唯一
usePageSeo({
  title: () => (page.value > 1 ? `日志 - 第 ${page.value} 页` : '日志'),
  description: '随手记录的只言片语',
})
useCanonical(computed(() => (page.value > 1 ? `/journals?page=${page.value}` : '/journals')))
</script>

<template>
  <PageHero title="日志" label="只言片语" />

  <section id="journal-list" class="scroll-mt-24" aria-label="日志列表">
    <div v-if="status === 'pending' && !data" class="mx-auto mt-10 max-w-3xl space-y-4" role="status" aria-label="正在加载日志">
      <div v-for="i in 3" :key="i" class="h-28 w-full animate-pulse rounded-xl bg-muted" aria-hidden="true" />
    </div>
    <AppEmptyState v-else-if="!data || data.items.length === 0" icon="journal" message="暂无日志" />

    <div
      v-else
      class="transition-opacity duration-150"
      :class="status === 'pending' ? 'pointer-events-none opacity-60' : ''"
      :aria-busy="status === 'pending'"
    >
      <ol class="mx-auto mt-10 max-w-3xl list-none space-y-6 border-l border-border pl-6">
        <li v-for="journal in data.items" :key="journal.id" class="group relative">
          <span
            class="absolute -left-[29px] top-6 size-2.5 rounded-full bg-primary/80 ring-4 ring-background transition-transform duration-200 group-hover:scale-110"
            aria-hidden="true"
          />
          <article class="rounded-xl border border-border/80 bg-card p-5 shadow-xs transition-colors group-hover:border-border">
            <time
              class="text-xs font-medium tabular-nums text-muted-foreground"
              :datetime="journal.created_at"
            >{{ formatDateTime(journal.created_at) }}</time>
            <HighlightedContent class="journal-content" :html="journal.content_html" />
            <div class="mt-4 flex flex-wrap items-center gap-4 border-t border-border/60 pt-3 text-xs text-muted-foreground">
              <button
                type="button"
                class="inline-flex items-center gap-1.5 transition-colors hover:text-primary"
                :class="isLiked(journal.id) ? 'font-medium text-primary' : ''"
                :aria-pressed="isLiked(journal.id)"
                :disabled="busyLikeIds.has(journal.id)"
                @click="toggleLike(journal)"
              >
                <svg
                  xmlns="http://www.w3.org/2000/svg"
                  width="14"
                  height="14"
                  viewBox="0 0 24 24"
                  :fill="isLiked(journal.id) ? 'currentColor' : 'none'"
                  stroke="currentColor"
                  stroke-width="1.8"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  :class="poppedLikeId === journal.id ? 'micro-pop' : ''"
                  aria-hidden="true"
                >
                  <path d="M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z" />
                </svg>
                <span class="tabular-nums">{{ likeCountFor(journal) > 0 ? likeCountFor(journal) : '点赞' }}</span>
              </button>
              <button
                type="button"
                class="inline-flex items-center gap-1.5 transition-colors hover:text-primary"
                :aria-expanded="openComments.has(journal.id)"
                @click="toggleComments(journal.id)"
              >
                <svg
                  xmlns="http://www.w3.org/2000/svg"
                  width="14"
                  height="14"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.8"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  aria-hidden="true"
                >
                  <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />
                </svg>
                <span class="tabular-nums">{{ (journal.comment_count ?? 0) > 0 ? `${journal.comment_count} 条评论` : '评论' }}</span>
              </button>
              <span v-if="likeError?.id === journal.id" class="text-destructive" role="status">
                {{ likeError.message }}
              </span>
            </div>
            <Transition name="journal-comments">
              <div v-if="openComments.has(journal.id)" class="mt-4 border-t border-border/60 pt-4">
                <CommentSection
                  target-type="journal"
                  :target-slug="String(journal.id)"
                  :list-path="`/journals/${journal.id}/comments`"
                />
              </div>
            </Transition>
          </article>
        </li>
      </ol>
      <div class="mx-auto max-w-3xl">
        <AppPagination :page="data.page" :page-size="data.page_size" :total="data.total" hash="#journal-list" />
      </div>
    </div>
  </section>
</template>
