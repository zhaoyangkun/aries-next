<script setup lang="ts">
/** 页面容器：统一页头 + 内容区留白。Props 见 LayoutHeaderProps。 */
import type { LayoutHeaderProps } from './types'

import BasicHeader from './basic-header.vue'

defineProps<LayoutHeaderProps>()
</script>

<template>
  <div>
    <BasicHeader
      :title="title"
      :description="description"
      :sticky="sticky"
    >
      <template #actions>
        <slot name="actions" />
      </template>
    </BasicHeader>

    <div class="py-4">
      <slot />
    </div>
  </div>
</template>
