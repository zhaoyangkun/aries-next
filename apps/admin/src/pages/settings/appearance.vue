<script setup lang="ts">
/** 外观设置页：Logo/Favicon/配色方案/列表密度。 */
import { LoaderCircleIcon } from '@lucide/vue'
import ContentLayout from '@/components/custom-theme/content-layout.vue'
import CustomColor from '@/components/custom-theme/custom-color.vue'
import CustomRadius from '@/components/custom-theme/custom-radius.vue'
import ToggleColorMode from '@/components/custom-theme/toggle-color-mode.vue'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardFooter, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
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
  type ColorSchemePreference,
  type ListDensity,
} from '@/modules/settings/api/settings'
import { getApiError } from '@/shared/api/client'
import { toast } from 'vue-sonner'

import SettingsLayout from './components/settings-layout.vue'

const session = useSessionStore()
// 站点外观影响公开站，仅 settings:manage（owner）可读写；管理界面偏好对所有用户开放。
const canManageSiteAppearance = computed(() => session.hasPermission('settings:manage'))

// 站点外观表单：null 表示沿用公开站默认（跟随系统/舒适密度）。
const siteForm = reactive({
  logo_url: '',
  favicon_url: '',
  color_scheme: '' as '' | ColorSchemePreference,
  list_density: '' as '' | ListDensity,
})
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
            <CardDescription>公开站的 Logo、Favicon 与默认展示偏好，保存后立即生效。</CardDescription>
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
