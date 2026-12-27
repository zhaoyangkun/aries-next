<script setup lang="ts">
// 左下角迷你音乐播放器：
// - 挂载在 default.vue 根布局，Nuxt 客户端切换路由时天然不断流。
// - 默认折叠为极简唱片圆形按钮（可在后台切换默认展开），绝不自动播放。
// - 优先加载后台「外观 → 迷你音乐播放器」预设歌单，访客仍可在浏览器本地追加自定义 HTTPS 音频直链。
import type { PublicSite } from '~/composables/usePublicApi'

interface MusicTrack {
  id: string
  title: string
  artist: string
  url: string
  coverUrl?: string | null
  preset?: boolean
}

const STORAGE_KEY = 'aries_music_tracks_v1'
const route = useRoute()
const siteState = useState<PublicSite | null>('public-site')
const musicConfig = computed(() => siteState.value?.music_player)
const playerEnabled = computed(() => Boolean(musicConfig.value?.enabled))
const isArticlePage = computed(() => route.path.startsWith('/articles/'))

const open = ref(false)
const localTracks = ref<MusicTrack[]>([])
const tracks = computed<MusicTrack[]>(() => {
  const presets: MusicTrack[] = (musicConfig.value?.tracks ?? []).map((track, idx) => ({
    id: `preset-${idx}-${track.url}`,
    title: track.title,
    artist: track.artist || '站点歌单',
    url: track.url,
    coverUrl: track.cover_url,
    preset: true,
  }))
  return [...presets, ...localTracks.value]
})
const currentIndex = ref(0)
const playing = ref(false)
const muted = ref(false)
const currentTime = ref(0)
const duration = ref(0)
const errorText = ref('')
const adding = ref(false)
const newTitle = ref('')
const newArtist = ref('')
const newUrl = ref('')

const audioRef = ref<HTMLAudioElement | null>(null)

const currentTrack = computed(() => tracks.value[currentIndex.value] ?? null)
const progressPercent = computed(() =>
  duration.value > 0 ? Math.min(100, (currentTime.value / duration.value) * 100) : 0,
)

function loadTracks() {
  if (!import.meta.client) return
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    if (!raw) return
    const parsed = JSON.parse(raw)
    if (Array.isArray(parsed)) {
      localTracks.value = parsed.filter(
        (item): item is MusicTrack =>
          Boolean(item && typeof item.url === 'string' && /^https:\/\//.test(item.url)),
      )
    }
  } catch {
    localTracks.value = []
  }
}

function saveTracks() {
  if (!import.meta.client) return
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(localTracks.value))
  } catch {
    // 隐私模式禁用存储时忽略
  }
}

function formatClock(sec: number): string {
  if (!Number.isFinite(sec) || sec <= 0) return '0:00'
  const total = Math.floor(sec)
  const m = Math.floor(total / 60)
  const s = total % 60
  return `${m}:${String(s).padStart(2, '0')}`
}

async function togglePlay() {
  const audio = audioRef.value
  if (!audio || !currentTrack.value) return
  errorText.value = ''
  if (playing.value) {
    audio.pause()
    playing.value = false
    return
  }
  try {
    await audio.play()
    playing.value = true
  } catch {
    playing.value = false
    errorText.value = '音频无法播放，请确认直链有效且允许跨域访问。'
  }
}

function stepTrack(delta: number) {
  if (tracks.value.length === 0) return
  currentIndex.value = (currentIndex.value + delta + tracks.value.length) % tracks.value.length
  currentTime.value = 0
  duration.value = 0
  errorText.value = ''
  nextTick(() => {
    if (playing.value && audioRef.value) {
      audioRef.value.play().catch(() => {
        playing.value = false
      })
    }
  })
}

function seek(event: MouseEvent) {
  const audio = audioRef.value
  const target = event.currentTarget as HTMLElement | null
  if (!audio || !target || duration.value <= 0) return
  const rect = target.getBoundingClientRect()
  const ratio = Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width))
  audio.currentTime = ratio * duration.value
  currentTime.value = audio.currentTime
}

function toggleMute() {
  muted.value = !muted.value
  if (audioRef.value) audioRef.value.muted = muted.value
}

