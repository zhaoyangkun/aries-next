<script setup lang="ts">
/** 团队导航（可折叠分组版），折叠状态存 Pinia。Props: navMain。 */
import { ChevronRightIcon, ExternalLinkIcon } from '@lucide/vue'

import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { SidebarGroup, SidebarGroupLabel, SidebarMenu, SidebarMenuButton, SidebarMenuItem, SidebarMenuSub, SidebarMenuSubButton, SidebarMenuSubItem, useSidebar } from '@/components/ui/sidebar'
import { isExternalUrl } from '@/utils/is-external-url'

import type { NavGroup, NavItem } from './types'

import MenuButton from './menu-button.vue'

const { navMain } = defineProps<{
  navMain: NavGroup[]
}>()

const route = useRoute()

const { state, isMobile } = useSidebar()

function normalizePath(path?: string): string {
  if (!path || path === '/')
    return '/'
  return path.replace(/\/+$/, '')
}

const activePath = computed(() => normalizePath(route.path))

function isCollapsed(menu: NavItem): boolean {
  const pathname = activePath.value
  if (menu.url && normalizePath(menu.url) === pathname)
    return true
  return !!menu.items?.some(item => item.url && normalizePath(item.url) === pathname)
}

function isActive(menu: NavItem): boolean {
  const pathname = activePath.value
  if (menu.url) {
    return pathname === normalizePath(menu.url)
  }
  return !!menu.items?.some(item => item.url && normalizePath(item.url) === pathname)
}
</script>

<template>
  <SidebarGroup v-for="group in navMain" :key="group.title">
    <SidebarGroupLabel>{{ group.title }}</SidebarGroupLabel>
    <SidebarMenu>
      <template v-for="menu in group.items" :key="menu.title">
        <SidebarMenuItem v-if="!menu.items">
          <MenuButton
            :is-active="isActive(menu)"
            :tooltip="menu.title"
            :is-external-url="isExternalUrl(menu.url)"
            :menu="menu as NavItem"
          />
        </SidebarMenuItem>

        <SidebarMenuItem v-else>
          <!-- sidebar expanded -->
          <Collapsible
            v-if="state !== 'collapsed' || isMobile"
            :default-open="isCollapsed(menu)"
            class="group/collapsible"
          >
            <CollapsibleTrigger as-child>
              <!-- 展开态下子项已独立高亮，父级仅作柔和强调，避免父子双重实底块堆叠。 -->
              <SidebarMenuButton
                :tooltip="menu.title"
                :class="isActive(menu) ? 'font-medium text-sidebar-foreground [&>svg:first-child]:text-sidebar-primary' : ''"
              >
                <component :is="menu.icon" v-if="menu.icon" :stroke-width="1.75" />
                <span>{{ menu.title }}</span>
                <ChevronRightIcon
                  :stroke-width="1.75"
                  class="ml-auto size-3.5 text-sidebar-foreground/45 transition-transform duration-200 group-data-[state=open]/collapsible:rotate-90"
                />
              </SidebarMenuButton>
            </CollapsibleTrigger>
            <CollapsibleContent>
              <SidebarMenuSub>
                <SidebarMenuSubItem v-for="subItem in menu.items" :key="subItem.title">
                  <SidebarMenuSubButton as-child :is-active="isActive(subItem as NavItem)">
                    <a v-if="isExternalUrl(subItem?.url)" :href="subItem?.url" target="_blank" rel="noopener noreferrer" class="flex items-center gap-2.5">
                      <component :is="subItem.icon" v-if="subItem.icon" :stroke-width="1.75" />
                      <span>{{ subItem.title }}</span>
                      <ExternalLinkIcon :stroke-width="1.75" class="ml-auto size-3.5 opacity-60" />
                    </a>
                    <router-link v-else :to="subItem?.url || '/'">
                      <component :is="subItem.icon" v-if="subItem.icon" :stroke-width="1.75" />
                      <span>{{ subItem.title }}</span>
                    </router-link>
                  </SidebarMenuSubButton>
                </SidebarMenuSubItem>
              </SidebarMenuSub>
            </CollapsibleContent>
          </Collapsible>

          <!-- sidebar collapsed -->
          <DropdownMenu v-else>
            <DropdownMenuTrigger as-child>
              <SidebarMenuButton :tooltip="menu.title" :is-active="isActive(menu)">
                <component :is="menu.icon" v-if="menu.icon" :stroke-width="1.75" />
                <span>{{ menu.title }}</span>
              </SidebarMenuButton>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="start" side="right" class="min-w-44">
              <DropdownMenuLabel class="text-xs text-muted-foreground">
                {{ menu.title }}
              </DropdownMenuLabel>
              <DropdownMenuSeparator />
              <DropdownMenuItem v-for="subItem in menu.items" :key="subItem.title" as-child>
                <a
                  v-if="isExternalUrl(subItem?.url)"
                  :href="subItem?.url"
                  target="_blank"
                  rel="noopener noreferrer"
                  class="flex items-center gap-2"
                >
                  <component :is="subItem.icon" v-if="subItem.icon" :stroke-width="1.75" />
                  <span>{{ subItem.title }}</span>
                  <ExternalLinkIcon :stroke-width="1.75" class="ml-auto size-3.5 opacity-60" />
                </a>
                <router-link
                  v-else
                  :to="subItem?.url || '/'"
                  :class="isActive(subItem as NavItem) ? 'bg-accent text-accent-foreground font-medium [&>svg]:text-primary' : ''"
                >
                  <component :is="subItem.icon" v-if="subItem.icon" :stroke-width="1.75" />
                  <span>{{ subItem.title }}</span>
                </router-link>
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </SidebarMenuItem>
      </template>
    </SidebarMenu>
  </SidebarGroup>
</template>
