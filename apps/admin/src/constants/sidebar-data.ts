import {
  ActivityIcon,
  BlocksIcon,
  BookOpenTextIcon,
  CompassIcon,
  DatabaseBackupIcon,
  FileTextIcon,
  FolderTreeIcon,
  GlobeIcon,
  HeartPulseIcon,
  ImageIcon,
  ImagePlusIcon,
  ImagesIcon,
  LayersIcon,
  LayoutDashboardIcon,
  LayoutGridIcon,
  LayoutPanelTopIcon,
  LibraryIcon,
  ListTodoIcon,
  MailCheckIcon,
  MailIcon,
  MessageSquareTextIcon,
  MessagesSquareIcon,
  NotebookPenIcon,
  PaletteIcon,
  ScrollTextIcon,
  SendIcon,
  SettingsIcon,
  Share2Icon,
  ShieldCheckIcon,
  SlidersHorizontalIcon,
  SparklesIcon,
  SquareTerminalIcon,
  TagIcon,
  UserRoundIcon,
  WebhookIcon,
} from '@lucide/vue'

import type { NavGroup, NavItem } from '@/components/app-sidebar/types'

type SidebarLink = Extract<NavItem, { url: string }>

// 设置子导航：settings 壳（settings-aside）与侧边栏共用。
export const settingsNavItems: SidebarLink[] = [
  { title: '个人资料', url: '/settings/', icon: UserRoundIcon, permission: 'profile:manage' },
  { title: '安全与令牌', url: '/settings/security', icon: ShieldCheckIcon, permission: 'profile:manage' },
  { title: '外观', url: '/settings/appearance', icon: PaletteIcon, permission: 'profile:manage' },
  { title: '站点设置', url: '/settings/site', icon: SlidersHorizontalIcon, permission: 'settings:manage' },
  { title: '媒体处理', url: '/settings/media', icon: ImagePlusIcon, permission: 'settings:manage' },
  { title: '邮件设置', url: '/settings/email', icon: MailIcon, permission: 'settings:manage' },
  { title: '邮件投递', url: '/settings/deliveries', icon: SendIcon, permission: 'settings:manage' },
  { title: '邮件订阅', url: '/settings/subscriptions', icon: MailCheckIcon, permission: 'settings:manage' },
  { title: '第三方集成', url: '/settings/integrations', icon: BlocksIcon, permission: 'settings:manage' },
  { title: 'Webhooks', url: '/settings/webhooks', icon: WebhookIcon, permission: 'settings:manage' },
  { title: '社交链接', url: '/settings/social', icon: Share2Icon, permission: 'settings:manage' },
  { title: 'AI 设置', url: '/settings/ai', icon: SparklesIcon, permission: 'settings:manage' },
]

// 主导航：permission 控制可见性（后端仍以 Permission Guard 为准）。
// 分组参考旧版 Aries 后台（d2-admin）侧边栏：内容 / 外观 / 互动 / 系统。
export const navData: NavGroup[] = [
  {
    title: '工作台',
    items: [
      { title: '概览', url: '/dashboard', icon: LayoutDashboardIcon, permission: 'dashboard:view' },
    ],
  },
  {
    title: '内容',
    items: [
      {
        title: '文章管理',
        icon: BookOpenTextIcon,
        permission: 'content:manage',
        items: [
          { title: '全部文章', url: '/articles', icon: FileTextIcon, permission: 'content:manage' },
          { title: '专栏系列', url: '/series', icon: LibraryIcon, permission: 'content:manage' },
          { title: '文章分类', url: '/categories', icon: FolderTreeIcon, permission: 'content:manage' },
          { title: '标签', url: '/tags', icon: TagIcon, permission: 'content:manage' },
        ],
      },
      { title: '内容健康', url: '/content-health', icon: HeartPulseIcon, permission: 'content:manage' },
      { title: '页面', url: '/pages', icon: LayoutPanelTopIcon, permission: 'content:manage' },
      { title: '日志', url: '/journals', icon: NotebookPenIcon, permission: 'content:manage' },
      { title: '媒体库', url: '/media', icon: ImageIcon, permission: 'content:manage' },
      {
        title: '外观与展示',
        icon: LayersIcon,
        items: [
          { title: '首页策划', url: '/homepage', icon: LayoutGridIcon, permission: 'content:manage' },
          { title: '导航菜单', url: '/navigation', icon: CompassIcon, permission: 'content:manage' },
          { title: '图库', url: '/galleries', icon: ImagesIcon, permission: 'content:manage' },
        ],
      },
      {
        title: '互动',
        icon: MessagesSquareIcon,
        items: [
          { title: '评论', url: '/comments', icon: MessageSquareTextIcon, permission: 'comments:moderate' },
          { title: '友情链接', url: '/links', icon: GlobeIcon, permission: 'content:manage' },
        ],
      },
    ],
  },
  {
    title: '系统',
    items: [
      { title: '任务中心', url: '/jobs', icon: ListTodoIcon, permission: 'dashboard:view' },
      { title: '审计日志', url: '/audit-logs', icon: ScrollTextIcon, permission: 'settings:manage' },
      { title: '运行日志', url: '/logs', icon: SquareTerminalIcon, permission: 'settings:manage' },
      { title: '系统监控', url: '/system', icon: ActivityIcon, permission: 'settings:manage' },
      { title: '整站备份', url: '/system/backups', icon: DatabaseBackupIcon, permission: 'settings:manage' },
      { title: '设置', items: settingsNavItems, icon: SettingsIcon, permission: 'profile:manage' },
    ],
  },
]
