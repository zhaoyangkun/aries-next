<script setup lang="ts">
/** 登录页：账号密码登录与初始化入口。 */
import { ArrowRightIcon, LockKeyholeIcon, UserRoundIcon } from '@lucide/vue'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Spinner } from '@/components/ui/spinner'
import { getApiError } from '@/modules/auth/api/auth'
import FieldMessage from '@/modules/auth/components/FieldMessage.vue'
import PasswordField from '@/modules/auth/components/PasswordField.vue'
import { useSessionStore } from '@/modules/auth/stores/session'
import { validateRequired } from '@/modules/auth/validation'
import { safeInternalPath } from '@/shared/api/client'

import AuthShell from './components/auth-shell.vue'

const router = useRouter()
const session = useSessionStore()
const loginName = ref('')
const password = ref('')
const loading = ref(false)
const loginError = ref('')
const passwordError = ref('')
const serverError = ref('')

async function submit() {
  loginError.value = validateRequired(loginName.value, '用户名或邮箱')
  passwordError.value = validateRequired(password.value, '密码')
  if (loginError.value || passwordError.value)
    return

  loading.value = true
  serverError.value = ''
  try {
    await session.login(loginName.value, password.value)
    const redirect = router.currentRoute.value.query.redirect as string | undefined
    // 防开放重定向：只接受站内路径。
    await router.replace(safeInternalPath(redirect || '/'))
  }
  catch (requestError) {
    serverError.value = getApiError(requestError, '登录失败，请检查账号和密码')
  }
  finally {
    loading.value = false
  }
}
</script>

<template>
  <AuthShell title="欢迎回来" description="使用管理员账号登录 Aries 内容管理控制台。">
    <form class="grid gap-5" novalidate @submit.prevent="submit">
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
      <FieldMessage :message="serverError" error variant="alert" />
      <Button
        class="group h-10 w-full gap-1.5 font-medium shadow-sm shadow-primary/20 transition-shadow hover:shadow-md hover:shadow-primary/25"
        type="submit"
        :disabled="loading"
      >
        <Spinner v-if="loading" />
        <span>{{ loading ? '正在登录...' : '登录' }}</span>
        <ArrowRightIcon
          v-if="!loading"
          class="size-4 transition-transform group-hover:translate-x-0.5"
        />
      </Button>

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
    </form>
  </AuthShell>
</template>
