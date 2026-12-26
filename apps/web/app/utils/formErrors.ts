/** 公开表单错误码中文映射：统一处理 Captcha、限流、反垃圾规则及业务校验错误。 */
const ERROR_MESSAGES: Record<string, string> = {
  CAPTCHA_REQUIRED: '请先完成人机验证',
  CAPTCHA_INVALID: '人机验证未通过，请重新验证',
  CAPTCHA_EXPIRED: '人机验证已过期，请重新验证',
  CAPTCHA_REUSED: '人机验证已失效，请重新验证后再试',
  CAPTCHA_FAILED: '人机验证服务暂不可用，请稍后再试',
  SUBMIT_TOO_FAST: '提交过快，请稍等片刻后重试',
  CONTENT_REJECTED: '内容触发反垃圾规则，请检查链接或敏感词后重试',
  COMMENT_REJECTED_AS_SPAM: '评论疑似垃圾广告，已被拦截',
  COMMENTS_CLOSED: '评论已关闭',
  RATE_LIMITED: '提交太频繁，请稍后再试',
  COMMENT_DUPLICATE: '相同内容已提交过，请勿重复发送',
  LINK_DUPLICATE: '该站点已提交或已收录，请勿重复申请',
  INVALID_LINK_URL: 'URL 格式不合法，仅支持 http/https 链接',
  INVALID_LINK_TITLE: '站点名称长度须为 1–100 个字符',
  INVALID_EMAIL: '邮箱格式不正确',
  INVALID_SUBSCRIPTION_EMAIL: '邮箱格式不正确',
  INVALID_COMMENT_AUTHOR_NAME: '昵称长度须为 1–60 个字符',
  INVALID_COMMENT_EMAIL: '邮箱格式不正确',
  INVALID_COMMENT_URL: '网址仅支持 http/https 链接',
  INVALID_COMMENT_CONTENT: '评论内容长度须为 1–2000 个字符',
  INVALID_ARTICLE_PASSWORD: '密码错误，请重试',
}

/** 按错误码与服务端文案解析面向访客的提示。 */
export function resolveFormErrorCode(
  code?: string,
  serverMessage?: string,
  fallback = '提交失败，请稍后重试',
): string {
  if (code && ERROR_MESSAGES[code]) return ERROR_MESSAGES[code]
  return serverMessage || fallback
}

/** 解析 `$fetch` 抛出的统一 `{"error": {"code", "message"}}` 响应体。 */
export function resolveFormError(error: unknown, fallback = '提交失败，请稍后重试'): string {
  const data = (error as { data?: { error?: { code?: string, message?: string } } })?.data?.error
  return resolveFormErrorCode(data?.code, data?.message, fallback)
}
