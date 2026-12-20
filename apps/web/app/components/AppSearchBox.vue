<script setup lang="ts">
// 顶栏搜索触发按钮（桌面端）：固定宽度，点击唤起全局 SearchPalette，
// 避免传统可伸缩输入框聚焦时挤动旁边导航菜单；快捷键由 layouts/default.vue 统一监听。
const { show } = useSearchPalette()

// SSR 与首帧统一输出 Ctrl K，挂载后再按平台切换为 ⌘K，避免 Hydration 不一致
const shortcutLabel = ref('Ctrl K')
onMounted(() => {
  const isApple = /Mac|iPhone|iPad|iPod/i.test(navigator.userAgent || navigator.platform || '')
  if (isApple) shortcutLabel.value = '⌘K'
})
</script>

<template>
  <button
    type="button"
    class="search-trigger"
    aria-label="打开站内搜索"
    @click="show()"
  >
    <svg
      class="search-trigger-icon"
      xmlns="http://www.w3.org/2000/svg"
      width="15"
      height="15"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="2"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <circle cx="11" cy="11" r="8" />
      <path d="m21 21-4.3-4.3" />
    </svg>
    <span class="search-trigger-placeholder">搜索…</span>
    <kbd class="search-trigger-kbd" aria-hidden="true">{{ shortcutLabel }}</kbd>
  </button>
</template>
