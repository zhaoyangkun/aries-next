import { describe, expect, it } from 'vitest'
import { resolveFormError, resolveFormErrorCode } from '../../app/utils/formErrors'

describe('resolveFormError', () => {
  it('将常见人机验证与反垃圾错误码映射为中文提示', () => {
    expect(resolveFormErrorCode('CAPTCHA_REQUIRED')).toBe('请先完成人机验证')
    expect(resolveFormErrorCode('CAPTCHA_REUSED')).toBe('人机验证已失效，请重新验证后再试')
    expect(resolveFormErrorCode('SUBMIT_TOO_FAST')).toBe('提交过快，请稍等片刻后重试')
    expect(resolveFormErrorCode('COMMENT_REJECTED_AS_SPAM')).toBe('评论疑似垃圾广告，已被拦截')
    expect(resolveFormErrorCode('LINK_DUPLICATE')).toBe('该站点已提交或已收录，请勿重复申请')
  })

  it('从统一 $fetch 错误体解析 error.code 与兜底文案', () => {
    expect(
      resolveFormError({ data: { error: { code: 'CAPTCHA_EXPIRED', message: 'Expired' } } }),
    ).toBe('人机验证已过期，请重新验证')
    expect(
      resolveFormError({ data: { error: { code: 'UNKNOWN_CODE', message: 'Server says hi' } } }),
    ).toBe('Server says hi')
    expect(resolveFormError(new Error('network'), '默认失败文案')).toBe('默认失败文案')
  })
})
