<script setup lang="ts">
/** 业务通用确认对话框：支持危险操作语义图标徽章与异步加载态锁定。 */
import { LoaderCircleIcon, TriangleAlertIcon } from '@lucide/vue'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'

const props = withDefaults(
  defineProps<{
    open: boolean
    title: string
    description: string
    confirmLabel?: string
    destructive?: boolean
    busy?: boolean
  }>(),
  {
    confirmLabel: '确认',
    destructive: false,
    busy: false,
  },
)

const emit = defineEmits<{
  'update:open': [open: boolean]
  confirm: []
}>()

function handleOpenChange(open: boolean) {
  if (!props.busy) emit('update:open', open)
}
</script>

<template>
  <Dialog :open="open" @update:open="handleOpenChange">
    <DialogContent class="max-w-md">
      <DialogHeader>
        <div class="flex items-start gap-3">
          <span
            v-if="destructive"
            class="mt-0.5 flex size-9 shrink-0 items-center justify-center rounded-lg border border-destructive/20 bg-destructive/10 text-destructive"
            aria-hidden="true"
          >
            <TriangleAlertIcon :stroke-width="1.75" class="size-4.5" />
          </span>
          <div class="min-w-0 space-y-1.5">
            <DialogTitle>{{ title }}</DialogTitle>
            <DialogDescription>{{ description }}</DialogDescription>
          </div>
        </div>
      </DialogHeader>
      <DialogFooter>
        <Button variant="outline" :disabled="busy" @click="emit('update:open', false)">取消</Button>
        <Button :variant="destructive ? 'destructive' : 'default'" :disabled="busy" @click="emit('confirm')">
          <LoaderCircleIcon v-if="busy" class="animate-spin" />
          {{ busy ? '正在处理' : confirmLabel }}
        </Button>
      </DialogFooter>
    </DialogContent>
  </Dialog>
</template>
