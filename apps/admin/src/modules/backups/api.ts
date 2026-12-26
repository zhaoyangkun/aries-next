import type { BackupResponse } from '@aries/api-client'
import { api } from '@/shared/api/client'

export type SiteBackup = BackupResponse

/** Owner 整站备份 API。 */
export const backupsApi = {
  /** 列出备份元数据。 */
  async list() {
    const { data } = await api.get<SiteBackup[]>('/api/admin/backups')
    return data
  },
  /** 创建异步备份任务。 */
  async create() {
    const { data } = await api.post<SiteBackup>('/api/admin/backups')
    return data
  },
  /** 删除 Ready/Failed 备份。 */
  async remove(id: number) {
    await api.delete(`/api/admin/backups/${id}`)
  },
  /** 构造需要 Session Cookie 的备份下载地址。 */
  downloadUrl(id: number) {
    return `/api/admin/backups/${id}/download`
  },
}
