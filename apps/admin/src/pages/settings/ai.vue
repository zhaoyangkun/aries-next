<script setup lang="ts">
/** AI 设置页：Provider 配置、功能开关与 Embedding 设置。 */
import { LoaderCircleIcon, RefreshCwIcon, SparklesIcon } from '@lucide/vue'
import dayjs from 'dayjs'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardFooter, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import {
  Table, TableBody, TableCell, TableHead, TableHeader, TableRow,
} from '@/components/ui/table'
import { AppDataTablePagination } from '@/shared/components/data-table'
import AppEmptyState from '@/shared/components/AppEmptyState.vue'
import { aiApi, type AiFeature, type AiRequestStatus, type AiUsageItem } from '@/modules/ai/api/ai'
import { settingsGroupApi, type AiProtocol, type CommentModerationAction } from '@/modules/settings/api/settings'
import { getApiError, getApiErrorCode } from '@/shared/api/client'
import { toast } from 'vue-sonner'

import SettingsLayout from './components/settings-layout.vue'

// api_key 为 write-only secret：GET 只回 api_key_set，
// 提交时留空表示保持不变，点击「清除」则显式提交空串删除已保存密钥。
const form = reactive({
  enabled: false,
  protocol: 'openai' as AiProtocol,
  base_url: '',
  model: '',
  editor_assist: false,
  comment_moderation: false,
  comment_moderation_action: 'mark_spam' as CommentModerationAction,
  smart_search: false,
  editor_internal_links: false,
  content_audit: false,
  embedding_base_url: '',
  embedding_model: '',
})
const apiKeySet = ref(false)
const newApiKey = ref('')
const clearApiKey = ref(false)
const version = ref(0)
const loading = ref(true)
const saving = ref(false)

// 「获取模型」：由服务端用已保存的 Provider 配置请求 /models，前端只做选择回填。
const modelsLoading = ref(false)
const modelOptions = ref<string[]>([])
const modelsError = ref('')

// 用量记录
const usageItems = ref<AiUsageItem[]>([])
const usageTotal = ref(0)
const usagePage = ref(1)
const usagePageSize = ref(10)
const usageFeature = ref<'' | AiFeature>('')
const usageLoading = ref(true)
const usageError = ref('')

const featureMeta: Record<AiFeature, string> = {
  editor_rewrite: '编辑器 · 改写',
  editor_summary: '编辑器 · 摘要',
  editor_metadata: '编辑器 · SEO 建议',
  editor_tags: '编辑器 · 标签推荐',
  editor_brief: '编辑器 · AI 导读',
  comment_moderation: '评论自动审核',
  editor_internal_links: '内容维护 · AI 内链',
  content_audit: '内容维护 · AI 巡检',
  search_ask: '公开站 · AI 问答',
}

const statusMeta: Record<AiRequestStatus, { label: string, variant: 'success' | 'secondary' | 'destructive' | 'outline' }> = {
  success: { label: '成功', variant: 'success' },
  failed: { label: '失败', variant: 'destructive' },
  cancelled: { label: '已取消', variant: 'outline' },
}

// 协议相关展示适配：anthropic 走官方端点时 base_url 可留空。
const baseUrlPlaceholder = computed(() =>
  form.protocol === 'anthropic' ? 'https://api.anthropic.com' : 'https://api.example.com/v1',
)
const baseUrlHint = computed(() =>
  form.protocol === 'anthropic' ? '可留空，默认 Anthropic 官方端点。' : 'OpenAI 兼容服务的 API 地址。',
)
const modelPlaceholder = computed(() =>
  form.protocol === 'anthropic' ? 'claude-sonnet-4-5' : 'gpt-4o-mini',
)

