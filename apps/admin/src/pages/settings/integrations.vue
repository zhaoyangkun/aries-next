<script setup lang="ts">
/** 集成设置页：统计 ID 与站点验证 Token。 */
import { LoaderCircleIcon } from '@lucide/vue'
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
import { Switch } from '@/components/ui/switch'
import { Textarea } from '@/components/ui/textarea'
import { settingsGroupApi, type AnalyticsProvider, type CaptchaProvider } from '@/modules/settings/api/settings'
import { getApiError } from '@/shared/api/client'
import { toast } from 'vue-sonner'

import SettingsLayout from './components/settings-layout.vue'

const form = reactive({
  analytics_provider: 'ga4' as AnalyticsProvider,
  analytics_id: '',
  analytics_script_url: '',
  site_verification_token: '',
  captcha_provider: 'none' as CaptchaProvider,
  turnstile_site_key: '',
  turnstile_secret_key: '',
  turnstile_secret_key_set: false,
  captcha_scopes: [] as string[],
  honeypot_enabled: true,
  min_submit_seconds: 0,
  comment_max_links: '',
  spam_keywords_text: '',
  spam_domains_text: '',
})
const version = ref(0)
const loading = ref(true)
const saving = ref(false)

function parseLines(raw: string): string[] {
  return raw
    .split(/\r?\n/)
    .map(line => line.trim())
    .filter(Boolean)
}

function handleCaptchaProviderChange(val: unknown) {
  const next = String(val ?? 'none') as CaptchaProvider
  const wasNone = form.captcha_provider === 'none'
  form.captcha_provider = next
  // 首次从关闭切到开启时默认勾选评论与友链申请，用户仍可手动全部取消
  if (wasNone && next !== 'none' && form.captcha_scopes.length === 0) {
    form.captcha_scopes = ['comment', 'link_apply']
  }
}

function toggleScope(scope: string) {
  if (form.captcha_scopes.includes(scope)) {
    form.captcha_scopes = form.captcha_scopes.filter(s => s !== scope)
  }
  else {
    form.captcha_scopes = [...form.captcha_scopes, scope]
  }
}

onMounted(async () => {
  try {
    const record = await settingsGroupApi.getIntegrations()
    version.value = record.version
    form.analytics_provider = record.settings.analytics_provider ?? 'ga4'
    form.analytics_id = record.settings.analytics_id ?? ''
    form.analytics_script_url = record.settings.analytics_script_url ?? ''
    form.site_verification_token = record.settings.site_verification_token ?? ''
    form.captcha_provider = record.settings.captcha_provider ?? 'none'
    form.turnstile_site_key = record.settings.turnstile_site_key ?? ''
    form.turnstile_secret_key_set = Boolean(record.settings.turnstile_secret_key_set)
    // 空数组明确代表不保护任何作用域，不得静默回填默认值
    form.captcha_scopes = Array.isArray(record.settings.captcha_scopes)
      ? [...record.settings.captcha_scopes]
      : []
    form.honeypot_enabled = record.settings.honeypot_enabled ?? true
    form.min_submit_seconds = record.settings.min_submit_seconds ?? 0
    form.comment_max_links = record.settings.comment_max_links == null
      ? ''
      : String(record.settings.comment_max_links)
    form.spam_keywords_text = (record.settings.spam_keywords ?? []).join('\n')
    form.spam_domains_text = (record.settings.spam_domains ?? []).join('\n')
  }
  catch (requestError) {
    toast.error(getApiError(requestError, '集成设置加载失败'))
  }
  finally {
    loading.value = false
  }
})

async function save() {
  saving.value = true
  try {
    const analyticsId = form.analytics_id.trim() || null
    const scriptUrl = form.analytics_script_url.trim() || null
    const rawMaxLinks = form.comment_max_links.trim()
    const parsedMaxLinks = rawMaxLinks === '' ? null : Number.parseInt(rawMaxLinks, 10)
    if (parsedMaxLinks !== null && (!Number.isFinite(parsedMaxLinks) || parsedMaxLinks < 0 || parsedMaxLinks > 50)) {
      toast.error('评论最大链接数须为 0–50 的整数（留空表示不限制）')
      return
    }
    const minSeconds = Math.max(0, Math.min(60, Math.trunc(Number(form.min_submit_seconds) || 0)))
    const payload = {
      analytics_provider: analyticsId ? form.analytics_provider : null,
      analytics_id: analyticsId,
      analytics_script_url: scriptUrl,
      site_verification_token: form.site_verification_token.trim() || null,
      captcha_provider: form.captcha_provider,
      turnstile_site_key: form.turnstile_site_key.trim() || null,
      captcha_scopes: form.captcha_scopes,
      honeypot_enabled: form.honeypot_enabled,
      min_submit_seconds: minSeconds,
      comment_max_links: parsedMaxLinks,
      spam_keywords: parseLines(form.spam_keywords_text),
      spam_domains: parseLines(form.spam_domains_text),
      ...(form.turnstile_secret_key.trim()
        ? { turnstile_secret_key: form.turnstile_secret_key.trim() }
        : {}),
    }
    const record = await settingsGroupApi.updateIntegrations(version.value, payload)
    version.value = record.version
    form.turnstile_secret_key = ''
    form.turnstile_secret_key_set = Boolean(record.settings.turnstile_secret_key_set)
    toast.success('集成设置已保存')
  }
  catch (requestError) {
    toast.error(getApiError(requestError, '保存失败'))
  }
  finally {
    saving.value = false
  }
}
</script>

