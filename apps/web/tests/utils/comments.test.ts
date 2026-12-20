import { describe, expect, it } from 'vitest'
import type { PublicComment } from '@aries/api-client'
import {
  insertMarkdownSnippet,
  parseCommentAnchorId,
  pruneApprovedPendingPreviews,
} from '../../app/utils/comments'

function makeComment(id: number, children: PublicComment[] = []): PublicComment {
  return {
    id,
    parent_id: null,
    reply_to_nickname: null,
    nickname: `User ${id}`,
    avatar_url: null,
    website: null,
    content_html: `<p>Comment ${id}</p>`,
    is_admin: false,
    is_pinned: false,
    like_count: 0,
    created_at: '2026-12-20T02:00:00Z',
    children,
  }
}

describe('parseCommentAnchorId', () => {
  it('解析合法的 #comment-{id} 锚点', () => {
    expect(parseCommentAnchorId('#comment-42')).toBe(42)
    expect(parseCommentAnchorId('  #comment-1  ')).toBe(1)
  })

  it('非法或空 hash 返回 null', () => {
    expect(parseCommentAnchorId('')).toBeNull()
    expect(parseCommentAnchorId(undefined)).toBeNull()
    expect(parseCommentAnchorId('#comment-0')).toBeNull()
    expect(parseCommentAnchorId('#section-1')).toBeNull()
    expect(parseCommentAnchorId('#comment-abc')).toBeNull()
  })
})

describe('insertMarkdownSnippet', () => {
  it('用选中文字包裹加粗/斜体/行内代码语法', () => {
    const bold = insertMarkdownSnippet('hello world', 6, 11, 'bold')
    expect(bold.text).toBe('hello **world**')
    expect(bold.text.slice(bold.selectionStart, bold.selectionEnd)).toBe('world')

    const italic = insertMarkdownSnippet('hello world', 0, 5, 'italic')
    expect(italic.text).toBe('*hello* world')

    const code = insertMarkdownSnippet('run cargo test', 4, 14, 'code')
    expect(code.text).toBe('run `cargo test`')
  })

  it('无选区时插入默认占位文本并选中占位内容', () => {
    const link = insertMarkdownSnippet('', 0, 0, 'link')
    expect(link.text).toBe('[链接文字](https://)')
    expect(link.text.slice(link.selectionStart, link.selectionEnd)).toBe('https://')

    const quote = insertMarkdownSnippet('第一行', 3, 3, 'quote')
    expect(quote.text).toBe('第一行\n> 引用内容')
  })

  it('多行引用为每行添加 > 前缀', () => {
    const quote = insertMarkdownSnippet('a\nb', 0, 3, 'quote')
    expect(quote.text).toBe('> a\n> b')
  })

  it('代码块在非行首插入时自动补换行', () => {
    const block = insertMarkdownSnippet('示例：', 3, 3, 'codeblock')
    expect(block.text).toBe('示例：\n```\ncode\n```')
  })
})

describe('pruneApprovedPendingPreviews', () => {
  it('剔除已出现在公开根评论或子回复中的预览项', () => {
    const previews = [makeComment(10), makeComment(11), makeComment(12)]
    const approved = [makeComment(10, [makeComment(12)])]
    const remaining = pruneApprovedPendingPreviews(previews, approved)
    expect(remaining.map(item => item.id)).toEqual([11])
  })
})
