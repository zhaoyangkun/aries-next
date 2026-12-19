<script setup lang="ts">
/** 编辑文章页：独立路由 /articles/:id。 */
import { computed } from 'vue'
import { useRoute } from 'vue-router'
import ArticleEditorView from './components/ArticleEditorView.vue'

const route = useRoute()
const articleId = computed(() => {
  const params = route.params as { id?: string | string[] }
  const raw = Array.isArray(params.id) ? params.id[0] : params.id
  const parsed = Number(raw)
  return Number.isInteger(parsed) && parsed > 0 ? parsed : null
})
</script>

<template>
  <ArticleEditorView v-if="articleId !== null" :article-id="articleId" />
  <div v-else class="flex min-h-[40vh] flex-col items-center justify-center gap-3 text-sm text-muted-foreground">
    <p>无效的文章 ID。</p>
    <RouterLink to="/articles" class="text-primary underline-offset-4 hover:underline">返回文章列表</RouterLink>
  </div>
</template>

<route lang="yaml">
meta:
  permission: content:manage
</route>
