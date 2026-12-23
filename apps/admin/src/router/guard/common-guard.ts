import type { Router } from 'vue-router'

import { routeProgress } from '@/shared/composables/useRouteProgress'

/**
 * 全局通用守卫：驱动顶部路由进度条，并在导航异常时确保收尾不卡死。
 */
export function setupCommonGuard(router: Router) {
  let pendingNav = false

  router.beforeEach((to, from) => {
    const toWithoutHash = to.fullPath.split('#')[0]
    const fromWithoutHash = from.fullPath.split('#')[0]
    if (toWithoutHash === fromWithoutHash) return
    // 同一次导航经过多次守卫重定向时只 start 一次，确保与单次 afterEach / onError 配对
    if (pendingNav) return
    pendingNav = true
    routeProgress.start()
  })

  router.afterEach(() => {
    if (!pendingNav) return
    pendingNav = false
    routeProgress.done()
  })

  router.onError(() => {
    if (!pendingNav) return
    pendingNav = false
    routeProgress.done()
  })
}
