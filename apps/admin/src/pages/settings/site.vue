<script setup lang="ts">
/** 站点设置页：站点名称/描述/地址/Logo、ICP 备案号与网安备号、评论策略与分页大小。 */
import { LoaderCircleIcon } from '@lucide/vue'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardFooter, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { Skeleton } from '@/components/ui/skeleton'
import { Textarea } from '@/components/ui/textarea'
import {
  siteSettingsApi,
  type CommentPolicySetting,
  type UpdateSiteSettingsPayload,
} from '@/modules/settings/api/settings'
import { getApiError } from '@/shared/api/client'
import { toast } from 'vue-sonner'

import SettingsLayout from './components/settings-layout.vue'

const form = reactive<UpdateSiteSettingsPayload>({
  site_name: '',
  site_description: '',
  site_url: '',
  logo_url: '',
  icp_text: '',
  police_text: '',
  default_cover_url: '',
  page_size_index: 10,
  page_size_archive: 20,
  page_size_search: 20,
  comment_policy: 'moderated',
  comments_per_page: 20,
  rss_full_text: false,
  outdated_notice_days: 365,
  license_text: 'CC BY-NC-SA 4.0',
  license_url: 'https://creativecommons.org/licenses/by-nc-sa/4.0/',
  article_revision_limit: 50,
})
const loading = ref(true)
const saving = ref(false)

onMounted(async () => {
  try {
    const settings = await siteSettingsApi.get()
    const { updated_at: _, ...payload } = settings
    Object.assign(form, payload)
  }
  catch (requestError) {
    toast.error(getApiError(requestError, '站点设置加载失败'))
  }
  finally {
    loading.value = false
  }
})

async function save() {
  const commentsPerPage = Math.trunc(Number(form.comments_per_page))
  if (!Number.isFinite(commentsPerPage) || commentsPerPage < 5 || commentsPerPage > 100) {
    toast.error('每页评论数须为 5–100 的整数')
    return
  }
  const articleRevisionLimit = Math.trunc(Number(form.article_revision_limit))
  if (!Number.isFinite(articleRevisionLimit) || articleRevisionLimit < 0 || articleRevisionLimit > 500) {
    toast.error('文章历史版本上限须为 0–500 的整数（0 表示不限制）')
    return
  }
  saving.value = true
  try {
    const settings = await siteSettingsApi.update({
      ...form,
      comments_per_page: commentsPerPage,
      article_revision_limit: articleRevisionLimit,
    })
    const { updated_at: _, ...payload } = settings
    Object.assign(form, payload)
    toast.success('站点设置已保存')
  }
  catch (requestError) {
    toast.error(getApiError(requestError, '保存失败'))
  }
  finally {
    saving.value = false
  }
}
</script>

