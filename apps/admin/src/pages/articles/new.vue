<script setup lang="ts">
/** 新建文章页：独立路由 /articles/new。 */
import ArticleEditorView from './components/ArticleEditorView.vue'
</script>

<template>
  <ArticleEditorView :article-id="null" />
</template>

<route lang="yaml">
meta:
  permission: content:manage
</route>
