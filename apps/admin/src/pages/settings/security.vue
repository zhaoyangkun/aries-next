<script setup lang="ts">
/** 安全与令牌设置页：TOTP 双因素认证（2FA）与个人访问令牌（PAT，用于 Obsidian / PicGo / CLI）。 */
import {
  CopyIcon,
  KeyRoundIcon,
  LoaderCircleIcon,
  PlusIcon,
  RefreshCwIcon,
  ShieldAlertIcon,
  ShieldCheckIcon,
  Trash2Icon,
} from '@lucide/vue'
import QRCode from 'qrcode'
import { toast } from 'vue-sonner'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import {
  tokensApi,
  totpApi,
  type PatScope,
  type PersonalAccessTokenItem,
  type TotpSetupResponse,
  type TotpStatusResponse,
} from '@/modules/auth/api/auth'
import { useSessionStore } from '@/modules/auth/stores/session'
import { getApiError } from '@/shared/api/client'
import AppConfirmDialog from '@/shared/components/AppConfirmDialog.vue'
import AppEmptyState from '@/shared/components/AppEmptyState.vue'

import SettingsLayout from './components/settings-layout.vue'

const session = useSessionStore()

// ----- TOTP 2FA -----
const totpStatus = ref<TotpStatusResponse>({ enabled: false, verified_at: null, recovery_codes_remaining: 0 })
const totpLoading = ref(true)
const setupOpen = ref(false)
const setupStep = ref<'password' | 'verify' | 'recovery'>('password')
const setupPassword = ref('')
const setupCode = ref('')
const setupData = ref<TotpSetupResponse | null>(null)
const setupQrDataUrl = ref('')
const setupSubmitting = ref(false)
const recoveryCodes = ref<string[]>([])

const actionDialogOpen = ref(false)
const actionMode = ref<'disable' | 'regenerate'>('disable')
const actionPassword = ref('')
const actionCode = ref('')
const actionSubmitting = ref(false)

// ----- PAT -----
const tokens = ref<PersonalAccessTokenItem[]>([])
const tokensLoading = ref(true)
const createOpen = ref(false)
const createSubmitting = ref(false)
const patName = ref('')
const patScopes = ref<PatScope[]>(['content:manage'])
const patExpiresDays = ref<string>('90')
const createdToken = ref('')
const pendingRevoke = ref<PersonalAccessTokenItem | null>(null)

const scopeCatalog: Array<{ value: PatScope; label: string; desc: string; perm: Parameters<typeof session.hasPermission>[0] }> = [
  { value: 'content:manage', label: 'content:manage', desc: '文章/页面/标签读写（Obsidian 写作）', perm: 'content:manage' },
  { value: 'media:upload', label: 'media:upload', desc: '仅图片上传与查询（PicGo 图床）', perm: 'content:manage' },
  { value: 'dashboard:view', label: 'dashboard:view', desc: '只读查看仪表盘与任务', perm: 'dashboard:view' },
  { value: 'comments:moderate', label: 'comments:moderate', desc: '评论审核', perm: 'comments:moderate' },
  { value: 'settings:manage', label: 'settings:manage', desc: '读写站点设置', perm: 'settings:manage' },
]

const availableScopes = computed(() => scopeCatalog.filter(s => session.hasPermission(s.perm)))

async function loadTotp() {
  totpLoading.value = true
  try {
    totpStatus.value = await totpApi.status()
  }
  catch (error) {
    toast.error(getApiError(error, '加载 2FA 状态失败'))
  }
  finally {
    totpLoading.value = false
  }
}

async function loadTokens() {
  tokensLoading.value = true
  try {
    tokens.value = await tokensApi.list()
  }
  catch (error) {
    toast.error(getApiError(error, '加载访问令牌失败'))
  }
  finally {
    tokensLoading.value = false
  }
}

function openSetup() {
  setupStep.value = 'password'
  setupPassword.value = ''
  setupCode.value = ''
  setupData.value = null
  setupQrDataUrl.value = ''
  recoveryCodes.value = []
  setupOpen.value = true
}

