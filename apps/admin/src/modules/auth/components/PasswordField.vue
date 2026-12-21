<script setup lang="ts">
/** 密码输入框：可见性切换、可选前置图标与大写锁定提示。Props: id/modelValue/label/autocomplete 等。 */
import { ref, useSlots } from 'vue'
import { EyeIcon, EyeOffIcon } from '@lucide/vue'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { cn } from '@/lib/utils'
import FieldMessage from './FieldMessage.vue'

withDefaults(
  defineProps<{
    id: string
    modelValue: string
    label: string
    autocomplete: string
    placeholder?: string
    hint?: string
    error?: string
    disabled?: boolean
    minlength?: number
    maxlength?: number
    inputClass?: string
    detectCapsLock?: boolean
  }>(),
  {
    placeholder: '',
    hint: '',
    error: '',
    disabled: false,
    minlength: undefined,
    maxlength: undefined,
    inputClass: '',
    detectCapsLock: false,
  },
)

const emit = defineEmits<{
  'update:modelValue': [value: string]
}>()

const slots = useSlots()
const visible = ref(false)
const capsLockOn = ref(false)

function updateCapsLock(event: KeyboardEvent) {
  capsLockOn.value = Boolean(event.getModifierState?.('CapsLock'))
}
</script>

<template>
  <div class="grid gap-2">
    <div class="flex items-center justify-between gap-3">
      <label :for="id" class="text-sm font-medium leading-none">{{ label }}</label>
      <slot name="action" />
    </div>
    <div class="group relative">
      <span
        v-if="slots.prefix"
        class="pointer-events-none absolute top-1/2 left-3 flex -translate-y-1/2 items-center text-muted-foreground transition-colors group-focus-within:text-primary"
      >
        <slot name="prefix" />
      </span>
      <Input
        :id="id"
        :model-value="modelValue"
        :type="visible ? 'text' : 'password'"
        :autocomplete="autocomplete"
        :placeholder="placeholder"
        :disabled="disabled"
        :minlength="minlength"
        :maxlength="maxlength"
        :aria-invalid="Boolean(error)"
        :aria-describedby="error || hint ? `${id}-message` : undefined"
        :class="cn(slots.prefix && 'pl-9', 'pr-10', inputClass)"
        @update:model-value="emit('update:modelValue', String($event ?? ''))"
        @keydown="detectCapsLock && updateCapsLock($event)"
        @keyup="detectCapsLock && updateCapsLock($event)"
        @blur="capsLockOn = false"
      />
      <Button
        type="button"
        variant="ghost"
        size="icon"
        class="absolute top-1/2 right-0.5 size-8 -translate-y-1/2 text-muted-foreground hover:bg-transparent hover:text-foreground"
        :disabled="disabled"
        :aria-label="visible ? '隐藏密码' : '显示密码'"
        @click="visible = !visible"
      >
        <EyeOffIcon v-if="visible" class="size-4" />
        <EyeIcon v-else class="size-4" />
      </Button>
    </div>
    <p
      v-if="detectCapsLock && capsLockOn"
      class="text-xs leading-5 text-warning"
      role="status"
    >
      大写锁定已开启
    </p>
    <FieldMessage
      v-if="error || hint"
      :id="`${id}-message`"
      :message="error || hint"
      :error="Boolean(error)"
    />
  </div>
</template>
