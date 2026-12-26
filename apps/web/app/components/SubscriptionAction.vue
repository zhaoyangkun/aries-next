<script setup lang="ts">
/** 邮件订阅确认/退订：从 Fragment 读取凭据，并通过 POST 改变状态。 */
const props = defineProps<{ action: 'confirm' | 'unsubscribe' }>()
const state = ref<'loading' | 'success' | 'error'>('loading')
const message = ref('正在处理…')

onMounted(async () => {
  const params = new URLSearchParams(window.location.hash.slice(1))
  try {
    const body = props.action === 'confirm'
      ? { token: params.get('token') ?? '' }
      : { id: Number(params.get('id')), token: params.get('token') ?? '' }
    const response = await postPublicApi<{ message: string }>(`/subscriptions/${props.action}`, body)
    state.value = 'success'
    message.value = response.message
  }
  catch {
    state.value = 'error'
    message.value = props.action === 'confirm' ? '确认链接无效或已过期，请重新订阅。' : '退订链接无效，请使用最新邮件中的链接。'
  }
})
usePageSeo({ title: props.action === 'confirm' ? '确认订阅' : '退订订阅' })
</script>

<template>
  <div class="mx-auto flex min-h-[60vh] max-w-lg flex-col items-center justify-center px-4 text-center">
    <h1 class="text-2xl font-semibold">{{ action === 'confirm' ? '确认订阅' : '退订订阅' }}</h1>
    <p class="mt-4" :class="state === 'error' ? 'text-destructive' : 'text-muted-foreground'" role="status">{{ message }}</p>
    <NuxtLink v-if="state !== 'loading'" to="/" class="mt-6 rounded-lg border px-4 py-2 text-sm hover:bg-accent">返回首页</NuxtLink>
  </div>
</template>
