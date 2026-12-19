const LOCAL_DATETIME_RE = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2}))?$/
const HAS_TIMEZONE_RE = /(?:Z|[+-]\d{2}:\d{2})$/i

/**
 * 将 `datetime-local` 的本地时间值（`YYYY-MM-DDTHH:mm` 或 `YYYY-MM-DDTHH:mm:ss`）
 * 按浏览器当前时区准确转换为 UTC RFC 3339 字符串；若已包含时区后缀则原样返回。
 */
export function toRfc3339(value: string): string | undefined {
  const trimmed = value.trim()
  if (!trimmed)
    return undefined
  if (HAS_TIMEZONE_RE.test(trimmed))
    return trimmed
  const match = LOCAL_DATETIME_RE.exec(trimmed)
  if (!match)
    return undefined
  const [, year, month, day, hour, minute, second = '00'] = match
  const date = new Date(
    Number(year),
    Number(month) - 1,
    Number(day),
    Number(hour),
    Number(minute),
    Number(second),
  )
  if (Number.isNaN(date.getTime()))
    return undefined
  return date.toISOString().replace('.000Z', 'Z')
}

/**
 * 将 RFC 3339 时间字符串转为 `datetime-local` 可用的本地时间格式（`YYYY-MM-DDTHH:mm:ss`）。
 */
export function rfc3339ToLocalInput(value: string): string {
  const date = new Date(value)
  if (Number.isNaN(date.getTime()))
    return ''
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`
}
