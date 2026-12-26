<script setup lang="ts">
/** 可插拔人机验证组件：未启用对应作用域时不渲染、不加载任何第三方脚本。 */
const props = defineProps<{
  scope: 'comment' | 'link_apply' | 'article_unlock' | 'search_ask' | 'subscription'
}>()

const token = defineModel<string>({ default: '' })
const site = await useSite()

const config = computed(() => {
  const c = site.value.captcha
  if (!c || c.provider === 'none') return null
  if (!c.scopes || c.scopes.length === 0 || !c.scopes.includes(props.scope)) return null
  return c
})

const solving = ref(false)
const solved = ref(false)
const errorText = ref('')
const sliderRef = ref<{ reset: () => void } | null>(null)
const turnstileEl = ref<HTMLElement | null>(null)
let turnstileWidgetId: string | null = null

interface TurnstileGlobal {
  render: (el: HTMLElement, opts: Record<string, unknown>) => string
  reset: (widgetId?: string) => void
  remove: (widgetId?: string) => void
}

function getTurnstile(): TurnstileGlobal | undefined {
  return (window as unknown as { turnstile?: TurnstileGlobal }).turnstile
}

// Altcha：纯浏览器 Web Crypto SHA-256 求解，零第三方依赖
async function solveAltcha() {
  if (solving.value || solved.value) return
  solving.value = true
  errorText.value = ''
  try {
    const ch = await $fetch<{
      algorithm: string
      challenge: string
      maxnumber: number
      salt: string
      signature: string
    }>('/api/public/captcha/challenge')
    const encoder = new TextEncoder()
    let found = -1
    for (let n = 0; n <= ch.maxnumber; n++) {
      const digest = await crypto.subtle.digest('SHA-256', encoder.encode(`${ch.salt}${n}`))
      const hex = Array.from(new Uint8Array(digest))
        .map(b => b.toString(16).padStart(2, '0'))
        .join('')
      if (hex === ch.challenge) {
        found = n
        break
      }
    }
    if (found < 0) {
      errorText.value = '验证计算失败，请重试'
      return
    }
    token.value = btoa(
      JSON.stringify({
        algorithm: ch.algorithm,
        challenge: ch.challenge,
        number: found,
        salt: ch.salt,
        signature: ch.signature,
      }),
    )
    solved.value = true
  }
  catch {
    errorText.value = '获取验证挑战失败，请稍后重试'
  }
  finally {
    solving.value = false
  }
}

function onSliderVerified(value: string) {
  token.value = value
  solved.value = true
  errorText.value = ''
}

function onSliderCleared() {
  token.value = ''
  solved.value = false
}

function reset() {
  token.value = ''
  solved.value = false
  errorText.value = ''
  sliderRef.value?.reset()
  if (import.meta.client && config.value?.provider === 'turnstile' && turnstileWidgetId !== null) {
    getTurnstile()?.reset(turnstileWidgetId)
  }
}

defineExpose({ required: computed(() => Boolean(config.value)), reset })

// Turnstile：仅在启用且客户端挂载时按需加载 script
onMounted(() => {
  if (config.value?.provider !== 'turnstile' || !config.value.site_key) return
  const renderWidget = () => {
    const turnstile = getTurnstile()
    if (!turnstileEl.value || !turnstile || !config.value?.site_key || turnstileWidgetId !== null) return
    turnstileWidgetId = turnstile.render(turnstileEl.value, {
      sitekey: config.value.site_key,
      callback: (value: string) => {
        token.value = value
        solved.value = true
        errorText.value = ''
      },
      'expired-callback': () => {
        token.value = ''
        solved.value = false
      },
      'error-callback': () => {
        token.value = ''
        solved.value = false
        errorText.value = '人机验证加载失败，请重试'
      },
    })
  }
  if (getTurnstile()) {
    renderWidget()
    return
  }
  const existing = document.querySelector('script[data-aries-turnstile]')
  if (existing) {
    existing.addEventListener('load', renderWidget)
    return
  }
  const script = document.createElement('script')
  script.src = 'https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit'
  script.async = true
  script.defer = true
  script.dataset.ariesTurnstile = '1'
  script.addEventListener('load', renderWidget)
  document.head.appendChild(script)
})

onBeforeUnmount(() => {
  if (!import.meta.client || turnstileWidgetId === null) return
  getTurnstile()?.remove(turnstileWidgetId)
  turnstileWidgetId = null
})
</script>

<template>
  <div v-if="config" class="my-2">
    <SliderCaptcha
      v-if="config.provider === 'slider'"
      ref="sliderRef"
      :scope="scope"
      @verified="onSliderVerified"
      @cleared="onSliderCleared"
    />
    <div v-else-if="config.provider === 'altcha'" class="inline-flex items-center gap-2.5 rounded-lg border border-border/80 bg-muted/35 px-3 py-2 text-xs">
      <button
        type="button"
        class="inline-flex items-center gap-1.5 font-medium transition-colors"
        :class="solved ? 'text-emerald-600 dark:text-emerald-400' : 'text-foreground hover:text-primary'"
        :disabled="solving || solved"
        @click="solveAltcha"
      >
        <span aria-hidden="true">{{ solved ? '✓' : solving ? '…' : '○' }}</span>
        <span>{{ solved ? '已通过人机验证' : solving ? '正在验证…' : '点击完成人机验证' }}</span>
      </button>
      <span v-if="errorText" class="text-destructive">{{ errorText }}</span>
    </div>
    <div v-else-if="config.provider === 'turnstile'" ref="turnstileEl" />
  </div>
</template>
