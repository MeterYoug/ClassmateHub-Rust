import { readonly, ref } from 'vue'

export const DEFAULT_THEME = 'violet'
const STORAGE_KEY = 'classmatehub.theme'

export const themes = [
  {
    id: 'violet',
    label: '鸢尾电紫',
    swatch: '#5243E8',
    swatchSoft: '#F0EEFF',
    description: '清透冷白画布配电光紫主色与淡紫雾白侧栏',
  },
  {
    id: 'azure',
    label: '晴空天蓝',
    swatch: '#256FF4',
    swatchSoft: '#EAF3FF',
    description: '冰蓝透白画布配明快天蓝与柔和冰蓝表头',
  },
  {
    id: 'cobalt',
    label: '钴蓝极简',
    swatch: '#2563EB',
    swatchSoft: '#EEF4FF',
    description: '纯白侧栏配极净冷白画布与克制钴蓝指示线',
  },
  {
    id: 'emerald',
    label: '清翠松青',
    swatch: '#148263',
    swatchSoft: '#EAF7F2',
    description: '清新松青主色配薄荷雾白侧栏与清爽底面',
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
