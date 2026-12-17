import { readonly, ref } from 'vue'

export const DEFAULT_THEME = 'violet'
const STORAGE_KEY = 'classmatehub.theme'

export const themes = [
  {
    id: 'violet',
    label: '鸢尾电紫',
    swatch: '#5243E8',
    swatchSoft: '#F0EEFF',
    description: '清透淡紫雾画布配鸢尾电紫主色与淡紫侧栏',
  },
  {
    id: 'sky',
    label: '晴空天蓝',
    swatch: '#0273B0',
    swatchSoft: '#E6F4FE',
    description: '清透冰蓝净白画布配晴空天蓝主色与轻雾蓝侧栏',
  },
  {
    id: 'azure',
    label: '晨雾书纸',
    swatch: '#1D5FD6',
    swatchSoft: '#EFE7DA',
    description: '温润象牙纸白画布配普鲁士蓝墨水与柔和暖雾侧栏',
  },
  {
    id: 'cobalt',
    label: '极简石墨',
    swatch: '#1E293B',
    swatchSoft: '#EFF1F5',
    description: '纯粹冷灰白画布配碳墨石墨主色与克制秩序感',
  },
  {
    id: 'emerald',
    label: '松雾青瓷',
    swatch: '#117659',
    swatchSoft: '#EAF5F0',
    description: '清润薄荷雾白侧栏配沉稳松针青主色与舒缓底面',
  },
]

const themeIds = new Set(themes.map(item => item.id))

function readStoredTheme() {
  try {
    const saved = globalThis.window?.localStorage?.getItem(STORAGE_KEY)
    if (saved && themeIds.has(saved)) return saved
  } catch {
    // Ignore storage restriction errors in sandboxed/test contexts.
  }
  return DEFAULT_THEME
}

function applyThemeToDocument(themeId) {
  const root = globalThis.document?.documentElement
  if (root && typeof root.setAttribute === 'function') {
    root.setAttribute('data-theme', themeId)
  } else if (root && root.dataset) {
    root.dataset.theme = themeId
  }
}

const current = ref(readStoredTheme())
export const activeTheme = readonly(current)

export function initTheme() {
  const resolved = readStoredTheme()
  current.value = resolved
  applyThemeToDocument(resolved)
  return resolved
}

export function setTheme(themeId) {
  if (!themeIds.has(themeId)) return false
  current.value = themeId
  applyThemeToDocument(themeId)
  try {
    globalThis.window?.localStorage?.setItem(STORAGE_KEY, themeId)
  } catch {
    // Theme still applies in memory for the current session.
  }
  return true
}

export function currentThemeMeta() {
  return themes.find(item => item.id === current.value) ?? themes[0]
}

applyThemeToDocument(current.value)
