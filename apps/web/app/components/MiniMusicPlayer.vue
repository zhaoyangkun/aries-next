<script setup lang="ts">
// 左下角现代迷你音乐播放器：
// - 挂载在 default.vue 根布局，Nuxt 客户端切换路由时天然不断流。
// - 默认折叠为极简唱片圆形按钮（播放时在桌面端展开为「唱片 + 律动 + 歌名」胶囊），绝不自动播放。
// - 优先加载后台「外观 → 迷你音乐播放器」预设歌单，访客仍可在浏览器本地追加自定义 HTTPS 音频直链。
// - 支持拖拽/键盘调节进度、缓冲条显示、顺序/单曲/随机播放模式、音量调节与 Media Session 系统控制。
import type { PublicSite } from '~/composables/usePublicApi'

type PlayMode = 'list' | 'one' | 'shuffle'

interface MusicTrack {
  id: string
  title: string
  artist: string
  url: string
  coverUrl?: string | null
  preset?: boolean
}

interface PlayerPrefs {
  volume?: number
  muted?: boolean
  playMode?: PlayMode
}

const STORAGE_KEY = 'aries_music_tracks_v1'
const PREFS_KEY = 'aries_music_prefs_v1'

const route = useRoute()
const siteState = useState<PublicSite | null>('public-site')
const musicConfig = computed(() => siteState.value?.music_player)
const playerEnabled = computed(() => Boolean(musicConfig.value?.enabled))
const isArticlePage = computed(() => route.path.startsWith('/articles/'))

const open = ref(false)
const playlistOpen = ref(false)
const volumeOpen = ref(false)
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
const buffering = ref(false)
const muted = ref(false)
const volume = ref(0.85)
const playMode = ref<PlayMode>('list')
const currentTime = ref(0)
const duration = ref(0)
const bufferedPercent = ref(0)
const scrubbing = ref(false)
const scrubPercent = ref(0)
const errorText = ref('')
const adding = ref(false)
const newTitle = ref('')
const newArtist = ref('')
const newUrl = ref('')
const failedCoverUrls = ref(new Set<string>())

const rootRef = ref<HTMLElement | null>(null)
const audioRef = ref<HTMLAudioElement | null>(null)
const progressBarRef = ref<HTMLElement | null>(null)

const currentTrack = computed(() => tracks.value[currentIndex.value] ?? null)
const currentCoverUrl = computed(() => {
  const url = currentTrack.value?.coverUrl
  return url && !failedCoverUrls.value.has(url) ? url : null
})
const progressPercent = computed(() => {
  if (scrubbing.value) return scrubPercent.value
  return duration.value > 0 ? Math.min(100, Math.max(0, (currentTime.value / duration.value) * 100)) : 0
})
const displayCurrentTime = computed(() =>
  scrubbing.value && duration.value > 0 ? (scrubPercent.value / 100) * duration.value : currentTime.value,
)
const playModeLabel = computed(() => {
  if (playMode.value === 'one') return '单曲循环'
  if (playMode.value === 'shuffle') return '随机播放'
  return '列表循环'
})

function onCoverError(url: string) {
  failedCoverUrls.value = new Set([...failedCoverUrls.value, url])
}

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

function loadPrefs() {
  if (!import.meta.client) return
  try {
    const raw = localStorage.getItem(PREFS_KEY)
    if (!raw) return
    const parsed = JSON.parse(raw) as PlayerPrefs
    if (typeof parsed.volume === 'number' && Number.isFinite(parsed.volume)) {
      volume.value = Math.min(1, Math.max(0, parsed.volume))
    }
    if (typeof parsed.muted === 'boolean') muted.value = parsed.muted
    if (parsed.playMode === 'list' || parsed.playMode === 'one' || parsed.playMode === 'shuffle') {
      playMode.value = parsed.playMode
    }
  } catch {
    // 忽略损坏的本地偏好
  }
}

function savePrefs() {
  if (!import.meta.client) return
  try {
    const payload: PlayerPrefs = {
      volume: volume.value,
      muted: muted.value,
      playMode: playMode.value,
    }
    localStorage.setItem(PREFS_KEY, JSON.stringify(payload))
  } catch {
    // 忽略隐私模式异常
  }
}

function formatClock(sec: number): string {
  if (!Number.isFinite(sec) || sec <= 0) return '0:00'
  const total = Math.floor(sec)
  const m = Math.floor(total / 60)
  const s = total % 60
  return `${m}:${String(s).padStart(2, '0')}`
}

function syncAudioVolume() {
  const audio = audioRef.value
  if (!audio) return
  audio.volume = volume.value
  audio.muted = muted.value
}

function updateBuffered() {
  const audio = audioRef.value
  if (!audio || duration.value <= 0 || audio.buffered.length === 0) {
    bufferedPercent.value = 0
    return
  }
  const end = audio.buffered.end(audio.buffered.length - 1)
  bufferedPercent.value = Math.min(100, Math.max(0, (end / duration.value) * 100))
}

