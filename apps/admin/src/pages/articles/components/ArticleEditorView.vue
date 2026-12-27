<script setup lang="ts">
/** 独立文章编辑视图：左栏全高 Markdown 编辑器 + 右栏分组 Tabs（基础 / SEO / 高级 / 历史）。 */
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { onBeforeRouteLeave, useRouter } from 'vue-router'
import { useColorMode } from '@vueuse/core'
import { toast } from 'vue-sonner'
import type Vditor from 'vditor'
import {
  ArrowLeftIcon,
  CheckIcon,
  ChevronDownIcon,
  CircleAlertIcon,
  HistoryIcon,
  ImagePlusIcon,
  LoaderCircleIcon,
  LockIcon,
  Minimize2Icon,
  PlusIcon,
  RotateCcwIcon,
  SaveIcon,
  SendIcon,
  SparklesIcon,
  TriangleAlertIcon,
  XIcon,
} from '@lucide/vue'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { Input } from '@/components/ui/input'
import { Kbd } from '@/components/ui/kbd'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { Switch } from '@/components/ui/switch'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { Textarea } from '@/components/ui/textarea'
import {
  articlesApi,
  type AdminArticle,
  type ArticleCategory,
  type ArticleRevision,
  type ArticleTag,
  type ArticlePreflight,
  type CreateArticlePayload,
} from '@/modules/articles/api/articles'
import {
  clearBackup,
  isBackupNewer,
  readBackup,
  useArticleAutosave,
  type ArticleBackup,
} from '@/modules/articles/composables/useArticleAutosave'
import { useSessionStore } from '@/modules/auth/stores/session'
import {
  MEDIA_MAX_FILE_SIZE,
  MEDIA_UPLOAD_ACCEPT,
  mediaApi,
  validateMediaFiles,
} from '@/modules/media/api/media'
import type { MediaAsset } from '@/modules/media/api/media'
import { getApiError, getApiErrorCode } from '@/shared/api/client'
import { useDebouncedWatch } from '@/composables/use-debounced-watch'
import AppConfirmDialog from '@/shared/components/AppConfirmDialog.vue'
import AppMediaPicker from '@/shared/components/AppMediaPicker.vue'
import ArticleAiAssistDialog, {
  type AiAssistApplyPayload,
  type AiAssistFeature,
} from './ArticleAiAssistDialog.vue'
import ArticleSchedulePreviewDialog from './ArticleSchedulePreviewDialog.vue'
import ArticleInternalLinksDialog from './ArticleInternalLinksDialog.vue'
import { contentMaintenanceApi, type ContentSuggestion } from '@/modules/content-maintenance/api'
import { applyInternalLink } from '@/modules/articles/utils/internalLinks'

const props = defineProps<{
  /** null 表示新建文章（/articles/new）；数字表示编辑既有文章（/articles/:id）。 */
  articleId: number | null
}>()

const router = useRouter()
const session = useSessionStore()
const colorMode = useColorMode()

const activePanelTab = ref<'basic' | 'seo' | 'advanced' | 'history'>('basic')

const title = ref('')
const slug = ref('')
const summary = ref('')
const aiBrief = ref('')
const content = ref('')
const coverUrl = ref('')
const seoKeywords = ref<string[]>([])
const seoTitle = ref('')
const seoDescription = ref('')
const canonicalUrl = ref('')
const noindex = ref(false)
const preflightReport = ref<ArticlePreflight | null>(null)
const checkingPreflight = ref(false)
const keywordInput = ref('')
const keywordError = ref('')
const allowComments = ref(true)
const isPinned = ref(false)
const categoryId = ref<number | null>(null)
const tagIds = ref<number[]>([])
const passwordProtected = ref(false)
const newPassword = ref('')
const clearPassword = ref(false)
const passwordError = ref('')
const categories = ref<ArticleCategory[]>([])
const tags = ref<ArticleTag[]>([])
const taxonomyLoading = ref(false)
const taxonomyError = ref('')
const newCategoryName = ref('')
const newTagName = ref('')
const creatingTaxonomy = ref<'category' | 'tag' | null>(null)
const saving = ref(false)
const saveIntent = ref<'draft' | 'publish' | null>(null)
const loadingArticle = ref(false)
const loadedArticle = ref<AdminArticle | null>(null)
const saveError = ref('')
const titleError = ref('')
const conflict = ref(false)
const revisions = ref<ArticleRevision[]>([])
const revisionsLoading = ref(false)
const revisionsError = ref('')
const expandedRevisionNo = ref<number | null>(null)
const restoreConfirmOpen = ref(false)
const pendingRestore = ref<ArticleRevision | null>(null)
const restoring = ref(false)
const savedSnapshot = ref('')
const dirtyState = ref(false)
const coverPickerOpen = ref(false)
const backupPrompt = ref<ArticleBackup | null>(null)
const editorNotice = ref('')
const aiDialogOpen = ref(false)
const aiFeature = ref<AiAssistFeature>('rewrite')
const aiRequest = ref<Record<string, string>>({})
const applyingAiTags = ref(false)
const leaveConfirmOpen = ref(false)
const pendingRoutePath = ref<string | null>(null)
let allowLeaveOnce = false

const vditorEl = ref<HTMLElement | null>(null)
const editorFullscreen = ref(false)
let vditorInstance: Vditor | null = null
let fullscreenObserver: MutationObserver | null = null
let loadGeneration = 0
let applyingServerState = false
let noticeTimer: ReturnType<typeof setTimeout> | undefined
let latestSnapshot = ''

const characterCount = computed(() => content.value.length)
const editing = computed(() => Boolean(loadedArticle.value ?? props.articleId !== null))
const currentArticleId = computed(() => loadedArticle.value?.id ?? props.articleId ?? null)
const currentStatus = computed(() => loadedArticle.value?.status ?? 'draft')
const canSave = computed(() => !loadingArticle.value && (props.articleId === null || loadedArticle.value !== null))
const currentStatusText = computed(() => {
  if (currentStatus.value === 'published') return '已发布'
  if (currentStatus.value === 'scheduled') return '定时发布'
  if (currentStatus.value === 'recycled') return '回收站'
  return '草稿'
})
const schedulePreviewOpen = ref(false)
const internalLinksOpen = ref(false)
const currentStatusVariant = computed<'success' | 'secondary' | 'outline'>(() => {
  if (currentStatus.value === 'published') return 'success'
  if (currentStatus.value === 'recycled') return 'outline'
  return 'secondary'
})

const autosave = useArticleAutosave({
  articleId: () => currentArticleId.value,
  baseUpdatedAt: () => loadedArticle.value?.updated_at ?? null,
  buildSnapshot: () => ({ payload: buildPayload(), snapshot: latestSnapshot }),
  save: (articleId, payload) => {
    const base = loadedArticle.value
    return articlesApi.update(articleId, { ...payload, expected_version: base?.version ?? 0 })
  },
  onSaved: (saved, sent) => {
    loadedArticle.value = saved
    savedSnapshot.value = sent.snapshot
    refreshDirty()
  },
  onConflict: () => {
    conflict.value = true
  },
})

