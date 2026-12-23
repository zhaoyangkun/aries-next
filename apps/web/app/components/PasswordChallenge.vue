<script setup lang="ts">
// 密码文章解锁表单：成功后后端下发 HttpOnly Cookie，整页刷新让 SSR 携带 Cookie 重新渲染正文
import { resolveFormError } from '~/utils/formErrors'

const props = defineProps<{ slug: string }>()

const password = ref('')
const captchaToken = ref('')
const captchaRef = ref<{ required?: boolean, reset: () => void } | null>(null)
const pending = ref(false)
const errorMessage = ref('')

async function submit() {
  if (!password.value || pending.value) return
  if (captchaRef.value?.required && !captchaToken.value) {
    errorMessage.value = '请先完成人机验证'
    return
  }
  pending.value = true
  errorMessage.value = ''
  try {
    await postPublicApi(`/articles/${props.slug}/access`, {
      password: password.value,
      captcha_token: captchaToken.value || null,
    })
    window.location.reload()
  } catch (error) {
    const statusCode = (error as { statusCode?: number }).statusCode
    if (statusCode === 401) errorMessage.value = '密码错误，请重试'
    else if (statusCode === 429) errorMessage.value = '尝试过于频繁，请稍后再试'
    else errorMessage.value = resolveFormError(error, '解锁失败，请稍后再试')
    captchaToken.value = ''
    captchaRef.value?.reset()
    pending.value = false
  }
}
</script>

<template>
  <div class="mx-auto mt-14 max-w-sm rounded-xl border border-border/80 bg-card p-8 text-center shadow-sm">
    <div class="mx-auto mb-4 grid size-12 place-items-center rounded-full border border-primary/20 bg-primary/10 text-primary" aria-hidden="true">
      <svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
        <rect width="18" height="11" x="3" y="11" rx="2" ry="2" />
        <path d="M7 11V7a5 5 0 0 1 10 0v4" />
      </svg>
    </div>
    <p class="m-0 text-lg font-semibold text-title">这是一篇受保护的文章</p>
    <p class="mt-2 mb-0 text-sm text-muted-foreground">请输入访问密码后继续阅读</p>
    <form class="mt-6 flex flex-col gap-3" @submit.prevent="submit">
      <input
        v-model="password"
        type="password"
        required
        autocomplete="off"
        placeholder="访问密码"
        aria-label="访问密码"
        class="w-full rounded-lg border bg-background px-3.5 py-2.5 text-sm outline-none transition-[border-color,box-shadow] focus:border-primary focus:ring-3 focus:ring-primary/15"
      />
      <CaptchaWidget ref="captchaRef" v-model="captchaToken" scope="article_unlock" />
      <p v-if="errorMessage" class="m-0 text-sm text-destructive" role="alert">{{ errorMessage }}</p>
      <button
        type="submit"
        :disabled="pending || !password"
        class="rounded-lg bg-primary px-4 py-2.5 text-sm font-medium text-primary-foreground shadow-xs transition-[opacity,transform] hover:opacity-90 active:scale-[0.98] disabled:cursor-not-allowed disabled:opacity-50"
      >
        {{ pending ? '验证中…' : '解锁阅读' }}
      </button>
    </form>
  </div>
</template>