function syncMediaSession() {
  if (!import.meta.client || !('mediaSession' in navigator)) return
  const track = currentTrack.value
  if (!track) {
    navigator.mediaSession.metadata = null
    return
  }
  try {
    navigator.mediaSession.metadata = new MediaMetadata({
      title: track.title,
      artist: track.artist,
      artwork: track.coverUrl ? [{ src: track.coverUrl }] : [],
    })
  } catch {
    // 部分浏览器不支持 MediaMetadata 构造
  }
}

async function playCurrent() {
  const audio = audioRef.value
  if (!audio || !currentTrack.value) return
  errorText.value = ''
  syncAudioVolume()
  syncMediaSession()
  try {
    buffering.value = true
    await audio.play()
    playing.value = true
  } catch {
    playing.value = false
    buffering.value = false
    errorText.value = '音频无法播放，请确认直链有效且允许跨域访问。'
  }
}

async function togglePlay() {
  const audio = audioRef.value
  if (!audio || !currentTrack.value) return
  if (playing.value) {
    audio.pause()
    playing.value = false
    buffering.value = false
    return
  }
  await playCurrent()
}

function pickNextIndex(delta: number, fromEnded = false): number {
  const len = tracks.value.length
  if (len === 0) return 0
  if (fromEnded && playMode.value === 'one') return currentIndex.value
  if (playMode.value === 'shuffle' && len > 1) {
    let next = currentIndex.value
    for (let i = 0; i < 6 && next === currentIndex.value; i++) {
      next = Math.floor(Math.random() * len)
    }
    return next
  }
  return (currentIndex.value + delta + len) % len
}

function stepTrack(delta: number, fromEnded = false) {
  if (tracks.value.length === 0) return
  const shouldPlay = playing.value || fromEnded
  const nextIndex = pickNextIndex(delta, fromEnded)
  const sameTrack = nextIndex === currentIndex.value
  currentIndex.value = nextIndex
  currentTime.value = 0
  bufferedPercent.value = 0
  if (!sameTrack) duration.value = 0
  errorText.value = ''
  nextTick(() => {
    const audio = audioRef.value
    if (!audio) return
    if (sameTrack && fromEnded) audio.currentTime = 0
    if (shouldPlay) void playCurrent()
    else syncMediaSession()
  })
}

function selectTrack(index: number) {
  if (index === currentIndex.value) {
    void togglePlay()
    return
  }
  currentIndex.value = index
  currentTime.value = 0
  duration.value = 0
  bufferedPercent.value = 0
  errorText.value = ''
  nextTick(() => {
    void playCurrent()
  })
}

function cyclePlayMode() {
  const order: PlayMode[] = ['list', 'one', 'shuffle']
  const idx = order.indexOf(playMode.value)
  playMode.value = order[(idx + 1) % order.length] ?? 'list'
  savePrefs()
}

function ratioFromClientX(clientX: number): number {
  const el = progressBarRef.value
  if (!el) return 0
  const rect = el.getBoundingClientRect()
  if (rect.width <= 0) return 0
  return Math.min(1, Math.max(0, (clientX - rect.left) / rect.width))
}

function onScrubStart(event: PointerEvent) {
  if (!currentTrack.value || duration.value <= 0) return
  const target = event.currentTarget as HTMLElement | null
  target?.setPointerCapture(event.pointerId)
  scrubbing.value = true
  scrubPercent.value = ratioFromClientX(event.clientX) * 100
}

function onScrubMove(event: PointerEvent) {
  if (!scrubbing.value) return
  scrubPercent.value = ratioFromClientX(event.clientX) * 100
}

function onScrubEnd(event: PointerEvent) {
  if (!scrubbing.value) return
  scrubbing.value = false
  const audio = audioRef.value
  if (audio && duration.value > 0) {
    const ratio = ratioFromClientX(event.clientX)
    audio.currentTime = ratio * duration.value
    currentTime.value = audio.currentTime
  }
}

function onScrubKeydown(event: KeyboardEvent) {
  const audio = audioRef.value
  if (!audio || duration.value <= 0) return
  const step = 5
  if (event.key === 'ArrowRight') {
    event.preventDefault()
    audio.currentTime = Math.min(duration.value, audio.currentTime + step)
    currentTime.value = audio.currentTime
  } else if (event.key === 'ArrowLeft') {
    event.preventDefault()
    audio.currentTime = Math.max(0, audio.currentTime - step)
    currentTime.value = audio.currentTime
  }
}

function toggleMute() {
  muted.value = !muted.value
  if (!muted.value && volume.value === 0) volume.value = 0.5
  syncAudioVolume()
  savePrefs()
}

function onVolumeInput(event: Event) {
  const next = Number((event.target as HTMLInputElement).value)
  if (!Number.isFinite(next)) return
  volume.value = Math.min(1, Math.max(0, next))
  muted.value = volume.value === 0
  syncAudioVolume()
  savePrefs()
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
    buffering.value = false
    currentIndex.value = 0
    currentTime.value = 0
    duration.value = 0
    bufferedPercent.value = 0
    return
  }
  if (currentIndex.value >= tracks.value.length) currentIndex.value = 0
  if (wasCurrent && playing.value) {
    nextTick(() => {
      void playCurrent()
    })
  }
}

function onAudioTimeUpdate() {
  if (!scrubbing.value) currentTime.value = audioRef.value?.currentTime ?? 0
}