const autosaveStatusText = computed(() => {
  switch (autosave.phase.value) {
    case 'pending':
      return '等待自动保存…'
    case 'saving':
      return '正在自动保存…'
    case 'saved':
      return '已自动保存'
    case 'offline':
      return '离线：已备份到本地，网络恢复后将自动续存'
    case 'conflict':
      return '版本冲突，等待处理'
    case 'failed':
      return autosave.lastError.value || '自动保存失败'
    case 'backed_up':
      return '已备份到本地（尚未保存到服务器）'
    default:
      return ''
  }
})

const autosaveStatusTone = computed(() => {
  if (autosave.phase.value === 'failed' || autosave.phase.value === 'conflict') return 'text-destructive'
  if (autosave.phase.value === 'offline' || autosave.phase.value === 'backed_up') return 'text-warning'
  return 'text-muted-foreground'
})

const saveShortcutHint = computed(() =>
  typeof navigator !== 'undefined' && navigator.userAgent.includes('Mac OS') ? '⌘S' : 'Ctrl+S',
)

async function initForArticleId(id: number | null) {
  loadGeneration += 1
  const generation = loadGeneration
  destroyVditor()
  autosave.reset()
  resetEditor()
  void loadTaxonomy()
  await nextTick()
  if (id !== null) {
    await openExistingEditor(id, generation)
  } else {
    void createVditor()
    checkBackupPrompt(null)
  }
}

watch(() => props.articleId, (id) => {
  void initForArticleId(id)
})

onMounted(() => {
  void initForArticleId(props.articleId)
  window.addEventListener('online', handleOnline)
  window.addEventListener('keydown', handleGlobalKeydown)
  window.addEventListener('beforeunload', handleBeforeUnload)
})

onBeforeUnmount(() => {
  window.removeEventListener('online', handleOnline)
  window.removeEventListener('keydown', handleGlobalKeydown)
  window.removeEventListener('beforeunload', handleBeforeUnload)
  if (noticeTimer) clearTimeout(noticeTimer)
  destroyVditor()
  autosave.dispose()
})

useDebouncedWatch(
  [title, slug, summary, aiBrief, content, coverUrl, seoKeywords, allowComments, isPinned, categoryId, tagIds, newPassword, clearPassword],
  () => {
    const snapshot = computeSnapshot()
    dirtyState.value = snapshot !== savedSnapshot.value
    if (applyingServerState || loadingArticle.value) return
    if (snapshot === savedSnapshot.value) return
    autosave.notifyChange()
  },
  500,
)

watch(
  () => colorMode.state.value,
  (mode) => {
    if (!vditorInstance) return
    const dark = mode === 'dark'
    vditorInstance.setTheme(dark ? 'dark' : 'classic', dark ? 'dark' : 'light', dark ? 'native' : 'github')
  },
)

onBeforeRouteLeave((to) => {
  if (allowLeaveOnce) {
    allowLeaveOnce = false
    return true
  }
  refreshDirty()
  if (!dirtyState.value) return true
  pendingRoutePath.value = to.fullPath
  leaveConfirmOpen.value = true
  return false
})

function handleBeforeUnload(event: BeforeUnloadEvent) {
  refreshDirty()
  if (dirtyState.value) {
    event.preventDefault()
    event.returnValue = ''
  }
}

function handleOnline() {
  if (autosave.phase.value === 'offline') void autosave.flush()
}

function handleGlobalKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape' && editorFullscreen.value && !event.defaultPrevented) {
    event.preventDefault()
    exitEditorFullscreen()
    return
  }
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 's') {
    event.preventDefault()
    void saveArticle(false)
  }
}

async function loadVditor() {
  const [{ default: VditorCtor }] = await Promise.all([
    import('vditor'),
    import('vditor/dist/index.css'),
  ])
  return VditorCtor
}

function mountVditor(VditorCtor: typeof Vditor, initialValue: string) {
  if (!vditorEl.value || vditorInstance) return
  const dark = colorMode.state.value === 'dark'
  vditorInstance = new VditorCtor(vditorEl.value, {
    mode: 'ir',
    theme: dark ? 'dark' : 'classic',
    preview: {
      theme: { current: dark ? 'dark' : 'light' },
      hljs: { style: dark ? 'native' : 'github' },
    },
    // 运行期资产走 npmmirror；升级 vditor 依赖时需同步版本号。
    cdn: 'https://registry.npmmirror.com/vditor/3.11.3/files',
    minHeight: 540,
    toolbarConfig: { pin: true },
    cache: { enable: false },
    counter: { enable: true, max: 100000 },
    placeholder: '使用 Markdown 编写正文，支持粘贴或拖拽图片上传...',
    value: initialValue,
    input: (value) => {
      if (applyingServerState) return
      content.value = value
    },
    upload: {
      accept: MEDIA_UPLOAD_ACCEPT,
      multiple: true,
      max: MEDIA_MAX_FILE_SIZE,
      fieldName: 'file[]',
      handler: (files: File[]) => handleVditorUpload(files) as Promise<string> | Promise<null>,
    },
  })
  if (vditorEl.value) {
    const element = vditorEl.value
    fullscreenObserver?.disconnect()
    fullscreenObserver = new MutationObserver(() => {
      editorFullscreen.value = element.classList.contains('vditor--fullscreen')
    })
    fullscreenObserver.observe(element, { attributes: true, attributeFilter: ['class'] })
  }
}

async function createVditor() {
  if (!vditorEl.value || vditorInstance) return
  const VditorCtor = await loadVditor()
  await nextTick()
  mountVditor(VditorCtor, content.value)
}

async function openExistingEditor(articleId: number, generation: number) {
  const [VditorCtor] = await Promise.all([loadVditor(), loadArticle(articleId)])
  if (generation !== loadGeneration) return
  await nextTick()
  if (generation !== loadGeneration) return
  mountVditor(VditorCtor, backupPrompt.value?.payload.markdown_source ?? content.value)
}

function exitEditorFullscreen() {
  const element = vditorEl.value
  if (!element?.classList.contains('vditor--fullscreen')) return
  const trigger = element.querySelector<HTMLButtonElement>('button[data-type="fullscreen"]')
  // 优先走 Vditor 自己的切换路径，同步恢复工具栏状态、图标与 body 滚动。
  trigger?.click()
  if (element.classList.contains('vditor--fullscreen')) {
    element.classList.remove('vditor--fullscreen')
    element.style.zIndex = ''
    document.body.style.overflow = ''
  }
  editorFullscreen.value = false
  trigger?.focus({ preventScroll: true })
}

function destroyVditor() {
  exitEditorFullscreen()
  fullscreenObserver?.disconnect()
  fullscreenObserver = null
  editorFullscreen.value = false
  if (!vditorInstance) return
  try {
    vditorInstance.destroy()
  } catch {
    // 销毁阶段内部异常不影响页面卸载。
  }
  vditorInstance = null
}

async function handleVditorUpload(files: File[]): Promise<string | null> {
  const validationError = validateMediaFiles(files)
  if (validationError) return validationError
  try {
    const uploaded = await mediaApi.upload(files)
    const markdown = uploaded
      .map((asset) => `![${asset.alt || asset.original_name}](${asset.url})`)
      .join('\n')
    vditorInstance?.insertValue(`${markdown}\n`)
    if (uploaded.some((asset) => asset.duplicate_of != null)) {
      showEditorNotice('部分图片与媒体库已有内容相同，已自动复用原文件。')
    }
    return null
  } catch (requestError) {
    return getApiError(requestError, '图片上传失败')
  }
}

