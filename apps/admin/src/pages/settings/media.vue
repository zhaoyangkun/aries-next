<script setup lang="ts">
/** 媒体自动处理设置页：EXIF 剥离、智能 WebP 转换、大图限宽与缩略图预生成。 */
import { LoaderCircleIcon } from '@lucide/vue'
import { toast } from 'vue-sonner'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Switch } from '@/components/ui/switch'
import { settingsGroupApi } from '@/modules/settings/api/settings'
import { getApiError } from '@/shared/api/client'

import SettingsLayout from './components/settings-layout.vue'

const version = ref(0)
const loading = ref(true)
const saving = ref(false)
const thumbnailWidthsText = ref('480, 768')
const maxWidthInput = ref('')

const form = reactive({
  strip_exif: true,
  auto_webp: false,
  jpeg_quality: 85,
  pregenerate_thumbnails: true,
})

function parseThumbnailWidths(raw: string): number[] | null {
  const parts = raw
    .split(/[,，\s]+/)
    .map(item => item.trim())
    .filter(Boolean)
  if (parts.length === 0) return []
  if (parts.length > 5) return null
  const widths: number[] = []
  for (const part of parts) {
    if (!/^\d+$/.test(part)) return null
    const value = Number(part)
    if (value < 16 || value > 1200) return null
    widths.push(value)
  }
  return Array.from(new Set(widths)).sort((a, b) => a - b)
}

async function load() {
  loading.value = true
  try {
    const record = await settingsGroupApi.getMedia()
    version.value = record.version
    form.strip_exif = record.settings.strip_exif
    form.auto_webp = record.settings.auto_webp
    form.jpeg_quality = record.settings.jpeg_quality
    form.pregenerate_thumbnails = record.settings.pregenerate_thumbnails
    maxWidthInput.value = record.settings.max_width ? String(record.settings.max_width) : ''
    thumbnailWidthsText.value = record.settings.thumbnail_widths.join(', ')
  }
  catch (error) {
    toast.error(getApiError(error, '媒体处理设置加载失败'))
  }
  finally {
    loading.value = false
  }
}

async function save() {
  const quality = Number(form.jpeg_quality)
  if (!Number.isInteger(quality) || quality < 60 || quality > 95) {
    toast.error('JPEG 质量需为 60 到 95 之间的整数')
    return
  }
  let maxWidth: number | null = null
  const maxWidthRaw = maxWidthInput.value.trim()
  if (maxWidthRaw) {
    if (!/^\d+$/.test(maxWidthRaw)) {
      toast.error('最大宽度需为整数像素值')
      return
    }
    maxWidth = Number(maxWidthRaw)
    if (maxWidth < 320 || maxWidth > 8192) {
      toast.error('最大宽度范围需在 320–8192 像素之间')
      return
    }
  }
  const widths = parseThumbnailWidths(thumbnailWidthsText.value)
  if (widths === null) {
    toast.error('缩略图宽度最多 5 档，且每档须在 16–1200 像素之间')
    return
  }

  saving.value = true
  try {
    const record = await settingsGroupApi.updateMedia(version.value, {
      strip_exif: form.strip_exif,
      auto_webp: form.auto_webp,
      jpeg_quality: quality,
      max_width: maxWidth,
      pregenerate_thumbnails: form.pregenerate_thumbnails,
      thumbnail_widths: widths,
    })
    version.value = record.version
    thumbnailWidthsText.value = record.settings.thumbnail_widths.join(', ')
    toast.success('媒体处理设置已保存，对新上传图片生效')
  }
  catch (error) {
    toast.error(getApiError(error, '保存媒体处理设置失败'))
  }
  finally {
    saving.value = false
  }
}

onMounted(load)
</script>