function onAudioLoadedMetadata() {
  duration.value = audioRef.value?.duration ?? 0
  updateBuffered()
}

function onAudioWaiting() {
  if (playing.value) buffering.value = true
}

function onAudioPlaying() {
  playing.value = true
  buffering.value = false
  syncMediaSession()
}

function onAudioPause() {
  playing.value = false
  buffering.value = false
}

function onAudioError() {
  playing.value = false
  buffering.value = false
  if (currentTrack.value) errorText.value = '音频加载失败，请检查链接。'
}

watch(currentIndex, () => {
  if (tracks.value.length > 0 && currentIndex.value >= tracks.value.length) {
    currentIndex.value = 0
  }
})

watch(audioRef, () => {
  syncAudioVolume()
})

watch(open, (isOpen) => {
  if (!isOpen) volumeOpen.value = false
})

onMounted(() => {
  loadTracks()
  loadPrefs()
  if (musicConfig.value?.default_expanded) open.value = true
  if (tracks.value.length === 0) playlistOpen.value = true
  nextTick(syncAudioVolume)

  const onKeydown = (event: KeyboardEvent) => {
    if (event.key === 'Escape' && open.value) open.value = false
  }
  const onOutsidePointerDown = (event: PointerEvent) => {
    if (!open.value) return
    const target = event.target as Node | null
    if (target && rootRef.value?.contains(target)) return
    open.value = false
  }
  window.addEventListener('keydown', onKeydown)
  document.addEventListener('pointerdown', onOutsidePointerDown)

  if ('mediaSession' in navigator) {
    try {
      navigator.mediaSession.setActionHandler('play', () => { void playCurrent() })
      navigator.mediaSession.setActionHandler('pause', () => {
        audioRef.value?.pause()
        playing.value = false
      })
      navigator.mediaSession.setActionHandler('previoustrack', () => stepTrack(-1))
      navigator.mediaSession.setActionHandler('nexttrack', () => stepTrack(1))
      navigator.mediaSession.setActionHandler('seekto', (details) => {
        if (audioRef.value && typeof details.seekTime === 'number' && Number.isFinite(details.seekTime)) {
          audioRef.value.currentTime = details.seekTime
          currentTime.value = details.seekTime
        }
      })
    } catch {
      // 浏览器不支持某个 MediaSession action 时静默降级
    }
  }

  onBeforeUnmount(() => {
    window.removeEventListener('keydown', onKeydown)
    document.removeEventListener('pointerdown', onOutsidePointerDown)
  })
})
</script>