function showEditorNotice(message: string) {
  editorNotice.value = message
  if (noticeTimer) clearTimeout(noticeTimer)
  noticeTimer = setTimeout(() => {
    editorNotice.value = ''
  }, 5000)
}

function openAiAssist(feature: AiAssistFeature) {
  if (!vditorInstance) return
  if (feature === 'rewrite') {
    const selection = vditorInstance.getSelection().trim()
    if (!selection) {
      toast.warning('请先在正文中选中要改写的文本。')
      return
    }
    if (selection.length > 8000) {
      toast.warning('选中内容不能超过 8000 字。')
      return
    }
    aiRequest.value = { text: selection }
  } else {
    if (!content.value.trim()) {
      toast.warning('请先编写正文内容，再使用 AI 助手。')
      return
    }
    aiRequest.value = { title: title.value.trim(), content: content.value }
  }
  aiFeature.value = feature
  aiDialogOpen.value = true
}

function handleAiApply(payload: AiAssistApplyPayload) {
  if (aiFeature.value === 'rewrite' && payload.text) {
    vditorInstance?.deleteValue()
    vditorInstance?.insertValue(payload.text)
    return
  }
  if ((aiFeature.value === 'summary' || aiFeature.value === 'brief') && payload.text) {
    if (aiFeature.value === 'summary') summary.value = payload.text.trim()
    else aiBrief.value = payload.text.trim()
    activePanelTab.value = 'seo'
    return
  }
  if (aiFeature.value === 'metadata') {
    if (payload.slug) slug.value = payload.slug
    if (payload.description) summary.value = payload.description
    if (payload.keywords?.length) {
      const merged = [...seoKeywords.value]
      for (const keyword of payload.keywords) {
        if (merged.length >= 20) break
        if (!merged.includes(keyword)) merged.push(keyword)
      }
      seoKeywords.value = merged
    }
    activePanelTab.value = 'seo'
  }
  if (aiFeature.value === 'tags' && payload.tags?.length) {
    void applyAiTags(payload.tags)
  }
}

async function applyAiTags(names: string[]) {
  if (applyingAiTags.value) return
  applyingAiTags.value = true
  try {
    const merged = [...tagIds.value]
    for (const name of names) {
      const trimmed = name.trim()
      if (!trimmed) continue
      let tag = tags.value.find(item => item.name === trimmed)
      if (!tag) {
        tag = await articlesApi.createTag(trimmed)
        tags.value = [...tags.value, tag]
      }
      if (!merged.includes(tag.id)) merged.push(tag.id)
    }
    tagIds.value = merged
    toast.success('AI 推荐标签已选中，未存在的标签已自动创建。')
  } catch (requestError) {
    toast.error(getApiError(requestError, '标签创建失败，部分标签未能选中'))
  } finally {
    applyingAiTags.value = false
  }
}

function handleCoverSelect(asset: MediaAsset) {
  coverUrl.value = asset.url
  coverPickerOpen.value = false
}

function checkBackupPrompt(article: AdminArticle | null) {
  const backup = readBackup(window.localStorage, article?.id ?? null)
  if (!backup) return
  if (article && !isBackupNewer(backup, article.updated_at)) {
    clearBackup(window.localStorage, article.id)
    return
  }
  backupPrompt.value = backup
}

function restoreBackup() {
  const backup = backupPrompt.value
  if (!backup) return
  const { payload } = backup
  title.value = payload.title
  slug.value = payload.slug ?? slug.value
  summary.value = payload.summary
  aiBrief.value = payload.ai_brief ?? ''
  content.value = payload.markdown_source
  vditorInstance?.setValue(payload.markdown_source)
  coverUrl.value = payload.cover_url ?? ''
  seoKeywords.value = [...(payload.seo_keywords ?? [])]
  allowComments.value = payload.allow_comments ?? true
  isPinned.value = payload.is_pinned ?? false
  categoryId.value = payload.category_id ?? null
  tagIds.value = [...(payload.tag_ids ?? [])]
  backupPrompt.value = null
}

function discardBackup() {
  clearBackup(window.localStorage, currentArticleId.value)
  backupPrompt.value = null
  const article = loadedArticle.value
  if (!article) return
  applyingServerState = true
  content.value = article.markdown_source
  vditorInstance?.setValue(article.markdown_source)
  void nextTick(() => {
    applyingServerState = false
  })
}

function formSnapshot() {
  return JSON.stringify({
    title: title.value,
    slug: slug.value,
    summary: summary.value,
    aiBrief: aiBrief.value,
    content: content.value,
    coverUrl: coverUrl.value,
    seoKeywords: seoKeywords.value,
    allowComments: allowComments.value,
    isPinned: isPinned.value,
    categoryId: categoryId.value,
    tagIds: [...tagIds.value].sort((left, right) => left - right),
    newPassword: newPassword.value,
    clearPassword: clearPassword.value,
  })
}

function computeSnapshot() {
  latestSnapshot = formSnapshot()
  return latestSnapshot
}

function refreshDirty() {
  dirtyState.value = computeSnapshot() !== savedSnapshot.value
}

function resetEditor() {
  activePanelTab.value = 'basic'
  title.value = ''
  slug.value = ''
  summary.value = ''
  aiBrief.value = ''
  content.value = ''
  coverUrl.value = ''
  seoKeywords.value = []
  seoTitle.value = ''
  seoDescription.value = ''
  canonicalUrl.value = ''
  noindex.value = false
  preflightReport.value = null
  keywordInput.value = ''
  keywordError.value = ''
  allowComments.value = true
  isPinned.value = false
  categoryId.value = null
  tagIds.value = []
  passwordProtected.value = false
  newPassword.value = ''
  clearPassword.value = false
  passwordError.value = ''
  saveError.value = ''
  titleError.value = ''
  conflict.value = false
  backupPrompt.value = null
  editorNotice.value = ''
  coverPickerOpen.value = false
  loadedArticle.value = null
  loadingArticle.value = false
  saveIntent.value = null
  taxonomyError.value = ''
  newCategoryName.value = ''
  newTagName.value = ''
  revisions.value = []
  revisionsError.value = ''
  expandedRevisionNo.value = null
  restoreConfirmOpen.value = false
  pendingRestore.value = null
  savedSnapshot.value = formSnapshot()
  latestSnapshot = savedSnapshot.value
  dirtyState.value = false
}

function applyArticle(article: AdminArticle) {
  applyingServerState = true
  loadedArticle.value = article
  title.value = article.title
  slug.value = article.slug
  summary.value = article.summary
  aiBrief.value = article.ai_brief ?? ''
  content.value = article.markdown_source
  vditorInstance?.setValue(article.markdown_source)
  coverUrl.value = article.cover_url ?? ''
  seoKeywords.value = [...article.seo_keywords]
  seoTitle.value = article.seo_title ?? ''
  seoDescription.value = article.seo_description ?? ''
  canonicalUrl.value = article.canonical_url ?? ''
  noindex.value = article.noindex
  preflightReport.value = null
  allowComments.value = article.allow_comments
  isPinned.value = article.is_pinned
  categoryId.value = article.category_id ?? null
  tagIds.value = [...article.tag_ids]
  passwordProtected.value = article.password_protected
  newPassword.value = ''
  clearPassword.value = false
  passwordError.value = ''
  conflict.value = false
  savedSnapshot.value = formSnapshot()
  latestSnapshot = savedSnapshot.value
  dirtyState.value = false
  void nextTick(() => {
    applyingServerState = false
  })
}