<template>
  <SettingsLayout title="第三方集成" description="受控的集成配置位，仅结构化字段，不支持任意脚本注入。">
    <Card>
      <form class="contents" novalidate @submit.prevent="save">
        <CardHeader>
          <CardTitle class="text-base">集成配置</CardTitle>
          <CardDescription>统计与站点验证等第三方服务的标识信息，由公开站在渲染时读取。</CardDescription>
        </CardHeader>
        <CardContent class="grid max-w-2xl gap-5">
          <div class="grid gap-4 sm:grid-cols-2">
            <div class="grid gap-2">
              <label for="analytics-provider" class="text-sm font-medium leading-none">统计服务商</label>
              <Select
                :model-value="form.analytics_provider"
                :disabled="loading || saving"
                @update:model-value="(val) => { form.analytics_provider = String(val ?? 'ga4') as AnalyticsProvider }"
              >
                <SelectTrigger id="analytics-provider" class="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="ga4">Google Analytics 4</SelectItem>
                  <SelectItem value="umami">Umami（隐私友好）</SelectItem>
                  <SelectItem value="plausible">Plausible（隐私友好）</SelectItem>
                </SelectContent>
              </Select>
            </div>
            <div class="grid gap-2">
              <label for="analytics-id" class="text-sm font-medium leading-none">统计 ID / Domain</label>
              <Input
                id="analytics-id"
                v-model="form.analytics_id"
                :placeholder="form.analytics_provider === 'ga4' ? 'G-XXXXXXXXXX' : form.analytics_provider === 'plausible' ? 'blog.example.com' : 'website-uuid'"
                :disabled="loading || saving"
              />
            </div>
          </div>
          <div v-if="form.analytics_provider !== 'ga4'" class="grid gap-2">
            <label for="analytics-script-url" class="text-sm font-medium leading-none">自建脚本 URL（可选）</label>
            <Input
              id="analytics-script-url"
              v-model="form.analytics_script_url"
              type="url"
              :placeholder="form.analytics_provider === 'umami' ? 'https://analytics.example.com/script.js' : 'https://plausible.example.com/js/script.js'"
              :disabled="loading || saving"
            />
            <p class="text-xs text-muted-foreground">仅支持 http/https 绝对脚本地址；Plausible 留空时默认使用官方 CDN。</p>
          </div>
          <p v-else class="text-xs text-muted-foreground">GA4 衡量 ID 留空表示不启用统计。</p>
          <div class="grid gap-2">
            <label for="site-verification" class="text-sm font-medium leading-none">站点验证 Token</label>
            <Input id="site-verification" v-model="form.site_verification_token" :disabled="loading || saving" />
            <p class="text-xs text-muted-foreground">搜索引擎站长平台的站点验证值，用于输出 google-site-verification meta 标签。</p>
          </div>
          <fieldset class="grid gap-4 border-t pt-5">
            <legend class="text-sm font-medium">人机验证（Captcha）</legend>
            <div class="grid gap-2">
              <label for="captcha-provider" class="text-xs text-muted-foreground">验证方式</label>
              <Select
                :model-value="form.captcha_provider"
                :disabled="loading || saving"
                @update:model-value="handleCaptchaProviderChange"
              >
                <SelectTrigger id="captcha-provider" class="w-full max-w-xs">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="none">关闭</SelectItem>
                  <SelectItem value="slider">滑块拼图（自托管随机缺口，零第三方依赖）</SelectItem>
                  <SelectItem value="altcha">Altcha（自托管 PoW，零第三方依赖）</SelectItem>
                  <SelectItem value="turnstile">Cloudflare Turnstile</SelectItem>
                </SelectContent>
              </Select>
              <p v-if="form.captcha_provider === 'slider'" class="text-xs text-muted-foreground">
                后端动态生成随机缺口拼图并校验位置、耗时与轨迹，Token 绑定作用域且单次有效，无需第三方密钥。
              </p>
            </div>
            <div v-if="form.captcha_provider === 'turnstile'" class="grid gap-4 sm:grid-cols-2">
              <div class="grid gap-2">
                <label for="turnstile-site-key" class="text-xs text-muted-foreground">Turnstile Site Key</label>
                <Input id="turnstile-site-key" v-model="form.turnstile_site_key" :disabled="loading || saving" />
              </div>
              <div class="grid gap-2">
                <label for="turnstile-secret-key" class="text-xs text-muted-foreground">
                  Turnstile Secret Key{{ form.turnstile_secret_key_set ? '（已配置，留空保持不变）' : '' }}
                </label>
                <Input id="turnstile-secret-key" v-model="form.turnstile_secret_key" type="password" :disabled="loading || saving" />
              </div>
            </div>
            <div v-if="form.captcha_provider !== 'none'" class="grid gap-2">
              <div class="flex flex-wrap gap-4 text-xs">
                <label class="flex items-center gap-1.5">
                  <input type="checkbox" class="size-4 accent-primary" :checked="form.captcha_scopes.includes('comment')" @change="toggleScope('comment')" />
                  保护评论提交
                </label>
                <label class="flex items-center gap-1.5">
                  <input type="checkbox" class="size-4 accent-primary" :checked="form.captcha_scopes.includes('link_apply')" @change="toggleScope('link_apply')" />
                  保护友链申请
                </label>
                <label class="flex items-center gap-1.5">
                  <input type="checkbox" class="size-4 accent-primary" :checked="form.captcha_scopes.includes('article_unlock')" @change="toggleScope('article_unlock')" />
                  保护密码文章解锁
                </label>
                <label class="flex items-center gap-1.5">
                  <input type="checkbox" class="size-4 accent-primary" :checked="form.captcha_scopes.includes('search_ask')" @change="toggleScope('search_ask')" />
                  保护站内 AI 问答
                </label>
                <label class="flex items-center gap-1.5">
                  <input type="checkbox" class="size-4 accent-primary" :checked="form.captcha_scopes.includes('login')" @change="toggleScope('login')" />
                  保护后台登录
                </label>
              </div>
              <p v-if="form.captcha_scopes.includes('login')" class="text-xs text-muted-foreground">
                已开启后台登录人机验证：每次账号密码登录均需完成验证（在密码校验前拦截），两步验证的动态码步骤不重复验证。
              </p>
              <p v-if="form.captcha_scopes.length === 0" class="text-xs text-muted-foreground">
                未勾选任何作用域时不会触发人机验证。
              </p>
            </div>
          </fieldset>
          <fieldset class="grid gap-4 border-t pt-5">
            <legend class="text-sm font-medium">反垃圾预筛（评论与友链申请）</legend>
            <div class="flex items-center justify-between gap-3">
              <label for="anti-spam-honeypot" class="cursor-pointer text-sm">
                启用隐藏蜜罐字段
                <span class="block text-xs font-normal text-muted-foreground">机器人自动填充隐藏字段时静默丢弃请求，不落库、不发通知、不消耗 AI Token。</span>
              </label>
              <Switch id="anti-spam-honeypot" v-model="form.honeypot_enabled" :disabled="loading || saving" />
            </div>
            <div class="grid gap-4 sm:grid-cols-2">
              <div class="grid gap-2">
                <label for="min-submit-seconds" class="text-xs text-muted-foreground">最短填写耗时（秒，0 表示关闭）</label>
                <Input
                  id="min-submit-seconds"
                  v-model.number="form.min_submit_seconds"
                  type="number"
                  min="0"
                  max="60"
                  :disabled="loading || saving"
                />
              </div>
              <div class="grid gap-2">
                <label for="comment-max-links" class="text-xs text-muted-foreground">评论正文最大链接数（留空不限制）</label>
                <Input
                  id="comment-max-links"
                  v-model="form.comment_max_links"
                  type="number"
                  min="0"
                  max="50"
                  placeholder="不限制"
                  :disabled="loading || saving"
                />
              </div>
            </div>
            <div class="grid gap-4 sm:grid-cols-2">
              <div class="grid gap-2">
                <label for="spam-keywords" class="text-xs text-muted-foreground">垃圾关键词黑名单（每行一个，不区分大小写）</label>
                <Textarea
                  id="spam-keywords"
                  v-model="form.spam_keywords_text"
                  rows="4"
                  placeholder="例如：&#10;代发广告&#10;casino"
                  :disabled="loading || saving"
                />
              </div>
              <div class="grid gap-2">
                <label for="spam-domains" class="text-xs text-muted-foreground">垃圾域名黑名单（每行一个，含子域名）</label>
                <Textarea
                  id="spam-domains"
                  v-model="form.spam_domains_text"
                  rows="4"
                  placeholder="例如：&#10;spam.example&#10;*.ads.example"
                  :disabled="loading || saving"
                />
              </div>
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
  </SettingsLayout>
</template>

<route lang="yaml">
meta:
  permission: settings:manage
</route>
