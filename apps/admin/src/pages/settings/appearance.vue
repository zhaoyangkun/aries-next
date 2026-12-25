<script setup lang="ts">
/** 外观设置页：Logo/Favicon/配色方案/列表密度/Markdown 代码高亮主题。 */
import { LoaderCircleIcon } from '@lucide/vue'
import ContentLayout from '@/components/custom-theme/content-layout.vue'
import CustomColor from '@/components/custom-theme/custom-color.vue'
import CustomRadius from '@/components/custom-theme/custom-radius.vue'
import ToggleColorMode from '@/components/custom-theme/toggle-color-mode.vue'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardFooter, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { useSessionStore } from '@/modules/auth/stores/session'
import {
  settingsGroupApi,
  type AppearanceSettings,
  type CodeHighlightTheme,
  type ColorSchemePreference,
  type ListDensity,
} from '@/modules/settings/api/settings'
import { getApiError } from '@/shared/api/client'
import { toast } from 'vue-sonner'

import SettingsLayout from './components/settings-layout.vue'

const session = useSessionStore()
// 站点外观影响公开站，仅 settings:manage（owner）可读写；管理界面偏好对所有用户开放。
const canManageSiteAppearance = computed(() => session.hasPermission('settings:manage'))

interface CodeThemePreview {
  label: string
  pairHint: string
  light: { bg: string, accent: string, secondary: string }
  dark: { bg: string, accent: string, secondary: string }
}

// 色板色值与各 Shiki 主题的实际 editor.background 与代表强调色一致，仅用于设置页即时预览。
const CODE_THEME_OPTIONS: Record<CodeHighlightTheme, CodeThemePreview> = {
  github: {
    label: 'GitHub（经典默认）',
    pairHint: 'github-light / github-dark',
    light: { bg: '#ffffff', accent: '#0969da', secondary: '#116329' },
    dark: { bg: '#24292e', accent: '#58a6ff', secondary: '#7ee787' },
  },
  vitesse: {
    label: 'Vitesse（低饱和柔和）',
    pairHint: 'vitesse-light / vitesse-dark',
    light: { bg: '#ffffff', accent: '#1c6b48', secondary: '#b07d48' },
    dark: { bg: '#121212', accent: '#4fc1ff', secondary: '#c98a7d' },
  },
  atom: {
    label: 'Atom One',
    pairHint: 'one-light / one-dark-pro',
    light: { bg: '#fafafa', accent: '#a626a4', secondary: '#50a14f' },
    dark: { bg: '#282c34', accent: '#c678dd', secondary: '#98c379' },
  },
  catppuccin: {
    label: 'Catppuccin（柔和粉彩）',
    pairHint: 'catppuccin-latte / catppuccin-mocha',
    light: { bg: '#eff1f5', accent: '#8839ef', secondary: '#40a02b' },
    dark: { bg: '#1e1e2e', accent: '#cba6f7', secondary: '#a6e3a1' },
  },
  solarized: {
    label: 'Solarized（护眼经典）',
    pairHint: 'solarized-light / solarized-dark',
    light: { bg: '#fdf6e3', accent: '#268bd2', secondary: '#859900' },
    dark: { bg: '#002b36', accent: '#2aa198', secondary: '#b58900' },
  },
  rose_pine: {
    label: 'Rosé Pine（暖粉自然）',
    pairHint: 'rose-pine-dawn / rose-pine',
    light: { bg: '#faf4ed', accent: '#d7827e', secondary: '#286983' },
    dark: { bg: '#191724', accent: '#ebbcba', secondary: '#9ccfd8' },
  },
  ayu: {
    label: 'Ayu（明亮干净）',
    pairHint: 'ayu-light / ayu-dark',
    light: { bg: '#fcfcfc', accent: '#f07178', secondary: '#86b300' },
    dark: { bg: '#10141c', accent: '#e6b450', secondary: '#c2d94c' },
  },
  material: {
    label: 'Material Ocean',
    pairHint: 'material-theme-lighter / material-theme-ocean',
    light: { bg: '#fafafa', accent: '#39adb5', secondary: '#91b859' },
    dark: { bg: '#0f111a', accent: '#82aaff', secondary: '#c3e88d' },
  },
}

const codeThemeSelectOptions = (Object.keys(CODE_THEME_OPTIONS) as CodeHighlightTheme[])
  .map(value => ({ value, label: CODE_THEME_OPTIONS[value].label }))

