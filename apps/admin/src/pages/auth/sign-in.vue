<script setup lang="ts">
/** 登录页：账号密码登录、TOTP 2FA 第二步验证与初始化入口。 */
import { ArrowLeftIcon, ArrowRightIcon, LockKeyholeIcon, ShieldCheckIcon, UserRoundIcon } from '@lucide/vue'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Spinner } from '@/components/ui/spinner'
import { getApiError } from '@/modules/auth/api/auth'
import FieldMessage from '@/modules/auth/components/FieldMessage.vue'
import LoginCaptcha from '@/modules/auth/components/LoginCaptcha.vue'
import PasswordField from '@/modules/auth/components/PasswordField.vue'
import { useSessionStore } from '@/modules/auth/stores/session'
import { validateRequired } from '@/modules/auth/validation'
import { api, getApiErrorCode, safeInternalPath } from '@/shared/api/client'

import AuthShell from './components/auth-shell.vue'

interface PublicCaptchaConfig {
  provider: string
  site_key?: string | null
  scopes?: string[] | null
}

const router = useRouter()
const session = useSessionStore()
const loginName = ref('')
const password = ref('')
const challengeToken = ref('')
const totpCode = ref('')
const loading = ref(false)
const loginError = ref('')
const passwordError = ref('')
const captchaToken = ref('')
const captchaError = ref('')
const captchaConfig = ref<PublicCaptchaConfig | null>(null)
const captchaRef = ref<{ reset: () => void } | null>(null)
const totpError = ref('')
const serverError = ref('')

const captchaRequired = computed(() => {
  const config = captchaConfig.value
  if (!config || config.provider === 'none' || !config.scopes?.includes('login')) return false
  return config.provider !== 'turnstile' || Boolean(config.site_key)
})

async function loadCaptchaConfig(noCache = false) {
  try {
    const { data } = await api.get<{ captcha?: PublicCaptchaConfig | null }>(
      '/api/public/site',
      noCache ? { headers: { 'Cache-Control': 'no-cache' } } : undefined,
    )
    captchaConfig.value = data.captcha ?? null
  }
  catch {
    if (!noCache) captchaConfig.value = null
  }
}

function onCaptchaUpdate(value: string) {
  captchaToken.value = value
  if (value) captchaError.value = ''
}

onMounted(() => {
  void loadCaptchaConfig()
})

async function finishRedirect() {
  const redirect = router.currentRoute.value.query.redirect as string | undefined
  // 防开放重定向：只接受站内路径。
  await router.replace(safeInternalPath(redirect || '/'))
}

async function submit() {
  if (challengeToken.value) {
    totpError.value = validateRequired(totpCode.value, '动态码或恢复码')
    if (totpError.value) return

    loading.value = true
    serverError.value = ''
    try {
      await session.verifyTotpLogin(challengeToken.value, totpCode.value.trim())
      await finishRedirect()
    }
    catch (requestError) {
      serverError.value = getApiError(requestError, '验证码无效或挑战已过期')
    }
    finally {
      loading.value = false
    }
    return
  }

  loginError.value = validateRequired(loginName.value, '用户名或邮箱')
  passwordError.value = validateRequired(password.value, '密码')
  captchaError.value = captchaRequired.value && !captchaToken.value ? '请先完成人机验证' : ''
  if (loginError.value || passwordError.value || captchaError.value)
    return

  loading.value = true
  serverError.value = ''
  try {
    const result = await session.login(loginName.value, password.value, captchaToken.value || undefined)
    if (result.requiresTotp) {
      challengeToken.value = result.challengeToken
      totpCode.value = ''
      totpError.value = ''
      captchaToken.value = ''
      return
    }
    await finishRedirect()
  }
  catch (requestError) {
    serverError.value = getApiError(requestError, '登录失败，请检查账号和密码')
    // Captcha Token 一次性且可能过期；失败后强制重置验证组件。
    // 若返回 Captcha 错误码，额外绕过缓存刷新公开配置，覆盖刚在后台开启验证码的场景。
    if (getApiErrorCode(requestError)?.startsWith('CAPTCHA_')) {
      await loadCaptchaConfig(true)
    }
    captchaToken.value = ''
    captchaRef.value?.reset()
  }
  finally {
    loading.value = false
  }
}

function backToPassword() {
  challengeToken.value = ''
  totpCode.value = ''
  totpError.value = ''
  captchaToken.value = ''
  captchaError.value = ''
  captchaRef.value?.reset()
  serverError.value = ''
}
</script>