onMounted(async () => {
  try {
    const record = await settingsGroupApi.getAi()
    version.value = record.version
    apiKeySet.value = record.settings.api_key_set
    form.enabled = record.settings.enabled
    form.protocol = record.settings.protocol
    form.base_url = record.settings.base_url ?? ''
    form.model = record.settings.model ?? ''
    form.editor_assist = record.settings.features.editor_assist
    form.comment_moderation = record.settings.features.comment_moderation
    form.comment_moderation_action = record.settings.comment_moderation_action ?? 'mark_spam'
    form.smart_search = record.settings.features.smart_search
    form.editor_internal_links = record.settings.features.editor_internal_links
    form.content_audit = record.settings.features.content_audit
    form.embedding_base_url = record.settings.embedding_base_url ?? ''
    form.embedding_model = record.settings.embedding_model ?? ''
  }
  catch (requestError) {
    toast.error(getApiError(requestError, 'AI 设置加载失败'))
  }
  finally {
    loading.value = false
  }
  void loadUsage()
})

async function save() {
  saving.value = true
  try {
    const record = await settingsGroupApi.updateAi(version.value, {
      enabled: form.enabled,
      protocol: form.protocol,
      base_url: form.base_url.trim() || null,
      model: form.model.trim() || null,
      // 三态语义：输入了新密钥优先更新，其次显式清除，否则缺省保持不变。
      ...(newApiKey.value
        ? { api_key: newApiKey.value }
        : clearApiKey.value
          ? { api_key: '' }
          : {}),
      features: {
        editor_assist: form.editor_assist,
        comment_moderation: form.comment_moderation,
        smart_search: form.smart_search,
        editor_internal_links: form.editor_internal_links,
        content_audit: form.content_audit,
      },
      comment_moderation_action: form.comment_moderation_action,
      // 省略/null 保持不变：留空提交 null，不清除服务端已保存的值。
      embedding_base_url: form.embedding_base_url.trim() || null,
      embedding_model: form.embedding_model.trim() || null,
    })
    version.value = record.version
    apiKeySet.value = record.settings.api_key_set
    newApiKey.value = ''
    clearApiKey.value = false
    toast.success('AI 设置已保存')
  }
  catch (requestError) {
    toast.error(getApiError(requestError, '保存失败'))
  }
  finally {
    saving.value = false
  }
}

async function fetchModels() {
  if (modelsLoading.value) return
  modelsLoading.value = true
  modelsError.value = ''
  try {
    const models = await aiApi.listModels()
    modelOptions.value = models
    if (models.length === 0) modelsError.value = 'Provider 未返回可用模型，请手动输入'
  }
  catch (requestError) {
    modelOptions.value = []
    modelsError.value = getApiErrorCode(requestError) === 'AI_NOT_CONFIGURED'
      ? '请先在下方保存 API Key（OpenAI 兼容协议还需 Base URL）后再获取'
      : getApiError(requestError, '获取模型列表失败')
  }
  finally {
    modelsLoading.value = false
  }
}

async function loadUsage() {
  usageLoading.value = true
  usageError.value = ''
  try {
    const result = await aiApi.listUsage({
      page: usagePage.value,
      page_size: usagePageSize.value,
      feature: usageFeature.value || undefined,
    })
    usageItems.value = result.items
    usageTotal.value = result.total
  }
  catch (requestError) {
    usageError.value = getApiError(requestError, '用量记录加载失败')
  }
  finally {
    usageLoading.value = false
  }
}

watch(usagePage, loadUsage)

function handleFeatureFilter(next: string) {
  usageFeature.value = next as '' | AiFeature
  const needPageReset = usagePage.value !== 1
  usagePage.value = 1
  if (!needPageReset) void loadUsage()
}

function formatTime(value: string) {
  const parsed = dayjs(value)
  return parsed.isValid() ? parsed.format('MM-DD HH:mm:ss') : '-'
}

function tokenText(item: AiUsageItem) {
  if (item.prompt_tokens === null && item.completion_tokens === null) return '-'
  return `${item.prompt_tokens ?? 0} + ${item.completion_tokens ?? 0}`
}
</script>

