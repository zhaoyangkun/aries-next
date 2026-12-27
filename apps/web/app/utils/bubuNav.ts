export interface BubuNavMatch {
  label: string
  to: string
  reply: string
}

const NAV_RULES: Array<{ keywords: string[], match: BubuNavMatch }> = [
  {
    keywords: ['阅读库', '收藏', '书签', '继续阅读', '历史'],
    match: {
      label: '打开我的阅读库',
      to: '/library',
      reply: '帮你找到啦，本地收藏和阅读进度都在「我的阅读库」里～',
    },
  },
  {
    keywords: ['专栏', '系列', '合集'],
    match: {
      label: '浏览专栏',
      to: '/series',
      reply: '这里按主题整理了系列文章，点下面就能直达专栏页。',
    },
  },
  {
    keywords: ['分类', '栏目'],
    match: {
      label: '查看分类',
      to: '/categories',
      reply: '按分类逛文章最省心，点这里直达分类页。',
    },
  },
  {
    keywords: ['标签', 'tag'],
    match: {
      label: '查看标签云',
      to: '/tags',
      reply: '想按关键词标签找文章？点这里前往标签页。',
    },
  },
  {
    keywords: ['归档', '时间线', '年度'],
    match: {
      label: '打开归档',
      to: '/archives',
      reply: '所有文章按年月排好了，去归档页慢慢翻吧。',
    },
  },
  {
    keywords: ['友链', '友情链接', '交换', '申请'],
    match: {
      label: '前往友链',
      to: '/links',
      reply: '友链列表和互换申请入口都在这里～',
    },
  },
  {
    keywords: ['日志', '说说', '动态', '碎碎念'],
    match: {
      label: '查看日志',
      to: '/journals',
      reply: '短动态和碎碎念都在日志页里记录着。',
    },
  },
  {
    keywords: ['图库', '相册', '图片', '摄影', '照片'],
    match: {
      label: '浏览图库',
      to: '/galleries',
      reply: '去图库看看照片和相册吧！',
    },
  },
  {
    keywords: ['关于', '博主', '作者', '联系'],
    match: {
      label: '关于本站',
      to: '/about',
      reply: '想认识一下博主？点下面去「关于」页面看看。',
    },
  },
]

/** 根据用户输入匹配站内快捷导航（纯本地、零延迟）。 */
export function matchBubuNavIntent(input: string): BubuNavMatch | null {
  const normalized = input.trim().toLowerCase()
  if (!normalized || normalized.length > 24) return null
  for (const rule of NAV_RULES) {
    if (rule.keywords.some(keyword => normalized.includes(keyword))) {
      return rule.match
    }
  }
  return null
}
