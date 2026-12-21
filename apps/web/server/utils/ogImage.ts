// Dynamic 1200x630 PNG Open Graph card renderer powered by Satori + resvg-wasm (zero native modules).
import { existsSync } from 'node:fs'
import { readFile } from 'node:fs/promises'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import satori, { type Font } from 'satori'
import { initWasm, Resvg } from '@resvg/resvg-wasm'
import { parseFontfaceIndex, selectFontSubsets, truncateCodePoints, type FontSubsetEntry } from './ogFonts'

export interface OgCardPayload {
  title: string
  summary?: string | null
  siteName: string
  category?: string | null
  authorName?: string | null
  dateText?: string | null
  host?: string | null
  locked?: boolean
}

const OG_WIDTH = 1200
const OG_HEIGHT = 630
const MAX_CACHE_ENTRIES = 100

let wasmReady: Promise<void> | null = null
const fontIndexCache = new Map<'400' | '700', FontSubsetEntry[]>()
const fontBufferCache = new Map<string, ArrayBuffer>()
const pngCache = new Map<string, Uint8Array>()

function resolveExistingPath(candidates: string[], label: string): string {
  for (const candidate of candidates) {
    if (existsSync(candidate)) return candidate
  }
  throw new Error(`OG asset not found: ${label}`)
}

function ogAssetCandidates(relativeFromOgRoot: string, devRelativeFromPackage: string): string[] {
  const moduleDir = fileURLToPath(new URL('.', import.meta.url))
  const cwd = process.cwd()
  return [
    // Production Nitro output launched from /app (Docker) or apps/web
    resolve(cwd, '.output/server/og-assets', relativeFromOgRoot),
    // Production Nitro output resolved relative to compiled route/util chunks
    resolve(moduleDir, '../../og-assets', relativeFromOgRoot),
    resolve(moduleDir, '../og-assets', relativeFromOgRoot),
    // Local dev server launched from apps/web or workspace root
    resolve(cwd, 'node_modules', devRelativeFromPackage),
    resolve(cwd, 'apps/web/node_modules', devRelativeFromPackage),
  ]
}

function toArrayBuffer(buffer: Buffer): ArrayBuffer {
  return buffer.buffer.slice(buffer.byteOffset, buffer.byteOffset + buffer.byteLength) as ArrayBuffer
}

async function ensureWasm(): Promise<void> {
  if (!wasmReady) {
    wasmReady = (async () => {
      const wasmPath = resolveExistingPath(
        ogAssetCandidates('index_bg.wasm', '@resvg/resvg-wasm/index_bg.wasm'),
        'index_bg.wasm',
      )
      const wasm = await readFile(wasmPath)
      await initWasm(toArrayBuffer(wasm))
    })().catch((err) => {
      // Clear memoized failure so a transient asset error does not poison the process forever.
      wasmReady = null
      throw err
    })
  }
  return wasmReady
}

async function loadFontIndex(weight: '400' | '700'): Promise<FontSubsetEntry[]> {
  const cached = fontIndexCache.get(weight)
  if (cached) return cached
  const cssPath = resolveExistingPath(
    ogAssetCandidates(`fonts/${weight}.css`, `@fontsource/noto-sans-sc/${weight}.css`),
    `${weight}.css`,
  )
  const css = await readFile(cssPath, 'utf8')
  const parsed = parseFontfaceIndex(css)
  fontIndexCache.set(weight, parsed)
  return parsed
}

interface LoadedFontGroup {
  fonts: Font[]
  family: string
}

async function loadFontsForText(text: string, weight: 400 | 700): Promise<LoadedFontGroup> {
  const weightKey = weight === 700 ? '700' : '400'
  const index = await loadFontIndex(weightKey)
  const files = selectFontSubsets(index, text)

  const loaded = await Promise.all(
    files.map(async (file, idx): Promise<Font | null> => {
      let data = fontBufferCache.get(file)
      if (!data) {
        try {
          const filePath = resolveExistingPath(
            ogAssetCandidates(`fonts/files/${file}`, `@fontsource/noto-sans-sc/files/${file}`),
            file,
          )
          data = toArrayBuffer(await readFile(filePath))
          fontBufferCache.set(file, data)
        }
        catch {
          return null
        }
      }
      // Satori does not merge unicode-range subsets that share one `name`; register each subset uniquely
      // and pass them as a comma-separated CSS `fontFamily` fallback chain.
      return {
        name: `OG_${weightKey}_${idx}`,
        data,
        weight,
        style: 'normal',
      }
    }),
  )
  const fonts = loaded.filter((item): item is Font => item !== null)
  return {
    fonts,
    family: fonts.map(font => font.name).join(', '),
  }
}

function getCachedPng(key: string): Uint8Array | undefined {
  const hit = pngCache.get(key)
  if (!hit) return undefined
  // Refresh insertion order for basic LRU eviction.
  pngCache.delete(key)
  pngCache.set(key, hit)
  return hit
}

function setCachedPng(key: string, png: Uint8Array) {
  if (pngCache.size >= MAX_CACHE_ENTRIES) {
    const oldest = pngCache.keys().next().value
    if (oldest !== undefined) pngCache.delete(oldest)
  }
  pngCache.set(key, png)
}

/**
 * Renders a branded Open Graph PNG image (`1200x630`) with subsetted Noto Sans SC fonts
 * and caches the result under `cacheKey` in a bounded in-memory LRU map.
 */