<template>
  <SettingsLayout title="AI 设置" description="配置 AI Provider 与功能开关；AI 只提供建议，不会自动发布或删除内容。">
    <div class="space-y-6">
      <Card>
        <form class="contents" novalidate @submit.prevent="save">
          <CardHeader>
            <CardTitle class="text-base">AI 服务</CardTitle>
            <CardDescription>API Key 为 write-only：服务端只返回是否已设置，永不回读明文。</CardDescription>
          </CardHeader>
          <CardContent class="grid max-w-2xl gap-5">
            <div class="flex items-center justify-between gap-3">
              <label for="ai-enabled-switch" class="cursor-pointer text-sm font-medium">启用 AI 功能（总开关）</label>
              <Switch id="ai-enabled-switch" v-model="form.enabled" :disabled="loading || saving" />
            </div>

            <fieldset class="grid gap-4 border-t pt-5">
              <legend class="text-sm font-medium">Provider 配置</legend>
              <div class="grid max-w-sm gap-2">
                <label for="ai-protocol" class="text-sm font-medium leading-none">协议</label>
                <Select v-model="form.protocol" :disabled="loading || saving">
                  <SelectTrigger id="ai-protocol" class="w-full">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="openai">OpenAI 兼容</SelectItem>
                    <SelectItem value="anthropic">Anthropic Claude</SelectItem>
                  </SelectContent>
                </Select>
              </div>
              <div class="grid gap-4 sm:grid-cols-2">
                <div class="grid gap-2">
                  <label for="ai-base-url" class="text-sm font-medium leading-none">Base URL</label>
                  <Input id="ai-base-url" v-model="form.base_url" type="url" :placeholder="baseUrlPlaceholder" :disabled="loading || saving" />
                </div>
                <div class="grid gap-2">
                  <label for="ai-model" class="text-sm font-medium leading-none">Model</label>
                  <div class="flex gap-2">
                    <Input id="ai-model" v-model="form.model" class="flex-1" :placeholder="modelPlaceholder" :disabled="loading || saving" />
                    <Button
                      type="button"
                      variant="outline"
                      :disabled="loading || saving || modelsLoading"
                      @click="fetchModels"
                    >
                      <LoaderCircleIcon v-if="modelsLoading" class="animate-spin" />
                      <RefreshCwIcon v-else />
                      {{ modelsLoading ? '获取中…' : '获取模型' }}
                    </Button>
                  </div>
                  <Select
                    v-if="modelOptions.length > 0"
                    :model-value="form.model || undefined"
                    :disabled="loading || saving"
                    @update:model-value="(val) => { if (val != null) form.model = String(val) }"
                  >
                    <SelectTrigger class="w-full">
                      <SelectValue placeholder="选择模型…" />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem v-for="item in modelOptions" :key="item" :value="item">{{ item }}</SelectItem>
                    </SelectContent>
                  </Select>
                  <p v-if="modelsError" class="text-xs text-destructive" role="alert">{{ modelsError }}</p>
                  <p v-else-if="modelOptions.length > 0" class="text-xs text-muted-foreground">使用已保存的 API Key 从 Provider 拉取；选择后仍需点击「保存设置」生效。</p>
                </div>
                <p class="-mt-2 text-xs text-muted-foreground sm:col-span-2">{{ baseUrlHint }}</p>
              </div>
              <div class="grid max-w-sm gap-2">
                <label for="ai-api-key" class="text-sm font-medium leading-none">
                  API Key
                  <span class="text-xs text-muted-foreground">（{{ apiKeySet ? '已设置' : '未设置' }}）</span>
                </label>
                <Input
                  id="ai-api-key"
                  v-model="newApiKey"
                  type="password"
                  autocomplete="new-password"
                  :placeholder="apiKeySet ? '留空保持当前密钥' : '输入 API Key'"
                  :disabled="loading || saving"
                  @update:model-value="clearApiKey = false"
                />
                <div v-if="apiKeySet && !newApiKey" class="space-y-1.5">
                  <Button
                    v-if="!clearApiKey"
                    type="button"
                    variant="outline"
                    size="sm"
                    :disabled="loading || saving"
                    @click="clearApiKey = true"
                  >
                    清除已保存的密钥
                  </Button>
                  <p v-else class="flex items-center justify-between gap-2 rounded-md border border-destructive/40 bg-destructive/5 px-2.5 py-1.5 text-xs text-destructive">
                    保存后将清除 API Key
                    <button type="button" class="font-medium underline" :disabled="saving" @click="clearApiKey = false">撤销</button>
                  </p>
                </div>
              </div>
            </fieldset>

            <fieldset class="grid gap-4 border-t pt-5">
              <legend class="text-sm font-medium">Embedding 配置（可选）</legend>
              <p class="text-xs text-muted-foreground">
                用于相关文章推荐与站内 AI 问答；推荐本地 Ollama（免费）。
              </p>
              <div class="grid gap-4 sm:grid-cols-2">
                <div class="grid gap-2">
                  <label for="ai-embedding-base-url" class="text-sm font-medium leading-none">Embedding Base URL</label>
                  <Input id="ai-embedding-base-url" v-model="form.embedding_base_url" type="url" placeholder="http://localhost:11434/v1" :disabled="loading || saving" />
                  <p class="text-xs text-muted-foreground">留空保持不变；OpenAI 兼容的 Embedding 服务地址。</p>
                </div>
                <div class="grid gap-2">
                  <label for="ai-embedding-model" class="text-sm font-medium leading-none">Embedding Model</label>
                  <Input id="ai-embedding-model" v-model="form.embedding_model" placeholder="bge-m3" :disabled="loading || saving" />
                  <p class="text-xs text-muted-foreground">留空保持不变。</p>
                </div>
              </div>
            </fieldset>

            <fieldset class="grid gap-3 border-t pt-5">
              <legend class="text-sm font-medium">功能开关</legend>
              <div class="flex items-center justify-between gap-3">
                <label for="ai-editor-assist" class="cursor-pointer text-sm">
                  编辑器助手
                  <span class="block text-xs font-normal text-muted-foreground">文章编辑器内的改写 / 摘要 / SEO 建议 / 标签推荐 / AI 导读</span>
                </label>
                <Switch id="ai-editor-assist" v-model="form.editor_assist" :disabled="loading || saving" />
              </div>
              <div class="flex items-center justify-between gap-3">
                <label for="ai-comment-mod" class="cursor-pointer text-sm">
                  评论自动审核
                  <span class="block text-xs font-normal text-muted-foreground">访客评论提交后由 AI 评估风险等级（含昵称、网址与正文），并跳过高置信垃圾的通知与 Webhook；不会自动通过正常评论，初始状态仍由站点评论策略决定</span>
                </label>
                <Switch id="ai-comment-mod" v-model="form.comment_moderation" :disabled="loading || saving" />
              </div>
              <div v-if="form.comment_moderation" class="grid max-w-md gap-2 pl-1">
                <label for="ai-comment-mod-action" class="text-xs text-muted-foreground">高置信垃圾处置策略</label>
                <Select
                  :model-value="form.comment_moderation_action"
                  :disabled="loading || saving"
                  @update:model-value="(val) => { form.comment_moderation_action = String(val ?? 'mark_spam') as CommentModerationAction }"
                >
                  <SelectTrigger id="ai-comment-mod-action" class="w-full">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="mark_spam">标记为垃圾（入库留痕，跳过通知，推荐）</SelectItem>
                    <SelectItem value="auto_reject">自动拒绝（以已拒绝状态入库，跳过通知）</SelectItem>
                    <SelectItem value="block">直接拦截（≥ 0.9 不入库返回 403，0.8–0.9 标为垃圾）</SelectItem>
                  </SelectContent>
                </Select>
              </div>
              <div class="flex items-center justify-between gap-3">
                <label for="ai-smart-search" class="cursor-pointer text-sm">
                  智能搜索
                  <span class="block text-xs font-normal text-muted-foreground">开启后启用相关文章推荐与站内 AI 问答；需配置 Embedding 端点，推荐本地 Ollama（免费）</span>
                </label>
                <Switch id="ai-smart-search" v-model="form.smart_search" :disabled="loading || saving" />
              </div>
              <div class="flex items-center justify-between gap-3">
                <label for="ai-internal-links" class="cursor-pointer text-sm">AI 内链建议<span class="block text-xs font-normal text-muted-foreground">为文章推荐候选已发布内容，人工审阅后才可应用</span></label>
                <Switch id="ai-internal-links" v-model="form.editor_internal_links" :disabled="loading || saving" />
              </div>
              <div class="flex items-center justify-between gap-3">
                <label for="ai-content-audit" class="cursor-pointer text-sm">AI 语义巡检<span class="block text-xs font-normal text-muted-foreground">在内容健康页显式开启后运行，记录 Token 用量</span></label>
                <Switch id="ai-content-audit" v-model="form.content_audit" :disabled="loading || saving" />
              </div>
            </fieldset>

          </CardContent>
          <CardFooter class="justify-end gap-4 border-t pt-6">
            <Button type="submit" :disabled="loading || saving">
              <LoaderCircleIcon v-if="saving" class="animate-spin" />
              {{ saving ? '保存中' : '保存设置' }}
            </Button>
          </CardFooter>
        </form>
      </Card>

      <Card>
        <CardHeader class="flex flex-row items-center justify-between gap-4 space-y-0">
          <div>
            <CardTitle class="text-base">用量记录</CardTitle>
            <CardDescription>每次 AI 请求的审计记录，按时间倒序。</CardDescription>
          </div>
          <Select
            :model-value="usageFeature || '__all__'"
            @update:model-value="(val) => handleFeatureFilter(val === '__all__' ? '' : String(val ?? ''))"
          >
            <SelectTrigger size="sm" aria-label="按功能筛选" class="w-40">
              <SelectValue placeholder="全部功能" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="__all__">全部功能</SelectItem>
              <SelectItem value="editor_rewrite">编辑器 · 改写</SelectItem>
              <SelectItem value="editor_summary">编辑器 · 摘要</SelectItem>
              <SelectItem value="editor_metadata">编辑器 · SEO 建议</SelectItem>
              <SelectItem value="editor_tags">编辑器 · 标签推荐</SelectItem>
              <SelectItem value="editor_brief">编辑器 · AI 导读</SelectItem>
              <SelectItem value="comment_moderation">评论自动审核</SelectItem>
            </SelectContent>
          </Select>
        </CardHeader>
        <CardContent class="p-0">
          <p v-if="usageError" class="border-b px-4 py-3 text-sm text-destructive">{{ usageError }}</p>
          <div v-if="usageLoading" class="space-y-2 p-4">
            <Skeleton v-for="index in 5" :key="index" class="h-10 w-full" />
          </div>
          <AppEmptyState
            v-else-if="usageItems.length === 0"
            :icon="SparklesIcon"
            title="还没有 AI 请求记录"
            description="使用编辑器助手或开启评论自动审核后，请求会记录在这里。"
          />
          <div v-else class="overflow-x-auto">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>时间</TableHead>
                  <TableHead>功能</TableHead>
                  <TableHead>模型</TableHead>
                  <TableHead>状态</TableHead>
                  <TableHead class="text-right">Token（输入 + 输出）</TableHead>
                  <TableHead class="text-right">耗时</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                <TableRow v-for="item in usageItems" :key="item.id">
                  <TableCell class="whitespace-nowrap tabular-nums text-xs text-muted-foreground">
                    {{ formatTime(item.created_at) }}
                  </TableCell>
                  <TableCell class="text-xs">{{ featureMeta[item.feature] ?? item.feature }}</TableCell>
                  <TableCell class="max-w-36 truncate font-mono text-xs">{{ item.model || '-' }}</TableCell>
                  <TableCell>
                    <Badge :variant="statusMeta[item.status].variant" class="text-xs">
                      {{ statusMeta[item.status].label }}
                    </Badge>
                    <span v-if="item.error_category" class="ml-1 text-xs text-muted-foreground">{{ item.error_category }}</span>
                  </TableCell>
                  <TableCell class="text-right text-xs tabular-nums">{{ tokenText(item) }}</TableCell>
                  <TableCell class="text-right text-xs tabular-nums text-muted-foreground">{{ item.latency_ms }} ms</TableCell>
                </TableRow>
              </TableBody>
            </Table>
          </div>
        </CardContent>
        <CardFooter class="h-auto">
          <AppDataTablePagination
            v-model:page="usagePage"
            v-model:page-size="usagePageSize"
            :total="usageTotal"
            :loading="usageLoading"
            unit="条记录"
          />
        </CardFooter>
      </Card>
    </div>
  </SettingsLayout>
</template>

<route lang="yaml">
meta:
  permission: settings:manage
</route>