<template>
  <SettingsLayout title="站点设置" description="公开站的基础信息与分页配置，保存后立即对公开端生效。">
    <Card>
      <form class="contents" novalidate @submit.prevent="save">
        <CardHeader>
          <CardTitle class="text-base">基础信息</CardTitle>
          <CardDescription>站点名称、描述与公开 URL，用于 SEO 与页脚展示。</CardDescription>
        </CardHeader>
        <CardContent v-if="loading" class="grid max-w-2xl gap-5" role="status" aria-label="正在加载站点设置">
          <Skeleton v-for="index in 5" :key="index" class="h-10 w-full rounded-md" />
        </CardContent>
        <CardContent v-else class="grid max-w-2xl gap-5">
          <div class="grid gap-4 sm:grid-cols-2">
            <div class="grid gap-2">
              <label for="site-name" class="text-sm font-medium leading-none">站点名称</label>
              <Input id="site-name" v-model="form.site_name" :disabled="saving" />
            </div>
            <div class="grid gap-2">
              <label for="site-url" class="text-sm font-medium leading-none">站点 URL</label>
              <Input id="site-url" v-model="form.site_url" type="url" placeholder="https://example.com" :disabled="saving" />
            </div>
          </div>
          <div class="grid gap-2">
            <label for="site-description" class="text-sm font-medium leading-none">站点描述</label>
            <Textarea id="site-description" v-model="form.site_description" rows="3" :disabled="saving" />
          </div>
          <div class="grid gap-4 sm:grid-cols-2">
            <div class="grid gap-2">
              <label for="icp-text" class="text-sm font-medium leading-none">ICP 备案号</label>
              <Input id="icp-text" v-model="form.icp_text" placeholder="京ICP备xxxxxxxx号" :disabled="saving" />
            </div>
            <div class="grid gap-2">
              <label for="police-text" class="text-sm font-medium leading-none">公安备案号</label>
              <Input id="police-text" v-model="form.police_text" placeholder="京公网安备 110105020xxxxx号" :disabled="saving" />
            </div>
          </div>
          <div class="grid gap-4 sm:grid-cols-2">
            <div class="grid gap-2">
              <label for="logo-url" class="text-sm font-medium leading-none">Logo URL</label>
              <div class="flex items-center gap-2.5">
                <img
                  v-if="form.logo_url?.trim()"
                  :src="form.logo_url.trim()"
                  alt="Logo 预览"
                  class="bg-checkerboard size-9 shrink-0 rounded-md border object-contain p-1"
                />
                <Input id="logo-url" v-model="form.logo_url" class="flex-1" :disabled="saving" />
              </div>
            </div>
            <div class="grid gap-2">
              <label for="default-cover" class="text-sm font-medium leading-none">默认封面 URL</label>
              <div class="flex items-center gap-2.5">
                <img
                  v-if="form.default_cover_url?.trim()"
                  :src="form.default_cover_url.trim()"
                  alt="默认封面预览"
                  class="bg-checkerboard h-9 w-14 shrink-0 rounded-md border object-cover"
                />
                <Input id="default-cover" v-model="form.default_cover_url" class="flex-1" :disabled="saving" />
              </div>
            </div>
          </div>

          <fieldset class="grid gap-4 border-t pt-5 sm:grid-cols-3">
            <legend class="text-sm font-medium">分页大小</legend>
            <div class="grid gap-2">
              <label for="page-size-index" class="text-xs text-muted-foreground">首页</label>
              <Input id="page-size-index" v-model.number="form.page_size_index" type="number" min="1" max="100" :disabled="loading || saving" />
            </div>
            <div class="grid gap-2">
              <label for="page-size-archive" class="text-xs text-muted-foreground">归档页</label>
              <Input id="page-size-archive" v-model.number="form.page_size_archive" type="number" min="1" max="100" :disabled="loading || saving" />
            </div>
            <div class="grid gap-2">
              <label for="page-size-search" class="text-xs text-muted-foreground">搜索页</label>
              <Input id="page-size-search" v-model.number="form.page_size_search" type="number" min="1" max="100" :disabled="loading || saving" />
            </div>
          </fieldset>

          <fieldset class="grid gap-4 border-t pt-5">
            <legend class="text-sm font-medium">评论</legend>
            <div class="grid gap-4 sm:grid-cols-2">
              <div class="grid gap-2">
                <label for="comment-policy" class="text-xs text-muted-foreground">评论策略</label>
                <Select
                  :model-value="form.comment_policy"
                  :disabled="loading || saving"
                  @update:model-value="(val) => { form.comment_policy = String(val ?? 'moderated') as CommentPolicySetting }"
                >
                  <SelectTrigger id="comment-policy" class="w-full">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="moderated">先审后发（推荐，进入待审核）</SelectItem>
                    <SelectItem value="auto_approve">自动通过（提交后直接公开）</SelectItem>
                    <SelectItem value="closed">关闭评论（保留历史评论）</SelectItem>
                  </SelectContent>
                </Select>
                <p class="text-xs text-muted-foreground">控制正常评论的初始状态；AI 审核只拦截垃圾，不会自动通过评论。</p>
              </div>
              <div class="grid gap-2">
                <label for="comments-per-page" class="text-xs text-muted-foreground">每页评论数（5–100）</label>
                <Input
                  id="comments-per-page"
                  v-model.number="form.comments_per_page"
                  type="number"
                  min="5"
                  max="100"
                  :disabled="loading || saving"
                />
              </div>
            </div>
          </fieldset>

          <fieldset class="grid gap-4 border-t pt-5">
            <legend class="text-sm font-medium">阅读与订阅</legend>
            <div class="grid gap-4 sm:grid-cols-2">
              <div class="grid gap-2">
                <label for="outdated-notice-days" class="text-xs text-muted-foreground">文章过时提示阈值（天，0 关闭）</label>
                <Input
                  id="outdated-notice-days"
                  v-model.number="form.outdated_notice_days"
                  type="number"
                  min="0"
                  max="3650"
                  :disabled="loading || saving"
                />
              </div>
              <div class="flex items-center gap-2.5 self-end pb-2">
                <input
                  id="rss-full-text"
                  v-model="form.rss_full_text"
                  type="checkbox"
                  class="size-4 accent-primary"
                  :disabled="loading || saving"
                />
                <label for="rss-full-text" class="text-sm">RSS / Atom / JSON Feed 输出全文</label>
              </div>
            </div>
            <div class="grid gap-4 sm:grid-cols-2">
              <div class="grid gap-2">
                <label for="license-text" class="text-xs text-muted-foreground">文章版权许可文案</label>
                <Input id="license-text" v-model="form.license_text" placeholder="CC BY-NC-SA 4.0" :disabled="loading || saving" />
              </div>
              <div class="grid gap-2">
                <label for="license-url" class="text-xs text-muted-foreground">版权许可协议链接</label>
                <Input id="license-url" v-model="form.license_url" type="url" placeholder="https://creativecommons.org/licenses/by-nc-sa/4.0/" :disabled="loading || saving" />
              </div>
            </div>
          </fieldset>

          <fieldset class="grid gap-4 border-t pt-5">
            <legend class="text-sm font-medium">内容与历史版本</legend>
            <div class="grid max-w-sm gap-2">
              <label for="article-revision-limit" class="text-xs text-muted-foreground">文章历史版本上限（0 不限制，1–500）</label>
              <Input
                id="article-revision-limit"
                v-model.number="form.article_revision_limit"
                type="number"
                min="0"
                max="500"
                :disabled="loading || saving"
              />
              <p class="text-xs text-muted-foreground">默认保留最近 50 个版本；调小后会在文章下次保存或状态变更时自动清理最早记录，设为 0 表示不限制。</p>
            </div>
          </fieldset>

        </CardContent>
        <CardFooter class="justify-end gap-4 border-t pt-6">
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
  permission: settings:manage
</route>
