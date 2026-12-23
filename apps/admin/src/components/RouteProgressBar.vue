<script setup lang="ts">
/**
 * 顶部路由进度条：独立于 <Suspense> 之外渲染在根节点，
 * 仅动画 GPU 合成属性（transform: scaleX 与 opacity），避免 NProgress 的阴影重绘与顿挫。
 */
import { routeProgress } from '@/shared/composables/useRouteProgress'

const { visible, progress, finishing } = routeProgress
</script>

<template>
  <div
    class="aries-route-progress"
    :class="{
      'is-visible': visible,
      'is-finishing': finishing,
    }"
    aria-hidden="true"
  >
    <div
      class="aries-route-progress__bar"
      :style="{ transform: `scaleX(${progress})` }"
    />
  </div>
</template>

<style scoped>
.aries-route-progress {
  position: fixed;
  top: 0;
  left: 0;
  z-index: 1031;
  width: 100%;
  height: 2px;
  pointer-events: none;
  opacity: 0;
  transition: opacity 160ms ease-out;
  contain: strict;
}

.aries-route-progress.is-visible {
  opacity: 1;
}

.aries-route-progress__bar {
  width: 100%;
  height: 100%;
  background: var(--primary);
  transform-origin: left center;
  will-change: transform;
}

/* 推进阶段由 rAF 逐帧驱动不加 CSS transition；收尾阶段用缓出曲线平滑滑满 100% */
.aries-route-progress.is-finishing .aries-route-progress__bar {
  transition: transform 180ms cubic-bezier(0.22, 1, 0.36, 1);
}

@media (prefers-reduced-motion: reduce) {
  .aries-route-progress,
  .aries-route-progress.is-finishing .aries-route-progress__bar {
    transition: none;
  }
}
</style>
