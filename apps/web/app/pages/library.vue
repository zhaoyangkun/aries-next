<script setup lang="ts">
/** 本地阅读库：收藏与继续阅读，仅展示当前浏览器保存的轻量快照。 */
const { library, loaded, load, clear } = useReaderLibrary()
const confirmClearOpen = ref(false)
onMounted(load)
usePageSeo({ title: '我的阅读库', description: '保存在当前浏览器中的文章收藏与阅读进度' })

function confirmClear() {
  clear()
  confirmClearOpen.value = false
}
</script>

<template>
  <PageHero title="我的阅读库" label="本地收藏" description="无需登录，收藏和阅读进度仅保存在当前浏览器中。" />
  <div class="mx-auto max-w-4xl px-4 py-10">
    <div v-if="library.reading.length || library.favorites.length" class="mb-8 flex items-center justify-end gap-2">
      <template v-if="confirmClearOpen">
        <span class="text-xs text-muted-foreground">确定清空全部本地收藏和进度？</span>
        <button
          type="button"
          class="cursor-pointer rounded-full border border-border px-3 py-1 text-xs text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
          @click="confirmClearOpen = false"
        >
          取消
        </button>
        <button
          type="button"
          class="cursor-pointer rounded-full bg-destructive px-3 py-1 text-xs font-medium text-white transition-opacity hover:opacity-90"
          @click="confirmClear"
        >
          确认清空
        </button>
      </template>
      <button
        v-else
        type="button"
        class="cursor-pointer rounded-full border border-border/80 px-3 py-1 text-xs text-muted-foreground transition-colors hover:border-destructive/50 hover:text-destructive"
        @click="confirmClearOpen = true"
      >
        清空阅读库
      </button>
    </div>
    <section v-if="library.reading.length" class="mb-12">
      <h2 class="list-heading">继续阅读</h2>
      <div class="mt-5 space-y-3">
        <NuxtLink
          v-for="entry in library.reading"
          :key="entry.article_id"
          :to="`/articles/${entry.slug}#article-content`"
          class="block rounded-xl border p-4 transition-colors hover:border-primary/40 hover:bg-accent/40"
        >
          <div class="flex items-center justify-between gap-4">
            <h3 class="font-medium">{{ entry.title }}</h3>
            <span class="shrink-0 text-sm text-primary">{{ entry.progress }}%</span>
          </div>
          <div class="mt-3 h-1.5 overflow-hidden rounded-full bg-muted"><div class="h-full bg-primary" :style="{ width: `${entry.progress}%` }" /></div>
        </NuxtLink>
      </div>
    </section>
    <section v-if="library.favorites.length">
      <h2 class="list-heading">我的收藏</h2>
      <div class="mt-5 grid gap-4 sm:grid-cols-2">
        <NuxtLink v-for="entry in library.favorites" :key="entry.article_id" :to="`/articles/${entry.slug}`" class="rounded-xl border p-5 transition-colors hover:border-primary/40 hover:bg-accent/40">
          <h3 class="font-medium">{{ entry.title }}</h3>
          <p class="mt-2 text-xs text-muted-foreground">收藏于 {{ formatDate(entry.updated_at) }}</p>
        </NuxtLink>
      </div>
    </section>
    <AppEmptyState v-if="loaded && library.reading.length === 0 && library.favorites.length === 0" icon="article" message="阅读库还是空的" description="在文章页点击收藏，或开始阅读一篇文章，稍后可从这里继续。" />
  </div>
</template>