<template>
  <ClientOnly>
    <div v-if="playerEnabled" ref="rootRef" class="player-root" :class="{ 'is-article': isArticlePage, 'is-open': open }">
      <audio
        ref="audioRef"
        :src="currentTrack?.url"
        :muted="muted"
        preload="none"
        @timeupdate="onAudioTimeUpdate"
        @loadedmetadata="onAudioLoadedMetadata"
        @progress="updateBuffered"
        @waiting="onAudioWaiting"
        @canplay="buffering = false"
        @playing="onAudioPlaying"
        @pause="onAudioPause"
        @ended="stepTrack(1, true)"
        @error="onAudioError"
      />

      <Transition name="player-panel">
        <section
          v-if="open"
          class="player-panel"
          role="region"
          aria-label="迷你音乐播放器"
        >
          <!-- 动态封面模糊光晕背景：仅在有封面时渲染 -->
          <div
            v-if="currentCoverUrl"
            class="player-ambient"
            :style="{ backgroundImage: `url(${JSON.stringify(currentCoverUrl)})` }"
            aria-hidden="true"
          />
          <div class="player-ambient-mask" aria-hidden="true" />

          <div class="relative z-10">
            <!-- 顶栏状态与操作 -->
            <header class="flex items-center justify-between px-4 pt-3.5 pb-1">
              <div class="flex items-center gap-2 text-[11px] font-medium text-muted-foreground">
                <span class="player-eq" :class="{ 'is-active': playing && !buffering }" aria-hidden="true">
                  <i /><i /><i />
                </span>
                <span>{{ buffering ? '缓冲中…' : (playing ? '正在播放' : (currentTrack ? '已暂停' : '等待添加')) }}</span>
              </div>
              <div class="flex items-center gap-1">
                <button
                  type="button"
                  class="player-icon-btn"
                  :class="{ 'is-active': playlistOpen }"
                  :aria-label="playlistOpen ? '收起播放列表' : '展开播放列表'"
                  :aria-expanded="playlistOpen"
                  @click="playlistOpen = !playlistOpen"
                >
                  <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                    <path d="M21 15V6" /><path d="M18.5 18a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5Z" />
                    <path d="M12 12H3" /><path d="M16 6H3" /><path d="M12 18H3" />
                  </svg>
                  <span v-if="tracks.length > 0" class="tabular-nums text-[10px]">{{ tracks.length }}</span>
                </button>
                <button
                  type="button"
                  class="player-icon-btn"
                  aria-label="收起播放器"
                  @click="open = false"
                >
                  <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                    <path d="m6 9 6 6 6-6" />
                  </svg>
                </button>
              </div>
            </header>

            <!-- 主视觉：现代圆角封面 + 曲目信息 -->
            <div class="flex items-center gap-3.5 px-4 pt-2 pb-3">
              <div class="player-artwork" :class="{ 'is-playing': playing }">
                <img
                  v-if="currentCoverUrl"
                  :src="currentCoverUrl"
                  :alt="currentTrack?.title ?? ''"
                  class="player-cover-img"
                  @error="onCoverError(currentCoverUrl)"
                >
                <div v-else class="player-artwork-fallback" aria-hidden="true">
                  <svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M9 18V5l12-2v13" />
                    <circle cx="6" cy="18" r="3" />
                    <circle cx="18" cy="16" r="3" />
                  </svg>
                </div>
                <span v-if="buffering" class="player-artwork-loading" aria-hidden="true">
                  <span class="size-4 animate-spin rounded-full border-2 border-white/40 border-t-white" />
                </span>
              </div>

              <div class="min-w-0 flex-1">
                <p class="m-0 truncate text-[15px] font-semibold tracking-tight text-title">
                  {{ currentTrack ? currentTrack.title : '迷你唱片机' }}
                </p>
                <p class="m-0 mt-0.5 flex items-center gap-1.5 truncate text-xs text-muted-foreground">
                  <span class="truncate">{{ currentTrack ? currentTrack.artist : '默认静音不自播，切页不断流' }}</span>
                  <span v-if="currentTrack?.preset" class="shrink-0 rounded-full bg-primary/12 px-1.5 py-px text-[9px] font-medium text-primary">
                    站长
                  </span>
                </p>
              </div>
            </div>

            <!-- 进度条与控制区 -->
            <div v-if="currentTrack" class="px-4 pb-3.5">
              <div
                ref="progressBarRef"
                class="player-scrub"
                :class="{ 'is-scrubbing': scrubbing }"
                role="slider"
                tabindex="0"
                aria-label="播放进度"
                :aria-valuemin="0"
                :aria-valuemax="100"
                :aria-valuenow="Math.round(progressPercent)"
                @pointerdown="onScrubStart"
                @pointermove="onScrubMove"
                @pointerup="onScrubEnd"
                @pointercancel="onScrubEnd"
                @keydown="onScrubKeydown"
              >
                <div class="player-scrub-track">
                  <div class="player-scrub-buffered" :style="{ width: `${bufferedPercent}%` }" />
                  <div class="player-scrub-fill" :style="{ width: `${progressPercent}%` }" />
                </div>
                <span class="player-scrub-thumb" :style="{ left: `${progressPercent}%` }" aria-hidden="true" />
              </div>

              <div class="mt-0.5 flex justify-between text-[10px] font-medium text-muted-foreground tabular-nums">
                <span>{{ formatClock(displayCurrentTime) }}</span>
                <span>{{ formatClock(duration) }}</span>
              </div>

              <!-- 主控栏 -->
              <div class="mt-2.5 flex items-center justify-between">
                <button
                  type="button"
                  class="player-ctrl is-ghost"
                  :class="{ 'is-active': playMode !== 'list' }"
                  :title="playModeLabel"
                  :aria-label="`切换播放模式，当前：${playModeLabel}`"
                  @click="cyclePlayMode"
                >
                  <svg v-if="playMode === 'one'" xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                    <path d="m17 2 4 4-4 4" /><path d="M3 11v-1a4 4 0 0 1 4-4h14" />
                    <path d="m7 22-4-4 4-4" /><path d="M21 13v1a4 4 0 0 1-4 4H3" />
                    <path d="M11 10h1v4" />
                  </svg>
                  <svg v-else-if="playMode === 'shuffle'" xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                    <path d="m18 14 4 4-4 4" /><path d="m18 2 4 4-4 4" />
                    <path d="M2 18h1.973a4 4 0 0 0 3.3-1.7l5.454-8.6a4 4 0 0 1 3.3-1.7H22" />
                    <path d="M2 6h1.972a4 4 0 0 1 3.6 2.2" />
                    <path d="M22 18h-6.041a4 4 0 0 1-3.3-1.8l-.359-.45" />
                  </svg>
                  <svg v-else xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                    <path d="m17 2 4 4-4 4" /><path d="M3 11v-1a4 4 0 0 1 4-4h14" />
                    <path d="m7 22-4-4 4-4" /><path d="M21 13v1a4 4 0 0 1-4 4H3" />
                  </svg>
                </button>

                <div class="flex items-center gap-2.5">
                  <button type="button" class="player-ctrl" aria-label="上一首" @click="stepTrack(-1)">
                    <svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                      <path d="M18 5.8v12.4c0 .8-.9 1.3-1.6.8L8.8 13.2a1.5 1.5 0 0 1 0-2.4l7.6-5.8c.7-.5 1.6 0 1.6.8ZM6 5a1 1 0 0 1 1 1v12a1 1 0 1 1-2 0V6a1 1 0 0 1 1-1Z" />
                    </svg>
                  </button>

                  <button
                    type="button"
                    class="player-ctrl is-primary"
                    :aria-label="playing ? '暂停' : '播放'"
                    @click="togglePlay"
                  >
                    <span v-if="buffering" class="size-4 animate-spin rounded-full border-2 border-white/35 border-t-white" aria-hidden="true" />
                    <svg v-else-if="playing" xmlns="http://www.w3.org/2000/svg" width="17" height="17" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                      <rect x="6" y="4.5" width="4.2" height="15" rx="1.4" />
                      <rect x="13.8" y="4.5" width="4.2" height="15" rx="1.4" />
                    </svg>
                    <svg v-else xmlns="http://www.w3.org/2000/svg" width="17" height="17" viewBox="0 0 24 24" fill="currentColor" class="translate-x-[1px]" aria-hidden="true">
                      <path d="M7 4.9c0-.9 1-1.4 1.7-.9l10.6 7.1a1.1 1.1 0 0 1 0 1.8L8.7 20c-.7.5-1.7 0-1.7-.9V4.9Z" />
                    </svg>
                  </button>

                  <button type="button" class="player-ctrl" aria-label="下一首" @click="stepTrack(1)">
                    <svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                      <path d="M6 5.8v12.4c0 .8.9 1.3 1.6.8l7.6-5.8a1.5 1.5 0 0 0 0-2.4L7.6 5c-.7-.5-1.6 0-1.6.8ZM18 5a1 1 0 0 0-1 1v12a1 1 0 1 0 2 0V6a1 1 0 0 0-1-1Z" />
                    </svg>
                  </button>
                </div>

                <!-- 音量控制 -->
                <div class="relative flex items-center">
                  <button
                    type="button"
                    class="player-ctrl is-ghost"
                    :class="{ 'is-active': volumeOpen || muted }"
                    :aria-label="muted ? '取消静音' : '音量调节'"
                    @click="volumeOpen = !volumeOpen"
                  >
                    <svg v-if="muted || volume === 0" xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                      <path d="M11 5 6 9H2v6h4l5 4V5Z" /><path d="m22 9-6 6" /><path d="m16 9 6 6" />
                    </svg>
                    <svg v-else-if="volume < 0.5" xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                      <path d="M11 5 6 9H2v6h4l5 4V5Z" /><path d="M15.54 8.46a5 5 0 0 1 0 7.07" />
                    </svg>
                    <svg v-else xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                      <path d="M11 5 6 9H2v6h4l5 4V5Z" /><path d="M15.54 8.46a5 5 0 0 1 0 7.07" /><path d="M19.07 4.93a10 10 0 0 1 0 14.14" />
                    </svg>
                  </button>
                </div>
              </div>

              <!-- 展开式音量细条 -->
              <Transition name="player-drawer">
                <div v-if="volumeOpen" class="mt-2.5 flex items-center gap-2 rounded-xl bg-muted/60 px-2.5 py-1.5">
                  <button
                    type="button"
                    class="cursor-pointer border-0 bg-transparent p-0 text-[10px] font-medium text-muted-foreground hover:text-primary"
                    @click="toggleMute"
                  >
                    {{ muted ? '取消静音' : '静音' }}
                  </button>
                  <input
                    type="range"
                    min="0"
                    max="1"
                    step="0.02"
                    :value="muted ? 0 : volume"
                    class="player-volume-range flex-1"
                    aria-label="音量"
                    @input="onVolumeInput"
                  >
                  <span class="w-7 text-right text-[10px] text-muted-foreground tabular-nums">
                    {{ muted ? 0 : Math.round(volume * 100) }}%
                  </span>
                </div>
              </Transition>
            </div>

            <p v-else class="m-0 px-4 pb-3 text-xs leading-relaxed text-muted-foreground">
              歌单还是空的。添加你的 HTTPS 音频直链（MP3 / OGG / FLAC），切换页面也能持续播放。
            </p>

            <p v-if="errorText" class="m-0 px-4 pb-2.5 text-[11px] text-destructive">{{ errorText }}</p>

            <!-- 可折叠播放列表抽屉 -->
            <Transition name="player-drawer">
              <div v-if="playlistOpen" class="border-t border-border/60 bg-background/45 px-3.5 py-2.5">
                <div class="mb-2 flex items-center justify-between px-0.5">
                  <span class="text-[11px] font-medium text-muted-foreground">播放列表 · {{ tracks.length }}</span>
                  <button
                    v-if="!adding"
                    type="button"
                    class="cursor-pointer rounded-full border border-border/80 bg-card/80 px-2 py-0.5 text-[10px] font-medium text-muted-foreground transition-colors hover:border-primary/40 hover:text-primary"
                    @click="adding = true"
                  >
                    + 添加直链
                  </button>
                </div>

                <div v-if="tracks.length > 0" class="thin-scrollbar max-h-36 space-y-1 overflow-y-auto pr-0.5">
                  <div
                    v-for="(track, idx) in tracks"
                    :key="track.id"
                    class="group flex items-center gap-2 rounded-xl px-2 py-1.5 transition-colors"
                    :class="idx === currentIndex ? 'bg-primary/10 text-primary' : 'text-foreground/85 hover:bg-muted/75'"
                  >
                    <button
                      type="button"
                      class="flex min-w-0 flex-1 cursor-pointer items-center gap-2.5 border-0 bg-transparent p-0 text-left"
                      @click="selectTrack(idx)"
                    >
                      <span class="grid size-6 shrink-0 place-items-center rounded-md bg-muted/90 text-[10px] font-medium text-muted-foreground tabular-nums">
                        <span v-if="idx === currentIndex && playing" class="player-eq is-sm is-active" aria-hidden="true">
                          <i /><i /><i />
                        </span>
                        <span v-else>{{ idx + 1 }}</span>
                      </span>
                      <span class="min-w-0 flex-1">
                        <span class="block truncate text-xs font-medium">{{ track.title }}</span>
                        <span class="block truncate text-[10px] text-muted-foreground">{{ track.artist }}</span>
                      </span>
                    </button>
                    <button
                      v-if="!track.preset"
                      type="button"
                      class="shrink-0 cursor-pointer border-0 bg-transparent px-1 text-[10px] text-muted-foreground opacity-60 hover:text-destructive hover:opacity-100"
                      aria-label="移除曲目"
                      @click="removeTrack(track, idx)"
                    >
                      移除
                    </button>
                    <span v-else class="shrink-0 text-[9px] text-muted-foreground/70">站长</span>
                  </div>
                </div>

                <form v-if="adding" class="mt-2.5 space-y-2 border-t border-border/50 pt-2.5" @submit.prevent="addTrack">
                  <input v-model="newTitle" type="text" placeholder="歌名（可选）" class="player-input">
                  <input v-model="newArtist" type="text" placeholder="歌手（可选）" class="player-input">
                  <input v-model="newUrl" type="url" required placeholder="https://...audio.mp3" class="player-input">
                  <div class="flex justify-end gap-1.5">
                    <button type="button" class="player-text-btn" @click="adding = false; errorText = ''">取消</button>
                    <button type="submit" class="player-text-btn is-primary">添加</button>
                  </div>
                </form>
              </div>
            </Transition>
          </div>
        </section>
      </Transition>

      <!-- 折叠触发器：极简现代毛玻璃图标，播放时桌面端扩展为「音符/封面 + 歌名」胶囊 -->
      <button
        type="button"
        class="player-fab"
        :class="{ 'is-playing': playing, 'has-track': Boolean(currentTrack) }"
        :aria-label="open ? '收起音乐播放器' : '打开音乐播放器'"
        :aria-expanded="open"
        @click="open = !open"
      >
        <span class="player-fab-badge" :class="{ 'is-playing': playing, 'has-cover': Boolean(currentCoverUrl) }" aria-hidden="true">
          <img
            v-if="currentCoverUrl"
            :src="currentCoverUrl"
            alt=""
            class="size-full rounded-full object-cover"
            @error="onCoverError(currentCoverUrl)"
          >
          <span v-else-if="playing" class="player-eq is-sm is-light is-active">
            <i /><i /><i />
          </span>
          <svg v-else xmlns="http://www.w3.org/2000/svg" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
            <path d="M9 18V5l12-2v13" />
            <circle cx="6" cy="18" r="3" />
            <circle cx="18" cy="16" r="3" />
          </svg>
        </span>

        <span v-if="playing && currentTrack" class="player-fab-meta">
          <span v-if="currentCoverUrl" class="player-eq is-sm is-active shrink-0" aria-hidden="true">
            <i /><i /><i />
          </span>
          <span class="truncate text-xs font-medium text-title">{{ currentTrack.title }}</span>
        </span>
      </button>
    </div>
  </ClientOnly>