<template>
  <SettingsLayout
    title="媒体处理"
    description="配置新上传图片的 EXIF 隐私剥离、智能 WebP 转换、大图限宽与缩略图预生成策略。"
  >
    <Card>
      <form class="contents" novalidate @submit.prevent="save">
        <CardHeader>
          <CardTitle class="text-base">自动图片处理管道</CardTitle>
          <CardDescription>仅影响开启后的新上传图片，已入库原图保持不变；GIF 动画始终原样保留。</CardDescription>
        </CardHeader>
        <CardContent class="grid gap-6">
          <div v-if="loading" class="text-sm text-muted-foreground">正在加载设置…</div>
          <template v-else>
            <div class="flex items-start justify-between gap-4 rounded-lg border p-4">
              <div class="space-y-1">
                <p class="text-sm font-medium leading-none">剥离 EXIF / 元数据</p>
                <p class="text-xs text-muted-foreground">
                  自动移除照片中的 GPS 位置、拍摄设备、注释及 tEXt/XMP 等隐私信息；无损剥离不降低像素质量。
                </p>
              </div>
              <Switch v-model="form.strip_exif" :disabled="saving" />
            </div>

            <div class="flex items-start justify-between gap-4 rounded-lg border p-4">
              <div class="space-y-1">
                <p class="text-sm font-medium leading-none">智能转换为 WebP</p>
                <p class="text-xs text-muted-foreground">
                  上传时尝试转码为无损 WebP，仅在转换后体积更小时启用，避免照片体积反增。
                </p>
              </div>
              <Switch v-model="form.auto_webp" :disabled="saving" />
            </div>

            <div class="grid gap-4 sm:grid-cols-2">
              <div class="grid gap-2">
                <label for="jpeg-quality" class="text-sm font-medium leading-none">JPEG 重编码质量</label>
                <Input
                  id="jpeg-quality"
                  v-model.number="form.jpeg_quality"
                  type="number"
                  min="60"
                  max="95"
                  :disabled="saving"
                />
                <p class="text-xs text-muted-foreground">范围 60–95，推荐 85。</p>
              </div>

              <div class="grid gap-2">
                <label for="max-width" class="text-sm font-medium leading-none">原图最大宽度（像素）</label>
                <Input
                  id="max-width"
                  v-model="maxWidthInput"
                  type="number"
                  min="320"
                  max="8192"
                  placeholder="留空不限制"
                  :disabled="saving"
                />
                <p class="text-xs text-muted-foreground">超出时等比缩小，不会放大原图（320–8192）。</p>
              </div>
            </div>

            <div class="space-y-4 rounded-lg border p-4">
              <div class="flex items-start justify-between gap-4">
                <div class="space-y-1">
                  <p class="text-sm font-medium leading-none">上传时预生成缩略图</p>
                  <p class="text-xs text-muted-foreground">
                    仅本地存储生效：提前生成常用宽度的磁盘缓存，减少前台首次访问延迟。
                  </p>
                </div>
                <Switch v-model="form.pregenerate_thumbnails" :disabled="saving" />
              </div>

              <div class="grid gap-2">
                <label for="thumb-widths" class="text-sm font-medium leading-none">预生成宽度档位</label>
                <Input
                  id="thumb-widths"
                  v-model="thumbnailWidthsText"
                  placeholder="480, 768"
                  :disabled="saving || !form.pregenerate_thumbnails"
                />
                <p class="text-xs text-muted-foreground">逗号分隔，最多 5 档，范围 16–1200（前台也支持 `?w=宽度&amp;format=webp` 按需请求）。</p>
              </div>
            </div>
          </template>
        </CardContent>
        <CardFooter class="justify-end border-t pt-6">
          <Button type="submit" :disabled="loading || saving">
            <LoaderCircleIcon v-if="saving" class="animate-spin" />
            {{ saving ? '保存中' : '保存设置' }}
          </Button>
        </CardFooter>
      </form>
    </Card>
  </SettingsLayout>
</template>

<route lang="yaml">
meta:
  title: 媒体处理
  permission: settings:manage
</route>