async function loadTaxonomy() {
  taxonomyLoading.value = true
  taxonomyError.value = ''
  try {
    const [loadedCategories, loadedTags] = await Promise.all([
      articlesApi.listAllCategories(),
      articlesApi.listAllTags(),
    ])
    categories.value = loadedCategories
    tags.value = loadedTags
  } catch (requestError) {
    taxonomyError.value = getApiError(requestError, '分类和标签加载失败')
  } finally {
    taxonomyLoading.value = false
  }
}

async function loadArticle(articleId: number) {
  loadingArticle.value = true
  saveError.value = ''
  try {
    const article = await articlesApi.get(articleId)
    applyArticle(article)
    checkBackupPrompt(article)
    void loadRevisions(articleId)
  } catch (requestError) {
    saveError.value = getApiError(requestError, '文章加载失败')
  } finally {
    loadingArticle.value = false
  }
}

async function loadRevisions(articleId: number) {
  revisionsLoading.value = true
  revisionsError.value = ''
  try {
    revisions.value = await articlesApi.listRevisions(articleId)
  } catch (requestError) {
    revisionsError.value = getApiError(requestError, '历史版本加载失败')
  } finally {
    revisionsLoading.value = false
  }
}

function commitKeywordInput() {
  const raw = keywordInput.value.replace(/，/g, ',')
  keywordError.value = ''
  if (!raw.trim()) {
    keywordInput.value = ''
    return
  }
  for (const part of raw.split(',').map((value) => value.trim()).filter(Boolean)) {
    if (part.length > 50) {
      keywordError.value = '每个关键词不能超过 50 个字符'
      continue
    }
    if (seoKeywords.value.includes(part)) continue
    if (seoKeywords.value.length >= 20) {
      keywordError.value = '最多添加 20 个关键词'
      break
    }
    seoKeywords.value = [...seoKeywords.value, part]
  }
  keywordInput.value = ''
}

function handleKeywordKeydown(event: KeyboardEvent) {
  if (event.key === 'Enter' || event.key === ',') {
    event.preventDefault()
    keywordError.value = ''
    commitKeywordInput()
  }
}

function removeKeyword(keyword: string) {
  keywordError.value = ''
  seoKeywords.value = seoKeywords.value.filter((value) => value !== keyword)
}

function buildPayload(): CreateArticlePayload {
  const payload: CreateArticlePayload = {
    title: title.value.trim(),
    summary: summary.value.trim(),
    markdown_source: content.value,
    category_id: categoryId.value,
    cover_url: coverUrl.value.trim() || null,
    seo_keywords: [...seoKeywords.value],
    seo_title: seoTitle.value.trim() || null,
    seo_description: seoDescription.value.trim() || null,
    canonical_url: canonicalUrl.value.trim() || null,
    noindex: noindex.value,
    allow_comments: allowComments.value,
    is_pinned: isPinned.value,
    tag_ids: [...tagIds.value],
    ai_brief: aiBrief.value.trim() || null,
  }
  const trimmedSlug = slug.value.trim()
  if (trimmedSlug) payload.slug = trimmedSlug
  if (newPassword.value) payload.access_password = newPassword.value
  else if (clearPassword.value) payload.access_password = null
  return payload
}

async function runPreflight() {
  if (checkingPreflight.value) return null
  checkingPreflight.value = true
  saveError.value = ''
  try {
    preflightReport.value = await articlesApi.preflight(currentArticleId.value, buildPayload())
    activePanelTab.value = 'seo'
    return preflightReport.value
  }
  catch (requestError) {
    saveError.value = getApiError(requestError, '发布前检查失败')
    return null
  }
  finally {
    checkingPreflight.value = false
  }
}

async function persistArticle() {
  const existing = loadedArticle.value
  const payload = buildPayload()
  if (existing) {
    return articlesApi.update(existing.id, {
      ...payload,
      expected_version: existing.version,
    })
  }
  return articlesApi.create(payload)
}

async function createTaxonomy(kind: 'category' | 'tag') {
  const name = (kind === 'category' ? newCategoryName.value : newTagName.value).trim()
  if (!name || creatingTaxonomy.value) return
  creatingTaxonomy.value = kind
  taxonomyError.value = ''
  try {
    if (kind === 'category') {
      const category = await articlesApi.createCategory(name)
      categories.value = [...categories.value, category]
      categoryId.value = category.id
      newCategoryName.value = ''
    } else {
      const tag = await articlesApi.createTag(name)
      tags.value = [...tags.value, tag]
      tagIds.value = [...tagIds.value, tag.id]
      newTagName.value = ''
    }
  } catch (requestError) {
    taxonomyError.value = getApiError(requestError, '创建失败')
  } finally {
    creatingTaxonomy.value = null
  }
}

async function saveArticle(publishAfterSave: boolean) {
  commitKeywordInput()
  titleError.value = title.value.trim() ? '' : '请输入文章标题'
  passwordError.value =
    newPassword.value && newPassword.value.trim().length < 6 ? '访问密码至少需要 6 个字符' : ''
  saveError.value = ''
  if (passwordError.value) activePanelTab.value = 'advanced'
  if (titleError.value || passwordError.value || saving.value || !canSave.value) return

  autosave.reset()
  const wasNew = currentArticleId.value === null
  saving.value = true
  saveIntent.value = publishAfterSave ? 'publish' : 'draft'
  let persisted: AdminArticle | null = null
  try {
    if (publishAfterSave) {
      const report = await runPreflight()
      if (!report) return
      if (report.status === 'blocked') {
        saveError.value = '存在阻断发布的问题，请按预检结果修正后再发布'
        return
      }
    }
    persisted = await persistArticle()
    applyArticle(persisted)
    clearBackup(window.localStorage, wasNew ? null : persisted.id)
    autosave.markSavedExternally()
    const result = publishAfterSave && persisted.status === 'draft'
      ? await articlesApi.changeStatus(persisted.id, 'publish', persisted.version)
      : persisted
    if (result.status !== persisted.status) loadedArticle.value = result
    void loadRevisions(persisted.id)
    toast.success(publishAfterSave ? '文章已发布' : '已保存')
    // 新建保存成功后替换为带 ID 的编辑 URL，支持直接刷新/分享。
    if (wasNew) {
      allowLeaveOnce = true
      await router.replace(`/articles/${result.id}`)
    }
  } catch (requestError) {
    if (getApiErrorCode(requestError) === 'ARTICLE_CONFLICT') {
      conflict.value = true
    } else {
      const message = getApiError(requestError, publishAfterSave ? '文章发布失败' : '文章保存失败')
      saveError.value = publishAfterSave && persisted ? `草稿已保存，但发布失败：${message}` : message
    }
  } finally {
    saving.value = false
    saveIntent.value = null
  }
}

