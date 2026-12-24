<script setup lang="ts">
import type { PublicPageDetail } from '~/composables/usePublicApi'

const site = await useSite()

// 关于页内容复用页面（Page）机制：管理端创建并发布 slug 为 about 的页面后此处自动生效；
// 尚未创建时后端返回 404，渲染轻量的站点简介与社交链接兜底卡片
const { data: pageData } = await usePublicApi<PublicPageDetail>('about-page', () => '/pages/about', {
  ignoreError: true,
})

usePageSeo({ title: () => pageData.value?.title ?? '关于' })
useCanonical('/about')
</script>

<template>
  <template v-if="pageData">
    <PageHero :title="pageData.title" label="关于" />
    <article class="prose-page mt-10">
      <!-- 后端已渲染并消毒的 HTML -->
      <HighlightedContent :html="pageData.content_html" />
    </article>

    <!-- 页面评论：与 /custom/[slug] 同语义，复用页面评论接口（approved 两级树 + ?page= 分页） -->
    <section class="prose-page mt-14 border-t pt-8" aria-label="评论">
      <CommentSection
        target-type="page"
        :target-slug="pageData.slug"
        :list-path="`/pages/${pageData.slug}/comments`"
      />
    </section>
  </template>

  <template v-else>
    <PageHero title="关于" :label="site.site_name" />
    <section class="prose-page mt-10">
      <div class="rounded-xl border border-border/80 bg-card p-6 shadow-xs sm:p-8">
        <h2 class="m-0 text-lg font-semibold text-title">{{ site.site_name }}</h2>
        <p class="mt-3 mb-0 text-sm leading-relaxed text-muted-foreground">
          {{ site.site_description || '记录技术、思考与日常。' }}
        </p>
        <div v-if="site.social_links.length > 0" class="mt-5 flex flex-wrap gap-2">
          <a
            v-for="(link, index) in site.social_links"
            :key="index"
            :href="link.url"
            target="_blank"
            rel="noopener noreferrer"
            class="inline-flex items-center gap-1.5 rounded-full border border-border/80 px-3 py-1.5 text-xs text-muted-foreground no-underline transition-colors hover:border-primary hover:text-primary"
          >
            <svg
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
              class="size-3.5"
              aria-hidden="true"
              v-html="socialIconMarkup(link.icon)"
            />
            {{ link.name }}
          </a>
        </div>
      </div>
    </section>
  </template>
</template>
