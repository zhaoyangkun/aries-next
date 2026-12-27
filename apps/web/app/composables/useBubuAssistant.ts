/** 右下角「布布」AI 导航助手的共享状态（支持跨组件唤起与预设问题）。 */
export function useBubuAssistant() {
  const open = useState<boolean>('bubu-assistant-open', () => false)
  const pendingQuestion = useState<string>('bubu-assistant-pending-q', () => '')

  function show(question?: string) {
    if (question?.trim()) pendingQuestion.value = question.trim()
    open.value = true
  }

  function hide() {
    open.value = false
  }

  function toggle() {
    open.value = !open.value
  }

  function consumePendingQuestion(): string {
    const q = pendingQuestion.value
    pendingQuestion.value = ''
    return q
  }

  return { open, pendingQuestion, show, hide, toggle, consumePendingQuestion }
}