async function submitSetupPassword() {
  if (!setupPassword.value) {
    toast.error('请输入当前密码')
    return
  }
  setupSubmitting.value = true
  try {
    const res = await totpApi.setup(setupPassword.value)
    setupData.value = res
    // 二维码完全在浏览器本地渲染，密钥不经过任何第三方图片服务。
    setupQrDataUrl.value = await QRCode.toDataURL(res.otpauth_uri, { width: 200, margin: 1 })
    setupStep.value = 'verify'
    setupPassword.value = ''
  }
  catch (error) {
    toast.error(getApiError(error, '初始化 2FA 失败'))
  }
  finally {
    setupSubmitting.value = false
  }
}

async function submitVerifySetup() {
  if (!setupCode.value.trim()) {
    toast.error('请输入身份验证器显示的 6 位验证码')
    return
  }
  setupSubmitting.value = true
  try {
    const res = await totpApi.verify(setupCode.value.trim())
    recoveryCodes.value = res.recovery_codes
    setupStep.value = 'recovery'
    await loadTotp()
    toast.success('双因素认证已启用，请立即保存恢复码')
  }
  catch (error) {
    toast.error(getApiError(error, '验证码无效，请重试'))
  }
  finally {
    setupSubmitting.value = false
  }
}

function openActionDialog(mode: 'disable' | 'regenerate') {
  actionMode.value = mode
  actionPassword.value = ''
  actionCode.value = ''
  actionDialogOpen.value = true
}

async function submitTotpAction() {
  if (!actionPassword.value || !actionCode.value.trim()) {
    toast.error('请填写当前密码与验证码')
    return
  }
  actionSubmitting.value = true
  try {
    if (actionMode.value === 'disable') {
      await totpApi.disable(actionPassword.value, actionCode.value.trim())
      actionDialogOpen.value = false
      await loadTotp()
      toast.success('双因素认证已关闭')
    }
    else {
      const res = await totpApi.regenerateRecoveryCodes(actionPassword.value, actionCode.value.trim())
      actionDialogOpen.value = false
      recoveryCodes.value = res.recovery_codes
      setupStep.value = 'recovery'
      setupOpen.value = true
      await loadTotp()
      toast.success('恢复码已重置，旧恢复码已失效')
    }
  }
  catch (error) {
    toast.error(getApiError(error, '操作失败，请检查密码和验证码'))
  }
  finally {
    actionSubmitting.value = false
  }
}

function openCreatePat() {
  patName.value = ''
  patScopes.value = availableScopes.value.length > 0 ? [availableScopes.value[0].value] : []
  patExpiresDays.value = '90'
  createOpen.value = true
}

function applyPreset(preset: 'obsidian' | 'picgo') {
  if (preset === 'obsidian') {
    patName.value = 'Obsidian'
    patScopes.value = ['content:manage', 'media:upload']
  }
  else {
    patName.value = 'PicGo'
    patScopes.value = ['media:upload']
  }
}

function toggleScope(scope: PatScope) {
  if (patScopes.value.includes(scope)) {
    patScopes.value = patScopes.value.filter(s => s !== scope)
  }
  else {
    patScopes.value = [...patScopes.value, scope]
  }
}

async function submitCreatePat() {
  if (!patName.value.trim()) {
    toast.error('请填写令牌名称')
    return
  }
  if (patScopes.value.length === 0) {
    toast.error('请至少选择一个权限范围')
    return
  }
  let expiresInDays: number | null = null
  const expRaw = patExpiresDays.value.trim()
  if (expRaw) {
    if (!/^\d+$/.test(expRaw)) {
      toast.error('有效天数必须为 1–365 的整数，或留空表示永不过期')
      return
    }
    expiresInDays = Number(expRaw)
    if (expiresInDays < 1 || expiresInDays > 365) {
      toast.error('有效天数范围需在 1–365 之间')
      return
    }
  }

  createSubmitting.value = true
  try {
    const res = await tokensApi.create({
      name: patName.value.trim(),
      scopes: patScopes.value,
      expires_in_days: expiresInDays,
    })
    createdToken.value = res.token
    createOpen.value = false
    await loadTokens()
    toast.success('个人访问令牌已创建，请立即复制保存')
  }
  catch (error) {
    toast.error(getApiError(error, '创建访问令牌失败'))
  }
  finally {
    createSubmitting.value = false
  }
}

