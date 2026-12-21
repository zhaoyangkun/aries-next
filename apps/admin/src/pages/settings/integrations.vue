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
  captcha_scopes: ['comment', 'link_apply'] as string[],
})
const version = ref(0)
const loading = ref(true)
const saving = ref(false)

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
    form.captcha_scopes = record.settings.captcha_scopes?.length
      ? [...record.settings.captcha_scopes]
      : ['comment', 'link_apply']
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
    const payload = {
      analytics_provider: analyticsId ? form.analytics_provider : null,
      analytics_id: analyticsId,
      analytics_script_url: scriptUrl,
      site_verification_token: form.site_verification_token.trim() || null,
      captcha_provider: form.captcha_provider,
      turnstile_site_key: form.turnstile_site_key.trim() || null,
      captcha_scopes: form.captcha_scopes,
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
                @update:model-value="(val) => { form.captcha_provider = String(val ?? 'none') as CaptchaProvider }"
              >
                <SelectTrigger id="captcha-provider" class="w-full max-w-xs">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="none">关闭</SelectItem>
                  <SelectItem value="altcha">Altcha（自托管 PoW，零第三方依赖）</SelectItem>
                  <SelectItem value="turnstile">Cloudflare Turnstile</SelectItem>
                </SelectContent>
              </Select>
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
            <div v-if="form.captcha_provider !== 'none'" class="flex flex-wrap gap-4 text-xs">
              <label class="flex items-center gap-1.5">
                <input type="checkbox" class="size-4 accent-primary" :checked="form.captcha_scopes.includes('comment')" @change="toggleScope('comment')" />
                保护评论提交
              </label>
              <label class="flex items-center gap-1.5">
                <input type="checkbox" class="size-4 accent-primary" :checked="form.captcha_scopes.includes('link_apply')" @change="toggleScope('link_apply')" />
                保护友链申请
              </label>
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
