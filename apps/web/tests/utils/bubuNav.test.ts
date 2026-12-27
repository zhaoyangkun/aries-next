import { describe, expect, it } from 'vitest'
import { matchBubuNavIntent } from '../../app/utils/bubuNav'

describe('matchBubuNavIntent', () => {
  it('matches known site navigation intents', () => {
    expect(matchBubuNavIntent('打开我的阅读库')?.to).toBe('/library')
    expect(matchBubuNavIntent('怎么申请友链')?.to).toBe('/links')
    expect(matchBubuNavIntent('看看归档时间线')?.to).toBe('/archives')
    expect(matchBubuNavIntent('有没有专栏')?.to).toBe('/series')
    expect(matchBubuNavIntent('去看图库')?.to).toBe('/galleries')
  })

  it('returns null for normal questions or long prompts', () => {
    expect(matchBubuNavIntent('Rust async 怎么处理 panic')).toBeNull()
    expect(matchBubuNavIntent('')).toBeNull()
    expect(matchBubuNavIntent('帮我解释一下为什么阅读库和收藏在复杂场景里需要持久化到浏览器本地存储里面')).toBeNull()
  })
})