</template>

<style scoped>
.player-root {
  position: fixed;
  left: 1.25rem;
  bottom: calc(1.25rem + env(safe-area-inset-bottom, 0px));
  z-index: 40;
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 0.75rem;
}

@media (min-width: 640px) {
  .player-root {
    left: 1.5rem;
    bottom: calc(1.5rem + env(safe-area-inset-bottom, 0px));
  }
}

/* 折叠触发器 */
.player-fab {
  display: inline-flex;
  align-items: center;
  gap: 0.5rem;
  height: 46px;
  min-width: 46px;
  max-width: 210px;
  padding: 4px;
  cursor: pointer;
  color: var(--foreground);
  background: color-mix(in oklab, var(--card) 86%, transparent);
  backdrop-filter: blur(16px) saturate(1.4);
  -webkit-backdrop-filter: blur(16px) saturate(1.4);
  border: 1px solid color-mix(in oklab, var(--border) 85%, transparent);
  border-radius: 9999px;
  box-shadow:
    0 8px 24px rgb(15 23 42 / 0.1),
    inset 0 1px 0 rgb(255 255 255 / 0.65);
  transition:
    transform 0.22s cubic-bezier(0.22, 1, 0.36, 1),
    border-color 0.2s ease,
    box-shadow 0.25s ease,
    padding 0.25s ease;
}