<template>
  <AuthShell
    :title="challengeToken ? '两步验证' : '欢迎回来'"
    :description="challengeToken ? '请输入身份验证器中的 6 位动态码，或一枚一次性恢复码。' : '使用管理员账号登录 Aries 内容管理控制台。'"
  >
    <form class="grid gap-5" novalidate @submit.prevent="submit">
      <template v-if="!challengeToken">
        <div class="grid gap-2">
          <label for="login" class="text-sm font-medium leading-none">用户名或邮箱</label>
          <div class="group relative">
            <span class="pointer-events-none absolute top-1/2 left-3 flex -translate-y-1/2 items-center text-muted-foreground transition-colors group-focus-within:text-primary">
              <UserRoundIcon class="size-4" />
            </span>
            <Input
              id="login"
              v-model="loginName"
              autocomplete="username"
              placeholder="owner@example.com"
              class="h-10 pl-9"
              :disabled="loading"
              :aria-invalid="Boolean(loginError)"
              :aria-describedby="loginError ? 'login-message' : undefined"
              @update:model-value="loginError = ''"
            />
          </div>
          <FieldMessage id="login-message" :message="loginError" error />
        </div>
        <PasswordField
          id="password"
          v-model="password"
          label="密码"
          autocomplete="current-password"
          placeholder="请输入密码"
          input-class="h-10"
          detect-caps-lock
          :disabled="loading"
          :error="passwordError"
          @update:model-value="passwordError = ''"
        >
          <template #prefix>
            <LockKeyholeIcon class="size-4" />
          </template>
          <template #action>
            <RouterLink
              to="/auth/forgot-password"
              class="text-xs font-medium text-primary underline-offset-4 transition-colors hover:underline"
            >
              忘记密码？
            </RouterLink>
          </template>
        </PasswordField>
        <div v-if="captchaRequired" class="grid gap-2">
          <span class="text-sm font-medium leading-none">人机验证</span>
          <LoginCaptcha
            ref="captchaRef"
            :key="`${captchaConfig?.provider}-${captchaConfig?.site_key ?? ''}`"
            :model-value="captchaToken"
            :provider="captchaConfig?.provider ?? 'none'"
            :site-key="captchaConfig?.site_key"
            @update:model-value="onCaptchaUpdate"
          />
          <FieldMessage :message="captchaError" error />
        </div>
      </template>

      <template v-else>
        <div class="grid gap-2">
          <label for="totp-code" class="text-sm font-medium leading-none">动态码 / 恢复码</label>
          <div class="group relative">
            <span class="pointer-events-none absolute top-1/2 left-3 flex -translate-y-1/2 items-center text-muted-foreground transition-colors group-focus-within:text-primary">
              <ShieldCheckIcon class="size-4" />
            </span>
            <Input
              id="totp-code"
              v-model="totpCode"
              autocomplete="one-time-code"
              placeholder="123456 或 XXXX-XXXX"
              class="h-10 pl-9 font-mono"
              :disabled="loading"
              :aria-invalid="Boolean(totpError)"
              @update:model-value="totpError = ''"
            />
          </div>
          <FieldMessage :message="totpError" error />
        </div>
      </template>

      <FieldMessage :message="serverError" error variant="alert" />
      <Button
        class="group h-10 w-full gap-1.5 font-medium shadow-sm shadow-primary/20 transition-shadow hover:shadow-md hover:shadow-primary/25"
        type="submit"
        :disabled="loading"
      >
        <Spinner v-if="loading" />
        <span>{{ loading ? '正在验证...' : challengeToken ? '验证并登录' : '登录' }}</span>
        <ArrowRightIcon
          v-if="!loading"
          class="size-4 transition-transform group-hover:translate-x-0.5"
        />
      </Button>

      <Button
        v-if="challengeToken"
        type="button"
        variant="ghost"
        size="sm"
        class="w-full"
        :disabled="loading"
        @click="backToPassword"
      >
        <ArrowLeftIcon class="size-4" />
        返回账号密码登录
      </Button>

      <template v-else>
        <div class="flex items-center gap-3 py-1" aria-hidden="true">
          <span class="h-px flex-1 bg-border/70" />
          <span class="text-[11px] text-muted-foreground">首次部署站点？</span>
          <span class="h-px flex-1 bg-border/70" />
        </div>

        <p class="text-center text-xs text-muted-foreground">
          还没有管理员账号？
          <RouterLink
            to="/auth/bootstrap"
            class="font-medium text-foreground underline underline-offset-4 transition-colors hover:text-primary"
          >
            初始化系统
          </RouterLink>
        </p>
      </template>
    </form>
  </AuthShell>
</template>