export async function renderOgImagePng(cacheKey: string, payload: OgCardPayload): Promise<Uint8Array> {
  const cached = getCachedPng(cacheKey)
  if (cached) return cached

  await ensureWasm()

  const siteName = truncateCodePoints(payload.siteName || 'Aries', 28)
  const title = truncateCodePoints(payload.title || siteName, 56)
  const summary = payload.locked || !payload.summary
    ? (payload.locked ? '受密码保护的文章 · 访问站点解锁全文' : '')
    : truncateCodePoints(payload.summary, 96)
  const category = payload.category ? truncateCodePoints(payload.category, 16) : ''
  const authorName = payload.authorName ? truncateCodePoints(payload.authorName, 24) : siteName
  const dateText = payload.dateText ? truncateCodePoints(payload.dateText, 24) : ''
  const host = payload.host ? truncateCodePoints(payload.host, 40) : ''

  const boldText = `${siteName}${title}${category}·`
  const regularText = `${summary}${authorName}${dateText}${host} ·/`
  const [boldGroup, regularGroup] = await Promise.all([
    loadFontsForText(boldText, 700),
    loadFontsForText(regularText, 400),
  ])

  const titleLength = Array.from(title).length
  const titleSize = titleLength > 34 ? 42 : titleLength > 20 ? 48 : 56

  const footerMeta = [authorName, dateText].filter(Boolean).join('  ·  ')

  // Satori uses Yoga flexbox layout; keep outer dimensions exact and let the inner panel fill via `flex: 1`.
  const svg = await satori(
    {
      type: 'div',
      props: {
        style: {
          width: `${OG_WIDTH}px`,
          height: `${OG_HEIGHT}px`,
          display: 'flex',
          boxSizing: 'border-box',
          padding: '44px',
          backgroundColor: '#14161c',
          backgroundImage:
            'radial-gradient(circle at 86% 18%, rgba(241, 64, 75, 0.24) 0%, rgba(241, 64, 75, 0) 46%), radial-gradient(circle at 12% 88%, rgba(96, 128, 190, 0.16) 0%, rgba(96, 128, 190, 0) 42%)',
          fontFamily: boldGroup.family || regularGroup.family,
          color: '#f5f6f8',
        },
        children: {
          type: 'div',
          props: {
            style: {
              flex: 1,
              display: 'flex',
              boxSizing: 'border-box',
              flexDirection: 'column',
              justifyContent: 'space-between',
              borderRadius: '28px',
              border: '1px solid rgba(255, 255, 255, 0.12)',
              backgroundColor: 'rgba(26, 29, 37, 0.78)',
              padding: '48px 56px',
            },
            children: [
              // Top bar: brand mark & optional category badge.
              {
                type: 'div',
                props: {
                  style: {
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    width: '100%',
                  },
                  children: [
                    {
                      type: 'div',
                      props: {
                        style: {
                          display: 'flex',
                          alignItems: 'center',
                          gap: '14px',
                        },
                        children: [
                          {
                            type: 'div',
                            props: {
                              style: {
                                width: '14px',
                                height: '14px',
                                borderRadius: '9999px',
                                backgroundColor: '#f1404b',
                              },
                            },
                          },
                          {
                            type: 'span',
                            props: {
                              style: {
                                fontFamily: boldGroup.family,
                                fontSize: '26px',
                                fontWeight: 700,
                                color: '#e6e8ee',
                              },
                              children: siteName,
                            },
                          },
                        ],
                      },
                    },
                    ...(category
                      ? [{
                          type: 'div',
                          props: {
                            style: {
                              display: 'flex',
                              borderRadius: '9999px',
                              border: '1px solid rgba(241, 64, 75, 0.42)',
                              backgroundColor: 'rgba(241, 64, 75, 0.14)',
                              padding: '8px 20px',
                              fontFamily: boldGroup.family,
                              fontSize: '20px',
                              fontWeight: 700,
                              color: '#ff858d',
                            },
                            children: category,
                          },
                        }]
                      : []),
                  ],
                },
              },
              // Center block: article title + concise summary.
              {
                type: 'div',
                props: {
                  style: {
                    display: 'flex',
                    flexDirection: 'column',
                    width: '100%',
                    gap: '20px',
                  },
                  children: [
                    {
                      type: 'div',
                      props: {
                        style: {
                          fontFamily: boldGroup.family,
                          fontSize: `${titleSize}px`,
                          fontWeight: 700,
                          lineHeight: 1.3,
                          color: '#ffffff',
                        },
                        children: title,
                      },
                    },
                    ...(summary
                      ? [{
                          type: 'div',
                          props: {
                            style: {
                              fontFamily: regularGroup.family,
                              fontSize: '24px',
                              fontWeight: 400,
                              lineHeight: 1.55,
                              color: '#b0b5c0',
                            },
                            children: summary,
                          },
                        }]
                      : []),
                  ],
                },
              },
              // Bottom bar: author/date + site host.
              {
                type: 'div',
                props: {
                  style: {
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    width: '100%',
                    borderTop: '1px solid rgba(255, 255, 255, 0.10)',
                    paddingTop: '24px',
                    fontFamily: regularGroup.family,
                    fontSize: '21px',
                    fontWeight: 400,
                    color: '#9aa0ad',
                  },
                  children: [
                    { type: 'span', props: { children: footerMeta } },
                    {
                      type: 'span',
                      props: {
                        style: { color: '#7e8594' },
                        children: host,
                      },
                    },
                  ],
                },
              },
            ],
          },
        },
      },
    } as never,
    {
      width: OG_WIDTH,
      height: OG_HEIGHT,
      fonts: [...boldGroup.fonts, ...regularGroup.fonts],
    },
  )

  const resvg = new Resvg(svg, { fitTo: { mode: 'width', value: OG_WIDTH } })
  const png = resvg.render().asPng()
  setCachedPng(cacheKey, png)
  return png
}
