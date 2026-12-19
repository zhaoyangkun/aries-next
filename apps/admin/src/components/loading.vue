<script setup lang="ts">
/** 全局加载占位：Suspense fallback 与页面加载中使用。 */
import { Spinner } from '@/components/ui/spinner'
</script>

<template>
  <div class="flex min-h-[40vh] w-full items-center justify-center" role="status" aria-label="加载中">
    <Spinner class="size-8 animate-spin text-muted-foreground" />
  </div>
</template>
