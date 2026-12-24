// 文章封面回退 Composable：文章未设置封面或封面加载失败时，
// 按「文章封面 -> 站点默认封面 -> 内置静态默认封面」顺序逐级降级，避免死循环与空白占位。
import { computed, ref, watch, toValue, type MaybeRefOrGetter } from 'vue'
import type { PublicSite } from './usePublicApi'
import { buildArticleCoverCandidates, DEFAULT_ARTICLE_COVER } from '~/utils/cover'

/**
 * 计算当前应渲染的文章封面 URL 与加载失败回退处理器。
 * 同步读取根布局已初始化的 `public-site` 状态，确保列表子组件不引入额外的异步边界。
 */
export function useArticleCover(articleCover: MaybeRefOrGetter<string | null | undefined>) {
  const site = useState<PublicSite | null>('public-site')
  const failedIndex = ref(0)

  const candidates = computed(() =>
    buildArticleCoverCandidates(toValue(articleCover), site.value?.default_cover_url),
  )

  watch(
    () => [toValue(articleCover), site.value?.default_cover_url],
    () => {
      failedIndex.value = 0
    },
  )

  const coverUrl = computed(() => candidates.value[failedIndex.value] ?? '')
  const isOwnCover = computed(() => {
    const own = (toValue(articleCover) ?? '').trim()
    return Boolean(own) && coverUrl.value === own
  })
  const isBuiltinDefault = computed(() => coverUrl.value === DEFAULT_ARTICLE_COVER)

  function onCoverError() {
    if (failedIndex.value < candidates.value.length) {
      failedIndex.value += 1
    }
  }

  return {
    coverUrl,
    isOwnCover,
    isBuiltinDefault,
    onCoverError,
  }
}