// 站点外观表单：null 表示沿用公开站默认（跟随系统/舒适密度/默认代码高亮配对）。
const siteForm = reactive({
  logo_url: '',
  favicon_url: '',
  color_scheme: '' as '' | ColorSchemePreference,
  list_density: '' as '' | ListDensity,
  code_theme: '' as '' | CodeHighlightTheme,
  code_theme_always_dark: false,
})
const selectedCodeThemePreview = computed(
  () => CODE_THEME_OPTIONS[siteForm.code_theme || 'github'],
)
const siteVersion = ref(0)
const siteLoading = ref(true)
const siteSaving = ref(false)

onMounted(async () => {
  if (!canManageSiteAppearance.value) {
    siteLoading.value = false
    return
  }
  try {
    const record = await settingsGroupApi.getAppearance()
    siteVersion.value = record.version
    siteForm.logo_url = record.settings.logo_url ?? ''
    siteForm.favicon_url = record.settings.favicon_url ?? ''
    siteForm.color_scheme = record.settings.color_scheme ?? ''
    siteForm.list_density = record.settings.list_density ?? ''
    siteForm.code_theme = record.settings.code_theme ?? ''
    siteForm.code_theme_always_dark = record.settings.code_theme_always_dark ?? false
  }
  catch (requestError) {
    toast.error(getApiError(requestError, '站点外观加载失败'))
  }
  finally {
    siteLoading.value = false
  }
})

async function saveSiteAppearance() {
  siteSaving.value = true
  try {
    const settings: AppearanceSettings = {
      logo_url: siteForm.logo_url.trim() || null,
      favicon_url: siteForm.favicon_url.trim() || null,
      color_scheme: siteForm.color_scheme || null,
      list_density: siteForm.list_density || null,
      code_theme: siteForm.code_theme || null,
      code_theme_always_dark: siteForm.code_theme_always_dark,
    }
    const record = await settingsGroupApi.updateAppearance(siteVersion.value, settings)
    siteVersion.value = record.version
    toast.success('站点外观已保存')
  }
  catch (requestError) {
    toast.error(getApiError(requestError, '保存失败'))
  }
  finally {
    siteSaving.value = false
  }
}
</script>

