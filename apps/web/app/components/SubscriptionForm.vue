<script setup lang="ts">
/** 邮件订阅表单：Double Opt-in、可选 Captcha 与通用防枚举成功提示。 */
const site = await useSite()
const email = ref('')
const captchaToken = ref('')
const captchaRef = ref<{ required?: boolean, reset: () => void } | null>(null)
const submitting = ref(false)
const message = ref('')
const error = ref('')

async function submit() {
  error.value = ''
  message.value = ''
  if (captchaRef.value?.required && !captchaToken.value) {
    error.value = '请先完成人机验证'
    return
  }
  submitting.value = true
  try {
    const response = await postPublicApi<{ message: string }>('/subscriptions', {
      email: email.value.trim(), captcha_token: captchaToken.value || null,
    })
    message.value = response.message
    email.value = ''
  }
  catch (requestError) {
    error.value = resolveFormError(requestError, '订阅请求失败，请稍后重试')
  }
  finally {
    submitting.value = false
    captchaToken.value = ''
    captchaRef.value?.reset()
  }
}
</script>

<template>
  <section v-if="site.subscription_enabled" class="mx-auto mt-12 max-w-3xl rounded-2xl border bg-card/60 p-6 sm:p-8" aria-labelledby="subscription-title">
    <h2 id="subscription-title" class="text-xl font-semibold">订阅新文章</h2>
    <p class="mt-2 text-sm text-muted-foreground">留下邮箱，确认订阅后接收新文章通知。每封邮件都可以随时退订。</p>
    <form class="mt-5" @submit.prevent="submit">
      <div class="flex flex-col gap-3 sm:flex-row">
        <input v-model="email" type="email" required maxlength="254" autocomplete="email" placeholder="你的邮箱地址" aria-label="订阅邮箱" class="min-w-0 flex-1 rounded-lg border bg-background px-4 py-2.5 text-sm outline-none focus:border-primary">
        <button type="submit" :disabled="submitting" class="rounded-lg bg-primary px-5 py-2.5 text-sm font-medium text-primary-foreground disabled:opacity-50">{{ submitting ? '提交中…' : '订阅' }}</button>
      </div>
      <CaptchaWidget ref="captchaRef" v-model="captchaToken" scope="subscription" />
      <p v-if="message" role="status" class="mt-3 text-sm text-emerald-600">{{ message }}</p>
      <p v-if="error" role="alert" class="mt-3 text-sm text-destructive">{{ error }}</p>
    </form>
  </section>
</template>