.player-fab:hover {
  transform: translateY(-1px);
  border-color: color-mix(in oklab, var(--primary) 42%, var(--border));
  box-shadow: 0 10px 28px rgb(15 23 42 / 0.14);
}

.player-fab.is-playing {
  padding-right: 0.85rem;
  border-color: color-mix(in oklab, var(--primary) 38%, var(--border));
}

.player-fab-badge {
  position: relative;
  display: grid;
  width: 36px;
  height: 36px;
  flex: none;
  place-items: center;
  border-radius: 9999px;
  overflow: hidden;
  color: var(--muted-foreground);
  background: transparent;
  transition: color 0.2s ease, background-color 0.25s ease, box-shadow 0.25s ease;
}

.player-fab:hover .player-fab-badge:not(.is-playing):not(.has-cover) {
  color: var(--primary);
  background: color-mix(in oklab, var(--primary) 10%, transparent);
}

.player-fab-badge.is-playing:not(.has-cover) {
  color: var(--primary-foreground);
  background: linear-gradient(135deg, var(--primary), color-mix(in oklab, var(--primary) 82%, #ff7a6b));
  box-shadow: 0 4px 12px color-mix(in oklab, var(--primary) 34%, transparent);
}

.player-fab-badge.has-cover {
  animation: player-spin 10s linear infinite;
  animation-play-state: paused;
}

.player-fab-badge.has-cover.is-playing {
  animation-play-state: running;
}

.player-fab-meta {
  display: none;
  align-items: center;
  gap: 0.45rem;
  min-width: 0;
  padding-right: 0.15rem;
}

@media (min-width: 640px) {
  .player-fab-meta {
    display: inline-flex;
  }
}

@media (max-width: 639.98px) {
  .player-fab.is-playing {
    padding-right: 4px;
  }
}

@media (max-width: 767.98px) {
  .player-root.is-article:not(.is-open) .player-fab {
    height: 40px;
    min-width: 40px;
    opacity: 0.78;
  }

  .player-root.is-article:not(.is-open) .player-fab-badge {
    width: 30px;
    height: 30px;
  }
}

/* 展开卡片 */
.player-panel {
  position: relative;
  width: min(324px, calc(100vw - 2.25rem));
  overflow: hidden;
  background: color-mix(in oklab, var(--card) 92%, transparent);
  backdrop-filter: blur(22px) saturate(1.5);
  -webkit-backdrop-filter: blur(22px) saturate(1.5);
  border: 1px solid color-mix(in oklab, var(--border) 90%, transparent);
  border-radius: 1.375rem;
  box-shadow:
    0 24px 60px rgb(15 23 42 / 0.16),
    inset 0 1px 0 rgb(255 255 255 / 0.65);
}

/* 封面氛围模糊光晕 */
.player-ambient {
  position: absolute;
  inset: -24px;
  z-index: 0;
  background-size: cover;
  background-position: center;
  filter: blur(30px) saturate(1.55);
  opacity: 0.22;
  pointer-events: none;
  transition: background-image 0.5s ease;
}

.player-ambient-mask {
  position: absolute;
  inset: 0;
  z-index: 0;
  background: linear-gradient(
    to bottom,
    transparent 0%,
    color-mix(in oklab, var(--card) 82%, transparent) 48%,
    var(--card) 100%
  );
  pointer-events: none;
}

/* 主封面卡片（简约圆角方形，替代密集纹路黑胶） */
.player-artwork {
  position: relative;
  display: grid;
  width: 56px;
  height: 56px;
  flex: none;
  place-items: center;
  border-radius: 0.95rem;
  overflow: hidden;
  border: 1px solid color-mix(in oklab, var(--border) 80%, transparent);
  box-shadow: 0 6px 18px rgb(15 23 42 / 0.12);
  transition: box-shadow 0.3s ease, border-color 0.3s ease;
}

.player-artwork.is-playing {
  border-color: color-mix(in oklab, var(--primary) 35%, var(--border));
  box-shadow: 0 8px 22px color-mix(in oklab, var(--primary) 20%, transparent);
}

.player-cover-img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.player-artwork-fallback {
  display: grid;
  width: 100%;
  height: 100%;
  place-items: center;
  color: var(--primary);
  background: linear-gradient(
    135deg,
    color-mix(in oklab, var(--primary) 16%, var(--card)),
    color-mix(in oklab, var(--muted) 92%, var(--primary) 8%)
  );
}

.player-artwork-loading {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  background: rgb(0 0 0 / 0.36);
  backdrop-filter: blur(2px);
}

/* 三柱律动条 */
.player-eq {
  display: inline-flex;
  align-items: flex-end;
  gap: 2px;
  height: 11px;
}

.player-eq i {
  display: block;
  width: 2.5px;
  height: 3.5px;
  border-radius: 9999px;
  background: currentColor;
  transition: height 0.2s ease;
}

.player-eq.is-sm {
  height: 10px;
  gap: 1.5px;
}

.player-eq.is-sm i {
  width: 2px;
  background: var(--primary);
}

.player-eq.is-light.is-active i,
.player-eq.is-light i {
  background: #ffffff;
}

.player-eq.is-active i {
  background: var(--primary);
  animation: player-eq-bounce 0.9s ease-in-out infinite;
}

.player-eq.is-active i:nth-child(2) {
  animation-delay: 0.22s;
}

.player-eq.is-active i:nth-child(3) {
  animation-delay: 0.44s;
}

@keyframes player-eq-bounce {
  0%, 100% { height: 3px; }
  50% { height: 11px; }
}

/* 可拖拽进度条 */
.player-scrub {
  position: relative;
  display: flex;
  align-items: center;
  height: 18px;
  cursor: pointer;
  touch-action: none;
  outline: none;
}

.player-scrub-track {
  position: relative;
  width: 100%;
  height: 4px;
  overflow: hidden;
  border-radius: 9999px;
  background: color-mix(in oklab, var(--muted-foreground) 18%, transparent);
  transition: height 0.16s ease;
}

.player-scrub:hover .player-scrub-track,
.player-scrub.is-scrubbing .player-scrub-track {
  height: 6px;
}

.player-scrub-buffered {
  position: absolute;
  top: 0;
  bottom: 0;
  left: 0;
  border-radius: 9999px;
  background: color-mix(in oklab, var(--muted-foreground) 26%, transparent);
  transition: width 0.25s linear;
}

.player-scrub-fill {
  position: absolute;
  top: 0;
  bottom: 0;
  left: 0;
  border-radius: 9999px;
  background: linear-gradient(90deg, color-mix(in oklab, var(--primary) 88%, #ff8a65), var(--primary));
}

.player-scrub-thumb {
  position: absolute;
  top: 50%;
  width: 11px;
  height: 11px;
  border-radius: 9999px;
  background: #ffffff;
  border: 2px solid var(--primary);
  box-shadow: 0 2px 8px rgb(0 0 0 / 0.18);
  transform: translate(-50%, -50%) scale(0);
  transition: transform 0.16s cubic-bezier(0.22, 1, 0.36, 1);
  pointer-events: none;
}

.player-scrub:hover .player-scrub-thumb,
.player-scrub.is-scrubbing .player-scrub-thumb,
.player-scrub:focus-visible .player-scrub-thumb {
  transform: translate(-50%, -50%) scale(1);
}

/* 控制按钮 */
.player-icon-btn {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  height: 26px;
  padding: 0 6px;
  cursor: pointer;
  color: var(--muted-foreground);
  background: transparent;
  border: none;
  border-radius: 9999px;
  transition: color 0.15s ease, background-color 0.15s ease;
}

.player-icon-btn:hover,
.player-icon-btn.is-active {
  color: var(--primary);
  background: color-mix(in oklab, var(--primary) 10%, transparent);
}

.player-ctrl {
  display: grid;
  width: 34px;
  height: 34px;
  cursor: pointer;
  place-items: center;
  color: var(--foreground);
  background: color-mix(in oklab, var(--muted) 88%, transparent);
  border: none;
  border-radius: 9999px;
  transition: transform 0.15s ease, color 0.15s ease, background-color 0.15s ease, box-shadow 0.2s ease;
}

.player-ctrl:hover {
  color: var(--primary);
  background: var(--accent);
}

.player-ctrl:active {
  transform: scale(0.94);
}

.player-ctrl.is-ghost {
  width: 30px;
  height: 30px;
  color: var(--muted-foreground);
  background: transparent;
}

.player-ctrl.is-ghost.is-active {
  color: var(--primary);
  background: color-mix(in oklab, var(--primary) 10%, transparent);
}

.player-ctrl.is-primary {
  width: 44px;
  height: 44px;
  color: var(--primary-foreground);
  background: linear-gradient(135deg, var(--primary), color-mix(in oklab, var(--primary) 82%, #ff7a6b));
  box-shadow: 0 8px 20px color-mix(in oklab, var(--primary) 34%, transparent);
}

.player-ctrl.is-primary:hover {
  color: var(--primary-foreground);
  transform: scale(1.04);
  box-shadow: 0 10px 24px color-mix(in oklab, var(--primary) 42%, transparent);
}

.player-volume-range {
  height: 4px;
  cursor: pointer;
  accent-color: var(--primary);
}

.player-input {
  width: 100%;
  padding: 0.42rem 0.7rem;
  font-size: 0.75rem;
  color: var(--foreground);
  background: var(--card);
  border: 1px solid var(--border);
  border-radius: 0.625rem;
  outline: none;
  transition: border-color 0.15s ease;
}

.player-input:focus {
  border-color: var(--primary);
}

.player-text-btn {
  cursor: pointer;
  padding: 0.28rem 0.75rem;
  font-size: 0.72rem;
  font-weight: 500;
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
  transition: opacity 0.24s cubic-bezier(0.22, 1, 0.36, 1), transform 0.24s cubic-bezier(0.22, 1, 0.36, 1);
}

.player-panel-enter-from,
.player-panel-leave-to {
  opacity: 0;
  transform: translateY(12px) scale(0.95);
}

.player-drawer-enter-active,
.player-drawer-leave-active {
  transition: opacity 0.2s ease, transform 0.2s ease;
}

.player-drawer-enter-from,
.player-drawer-leave-to {
  opacity: 0;
  transform: translateY(-4px);
}

@media (prefers-reduced-motion: reduce) {
  .player-fab-badge.has-cover,
  .player-eq.is-active i {
    animation: none;
  }

  .player-panel-enter-active,
  .player-panel-leave-active,
  .player-drawer-enter-active,
  .player-drawer-leave-active {
    transition: none;
  }
}
</style>

<style>
.dark .player-fab,
.dark .player-panel {
  box-shadow:
    inset 0 1px 0 rgb(255 255 255 / 0.08),
    0 20px 50px rgb(0 0 0 / 0.5);
}

.dark .player-ambient {
  opacity: 0.3;
}
</style>
