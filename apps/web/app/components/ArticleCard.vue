<script setup lang="ts">
// 文章列表条目：无卡片包裹，列表分隔线由 .article-list 提供；
// 结构为顶部眉标（日期/置顶/加密/分类）+ 标题 + 摘要 + 底部轻信息行（标签/计数/阅读全文），封面缩略图居右
import type { PublicArticleListItem, PublicTaxonomyRef } from '~/composables/usePublicApi'

const props = defineProps<{
  article: PublicArticleListItem
  /** 列表项只有 category_id，名称由页面侧查表后传入 */
  category?: PublicTaxonomyRef | null
  /** 列表项只有 tag_ids，名称同样由页面侧查表后传入 */
  tags?: PublicTaxonomyRef[]
  /** 搜索关键词：传入时标题/摘要/命中片段中的关键词高亮（仅搜索页使用） */
  keywords?: string[]
}>()

const dateText = computed(() => formatDate(props.article.published_at))

// 封面未设置或加载失败（迁移旧文常见）时按「文章封面 -> 站点默认封面 -> 内置默认图」逐级回退
const {
  coverUrl: resolvedCoverUrl,
  isOwnCover,
  isBuiltinDefault,
  onCoverError,
} = useArticleCover(() => props.article.cover_url)
</script>

<template>
  <article class="post-item group">
    <div class="post-item-body">
      <!-- 顶部眉标：日期 + 状态徽章 + 独立色调分类胶囊，与下方标签清晰分层 -->
      <div class="post-meta">
        <time v-if="dateText" class="post-item-date tabular-nums">{{ dateText }}</time>
        <span v-if="article.is_pinned" class="badge-pinned">置顶</span>
        <span v-if="article.password_protected" class="badge-locked">
          <svg
            xmlns="http://www.w3.org/2000/svg"
            width="11"
            height="11"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <rect width="18" height="11" x="3" y="11" rx="2" ry="2" />
            <path d="M7 11V7a5 5 0 0 1 10 0v4" />
          </svg>
          加密
        </span>
        <NuxtLink
          v-if="category"
          :to="`/categories/${category.slug}`"
          class="post-category"
        >{{ category.name }}</NuxtLink>
      </div>

      <h2 class="post-title">
        <NuxtLink :to="`/articles/${article.slug}`">
          <HighlightText :text="article.title" :keywords />
        </NuxtLink>
      </h2>

      <!-- 摘要未覆盖的正文命中由后端给出纯文本片段，优先于摘要展示 -->
      <p v-if="article.matched_excerpt" class="post-summary">
        <HighlightText :text="article.matched_excerpt" :keywords />
      </p>
      <p v-else-if="article.summary" class="post-summary">
        <HighlightText :text="article.summary" :keywords />
      </p>

      <!-- 底部轻信息行：标签 + 阅读/评论计数 + 阅读全文 -->
      <div class="post-footer">
        <NuxtLink :to="`/articles/${article.slug}`" class="post-more">
          阅读全文
          <svg
            xmlns="http://www.w3.org/2000/svg"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <path d="M5 12h14" />
            <path d="m12 5 7 7-7 7" />
          </svg>
        </NuxtLink>
        <div
          v-if="(tags && tags.length > 0) || article.visit_count > 0 || article.comment_count > 0"
          class="post-footer-meta"
        >
          <NuxtLink
            v-for="tag in tags"
            :key="tag.id"
            :to="`/tags/${tag.slug}`"
            class="post-tag"
          >#{{ tag.name }}</NuxtLink>
          <span v-if="article.visit_count > 0" class="post-stat tabular-nums" :title="`${article.visit_count} 次阅读`">
            <svg
              xmlns="http://www.w3.org/2000/svg"
              width="13"
              height="13"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.8"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <path d="M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0" />
              <circle cx="12" cy="12" r="3" />
            </svg>
            {{ article.visit_count }}
          </span>
          <span v-if="article.comment_count > 0" class="post-stat tabular-nums" :title="`${article.comment_count} 条评论`">
            <svg
              xmlns="http://www.w3.org/2000/svg"
              width="13"
              height="13"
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
            {{ article.comment_count }}
          </span>
        </div>
      </div>
    </div>

    <NuxtLink
      v-if="resolvedCoverUrl"
      :to="`/articles/${article.slug}`"
      class="post-thumb"
      tabindex="-1"
      :aria-label="article.title"
    >
      <!-- 列表展示面小（桌面 w-52）：本地托管图片走 ?w= 按需缩略图 + srcset 响应式，
           外部地址与内置默认图用原图；view-transition-name 与详情页封面配对，实现共享元素过渡 -->
      <SmoothImage
        :src="thumbUrl(resolvedCoverUrl, 480)"
        :srcset="thumbSrcset(resolvedCoverUrl, [480, 768, 1200])"
        sizes="(max-width: 639px) 100vw, 208px"
        :alt="article.title"
        :width="isOwnCover ? (article.cover_width ?? undefined) : (isBuiltinDefault ? 1200 : undefined)"
        :height="isOwnCover ? (article.cover_height ?? undefined) : (isBuiltinDefault ? 800 : undefined)"
        wrapper-class="aspect-[3/2] w-full"
        :img-style="{ viewTransitionName: `cover-${article.id}` }"
        loading="lazy"
        decoding="async"
        @error="onCoverError"
      />
    </NuxtLink>
    <!-- 全部候选封面（含内置默认图）均加载失败时的最终兜底，保持列表行高稳定 -->
    <div
      v-else
      class="post-thumb post-thumb-fallback"
      aria-hidden="true"
    >
      <svg
        xmlns="http://www.w3.org/2000/svg"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        stroke-width="1.5"
        stroke-linecap="round"
        stroke-linejoin="round"
        class="size-7"
      >
        <rect width="18" height="18" x="3" y="3" rx="2" />
        <circle cx="9" cy="9" r="2" />
        <path d="m21 15-3.1-3.1a2 2 0 0 0-2.8 0L6 21" />
      </svg>
    </div>
  </article>
</template>