async function revokePat() {
  if (!pendingRevoke.value) return
  try {
    await tokensApi.revoke(pendingRevoke.value.id)
    pendingRevoke.value = null
    await loadTokens()
    toast.success('令牌已吊销')
  }
  catch (error) {
    toast.error(getApiError(error, '吊销失败'))
  }
}

async function copyText(text: string, label: string) {
  try {
    await navigator.clipboard.writeText(text)
    toast.success(`${label}已复制`)
  }
  catch {
    toast.error('复制失败，请手动选中复制')
  }
}

onMounted(() => {
  loadTotp()
  loadTokens()
})
</script>

<template>
  <SettingsLayout title="安全与令牌" description="管理 TOTP 两步验证（2FA）以及用于 Obsidian / PicGo / CLI 自动化的个人访问令牌（PAT）。">
    <div class="space-y-6">
      <!-- TOTP 2FA -->
      <Card>
        <CardHeader class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
          <div class="space-y-1">
            <div class="flex items-center gap-2">
              <ShieldCheckIcon v-if="totpStatus.enabled" class="size-4 text-emerald-600 dark:text-emerald-400" />
              <ShieldAlertIcon v-else class="size-4 text-muted-foreground" />
              <CardTitle class="text-base">两步验证（TOTP 2FA）</CardTitle>
              <Badge :variant="totpStatus.enabled ? 'success' : 'secondary'">
                {{ totpStatus.enabled ? '已启用' : '未启用' }}
              </Badge>
            </div>
            <CardDescription>
              登录后台除密码外还需输入身份验证器（Google Authenticator / 1Password / Bitwarden）的 6 位动态码。
            </CardDescription>
          </div>
          <div class="flex flex-wrap gap-2">
            <Button v-if="!totpStatus.enabled" :disabled="totpLoading" @click="openSetup">
              启用 2FA
            </Button>
            <template v-else>
              <Button variant="outline" size="sm" @click="openActionDialog('regenerate')">
                <RefreshCwIcon />
                重置恢复码
              </Button>
              <Button variant="destructive" size="sm" @click="openActionDialog('disable')">
                禁用 2FA
              </Button>
            </template>
          </div>
        </CardHeader>
        <CardContent v-if="totpStatus.enabled" class="text-sm text-muted-foreground">
          剩余可用恢复码：<strong class="text-foreground">{{ totpStatus.recovery_codes_remaining }}</strong> / 8
          <span v-if="totpStatus.verified_at" class="ml-3">
            启用时间：{{ new Date(totpStatus.verified_at).toLocaleString('zh-CN') }}
          </span>
        </CardContent>
      </Card>

      <!-- PAT -->
      <Card>
        <CardHeader class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
          <div class="space-y-1">
            <CardTitle class="text-base">个人访问令牌（PAT）</CardTitle>
            <CardDescription>
              使用 `Authorization: Bearer aries_pat_...` 调用管理 API，免 Cookie、免 Origin，适合 Obsidian / PicGo / CI 发布脚本。
            </CardDescription>
          </div>
          <Button @click="openCreatePat">
            <PlusIcon />
            新建令牌
          </Button>
        </CardHeader>
        <CardContent class="space-y-4">
          <div v-if="createdToken" class="rounded-lg border border-primary/30 bg-primary/5 p-4">
            <p class="text-sm font-medium">新令牌已生成（仅展示一次，请立即复制保存）：</p>
            <div class="mt-2 flex items-center gap-2">
              <Input :model-value="createdToken" readonly class="font-mono text-xs" />
              <Button size="sm" variant="outline" @click="copyText(createdToken, '访问令牌')">
                <CopyIcon />
                复制
              </Button>
              <Button size="sm" variant="ghost" @click="createdToken = ''">关闭</Button>
            </div>
          </div>

          <div v-if="tokensLoading" class="py-4 text-sm text-muted-foreground">正在加载令牌列表…</div>
          <AppEmptyState
            v-else-if="tokens.length === 0"
            :icon="KeyRoundIcon"
            title="还没有个人访问令牌"
            description="创建一个最小权限令牌，打通本地 Obsidian 写作或 PicGo 图床上传。"
          />
          <div v-else class="divide-y rounded-lg border">
            <div v-for="item in tokens" :key="item.id" class="flex flex-col gap-3 p-4 sm:flex-row sm:items-center">
              <div class="min-w-0 flex-1 space-y-1">
                <div class="flex flex-wrap items-center gap-2">
                  <span class="font-medium">{{ item.name }}</span>
                  <code class="rounded bg-muted px-1.5 py-0.5 text-xs">{{ item.token_prefix }}…</code>
                  <Badge v-if="item.revoked_at" variant="destructive">已吊销</Badge>
                  <Badge v-for="scope in item.scopes" :key="scope" variant="outline">{{ scope }}</Badge>
                </div>
                <p class="text-xs text-muted-foreground">
                  创建于 {{ new Date(item.created_at).toLocaleString('zh-CN') }}
                  · {{ item.expires_at ? `过期于 ${new Date(item.expires_at).toLocaleDateString('zh-CN')}` : '永不过期' }}
                  · {{ item.last_used_at ? `最近使用 ${new Date(item.last_used_at).toLocaleString('zh-CN')}` : '尚未使用' }}
                </p>
              </div>
              <Button
                v-if="!item.revoked_at"
                variant="ghost"
                size="icon-sm"
                aria-label="吊销令牌"
                @click="pendingRevoke = item"
              >
                <Trash2Icon />
              </Button>
            </div>
          </div>

          <details class="rounded-lg border p-3 text-xs text-muted-foreground">
            <summary class="cursor-pointer font-medium text-foreground">PicGo / Obsidian / curl 调用示例</summary>
            <pre class="mt-2 overflow-x-auto rounded bg-muted p-3 font-mono text-[11px] text-foreground">curl -X POST https://your-blog.com/api/admin/media \
  -H "Authorization: Bearer aries_pat_YOUR_TOKEN" \
  -F "file[]=@cover.png"</pre>
          </details>
        </CardContent>
      </Card>
    </div>

    <!-- Setup 2FA Dialog -->
    <Dialog v-model:open="setupOpen">
      <DialogContent class="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>
            {{ setupStep === 'password' ? '验证身份' : setupStep === 'verify' ? '绑定身份验证器' : '保存一次性恢复码' }}
          </DialogTitle>
          <DialogDescription>
            {{
              setupStep === 'password'
                ? '请输入当前管理员密码以生成 2FA 绑定密钥。'
                : setupStep === 'verify'
                  ? '使用验证器 App 扫描二维码（或手动输入密钥），然后输入 6 位动态码。'
                  : '丢失验证器设备时可使用恢复码登录，每枚仅限使用一次。'
            }}
          </DialogDescription>
        </DialogHeader>

        <form v-if="setupStep === 'password'" class="grid gap-4" @submit.prevent="submitSetupPassword">
          <Input v-model="setupPassword" type="password" placeholder="当前密码" autocomplete="current-password" />
          <DialogFooter>
            <Button type="submit" :disabled="setupSubmitting">
              <LoaderCircleIcon v-if="setupSubmitting" class="animate-spin" />
              下一步
            </Button>
          </DialogFooter>
        </form>

        <form v-else-if="setupStep === 'verify' && setupData" class="grid gap-4" @submit.prevent="submitVerifySetup">
          <div class="flex justify-center">
            <img v-if="setupQrDataUrl" :src="setupQrDataUrl" alt="TOTP 二维码" class="size-48 rounded-lg border bg-white p-2" />
          </div>
          <div class="flex items-center gap-2">
            <Input :model-value="setupData.secret" readonly class="font-mono text-xs" />
            <Button type="button" size="sm" variant="outline" @click="copyText(setupData.secret, '密钥')">
              <CopyIcon />
            </Button>
          </div>
          <Input v-model="setupCode" inputmode="numeric" maxlength="6" placeholder="输入 6 位动态码" />
          <DialogFooter>
            <Button type="submit" :disabled="setupSubmitting">
              <LoaderCircleIcon v-if="setupSubmitting" class="animate-spin" />
              确认启用
            </Button>
          </DialogFooter>
        </form>

        <div v-else class="grid gap-4">
          <div class="grid grid-cols-2 gap-2 rounded-lg border bg-muted/40 p-3 font-mono text-sm">
            <span v-for="code in recoveryCodes" :key="code" class="text-center">{{ code }}</span>
          </div>
          <DialogFooter class="flex flex-wrap gap-2">
            <Button type="button" variant="outline" @click="copyText(recoveryCodes.join('\n'), '恢复码')">
              <CopyIcon />
              复制全部
            </Button>
            <Button type="button" @click="setupOpen = false">我已保存</Button>
          </DialogFooter>
        </div>
      </DialogContent>
    </Dialog>

    <!-- Disable / Regenerate Dialog -->
    <Dialog v-model:open="actionDialogOpen">
      <DialogContent class="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{{ actionMode === 'disable' ? '禁用两步验证' : '重置恢复码' }}</DialogTitle>
          <DialogDescription>
            {{
              actionMode === 'disable'
                ? '请输入当前密码以及 6 位动态码（或恢复码）。'
                : '请输入当前密码以及 6 位动态码，旧恢复码将立即失效。'
            }}
          </DialogDescription>
        </DialogHeader>
        <form class="grid gap-4" @submit.prevent="submitTotpAction">
          <Input v-model="actionPassword" type="password" placeholder="当前密码" autocomplete="current-password" />
          <Input v-model="actionCode" placeholder="6 位动态码 / 恢复码" />
          <DialogFooter>
            <Button type="submit" :variant="actionMode === 'disable' ? 'destructive' : 'default'" :disabled="actionSubmitting">
              <LoaderCircleIcon v-if="actionSubmitting" class="animate-spin" />
              确认
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>

    <!-- Create PAT Dialog -->
    <Dialog v-model:open="createOpen">
      <DialogContent class="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>新建个人访问令牌</DialogTitle>
          <DialogDescription>按最小权限原则勾选 Scope，令牌创建后仅展示一次。</DialogDescription>
        </DialogHeader>
        <form class="grid gap-4" @submit.prevent="submitCreatePat">
          <div class="flex flex-wrap gap-2">
            <Button type="button" variant="outline" size="sm" @click="applyPreset('obsidian')">预设：Obsidian 写作</Button>
            <Button type="button" variant="outline" size="sm" @click="applyPreset('picgo')">预设：PicGo 图床</Button>
          </div>
          <div class="grid gap-2">
            <label for="pat-name" class="text-sm font-medium leading-none">令牌名称</label>
            <Input id="pat-name" v-model="patName" placeholder="例如：Obsidian / PicGo" />
          </div>
          <div class="grid gap-2">
            <label for="pat-expire" class="text-sm font-medium leading-none">有效天数（1–365，留空永不过期）</label>
            <Input id="pat-expire" v-model="patExpiresDays" type="number" min="1" max="365" placeholder="90" />
          </div>
          <div class="grid gap-2">
            <span class="text-sm font-medium leading-none">授权范围（Scope）</span>
            <div class="grid gap-2">
              <label
                v-for="scope in availableScopes"
                :key="scope.value"
                class="flex cursor-pointer items-start gap-3 rounded-md border p-3 text-sm hover:bg-accent/40"
              >
                <input
                  type="checkbox"
                  class="mt-0.5"
                  :checked="patScopes.includes(scope.value)"
                  @change="toggleScope(scope.value)"
                />
                <span>
                  <span class="block font-mono text-xs font-medium">{{ scope.label }}</span>
                  <span class="block text-xs text-muted-foreground">{{ scope.desc }}</span>
                </span>
              </label>
            </div>
          </div>
          <DialogFooter>
            <Button type="submit" :disabled="createSubmitting">
              <LoaderCircleIcon v-if="createSubmitting" class="animate-spin" />
              创建令牌
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>

    <AppConfirmDialog
      :open="pendingRevoke !== null"
      title="吊销访问令牌"
      description="吊销后使用该令牌的 Obsidian / PicGo / 脚本将立即收到 401，此操作无法撤销。"
      confirm-label="立即吊销"
      destructive
      @update:open="(open) => { if (!open) pendingRevoke = null }"
      @confirm="revokePat"
    />
  </SettingsLayout>
</template>

<route lang="yaml">
meta:
  title: 安全与令牌
  permission: profile:manage
</route>
