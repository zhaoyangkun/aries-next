<script setup lang="ts">
/** 本地收藏按钮：仅写当前浏览器，不携带账号或服务端状态。 */
const props = defineProps<{
  article: {
    id: number
    slug: string
    title: string
    cover_url?: string | null
    published_at?: string | null
  }
}>()
const { toggleFavorite, isFavorite, load } = useReaderLibrary()
const favorite = isFavorite(props.article.id)
onMounted(load)
</script>

<template>
  <button
    type="button"
    class="inline-flex min-h-9 items-center gap-2 rounded-full border px-3 text-sm transition-colors hover:bg-accent"
    :class="favorite ? 'border-primary/40 text-primary' : 'text-muted-foreground'"
    :aria-pressed="favorite"
    :aria-label="favorite ? '取消收藏' : '收藏文章'"
    @click="toggleFavorite({ article_id: article.id, slug: article.slug, title: article.title, cover_url: article.cover_url ?? null, published_at: article.published_at ?? null })"
  >
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" :fill="favorite ? 'currentColor' : 'none'" stroke="currentColor" stroke-width="1.8" class="size-4" aria-hidden="true">
      <path d="m19 21-7-4-7 4V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2z" />
    </svg>
    {{ favorite ? '已收藏' : '收藏' }}
  </button>
</template>