function addTrack() {
  const url = newUrl.value.trim()
  if (!/^https:\/\/\S+/.test(url)) {
    errorText.value = '请输入以 https:// 开头的音频直链。'
    return
  }
  const title = newTitle.value.trim() || url.split('/').pop()?.split('?')[0] || '未命名曲目'
  const artist = newArtist.value.trim() || '自定义歌单'
  localTracks.value.push({
    id: `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
    title,
    artist,
    url,
  })
  saveTracks()
  newTitle.value = ''
  newArtist.value = ''
  newUrl.value = ''
  errorText.value = ''
  adding.value = false
  if (tracks.value.length === 1) currentIndex.value = 0
}

function removeTrack(track: MusicTrack, index: number) {
  if (track.preset) return
  const wasCurrent = index === currentIndex.value
  localTracks.value = localTracks.value.filter(item => item.id !== track.id)
  saveTracks()
  if (tracks.value.length === 0) {
    playing.value = false
    currentIndex.value = 0
    currentTime.value = 0
    duration.value = 0
    return
  }
  if (currentIndex.value >= tracks.value.length) currentIndex.value = 0
  if (wasCurrent && playing.value) {
    nextTick(() => {
      audioRef.value?.play().catch(() => {
        playing.value = false
      })
    })
  }
}

onMounted(() => {
  loadTracks()
  if (musicConfig.value?.default_expanded) open.value = true
  const onKeydown = (event: KeyboardEvent) => {
    if (event.key === 'Escape' && open.value) open.value = false
  }
  window.addEventListener('keydown', onKeydown)
  onBeforeUnmount(() => window.removeEventListener('keydown', onKeydown))
})
</script>

<template>
  <ClientOnly>
    <div v-if="playerEnabled" class="player-root" :class="{ 'is-article': isArticlePage, 'is-open': open }">
      <audio
        ref="audioRef"
        :src="currentTrack?.url"
        :muted="muted"
        preload="none"
        @timeupdate="currentTime = audioRef?.currentTime ?? 0"
        @loadedmetadata="duration = audioRef?.duration ?? 0"
        @ended="stepTrack(1)"
        @error="playing = false; if (currentTrack) errorText = '音频加载失败，请检查链接。'"
      />

      <Transition name="player-panel">
        <section
          v-if="open"
          class="player-panel"
          role="region"
          aria-label="迷你音乐播放器"
        >
          <header class="flex items-center justify-between border-b border-border/70 px-3.5 py-2.5">
            <div class="flex min-w-0 items-center gap-2">
              <img
                v-if="currentTrack?.coverUrl"
                :src="currentTrack.coverUrl"
                :alt="currentTrack.title"
                class="size-6 shrink-0 rounded-full object-cover"
                :class="{ 'player-spin': playing }"
              >
              <span v-else class="player-disc-mini" :class="{ 'is-spinning': playing }" aria-hidden="true" />
              <div class="min-w-0">
                <p class="m-0 truncate text-xs font-semibold text-title">
                  {{ currentTrack ? currentTrack.title : '迷你唱片机' }}
                </p>
                <p class="m-0 truncate text-[11px] text-muted-foreground">
                  {{ currentTrack ? currentTrack.artist : '默认静音不自播，本地保存歌单' }}
                </p>
              </div>
            </div>
            <button
              type="button"
              class="grid size-6 shrink-0 cursor-pointer place-items-center rounded-full text-muted-foreground hover:bg-muted hover:text-foreground"
              aria-label="收起播放器"
              @click="open = false"
            >
              <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M18 6 6 18" />
                <path d="m6 6 12 12" />
              </svg>
            </button>
          </header>

          <div class="space-y-3 p-3.5">
            <template v-if="currentTrack">
              <div>
                <div
                  class="h-1.5 w-full cursor-pointer overflow-hidden rounded-full bg-muted"
                  role="progressbar"
                  :aria-valuenow="Math.round(progressPercent)"
                  aria-valuemin="0"
                  aria-valuemax="100"
                  @click="seek"
                >
                  <div class="h-full rounded-full bg-primary transition-[width] duration-150" :style="{ width: `${progressPercent}%` }" />
                </div>
                <div class="mt-1 flex justify-between text-[10px] text-muted-foreground tabular-nums">
                  <span>{{ formatClock(currentTime) }}</span>
                  <span>{{ formatClock(duration) }}</span>
                </div>
              </div>

              <div class="flex items-center justify-center gap-2">
                <button type="button" class="player-ctrl" aria-label="上一首" @click="stepTrack(-1)">
                  <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
                    <path d="m19 20-10-8 10-8v16Z" /><path d="M5 19V5" />
                  </svg>
                </button>
                <button type="button" class="player-ctrl is-primary" :aria-label="playing ? '暂停' : '播放'" @click="togglePlay">
                  <svg v-if="playing" xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                    <rect x="6" y="5" width="4" height="14" rx="1" /><rect x="14" y="5" width="4" height="14" rx="1" />
                  </svg>
                  <svg v-else xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                    <path d="m7 4 12 8-12 8V4Z" />
                  </svg>
                </button>
                <button type="button" class="player-ctrl" aria-label="下一首" @click="stepTrack(1)">
                  <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
                    <path d="m5 4 10 8-10 8V4Z" /><path d="M19 5v14" />
                  </svg>
                </button>
                <button type="button" class="player-ctrl" :aria-label="muted ? '取消静音' : '静音'" @click="toggleMute">
                  <svg v-if="muted" xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
                    <path d="M11 5 6 9H2v6h4l5 4V5Z" /><path d="m22 9-6 6" /><path d="m16 9 6 6" />
                  </svg>
                  <svg v-else xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
                    <path d="M11 5 6 9H2v6h4l5 4V5Z" /><path d="M15.54 8.46a5 5 0 0 1 0 7.07" />
                  </svg>
                </button>
              </div>
            </template>

            <p v-else class="m-0 text-xs leading-relaxed text-muted-foreground">
              歌单还是空的。添加你的 HTTPS 音频直链（如 MP3 / OGG），切页不断流～
            </p>

            <p v-if="errorText" class="m-0 text-[11px] text-destructive">{{ errorText }}</p>

            <div v-if="tracks.length > 0" class="max-h-28 space-y-1 overflow-y-auto border-t border-border/60 pt-2">
              <div
                v-for="(track, idx) in tracks"
                :key="track.id"
                class="flex items-center justify-between gap-2 rounded-lg px-2 py-1 text-xs"
                :class="idx === currentIndex ? 'bg-accent/70 text-primary' : 'text-muted-foreground hover:bg-muted/70'"
              >
                <button
                  type="button"
                  class="min-w-0 flex-1 cursor-pointer truncate text-left"
                  @click="currentIndex = idx; errorText = ''; playing = false"
                >
                  {{ idx + 1 }}. {{ track.title }}
                </button>
                <button
                  v-if="!track.preset"
                  type="button"
                  class="shrink-0 cursor-pointer text-[11px] opacity-70 hover:text-destructive hover:opacity-100"
                  aria-label="移除曲目"
                  @click="removeTrack(track, idx)"
                >
                  移除
                </button>
                <span v-else class="shrink-0 text-[10px] text-muted-foreground/70">站长</span>
              </div>
            </div>

            <form v-if="adding" class="space-y-2 border-t border-border/60 pt-2.5" @submit.prevent="addTrack">
              <input v-model="newTitle" type="text" placeholder="歌名（可选）" class="player-input">
              <input v-model="newArtist" type="text" placeholder="歌手（可选）" class="player-input">
              <input v-model="newUrl" type="url" required placeholder="https://...audio.mp3" class="player-input">
              <div class="flex justify-end gap-1.5">
                <button type="button" class="player-text-btn" @click="adding = false; errorText = ''">取消</button>
                <button type="submit" class="player-text-btn is-primary">添加</button>
              </div>
            </form>
            <button
              v-else
              type="button"
              class="w-full cursor-pointer rounded-lg border border-dashed border-border py-1.5 text-[11px] text-muted-foreground transition-colors hover:border-primary/40 hover:text-primary"
              @click="adding = true"
            >
              + 添加音频直链
            </button>
          </div>
        </section>
      </Transition>

      <button
        type="button"
        class="player-fab"
        :class="{ 'is-playing': playing }"
        :aria-label="open ? '收起音乐播放器' : '打开音乐播放器'"
        :aria-expanded="open"
        @click="open = !open"
      >
        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" class="size-[18px]" aria-hidden="true">
          <path d="M9 18V5l12-2v13" />
          <circle cx="6" cy="18" r="3" />
          <circle cx="18" cy="16" r="3" />
        </svg>
      </button>
    </div>
  </ClientOnly>
</template>

<style scoped>
.player-root {
  position: fixed;
  left: 1.5rem;
  bottom: calc(1.5rem + env(safe-area-inset-bottom, 0px));
  z-index: 40;
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 0.75rem;
}

.player-fab {
  display: grid;
  width: 44px;
  height: 44px;
  cursor: pointer;
  place-items: center;
  color: var(--muted-foreground);
  background: color-mix(in oklab, var(--card) 92%, transparent);
  backdrop-filter: blur(10px);
  border: 1px solid var(--border);
  border-radius: 9999px;
  box-shadow: 0 4px 16px rgb(0 0 0 / 0.12);
  transition: color 0.2s ease, border-color 0.2s ease, opacity 0.2s ease;
}

.player-fab:hover,
.player-fab.is-playing {
  color: var(--primary);
  border-color: color-mix(in oklab, var(--primary) 50%, var(--border));
}

.player-fab.is-playing svg {
  animation: player-spin 6s linear infinite;
}

@media (max-width: 767.98px) {
  .player-root.is-article:not(.is-open) .player-fab {
    width: 38px;
    height: 38px;
    opacity: 0.72;
  }
}

.player-panel {
  width: min(296px, calc(100vw - 2.5rem));
  overflow: hidden;
  background: color-mix(in oklab, var(--card) 96%, transparent);
  backdrop-filter: blur(14px);
  border: 1px solid var(--border);
  border-radius: 1.125rem;
  box-shadow: 0 18px 48px rgb(0 0 0 / 0.16);
}

:global(.dark) .player-fab,
:global(.dark) .player-panel {
  box-shadow:
    inset 0 1px 0 rgb(255 255 255 / 0.06),
    0 12px 32px rgb(0 0 0 / 0.45);
}

.player-disc-mini {
  width: 24px;
  height: 24px;
  flex: none;
  border-radius: 9999px;
  background:
    radial-gradient(circle, var(--card) 0 3px, var(--primary) 3.5px 5.5px, #23262e 6px 12px);
}

.player-disc-mini.is-spinning,
.player-spin {
  animation: player-spin 5s linear infinite;
}

.player-ctrl {
  display: grid;
  width: 32px;
  height: 32px;
  cursor: pointer;
  place-items: center;
  color: var(--foreground);
  background: var(--muted);
  border: none;
  border-radius: 9999px;
  transition: opacity 0.15s ease, background-color 0.15s ease;
}

.player-ctrl:hover {
  background: var(--accent);
  color: var(--primary);
}

.player-ctrl.is-primary {
  width: 38px;
  height: 38px;
  color: var(--primary-foreground);
  background: var(--primary);
}

.player-input {
  width: 100%;
  padding: 0.35rem 0.65rem;
  font-size: 0.75rem;
  color: var(--foreground);
  background: var(--background);
  border: 1px solid var(--border);
  border-radius: 0.5rem;
  outline: none;
}

.player-input:focus {
  border-color: var(--primary);
}

.player-text-btn {
  cursor: pointer;
  padding: 0.25rem 0.65rem;
  font-size: 0.72rem;
  color: var(--muted-foreground);
  background: var(--muted);
  border: none;
  border-radius: 9999px;
}

.player-text-btn.is-primary {
  color: var(--primary-foreground);
  background: var(--primary);
}

@keyframes player-spin {
  to {
    transform: rotate(360deg);
  }
}

.player-panel-enter-active,
.player-panel-leave-active {
  transition: opacity 0.2s ease, transform 0.2s ease;
}

.player-panel-enter-from,
.player-panel-leave-to {
  opacity: 0;
  transform: translateY(10px) scale(0.96);
}

@media (prefers-reduced-motion: reduce) {
  .player-fab.is-playing svg,
  .player-disc-mini.is-spinning,
  .player-spin {
    animation: none;
  }

  .player-panel-enter-active,
  .player-panel-leave-active {
    transition: none;
  }
}
</style>
