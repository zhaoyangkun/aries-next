<script setup lang="ts">
/**
 * 友链自助申请模态弹窗：Teleport 到 body，提供 Esc 关闭、滚动锁、
 * 初始焦点与 Tab 焦点圈定，关闭后把焦点还给触发按钮。
 */
import { trapTabFocus } from '~/utils/focusTrap'
import { resolveFormError } from '~/utils/formErrors'

const props = defineProps<{
  open: boolean
}>()

const emit = defineEmits<{
  'update:open': [open: boolean]
}>()

const panelRef = ref<HTMLElement | null>(null)
const closeBtnRef = ref<HTMLButtonElement | null>(null)
let lastActiveElement: HTMLElement | null = null

const applyForm = reactive({
  title: '',
  url: '',
  icon_url: '',
  feed_url: '',
  owner_email: '',
  description: '',
})
const captchaToken = ref('')
const captchaRef = ref<{ required?: boolean, reset: () => void } | null>(null)
const fax = ref('')
const formRenderedAt = ref<number | null>(null)
const applyBusy = ref(false)
const applyMsg = ref('')
const applyError = ref('')

function close() {
  emit('update:open', false)
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    event.preventDefault()
    close()
    return
  }
  trapTabFocus(event, panelRef.value)
}

watch(() => props.open, async (value) => {
  if (!import.meta.client) return
  if (value) {
    applyMsg.value = ''
    applyError.value = ''
    fax.value = ''
    formRenderedAt.value = Math.floor(Date.now() / 1000)
    captchaToken.value = ''
    lastActiveElement = document.activeElement instanceof HTMLElement ? document.activeElement : null
    document.body.style.overflow = 'hidden'
    await nextTick()
    closeBtnRef.value?.focus()
  }
  else {
    document.body.style.overflow = ''
    lastActiveElement?.focus()
    lastActiveElement = null
  }
})

onBeforeUnmount(() => {
  if (!import.meta.client) return
  document.body.style.overflow = ''
})

async function submitApply() {
  applyError.value = ''
  applyMsg.value = ''
  if (!applyForm.title.trim() || !applyForm.url.trim()) {
    applyError.value = '请填写站点名称和 URL'
    return
  }
  if (captchaRef.value?.required && !captchaToken.value) {
    applyError.value = '请先完成人机验证'
    return
  }
  applyBusy.value = true
  try {
    await postPublicApi('/links/apply', {
      title: applyForm.title.trim(),
      url: applyForm.url.trim(),
      icon_url: applyForm.icon_url.trim() || null,
      feed_url: applyForm.feed_url.trim() || null,
      owner_email: applyForm.owner_email.trim() || null,
      description: applyForm.description.trim(),
      captcha_token: captchaToken.value || null,
      fax: fax.value || null,
      form_rendered_at: formRenderedAt.value,
    })
    applyMsg.value = '申请已提交，待站长审核通过后展示。'
    Object.assign(applyForm, { title: '', url: '', icon_url: '', feed_url: '', owner_email: '', description: '' })
    fax.value = ''
    formRenderedAt.value = Math.floor(Date.now() / 1000)
    captchaToken.value = ''
    captchaRef.value?.reset()
  }
  catch (err) {
    applyError.value = resolveFormError(err, '提交失败，请检查输入后重试')
    captchaToken.value = ''
    captchaRef.value?.reset()
  }
  finally {
    applyBusy.value = false
  }
}

const fieldClass = 'w-full rounded-lg border bg-background px-3 py-2 text-sm outline-none transition-[border-color,box-shadow] focus:border-primary focus:ring-3 focus:ring-primary/15'
</script>

<template>
  <Teleport to="body">
    <Transition name="link-modal">
      <div
        v-if="open"
        class="fixed inset-0 z-50 grid place-items-center bg-black/60 p-4"
        @click.self="close"
      >
        <div
          ref="panelRef"
          class="link-modal-panel max-h-[calc(100svh-2rem)] w-full max-w-md overflow-y-auto rounded-2xl border bg-card p-6 shadow-xl"
          role="dialog"
          aria-modal="true"
          aria-labelledby="link-apply-title"
          @keydown="onKeydown"
        >
          <div class="flex items-center justify-between gap-3">
            <h2 id="link-apply-title" class="m-0 text-lg font-semibold">申请友情链接</h2>
            <button
              ref="closeBtnRef"
              type="button"
              class="grid size-8 place-items-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
              aria-label="关闭申请弹窗"
              @click="close"
            >
              <svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M18 6 6 18" />
                <path d="m6 6 12 12" />
              </svg>
            </button>
          </div>
          <p class="mt-1 mb-4 text-xs text-muted-foreground">提交后进入人工审核，邮箱仅用于必要联系，不会公开展示。</p>
          <form class="space-y-3" @submit.prevent="submitApply">
            <div class="sr-only" aria-hidden="true">
              <input v-model="fax" type="text" name="fax" tabindex="-1" autocomplete="new-password" />
            </div>
            <input v-model="applyForm.title" placeholder="站点名称 *" aria-label="站点名称" :class="fieldClass" required />
            <input v-model="applyForm.url" type="url" placeholder="站点 URL *（https://...）" aria-label="站点 URL" :class="fieldClass" required />
            <input v-model="applyForm.icon_url" type="url" placeholder="站点图标 URL（可选）" aria-label="站点图标 URL" :class="fieldClass" />
            <input v-model="applyForm.feed_url" type="url" placeholder="RSS / Atom 地址（可选，用于朋友圈）" aria-label="RSS 或 Atom 地址" :class="fieldClass" />
            <input v-model="applyForm.owner_email" type="email" placeholder="联系邮箱（可选，保密）" aria-label="联系邮箱" :class="fieldClass" />
            <textarea v-model="applyForm.description" rows="2" placeholder="站点简介（可选）" aria-label="站点简介" :class="fieldClass" />
            <CaptchaWidget ref="captchaRef" v-model="captchaToken" scope="link_apply" />
            <p v-if="applyError" class="m-0 text-xs text-destructive" role="alert">{{ applyError }}</p>
            <p v-if="applyMsg" class="m-0 text-xs text-emerald-600 dark:text-emerald-400" role="status">{{ applyMsg }}</p>
            <div class="flex justify-end gap-2 pt-2">
              <button type="button" class="rounded-lg border px-4 py-2 text-xs transition-colors hover:bg-muted" @click="close">取消</button>
              <button type="submit" :disabled="applyBusy" class="rounded-lg bg-primary px-4 py-2 text-xs font-medium text-primary-foreground transition-opacity hover:opacity-90 disabled:opacity-60">
                {{ applyBusy ? '提交中…' : '提交申请' }}
              </button>
            </div>
          </form>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>

<style scoped>
.link-modal-enter-active,
.link-modal-leave-active {
  transition: opacity 0.18s ease;
}

.link-modal-enter-active .link-modal-panel,
.link-modal-leave-active .link-modal-panel {
  transition: transform 0.2s cubic-bezier(0.22, 1, 0.36, 1);
}

.link-modal-enter-from,
.link-modal-leave-to {
  opacity: 0;
}

.link-modal-enter-from .link-modal-panel,
.link-modal-leave-to .link-modal-panel {
  transform: translate3d(0, 10px, 0) scale(0.98);
}

@media (prefers-reduced-motion: reduce) {
  .link-modal-enter-active,
  .link-modal-leave-active,
  .link-modal-enter-active .link-modal-panel,
  .link-modal-leave-active .link-modal-panel {
    transition: none;
  }
}
</style>