<template>
  <SettingsLayout title="外观" description="站点外观影响公开站；界面偏好仅影响你自己的浏览器。">
    <div class="space-y-6">
      <Card v-if="canManageSiteAppearance">
        <form class="contents" novalidate @submit.prevent="saveSiteAppearance">
          <CardHeader>
            <CardTitle class="text-base">站点外观</CardTitle>
            <CardDescription>公开站的 Logo、Favicon、列表密度与 Markdown 代码高亮主题，保存后立即生效。</CardDescription>
          </CardHeader>
          <CardContent v-if="siteLoading" class="grid max-w-2xl gap-5" role="status" aria-label="正在加载站点外观">
            <Skeleton v-for="index in 2" :key="index" class="h-10 w-full rounded-md" />
          </CardContent>
          <CardContent v-else class="grid max-w-2xl gap-5">
            <div class="grid gap-4 sm:grid-cols-2">
              <div class="grid gap-2">
                <label for="appearance-logo" class="text-sm font-medium leading-none">Logo URL</label>
                <div class="flex items-center gap-2.5">
                  <img
                    v-if="siteForm.logo_url.trim()"
                    :src="siteForm.logo_url.trim()"
                    alt="Logo 预览"
                    class="bg-checkerboard size-9 shrink-0 rounded-md border object-contain p-1"
                  />
                  <Input id="appearance-logo" v-model="siteForm.logo_url" class="flex-1" :disabled="siteSaving" />
                </div>
              </div>
              <div class="grid gap-2">
                <label for="appearance-favicon" class="text-sm font-medium leading-none">Favicon URL</label>
                <div class="flex items-center gap-2.5">
                  <img
                    v-if="siteForm.favicon_url.trim()"
                    :src="siteForm.favicon_url.trim()"
                    alt="Favicon 预览"
                    class="bg-checkerboard size-9 shrink-0 rounded-md border object-contain p-1.5"
                  />
                  <Input id="appearance-favicon" v-model="siteForm.favicon_url" class="flex-1" :disabled="siteSaving" />
                </div>
              </div>
            </div>
            <div class="grid gap-4 sm:grid-cols-2">
              <div class="grid gap-2">
                <label for="appearance-color-scheme" class="text-sm font-medium leading-none">颜色模式偏好</label>
                <Select
                  :model-value="siteForm.color_scheme || '__default__'"
                  :disabled="siteLoading || siteSaving"
                  @update:model-value="(val) => { siteForm.color_scheme = (val === '__default__' ? '' : String(val ?? '')) as '' | ColorSchemePreference }"
                >
                  <SelectTrigger id="appearance-color-scheme" class="w-full">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="__default__">站点默认</SelectItem>
                    <SelectItem value="system">跟随系统</SelectItem>
                    <SelectItem value="light">固定亮色</SelectItem>
                    <SelectItem value="dark">固定暗色</SelectItem>
                  </SelectContent>
                </Select>
              </div>
              <div class="grid gap-2">
                <label for="appearance-list-density" class="text-sm font-medium leading-none">列表密度</label>
                <Select
                  :model-value="siteForm.list_density || '__default__'"
                  :disabled="siteLoading || siteSaving"
                  @update:model-value="(val) => { siteForm.list_density = (val === '__default__' ? '' : String(val ?? '')) as '' | ListDensity }"
                >
                  <SelectTrigger id="appearance-list-density" class="w-full">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="__default__">站点默认</SelectItem>
                    <SelectItem value="comfortable">舒适</SelectItem>
                    <SelectItem value="compact">紧凑</SelectItem>
                  </SelectContent>
                </Select>
              </div>
            </div>

            <div class="grid items-start gap-4 rounded-lg border border-border/70 bg-muted/20 p-4 sm:grid-cols-[1fr_auto]">
              <div class="space-y-2">
                <label for="appearance-code-theme" class="text-sm font-medium leading-none">Markdown 代码高亮主题</label>
                <Select
                  :model-value="siteForm.code_theme || '__default__'"
                  :disabled="siteLoading || siteSaving"
                  @update:model-value="(val) => { siteForm.code_theme = (val === '__default__' ? '' : String(val ?? '')) as '' | CodeHighlightTheme }"
                >
                  <SelectTrigger id="appearance-code-theme" class="w-full">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="__default__">站点默认（GitHub 配对）</SelectItem>
                    <SelectItem
                      v-for="option in codeThemeSelectOptions"
                      :key="option.value"
                      :value="option.value"
                    >
                      {{ option.label }}
                    </SelectItem>
                  </SelectContent>
                </Select>
                <p class="text-xs leading-relaxed text-muted-foreground">
                  作用于文章、页面、日志和评论的代码块；亮/暗模式切换时自动使用对应子主题，保存后公开站刷新即生效。
                </p>
                <div class="flex items-center gap-3 pt-1">
                  <Switch
                    id="appearance-code-theme-always-dark"
                    v-model="siteForm.code_theme_always_dark"
                    :disabled="siteLoading || siteSaving"
                  />
                  <div class="grid gap-0.5">
                    <label for="appearance-code-theme-always-dark" class="text-sm font-medium cursor-pointer">代码块始终深色</label>
                    <p class="text-xs text-muted-foreground">开启后即使页面处于亮色模式，代码块也固定使用该主题的暗色配色。</p>
                  </div>
                </div>
              </div>

              <div class="grid w-full gap-2 sm:w-52" aria-label="代码高亮主题配色预览">
                <div
                  v-for="mode in (siteForm.code_theme_always_dark ? ['dark'] : ['light', 'dark']) as Array<'light' | 'dark'>"
                  :key="mode"
                  class="rounded-md border border-border/60 px-3 py-2 shadow-2xs"
                  :style="{ backgroundColor: selectedCodeThemePreview[mode].bg }"
                >
                  <div class="mb-1.5 flex items-center justify-between text-[10px] font-medium" :style="{ color: selectedCodeThemePreview[mode].secondary }">
                    <span>{{ siteForm.code_theme_always_dark ? '固定深色预览' : (mode === 'light' ? '亮色预览' : '暗色预览') }}</span>
                    <span class="font-mono opacity-80">{{ selectedCodeThemePreview.pairHint.split(' / ')[mode === 'light' ? 0 : 1] }}</span>
                  </div>
                  <div class="space-y-1">
                    <div class="h-1.5 rounded-full" :style="{ width: '78%', backgroundColor: selectedCodeThemePreview[mode].accent, opacity: 0.85 }" />
                    <div class="h-1.5 rounded-full" :style="{ width: '54%', backgroundColor: selectedCodeThemePreview[mode].secondary, opacity: 0.75 }" />
                  </div>
                </div>
              </div>
            </div>
          </CardContent>
          <CardFooter class="justify-end gap-4 border-t pt-6">
            <Button type="submit" :disabled="siteLoading || siteSaving">
              <LoaderCircleIcon v-if="siteSaving" class="animate-spin" />
              {{ siteSaving ? '保存中' : '保存设置' }}
            </Button>
          </CardFooter>
        </form>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle class="text-base">界面偏好</CardTitle>
          <CardDescription>所有选项即时生效，并保存在本机。</CardDescription>
        </CardHeader>
        <CardContent class="max-w-xl">
          <ToggleColorMode />
          <CustomColor />
          <CustomRadius />
          <ContentLayout />
        </CardContent>
      </Card>
    </div>
  </SettingsLayout>
</template>
