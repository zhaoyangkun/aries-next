<script setup lang="ts">
/** 默认布局：侧边栏 + 顶栏（面包屑/命令搜索/外观操作）+ 多页签栏 + 主内容区。 */
import { Motion } from 'motion-v'
import { useCookies } from '@vueuse/integrations/useCookies'
import { ChevronRightIcon, ExternalLinkIcon } from '@lucide/vue'
import { storeToRefs } from 'pinia'

import AppSidebar from '@/components/app-sidebar/index.vue'
import CommandMenuPanel from '@/components/command-menu-panel/index.vue'
import ThemePopover from '@/components/custom-theme/theme-popover.vue'
import TabsBar from '@/components/tabs-bar/tabs-bar.vue'
import ToggleTheme from '@/components/toggle-theme.vue'
import { Button } from '@/components/ui/button'
import { Separator } from '@/components/ui/separator'
import { SidebarInset, SidebarProvider, SidebarTrigger } from '@/components/ui/sidebar'
import { SIDEBAR_COOKIE_NAME } from '@/components/ui/sidebar/utils'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { usePublicSiteUrl } from '@/composables/use-public-site-url'
import { cn } from '@/lib/utils'
import { resolveNavRoute } from '@/shared/utils/nav-route'
import { useThemeStore } from '@/stores/theme'

const route = useRoute()
const defaultOpen = useCookies([SIDEBAR_COOKIE_NAME])
const themeStore = useThemeStore()
const { contentLayout } = storeToRefs(themeStore)

// 「打开公开站」地址：运行期从站点设置 site_url 读取（见 composable），未配置时隐藏入口
const publicSiteUrl = usePublicSiteUrl()

const breadcrumbs = computed(() => resolveNavRoute(route.path, route.meta.title).breadcrumbs)
</script>

<template>
  <SidebarProvider :default-open="defaultOpen.get(SIDEBAR_COOKIE_NAME)">
    <AppSidebar />
    <SidebarInset class="w-full max-w-full peer-data-[state=collapsed]:w-[calc(100%-var(--sidebar-width-icon)-1rem)] peer-data-[state=expanded]:w-[calc(100%-var(--sidebar-width))]">
      <header
        class="sticky top-0 z-20 flex h-14 shrink-0 items-center gap-2.5 border-b border-border/80 bg-background/90 px-4 backdrop-blur-md transition-[width,height] ease-linear supports-[backdrop-filter]:bg-background/80 sm:gap-3"
      >
        <SidebarTrigger class="-ml-1" />
        <Separator orientation="vertical" class="h-4" />
        <CommandMenuPanel />
        <nav
          v-if="breadcrumbs.length > 0"
          aria-label="当前位置"
          class="hidden min-w-0 items-center gap-1.5 text-xs text-muted-foreground lg:flex"
        >
          <Separator orientation="vertical" class="mx-1 h-4" />
          <template v-for="(crumb, index) in breadcrumbs" :key="`${crumb}-${index}`">
            <ChevronRightIcon
              v-if="index > 0"
              :stroke-width="1.75"
              class="size-3 shrink-0 text-muted-foreground/50"
            />
            <span
              class="truncate"
              :class="index === breadcrumbs.length - 1 ? 'font-medium text-foreground' : ''"
            >
              {{ crumb }}
            </span>
          </template>
        </nav>
        <div class="flex-1" />
        <div class="ml-auto flex items-center gap-1.5">
          <Tooltip v-if="publicSiteUrl">
            <TooltipTrigger as-child>
              <Button variant="outline" size="icon-sm" as-child>
                <a :href="publicSiteUrl" target="_blank" rel="noreferrer">
                  <ExternalLinkIcon :stroke-width="1.75" />
                  <span class="sr-only">打开公开站</span>
                </a>
              </Button>
            </TooltipTrigger>
            <TooltipContent>打开公开站</TooltipContent>
          </Tooltip>
          <ToggleTheme />
          <ThemePopover />
        </div>
      </header>

      <TabsBar />

      <main
        :class="cn(
          'relative grow p-4',
          contentLayout === 'centered' ? 'container mx-auto' : '',
        )"
      >
        <router-view v-slot="{ Component, route: currentRoute }">
          <Motion
            :key="currentRoute.path"
            :initial="{ opacity: 0.55 }"
            :animate="{ opacity: 1 }"
            :transition="{ duration: 0.18, ease: 'easeOut' }"
          >
            <component :is="Component" />
          </Motion>
        </router-view>
      </main>
    </SidebarInset>
  </SidebarProvider>
</template>