async function handleInternalLinkApply(suggestion: ContentSuggestion) {
  const next = applyInternalLink(content.value, suggestion)
  if (!next || !loadedArticle.value) return
  const previousVersion = loadedArticle.value.version
  content.value = next
  vditorInstance?.setValue(next)
  await saveArticle(false)
  if (loadedArticle.value && loadedArticle.value.version !== previousVersion) {
    try {
      await contentMaintenanceApi.accept(suggestion.id)
      toast.success('内链已应用并保存')
    }
    catch (error) { toast.error(getApiError(error, '正文已保存，但建议状态更新失败')) }
  }
}

function reloadAfterConflict() {
  conflict.value = false
  autosave.reset()
  if (currentArticleId.value !== null) void loadArticle(currentArticleId.value)
}

function toggleRevision(revisionNo: number) {
  expandedRevisionNo.value = expandedRevisionNo.value === revisionNo ? null : revisionNo
}

function requestRestore(revision: ArticleRevision) {
  revisionsError.value = ''
  pendingRestore.value = revision
  restoreConfirmOpen.value = true
}

async function confirmRestore() {
  const article = loadedArticle.value
  const revision = pendingRestore.value
  if (!article || !revision || restoring.value) return
  restoring.value = true
  try {
    const restored = await articlesApi.restoreRevision(article.id, revision.revision_no, article.version)
    applyArticle(restored)
    restoreConfirmOpen.value = false
    pendingRestore.value = null
    expandedRevisionNo.value = null
    await loadRevisions(restored.id)
    toast.success(`已恢复至版本 v${revision.revision_no}`)
  } catch (requestError) {
    if (getApiErrorCode(requestError) === 'ARTICLE_CONFLICT') {
      conflict.value = true
      restoreConfirmOpen.value = false
    } else {
      revisionsError.value = getApiError(requestError, '版本恢复失败')
    }
  } finally {
    restoring.value = false
  }
}

function confirmLeave() {
  leaveConfirmOpen.value = false
  autosave.reset()
  clearBackup(window.localStorage, currentArticleId.value)
  allowLeaveOnce = true
  const target = pendingRoutePath.value ?? '/articles'
  pendingRoutePath.value = null
  void router.push(target)
}

function goBack() {
  void router.push('/articles')
}

function categoryName(id: number | null) {
  if (id === null) return '无分类'
  return categories.value.find((category) => category.id === id)?.name ?? `分类 #${id}`
}

function operatorText(operatorId: number) {
  if (operatorId === session.user?.id) return session.user.display_name
  return `用户 #${operatorId}`
}

function formatRevisionTime(value: string) {
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return '-'
  return new Intl.DateTimeFormat('zh-CN', {
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    hour12: false,
  }).format(date)
}
</script>

