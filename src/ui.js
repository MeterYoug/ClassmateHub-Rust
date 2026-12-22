import { ElMessage, ElMessageBox } from 'element-plus'
import { localizeMessage } from './i18n.js'

export function formatError(error) {
  if (!error) return localizeMessage('操作失败')
  return localizeMessage(typeof error === 'string' ? error : (error.message ?? String(error)))
}

export function notifySuccess(message) {
  ElMessage.success({ message: localizeMessage(message), duration: 2600, grouping: true })
}

export function notifyError(error) {
  ElMessage.error({ message: formatError(error), duration: 4500, showClose: true, grouping: true })
}

export function notifyWarning(message) {
  ElMessage.warning({ message: localizeMessage(message), duration: 3600, showClose: true, grouping: true })
}

export function notifyInfo(message) {
  ElMessage.info({ message: localizeMessage(message), duration: 2800, grouping: true })
}

export function formatLocalTime(value) {
  if (!value) return ''
  const raw = String(value).trim()
  const sqliteUtc = /^(\d{4})-(\d{2})-(\d{2})[ T](\d{2}):(\d{2})(?::(\d{2}))?$/.exec(raw)
  let date
  if (sqliteUtc) {
    const [, y, m, d, hh, mm, ss = '0'] = sqliteUtc
    date = new Date(Date.UTC(Number(y), Number(m) - 1, Number(d), Number(hh), Number(mm), Number(ss)))
  } else {
    date = new Date(raw)
  }
  if (!Number.isFinite(date.getTime())) return raw.replace('T', ' ').slice(0, 16)
  const pad = n => String(n).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`
}

export async function confirmAction(message, options = {}) {
  const {
    title = '操作确认',
    confirmText = '确定',
    cancelText = '取消',
    type = 'warning',
    danger = false,
  } = options
  try {
    await ElMessageBox.confirm(localizeMessage(message), localizeMessage(title), {
      confirmButtonText: localizeMessage(confirmText),
      cancelButtonText: localizeMessage(cancelText),
      type,
      confirmButtonClass: danger ? 'el-button--danger' : '',
      closeOnClickModal: false,
      distinguishCancelAndClose: true,
    })
    return true
  } catch {
    return false
  }
}
