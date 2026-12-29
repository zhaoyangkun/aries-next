<script setup lang="ts">
/** 后台登录人机验证组件：按服务端公开配置渲染 Turnstile、自托管 Altcha PoW 或自托管滑块。 */
import { api, getApiError } from '@/shared/api/client'
import SliderCaptcha from './SliderCaptcha.vue'

const props = defineProps<{
  provider: string
  siteKey?: string | null
}>()

const token = defineModel<string>({ default: '' })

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

interface AltchaChallenge {
  algorithm: string
  challenge: string
  maxnumber: number
  salt: string
  signature: string
}

function getTurnstile(): TurnstileGlobal | undefined {
  return (window as unknown as { turnstile?: TurnstileGlobal }).turnstile
}

// Altcha：纯浏览器 Web Crypto SHA-256 求解，零第三方脚本依赖
async function solveAltcha() {
  if (solving.value || solved.value) return
  solving.value = true
  errorText.value = ''
  try {
    const { data: ch } = await api.get<AltchaChallenge>('/api/public/captcha/challenge')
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
  catch (err) {
    errorText.value = getApiError(err, '获取验证挑战失败，请稍后重试')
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

/** 重置验证状态并刷新一次性 Token；登录失败后必须重新验证。 */
function reset() {
  token.value = ''
  solved.value = false
  solving.value = false
  errorText.value = ''
  sliderRef.value?.reset()
  if (props.provider === 'turnstile' && turnstileWidgetId !== null) {
    getTurnstile()?.reset(turnstileWidgetId)
  }
}

defineExpose({ reset })

onMounted(() => {
  if (props.provider !== 'turnstile' || !props.siteKey) return
  const renderWidget = () => {
    const turnstile = getTurnstile()
    if (!turnstileEl.value || !turnstile || !props.siteKey || turnstileWidgetId !== null) return
    turnstileWidgetId = turnstile.render(turnstileEl.value, {
      sitekey: props.siteKey,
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
    existing.addEventListener('error', () => {
      errorText.value = '人机验证脚本加载失败，请检查网络后刷新'
    }, { once: true })
    return
  }
  const script = document.createElement('script')
  script.src = 'https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit'
  script.async = true
  script.defer = true
  script.dataset.ariesTurnstile = '1'
  script.addEventListener('load', renderWidget)
  script.addEventListener('error', () => {
    errorText.value = '人机验证脚本加载失败，请检查网络后刷新'
  }, { once: true })
  document.head.appendChild(script)
})

onBeforeUnmount(() => {
  if (turnstileWidgetId === null) return
  getTurnstile()?.remove(turnstileWidgetId)
  turnstileWidgetId = null
})
</script>

<template>
  <div class="grid gap-1.5">
    <SliderCaptcha
      v-if="provider === 'slider'"
      ref="sliderRef"
      scope="login"
      @verified="onSliderVerified"
      @cleared="onSliderCleared"
    />
    <div v-else-if="provider === 'altcha'" class="flex flex-wrap items-center gap-2.5 text-xs">
      <button
        type="button"
        class="inline-flex items-center gap-1.5 rounded-lg border border-border/80 bg-muted/35 px-3 py-2 font-medium transition-colors"
        :class="solved ? 'text-emerald-600 dark:text-emerald-400' : 'text-foreground hover:text-primary'"
        :disabled="solving || solved"
        @click="solveAltcha"
      >
        <span aria-hidden="true">{{ solved ? '✓' : solving ? '…' : '○' }}</span>
        <span>{{ solved ? '已通过人机验证' : solving ? '正在验证…' : '点击完成人机验证' }}</span>
      </button>
      <span v-if="errorText" class="text-destructive">{{ errorText }}</span>
    </div>
    <template v-else-if="provider === 'turnstile'">
      <div ref="turnstileEl" />
      <span v-if="errorText" class="text-xs text-destructive">{{ errorText }}</span>
    </template>
  </div>
</template>