<template>
  <div class="flex min-h-[calc(100dvh-7.5rem)] flex-col">
    <!-- 顶部粘性操作栏：-mx-4 px-4 贴满内容区边缘，防止滚动正文从两侧缝隙透出 -->
    <header class="sticky top-14 z-10 -mx-4 flex flex-wrap items-center justify-between gap-3 border-b border-border/80 bg-background/95 px-4 py-2.5 md:bg-background/90 md:backdrop-blur-sm">
      <div class="flex min-w-0 items-center gap-2.5">
        <Button variant="ghost" size="sm" class="h-8 gap-1 px-2" @click="goBack">
          <ArrowLeftIcon class="size-4" />
          返回列表
        </Button>
        <span class="h-4 w-px bg-border" aria-hidden="true" />
        <h1 class="truncate text-base font-semibold">
          {{ editing ? '编辑文章' : '写文章' }}
        </h1>
        <Badge :variant="currentStatusVariant">{{ currentStatusText }}</Badge>
        <span
          v-if="autosaveStatusText"
          class="hidden items-center gap-1.5 text-xs sm:inline-flex"
          :class="autosaveStatusTone"
          role="status"
        >
          <LoaderCircleIcon v-if="autosave.phase.value === 'saving'" class="size-3.5 animate-spin" />
          {{ autosaveStatusText }}
        </span>
      </div>

      <div class="flex shrink-0 items-center gap-2">
        <DropdownMenu>
          <DropdownMenuTrigger as-child>
            <Button variant="outline" size="sm" class="h-8 gap-1" :disabled="loadingArticle || saving">
              <SparklesIcon class="size-3.5" />
              AI 助手
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" class="w-44">
            <DropdownMenuItem @click="openAiAssist('rewrite')">改写选中文本</DropdownMenuItem>
            <DropdownMenuItem @click="openAiAssist('summary')">生成摘要</DropdownMenuItem>
            <DropdownMenuItem @click="openAiAssist('metadata')">SEO 建议</DropdownMenuItem>
            <DropdownMenuItem @click="openAiAssist('brief')">生成 AI 导读</DropdownMenuItem>
            <DropdownMenuItem @click="openAiAssist('tags')">推荐标签</DropdownMenuItem>
            <DropdownMenuItem :disabled="!loadedArticle" @click="internalLinksOpen = true">AI 内链建议</DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>

        <Button
          v-if="loadedArticle"
          variant="outline"
          size="sm"
          class="h-8 gap-1"
          :disabled="loadingArticle || saving"
          @click="schedulePreviewOpen = true"
        >
          定时 / 预览
        </Button>

        <Button
          v-if="currentStatus === 'draft'"
          variant="outline"
          size="sm"
          class="h-8"
          :disabled="saving || !canSave"
          @click="saveArticle(false)"
        >
          <LoaderCircleIcon v-if="saveIntent === 'draft'" class="animate-spin" />
          <SaveIcon v-else />
          {{ saveIntent === 'draft' ? '正在保存' : '保存草稿' }}
          <Kbd class="ml-1 hidden text-[10px] sm:inline-flex">{{ saveShortcutHint }}</Kbd>
        </Button>

        <Button
          v-if="currentStatus === 'draft'"
          size="sm"
          class="h-8"
          :disabled="saving || !canSave"
          @click="saveArticle(true)"
        >
          <LoaderCircleIcon v-if="saveIntent === 'publish'" class="animate-spin" />
          <SendIcon v-else />
          {{ saveIntent === 'publish' ? '正在发布' : '发布' }}
        </Button>
        <Button v-else size="sm" class="h-8" :disabled="saving || !canSave" @click="saveArticle(false)">
          <LoaderCircleIcon v-if="saveIntent === 'draft'" class="animate-spin" />
          <SaveIcon v-else />
          {{ saving ? '正在保存' : '保存修改' }}
          <Kbd class="ml-1 hidden bg-primary-foreground/15 text-[10px] text-primary-foreground sm:inline-flex">{{ saveShortcutHint }}</Kbd>
        </Button>
      </div>
    </header>

    <!-- 顶部醒目冲突 / 保存报错条 -->
    <div
      v-if="conflict"
      role="alert"
      class="mt-3 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-destructive/40 bg-destructive/10 px-4 py-2.5 text-xs"
    >
      <div class="flex min-w-0 items-center gap-2 text-destructive">
        <TriangleAlertIcon class="size-4 shrink-0" />
        <span class="font-medium">服务器版本已变更：</span>
        <span class="text-foreground/80">文章已在别处被修改，无法直接保存。</span>
      </div>
      <div class="flex shrink-0 items-center gap-2">
        <Button variant="outline" size="sm" class="h-7" :disabled="loadingArticle" @click="reloadAfterConflict">
          <LoaderCircleIcon v-if="loadingArticle" class="animate-spin" />
          重新加载
        </Button>
        <Button variant="ghost" size="sm" class="h-7" @click="conflict = false">保留本地副本</Button>
      </div>
    </div>
    <div
      v-else-if="saveError"
      role="alert"
      class="mt-3 flex items-center gap-2 rounded-lg border border-destructive/40 bg-destructive/10 px-4 py-2.5 text-xs font-medium text-destructive"
    >
      <CircleAlertIcon class="size-4 shrink-0" />
      {{ saveError }}
    </div>

    <div
      v-if="backupPrompt"
      role="alert"
      class="mt-3 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-warning/40 bg-warning/10 px-4 py-2.5 text-xs"
    >
      <div class="flex items-center gap-2 text-warning">
        <TriangleAlertIcon class="size-4 shrink-0" />
        <span>检测到比服务器更新的本地备份（{{ formatRevisionTime(backupPrompt.saved_at) }}）。</span>
      </div>
      <div class="flex shrink-0 items-center gap-2">
        <Button variant="outline" size="sm" class="h-7" @click="restoreBackup">恢复本地备份</Button>
        <Button variant="ghost" size="sm" class="h-7" @click="discardBackup">丢弃备份</Button>
      </div>
    </div>

    <!-- 主编辑区：左正文 + 右分组 Tabs 设置栏 -->
    <div class="mt-4 grid flex-1 gap-6 lg:grid-cols-[minmax(0,1fr)_340px]">
      <section class="min-w-0 space-y-4" aria-label="文章正文">
        <div class="space-y-1.5">
          <Input
            id="article-title"
            v-model="title"
            class="h-14 border-0 border-b border-border/80 bg-transparent px-0 text-2xl font-bold tracking-tight shadow-none placeholder:text-muted-foreground/45 focus-visible:border-primary focus-visible:ring-0 sm:text-3xl"
            placeholder="输入文章标题…"
            :aria-invalid="Boolean(titleError)"
            aria-label="文章标题"
            @update:model-value="titleError = ''"
          />
          <p
            v-if="titleError"
            role="alert"
            class="flex items-center gap-1.5 text-xs font-medium text-destructive"
          >
            <CircleAlertIcon class="size-3.5" />
            {{ titleError }}
          </p>
        </div>

        <div class="flex items-center justify-between gap-2 text-xs text-muted-foreground">
          <span v-if="loadingArticle" class="flex items-center gap-1.5">
            <LoaderCircleIcon class="size-3.5 animate-spin" />
            正在加载文章…
          </span>
          <span v-else-if="editorNotice">{{ editorNotice }}</span>
          <span v-else>正文支持 Markdown，可直接粘贴或拖拽图片上传</span>
          <span class="tabular-nums">{{ characterCount }} 字符</span>
        </div>

        <div ref="vditorEl" class="min-h-[540px] w-full" aria-label="文章正文" />
      </section>

      <!-- 右侧分组设置栏 -->
      <aside class="min-w-0 rounded-xl border bg-card p-4 lg:sticky lg:top-28 lg:max-h-[calc(100dvh-8.5rem)] lg:overflow-y-auto" aria-label="文章设置">
        <Tabs v-model="activePanelTab" class="w-full">
          <TabsList class="grid w-full grid-cols-4">
            <TabsTrigger value="basic">基础</TabsTrigger>
            <TabsTrigger value="seo">SEO</TabsTrigger>
            <TabsTrigger value="advanced">高级</TabsTrigger>
            <TabsTrigger value="history">历史</TabsTrigger>
          </TabsList>

          <!-- 基础 -->
          <TabsContent value="basic" class="mt-4 space-y-5">
            <div class="space-y-1.5">
              <label for="article-slug" class="text-xs font-medium">Slug</label>
              <Input
                id="article-slug"
                v-model="slug"
                class="h-9 text-sm"
                :placeholder="editing ? '留空保持当前 Slug' : '留空按标题自动生成'"
              />
              <p class="text-xs text-muted-foreground">
                {{ slug.trim() ? `将保存为：/${slug.trim()}` : editing ? '留空则不修改当前 Slug。' : '保存时按标题自动生成。' }}
              </p>
            </div>

            <div class="space-y-2">
              <span class="text-xs font-medium">封面</span>
              <div
                v-if="coverUrl"
                class="group relative overflow-hidden rounded-lg border bg-muted"
              >
                <img :src="coverUrl" alt="封面预览" class="aspect-[16/9] w-full object-cover" />
                <div class="absolute inset-0 flex items-center justify-center gap-2 bg-black/50 opacity-0 backdrop-blur-[2px] transition-opacity group-hover:opacity-100 group-focus-within:opacity-100">
                  <Button type="button" variant="secondary" size="sm" class="h-7 text-xs" :disabled="saving" @click="coverPickerOpen = true">
                    更换封面
                  </Button>
                  <Button type="button" variant="destructive" size="sm" class="h-7 text-xs" :disabled="saving" @click="coverUrl = ''">
                    清除
                  </Button>
                </div>
              </div>
              <button
                v-else
                type="button"
                class="flex aspect-[16/9] w-full flex-col items-center justify-center gap-1.5 rounded-lg border border-dashed border-border/80 bg-muted/25 text-xs text-muted-foreground transition-colors hover:border-primary/50 hover:bg-muted/45 hover:text-foreground disabled:pointer-events-none disabled:opacity-50"
                :disabled="saving"
                @click="coverPickerOpen = true"
              >
                <ImagePlusIcon :stroke-width="1.75" class="size-5 opacity-75" />
                <span>从媒体库选择封面</span>
              </button>
            </div>

            <div class="space-y-2">
              <label for="article-category" class="text-xs font-medium">分类</label>
              <Select
                :model-value="categoryId == null ? '__none__' : String(categoryId)"
                :disabled="taxonomyLoading || saving"
                @update:model-value="(val) => { categoryId = val === '__none__' ? null : Number(val) }"
              >
                <SelectTrigger id="article-category" class="w-full">
                  <SelectValue placeholder="未选择分类" />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="__none__">未选择分类</SelectItem>
                  <SelectItem v-for="category in categories" :key="category.id" :value="String(category.id)">
                    {{ category.name }}
                  </SelectItem>
                </SelectContent>
              </Select>
              <div class="flex gap-2">
                <Input v-model="newCategoryName" class="h-8 text-xs" placeholder="快速新建分类" @keydown.enter.prevent="createTaxonomy('category')" />
                <Button type="button" size="icon-sm" variant="outline" :disabled="!newCategoryName.trim() || creatingTaxonomy !== null" aria-label="新建分类" @click="createTaxonomy('category')">
                  <LoaderCircleIcon v-if="creatingTaxonomy === 'category'" class="animate-spin" />
                  <PlusIcon v-else />
                </Button>
              </div>
            </div>

            <div class="space-y-2">
              <div class="flex items-center justify-between gap-2">
                <span class="flex items-center gap-1.5 text-xs font-medium">
                  标签
                  <Badge v-if="tagIds.length > 0" variant="secondary" class="h-4 px-1.5 text-[10px] tabular-nums">
                    {{ tagIds.length }}
                  </Badge>
                </span>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  class="h-7 gap-1 px-2 text-xs"
                  :disabled="loadingArticle || saving"
                  @click="openAiAssist('tags')"
                >
                  <SparklesIcon class="size-3" />
                  AI 推荐
                </Button>
              </div>
              <div v-if="tags.length" class="flex flex-wrap gap-1.5">
                <label
                  v-for="tag in tags"
                  :key="tag.id"
                  class="inline-flex cursor-pointer items-center gap-1 rounded-md border px-2 py-1 text-xs transition-colors hover:border-primary/40 has-[:checked]:border-primary has-[:checked]:bg-primary/10 has-[:checked]:font-medium has-[:checked]:text-primary"
                >
                  <input v-model="tagIds" type="checkbox" class="sr-only" :value="tag.id" :disabled="saving" />
                  <CheckIcon v-if="tagIds.includes(tag.id)" :stroke-width="2" class="size-3 shrink-0" />
                  {{ tag.name }}
                </label>
              </div>
              <p v-else class="text-xs text-muted-foreground">暂无标签</p>
              <div class="flex gap-2">
                <Input v-model="newTagName" class="h-8 text-xs" placeholder="快速新建标签" @keydown.enter.prevent="createTaxonomy('tag')" />
                <Button type="button" size="icon-sm" variant="outline" :disabled="!newTagName.trim() || creatingTaxonomy !== null" aria-label="新建标签" @click="createTaxonomy('tag')">
                  <LoaderCircleIcon v-if="creatingTaxonomy === 'tag'" class="animate-spin" />
                  <PlusIcon v-else />
                </Button>
              </div>
            </div>

            <p v-if="taxonomyError" role="alert" class="text-xs font-medium text-destructive">{{ taxonomyError }}</p>
          </TabsContent>

          <!-- SEO -->
          <TabsContent value="seo" class="mt-4 space-y-5">
            <Button type="button" variant="outline" class="w-full" :disabled="checkingPreflight || saving" @click="runPreflight">
              <LoaderCircleIcon v-if="checkingPreflight" class="animate-spin" />
              <CircleAlertIcon v-else />
              {{ checkingPreflight ? '正在检查…' : '发布前检查' }}
            </Button>
            <div v-if="preflightReport" class="rounded-lg border p-3 text-xs" :class="preflightReport.status === 'blocked' ? 'border-destructive/40' : ''">
              <p class="font-medium">{{ preflightReport.status === 'pass' ? '检查通过' : preflightReport.status === 'blocked' ? '存在阻断问题' : '检查通过，有改进建议' }}</p>
              <ul class="mt-2 space-y-1.5">
                <li v-for="issue in preflightReport.issues" :key="`${issue.code}-${issue.message}`" :class="issue.severity === 'blocker' ? 'text-destructive' : 'text-muted-foreground'">
                  {{ issue.severity === 'blocker' ? '必须修复' : '建议' }} · {{ issue.message }}
                </li>
              </ul>
            </div>
            <div class="space-y-1.5">
              <label for="article-seo-title" class="text-xs font-medium">SEO 标题</label>
              <Input id="article-seo-title" v-model="seoTitle" maxlength="200" placeholder="留空使用文章标题" />
            </div>
            <div class="space-y-1.5">
              <label for="article-seo-description" class="text-xs font-medium">SEO 描述</label>
              <Textarea id="article-seo-description" v-model="seoDescription" maxlength="500" class="min-h-20" placeholder="留空使用文章摘要" />
            </div>
            <div class="space-y-1.5">
              <label for="article-canonical" class="text-xs font-medium">Canonical URL</label>
              <Input id="article-canonical" v-model="canonicalUrl" type="url" placeholder="留空使用本站文章地址" />
            </div>
            <div class="flex items-center justify-between gap-3">
              <label for="article-noindex" class="text-xs font-medium">禁止搜索引擎索引</label>
              <Switch id="article-noindex" v-model="noindex" />
            </div>
            <div class="space-y-1.5">
              <div class="flex items-center justify-between gap-2">
                <label for="article-summary" class="text-xs font-medium">摘要</label>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  class="h-7 gap-1 px-2 text-xs"
                  :disabled="loadingArticle || saving"
                  @click="openAiAssist('summary')"
                >
                  <SparklesIcon class="size-3" />
                  AI 生成
                </Button>
              </div>
              <Textarea id="article-summary" v-model="summary" class="min-h-28 resize-y" placeholder="简要说明文章内容，用于列表与搜索结果展示" />
            </div>

            <div class="space-y-1.5">
              <div class="flex items-center justify-between gap-2">
                <label for="article-ai-brief" class="text-xs font-medium">AI 导读</label>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  class="h-7 gap-1 px-2 text-xs"
                  :disabled="loadingArticle || saving"
                  @click="openAiAssist('brief')"
                >
                  <SparklesIcon class="size-3" />
                  AI 生成
                </Button>
              </div>
              <Textarea
                id="article-ai-brief"
                v-model="aiBrief"
                class="min-h-24 resize-y"
                placeholder="150 字以内的 AI 导读，生成后可直接编辑"
              />
              <p class="text-xs text-muted-foreground">展示在文章详情页头部，留空则不显示。</p>
            </div>

            <div class="space-y-1.5">
              <label for="article-keywords" class="text-xs font-medium">SEO 关键词</label>
              <div v-if="seoKeywords.length" class="flex flex-wrap gap-1.5">
                <span
                  v-for="keyword in seoKeywords"
                  :key="keyword"
                  class="inline-flex items-center gap-1 rounded-md border bg-muted/40 px-2 py-0.5 text-xs"
                >
                  {{ keyword }}
                  <button
                    type="button"
                    class="text-muted-foreground hover:text-foreground"
                    :aria-label="`移除关键词 ${keyword}`"
                    :disabled="saving"
                    @click="removeKeyword(keyword)"
                  >
                    <XIcon class="size-3" />
                  </button>
                </span>
              </div>
              <Input
                id="article-keywords"
                v-model="keywordInput"
                class="h-9 text-sm"
                placeholder="回车或逗号分隔，最多 20 个"
                :disabled="saving"
                @keydown="handleKeywordKeydown"
                @blur="commitKeywordInput"
              />
              <p v-if="keywordError" role="alert" class="text-xs font-medium text-destructive">{{ keywordError }}</p>
            </div>
          </TabsContent>

          <!-- 高级 -->
          <TabsContent value="advanced" class="mt-4 space-y-5">
            <div class="space-y-3">
              <div class="flex items-center justify-between gap-3">
                <label for="article-allow-comments" class="cursor-pointer text-sm font-medium">允许评论</label>
                <Switch id="article-allow-comments" v-model="allowComments" :disabled="saving" />
              </div>
              <div class="flex items-center justify-between gap-3">
                <label for="article-is-pinned" class="cursor-pointer text-sm font-medium">置顶文章</label>
                <Switch id="article-is-pinned" v-model="isPinned" :disabled="saving" />
              </div>
            </div>

            <div class="space-y-2 border-t pt-4">
              <span class="flex items-center gap-1.5 text-xs font-medium">
                <LockIcon class="size-3.5 text-muted-foreground" />
                访问密码
              </span>
              <p class="text-xs text-muted-foreground">
                {{ passwordProtected ? '已设置访问密码，原文不会回显。' : '未设置访问密码。' }}
              </p>
              <Input
                id="article-password"
                v-model="newPassword"
                type="password"
                class="h-9 text-sm"
                placeholder="输入新密码（至少 6 个字符）"
                autocomplete="new-password"
                :disabled="saving"
                @update:model-value="passwordError = ''; clearPassword = false"
              />
              <p v-if="passwordError" role="alert" class="text-xs font-medium text-destructive">{{ passwordError }}</p>
              <div v-if="passwordProtected && !newPassword" class="space-y-1.5">
                <Button
                  v-if="!clearPassword"
                  type="button"
                  variant="outline"
                  size="sm"
                  :disabled="saving"
                  @click="clearPassword = true"
                >
                  清除访问密码
                </Button>
                <p v-else class="flex items-center justify-between gap-2 rounded-md border border-destructive/40 bg-destructive/5 px-2.5 py-1.5 text-xs text-destructive">
                  保存后将清除访问密码
                  <button type="button" class="font-medium underline" :disabled="saving" @click="clearPassword = false">撤销</button>
                </p>
              </div>
            </div>

            <dl class="divide-y overflow-hidden rounded-lg border text-xs">
              <div class="flex items-center justify-between gap-3 px-3 py-2.5">
                <dt class="text-muted-foreground">状态</dt>
                <dd><Badge :variant="currentStatusVariant">{{ currentStatusText }}</Badge></dd>
              </div>
              <div class="flex items-center justify-between gap-3 px-3 py-2.5">
                <dt class="text-muted-foreground">可见性</dt>
                <dd class="font-medium">{{ currentStatus === 'published' ? '公开可见' : '后台可见' }}</dd>
              </div>
            </dl>
          </TabsContent>

          <!-- 历史 -->
          <TabsContent value="history" class="mt-4 space-y-3">
            <div v-if="!editing" class="py-6 text-center text-xs text-muted-foreground">
              首次保存文章后将自动记录历史版本。
            </div>
            <template v-else>
              <p v-if="revisionsLoading" class="flex items-center gap-1.5 text-xs text-muted-foreground">
                <LoaderCircleIcon class="size-3.5 animate-spin" />
                正在加载历史版本…
              </p>
              <div v-else-if="revisionsError" class="space-y-2">
                <p role="alert" class="text-xs font-medium text-destructive">{{ revisionsError }}</p>
                <Button variant="outline" size="sm" :disabled="currentArticleId === null" @click="currentArticleId !== null && loadRevisions(currentArticleId)">重试</Button>
              </div>
              <p v-else-if="revisions.length === 0" class="flex items-center gap-1.5 py-6 text-center text-xs text-muted-foreground">
                <HistoryIcon class="size-3.5" />
                暂无历史版本，保存或恢复后会自动留档。
              </p>
              <div v-else class="space-y-2">
                <p class="text-[11px] text-muted-foreground">历史版本保留上限可在「站点设置」中配置（默认最近 50 个），超出后自动清理最早记录。</p>
                <div v-for="revision in revisions" :key="revision.revision_no" class="overflow-hidden rounded-md border bg-background">
                  <button
                    type="button"
                    class="flex w-full items-center gap-2 px-2.5 py-2 text-left transition-colors hover:bg-accent/50"
                    :aria-expanded="expandedRevisionNo === revision.revision_no"
                    @click="toggleRevision(revision.revision_no)"
                  >
                    <Badge variant="secondary" class="shrink-0">v{{ revision.revision_no }}</Badge>
                    <span class="min-w-0 flex-1">
                      <span class="block truncate text-xs font-medium">{{ revision.title || '（无标题）' }}</span>
                      <span class="block text-xs text-muted-foreground">
                        {{ formatRevisionTime(revision.created_at) }} · {{ operatorText(revision.operator_id) }}
                      </span>
                    </span>
                    <ChevronDownIcon
                      class="size-3.5 shrink-0 text-muted-foreground transition-transform"
                      :class="expandedRevisionNo === revision.revision_no ? 'rotate-180' : ''"
                    />
                  </button>
                  <div v-if="expandedRevisionNo === revision.revision_no" class="space-y-2 border-t px-2.5 py-2">
                    <dl class="space-y-1 text-xs leading-5">
                      <div class="flex gap-2">
                        <dt class="shrink-0 text-muted-foreground">Slug</dt>
                        <dd class="min-w-0 truncate">{{ revision.slug }}</dd>
                      </div>
                      <div class="flex gap-2">
                        <dt class="shrink-0 text-muted-foreground">分类</dt>
                        <dd class="min-w-0 truncate">{{ categoryName(revision.category_id ?? null) }}</dd>
                      </div>
                      <div v-if="revision.seo_keywords.length" class="flex gap-2">
                        <dt class="shrink-0 text-muted-foreground">关键词</dt>
                        <dd class="min-w-0">{{ revision.seo_keywords.join('、') }}</dd>
                      </div>
                    </dl>
                    <pre class="max-h-40 overflow-auto whitespace-pre-wrap rounded bg-muted/50 p-2 font-mono text-xs leading-5">{{ revision.markdown_source }}</pre>
                    <Button variant="outline" size="sm" :disabled="restoring || saving" @click="requestRestore(revision)">
                      <RotateCcwIcon />
                      恢复此版本
                    </Button>
                  </div>
                </div>
              </div>
            </template>
          </TabsContent>
        </Tabs>
      </aside>
    </div>

    <ArticleInternalLinksDialog
      v-if="loadedArticle"
      v-model:open="internalLinksOpen"
      :article-id="loadedArticle.id"
      :markdown="content"
      @apply="handleInternalLinkApply"
    />
    <AppConfirmDialog
      v-model:open="leaveConfirmOpen"
      title="放弃未保存的修改？"
      description="当前编辑内容尚未保存，离开页面后将丢失。"
      confirm-label="放弃并离开"
      destructive
      @confirm="confirmLeave"
    />
    <AppConfirmDialog
      v-model:open="restoreConfirmOpen"
      :title="`恢复到版本 v${pendingRestore?.revision_no ?? ''}？`"
      description="编辑器内容将被该版本覆盖，当前版本会先自动留档为新的历史版本。"
      confirm-label="恢复此版本"
      :busy="restoring"
      @confirm="confirmRestore"
    />
    <AppMediaPicker v-model:open="coverPickerOpen" @select="handleCoverSelect" />
    <ArticleAiAssistDialog
      v-model:open="aiDialogOpen"
      :feature="aiFeature"
      :request="aiRequest"
      @apply="handleAiApply"
    />
    <ArticleSchedulePreviewDialog
      v-if="loadedArticle"
      v-model:open="schedulePreviewOpen"
      :article="loadedArticle"
      @updated="(updated) => { loadedArticle = updated }"
    />
    <Teleport to="body">
      <Button
        v-if="editorFullscreen"
        type="button"
        variant="secondary"
        size="sm"
        class="fixed right-4 bottom-4 z-[100] gap-2 shadow-lg"
        aria-label="退出 Markdown 编辑器全屏模式（Esc）"
        @click="exitEditorFullscreen"
      >
        <Minimize2Icon />
        退出全屏
        <Kbd>Esc</Kbd>
      </Button>
    </Teleport>
  </div>
</template>
