import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import { test } from 'node:test'
import { setImmediate } from 'node:timers/promises'
import { createRenderer, h, nextTick, provide, reactive, ref, toRaw } from 'vue'
import { compileScript, compileTemplate, parse } from 'vue/compiler-sfc'
import { ElMessage, ElMessageBox } from 'element-plus'
import { clearMocks, mockIPC, mockWindows } from '@tauri-apps/api/mocks'
import { emit } from '@tauri-apps/api/event'
import { renderExamRoom, renderPlan } from '../src/planExport.js'
import { elementLocale, languages, locale, localizeMessage, setLocale, t as translate } from '../src/i18n.js'
import { subjectLabel } from '../src/classOptions.js'

// Exercise the component setup and IPC payloads without opening a desktop window.
registerHooks({
  load(url, context, next) {
    const rendered = url.endsWith('.vue?render')
    if (!url.endsWith('.vue') && !rendered) return next(url, context)
    const file = new URL(url)
    const { descriptor } = parse(readFileSync(file, 'utf8'), { filename: file.pathname })
    if (rendered) {
      const script = compileScript(descriptor, { id: file.pathname, genDefaultAs: 'component' })
      const template = compileTemplate({
        id: file.pathname, filename: file.pathname, source: descriptor.template.content,
        compilerOptions: { bindingMetadata: script.bindings },
      })
      assert.deepEqual(template.errors, [])
      const source = `${script.content}\n${template.code}\ncomponent.render = render\nexport default component`
      return { format: 'module', source, shortCircuit: true }
    }
    return { format: 'module', source: compileScript(descriptor, { id: file.pathname }).content, shortCircuit: true }
  },
})
const { default: Scores } = await import('../src/Scores.vue')
const { default: Management } = await import('../src/Management.vue')
const { default: DataTools } = await import('../src/DataTools.vue')
const { default: Seating } = await import('../src/Seating.vue')
const { default: App } = await import('../src/App.vue')
const { default: LockScreen } = await import('../src/LockScreen.vue')
const { default: SecurityLock } = await import('../src/SecurityLock.vue')
const { default: ClassroomView } = await import('../src/ClassroomMode.vue?render')
const { default: ReviewView } = await import('../src/ScoreReview.vue?render')
const { default: ImportAssistant } = await import('../src/ExcelImportAssistant.vue')
const { default: ClassroomGroups } = await import('../src/ClassroomGroups.vue')
const { default: ExamRooms } = await import('../src/ExamRooms.vue')
const { default: ExamRoomsView } = await import('../src/ExamRooms.vue?render')
const { default: GroupProjectionView } = await import('../src/GroupProjection.vue?render')
const { default: AppView } = await import('../src/App.vue?render')
const { default: DashboardInsights } = await import('../src/DashboardInsights.vue')
const { default: GlobalSearchDialog } = await import('../src/GlobalSearchDialog.vue')
const { default: StudentMemoPanel } = await import('../src/StudentMemoPanel.vue')
const renderer = createRenderer({ createComment: () => ({}), insert() {}, remove() {}, parentNode() {}, nextSibling() {} })
globalThis.window = Object.assign(new EventTarget(), { atob, btoa, crypto })

function findNodes(node, predicate) {
  return [ ...(predicate(node) ? [node] : []), ...node.children.flatMap(child => findNodes(child, predicate)) ]
}

function contentOf(node) {
  return node.text + node.children.map(contentOf).join('')
}

// Render the actual templates into a small in-memory DOM while keeping native fullscreen controllable.
function createTestDom(t) {
  globalThis.Document = class extends EventTarget {}
  globalThis.ShadowRoot = class {}
  const doc = Object.assign(new Document(), { fullscreenEnabled: true, fullscreenElement: null, activeElement: null })
  globalThis.document = doc
  let app
  t.after(() => {
    app?.unmount()
    delete globalThis.document
    delete globalThis.Document
    delete globalThis.ShadowRoot
  })
  const setFullscreen = element => {
    doc.fullscreenElement = element
    doc.dispatchEvent(new Event('fullscreenchange'))
  }
  doc.exitFullscreen = async () => setFullscreen(null)
  function element(tag, text = '') {
    return {
      tag, text, children: [], parent: null, props: {}, style: {},
      get isConnected() { return tag === 'root' || !!this.parent?.isConnected },
      get tabIndex() { return Number(this.props.tabindex ?? (['button', 'input', 'select'].includes(tag) ? 0 : -1)) },
      get options() { return this.children.filter(child => child.tag === 'option') },
      addEventListener() {},
      focus() {
        doc.activeElement = this
        const event = new Event('focusin')
        Object.defineProperty(event, 'target', { value: this })
        doc.dispatchEvent(event)
      },
      contains(target) { return target === this || this.children.some(child => child.contains(target)) },
      getRootNode() { return doc },
      querySelectorAll() { return findNodes(this, node => node !== this && node.tabIndex >= 0) },
      querySelector(selector) {
        const id = selector.match(/^\[data-classroom-student="(\d+)"\]$/)?.[1]
        return findNodes(this, node => String(node.props['data-classroom-student']) === id)[0]
      },
      matches(selector) { return selector === ':disabled' && !!this.props.disabled },
      closest() { return ['button', 'input', 'select'].includes(tag) ? this : null },
      getClientRects() { return this.style.display === 'none' ? [] : [{}] },
      requestFullscreen: async function () { setFullscreen(this) },
    }
  }
  function remove(node) {
    if (!node.parent) return
    node.parent.children.splice(node.parent.children.indexOf(node), 1)
    node.parent = null
  }
  const host = createRenderer({
    createElement: tag => element(tag),
    createText: text => element('#text', text),
    createComment: () => element('#comment'),
    setText: (node, text) => { node.text = text },
    setElementText: (node, text) => {
      node.children.forEach(child => { child.parent = null })
      node.children = []
      node.text = text
    },
    patchProp: (node, key, _previous, value) => {
      node.props[key] = value
      if (key === 'value') node.value = value
    },
    insert(node, parent, anchor = null) {
      remove(node)
      const index = anchor ? parent.children.indexOf(anchor) : parent.children.length
      parent.children.splice(index, 0, node)
      node.parent = parent
    },
    remove,
    parentNode: node => node.parent,
    nextSibling(node) { return node.parent?.children[node.parent.children.indexOf(node) + 1] ?? null },
  })
  const root = element('root')
  function mount(component, props) {
    app = host.createApp(component, props)
    app.mount(root)
  }
  return { doc, root, mount, setFullscreen, element }
}

function withTemplateState(component, capture, replacements = {}) {
  return {
    ...component,
    setup(props, context) {
      const state = component.setup(props, context)
      capture(state)
      const bindings = { ...state, ...replacements }
      Object.defineProperty(bindings, '__isScriptSetup', { value: true })
      return bindings
    },
  }
}

const classroomControls = {
  ElButton: 'button', ElInput: 'input', ElCheckbox: 'label', ElRadioButton: 'button', ElRadioGroup: 'div', ElTag: 'span',
}

const projectionFixture = {
  rows: 1, columns: 3, podiumSide: 'left', podiumFront: true,
  positions: [
    { id: 1, row: 1, column: 1, kind: 'seat' },
    { id: 2, row: 1, column: 2, kind: 'seat' },
    { id: 3, row: 1, column: 3, kind: 'aisle' },
  ],
  seatedStudents: [
    { id: 1, name: '测试同名', positionId: 1, row: 1, column: 1 },
    { id: 2, name: '测试同名', positionId: 2, row: 1, column: 2 },
  ],
}

function pressKey(key, target, attributes = {}) {
  const event = Object.assign(new Event('keydown', { cancelable: true }), { key, ...attributes })
  if (target) Object.defineProperty(event, 'target', { value: target })
  window.dispatchEvent(event)
  return event
}

async function mount(t, component, props, invoke, options) {
  mockIPC(invoke, options)
  let state
  const app = renderer.createApp({
    ...component,
    setup(props, context) {
      state = component.setup(props, context)
      return () => null
    },
  }, props)
  app.mount({})
  t.after(() => { app.unmount(); clearMocks() })
  await setImmediate()
  return state
}

const unlocked = { enabled: true, locked: false, corrupted: false, idle_timeout_minutes: 0, retry_after_seconds: 0 }
const locked = { ...unlocked, locked: true }

function desktopWindow(t) {
  mockWindows('main')
  globalThis.isTauri = true
  t.after(() => { delete globalThis.isTauri })
}

test('cold start calls only status until unlock and then initializes the workspace once', async t => {
  desktopWindow(t)
  const calls = []
  const state = await mount(t, App, {}, (command) => {
    calls.push(command)
    if (command === 'app_lock_status') return locked
    return []
  })
  assert.equal(calls[0], 'app_lock_status')
  assert.equal(state.workspaceReady.value, false)
  assert.ok(!calls.includes('desktop_status'))
  assert.ok(!calls.includes('dashboard_summary'))
  assert.ok(!calls.includes('list_records'))
  await state.enterWorkspace(unlocked)
  assert.equal(state.workspaceReady.value, true)
  assert.deepEqual(calls.filter(command => !command.startsWith('plugin:')), [
    'app_lock_status', 'desktop_status', 'dashboard_summary', 'list_records',
  ])
  await state.enterWorkspace(unlocked)
  assert.equal(calls.filter(command => command === 'dashboard_summary').length, 1)
})

test('a desktop status failure stays closed', async t => {
  desktopWindow(t)
  const state = await mount(t, App, {}, command => {
    if (command === 'app_lock_status') throw new Error('fixture offline')
    assert.match(command, /^plugin:/)
  })
  assert.equal(state.workspaceReady.value, false)
  assert.equal(state.startupError.value, 'fixture offline')
})

test('browser preview starts without desktop lock IPC', async t => {
  const calls = []
  const preview = await mount(t, App, {}, command => { calls.push(command); return [] })
  assert.equal(preview.workspaceReady.value, true)
  assert.equal(preview.appLock.value.enabled, false)
  assert.ok(!calls.includes('app_lock_status'))
})

test('shortcut lock keeps the editor and blocks closing with a draft while locked', async t => {
  desktopWindow(t)
  const calls = []
  const draft = { value: '尚未保存的成绩', hasUnsavedChanges: () => true, isBusy: () => true }
  let prompts = 0
  t.mock.method(ElMessageBox, 'confirm', async () => { prompts++ })
  const state = await mount(t, App, {}, command => {
    calls.push(command)
    if (command === 'app_lock_status') return unlocked
    if (command === 'lock_app') {
      assert.equal(state.appLock.value.locked, false)
      return locked
    }
    return []
  }, { shouldMockEvents: true })
  state.page.value = 'scores'
  state.activePage.value = draft
  const shortcut = Object.assign(new Event('keydown', { cancelable: true }), {
    code: 'KeyL', metaKey: true, shiftKey: true,
  })
  window.dispatchEvent(shortcut)
  await setImmediate()
  assert.ok(shortcut.defaultPrevented)
  assert.equal(state.appLock.value.locked, true)
  assert.equal(state.workspaceReady.value, true)
  assert.equal(state.page.value, 'scores')
  assert.equal(state.activePage.value.value, draft.value)
  await emit('tauri://close-requested')
  await setImmediate()
  assert.equal(prompts, 0)
  assert.ok(!calls.includes('plugin:window|destroy'))
  assert.equal(state.closeBlocked.value, true)
  await state.enterWorkspace(unlocked)
  assert.equal(state.closeBlocked.value, false)
  assert.equal(state.activePage.value.value, draft.value)
  assert.equal(calls.filter(command => command === 'dashboard_summary').length, 1)
  await state.lockWorkspace()
  await state.refreshGlobalData()
  assert.equal(calls.filter(command => command === 'dashboard_summary').length, 1)
  await state.enterWorkspace(unlocked)
  assert.equal(calls.filter(command => command === 'dashboard_summary').length, 2)
  const appSource = readFileSync(new URL('../src/App.vue', import.meta.url), 'utf8')
  assert.match(appSource, /v-if="workspaceReady"\s+v-show="!workspaceConcealed"\s+:inert="workspaceConcealed"/)
  assert.match(appSource, /:close-blocked="closeBlocked"/)
})

test('closing is blocked during a pending lock with a draft and allowed after locking without a draft', async t => {
  desktopWindow(t)
  const pending = Promise.withResolvers()
  const calls = []
  const confirm = t.mock.method(ElMessageBox, 'confirm', async () => {})
  const state = await mount(t, App, {}, command => {
    calls.push(command)
    if (command === 'app_lock_status') return unlocked
    if (command === 'lock_app') return pending.promise
    return []
  }, { shouldMockEvents: true })
  state.activePage.value = { hasUnsavedChanges: () => true }
  const locking = state.lockWorkspace()
  assert.equal(state.lockPending.value, true)
  assert.equal(state.workspaceConcealed.value, true)
  await emit('tauri://close-requested')
  await setImmediate()
  assert.equal(confirm.mock.callCount(), 0)
  assert.ok(!calls.includes('plugin:window|destroy'))
  assert.equal(state.closeBlocked.value, true)

  pending.resolve(locked)
  await locking
  assert.equal(state.appLock.value.locked, true)
  state.activePage.value = { hasUnsavedChanges: () => false }
  await emit('tauri://close-requested')
  await setImmediate()
  assert.equal(confirm.mock.callCount(), 0)
  assert.ok(calls.includes('plugin:window|destroy'))
})

test('accepting a draft close prompt checks whether the app locked during the prompt', async t => {
  desktopWindow(t)
  const confirmation = Promise.withResolvers()
  const calls = []
  const confirm = t.mock.method(ElMessageBox, 'confirm', () => confirmation.promise)
  const state = await mount(t, App, {}, command => {
    calls.push(command)
    if (command === 'app_lock_status') return unlocked
    if (command === 'lock_app') return locked
    return []
  }, { shouldMockEvents: true })
  state.activePage.value = { hasUnsavedChanges: () => true }
  await emit('tauri://close-requested')
  await setImmediate()
  assert.equal(confirm.mock.callCount(), 1)
  await state.lockWorkspace()
  confirmation.resolve()
  await setImmediate()
  assert.ok(!calls.includes('plugin:window|destroy'))
  await state.enterWorkspace(unlocked)
  await emit('tauri://close-requested')
  await setImmediate()
  assert.equal(confirm.mock.callCount(), 2)
  assert.ok(calls.includes('plugin:window|destroy'))
})

test('activity resets the idle lock timer and an off setting clears it', async t => {
  desktopWindow(t)
  t.mock.timers.enable({ apis: ['setTimeout'] })
  let lockCalls = 0
  const timeout = { ...unlocked, idle_timeout_minutes: 5 }
  const state = await mount(t, App, {}, command => {
    if (command === 'app_lock_status') return timeout
    if (command === 'lock_app') { lockCalls++; return { ...timeout, locked: true } }
    return []
  })
  t.mock.timers.tick(299_000)
  window.dispatchEvent(new Event('wheel'))
  t.mock.timers.tick(299_000)
  assert.equal(lockCalls, 0)
  t.mock.timers.tick(1000)
  await setImmediate()
  assert.equal(lockCalls, 1)
  await state.enterWorkspace(timeout)
  await setImmediate()
  state.updateLockSettings(unlocked)
  await setImmediate()
  t.mock.timers.tick(600_000)
  assert.equal(lockCalls, 1)
})

test('lock screen handles cooldown and keeps the workspace hidden until the new code is acknowledged', async t => {
  let status = locked
  const calls = []
  const recovered = []
  const screen = await mount(t, LockScreen, { status: locked, onUnlocked: value => recovered.push(value) }, (command, args) => {
    calls.push([command, args])
    if (command === 'unlock_app') throw '密码错误次数过多，请在 5 秒后重试'
    if (command === 'app_lock_status') return status
    return { status: unlocked, recovery_code: 'ABCD-ABCD-ABCD-ABCD' }
  })
  status = { ...locked, retry_after_seconds: 5 }
  screen.password.value = 'wrong-password'
  await screen.submit()
  assert.equal(screen.retrySeconds.value, 5)
  assert.equal(screen.password.value, '')
  await screen.switchForm()
  await screen.submit()
  assert.equal(calls.length, 2)
  screen.retrySeconds.value = 0
  screen.recoveryCode.value = 'abcd abcd abcd abcd'
  screen.newPassword.value = 'new-password'
  screen.confirmation.value = 'different'
  await screen.submit()
  assert.equal(calls.length, 2)
  screen.confirmation.value = 'new-password'
  await screen.submit()
  assert.deepEqual(calls.at(-1), ['recover_app_lock', {
    recoveryCode: 'abcd abcd abcd abcd', newPassword: 'new-password',
  }])
  assert.equal(recovered.length, 0)
  assert.equal(screen.result.value.recovery_code, 'ABCD-ABCD-ABCD-ABCD')
  await screen.confirmSaved()
  assert.equal(recovered.length, 0)
  screen.saved.value = true
  status = { ...unlocked, idle_timeout_minutes: 10 }
  await screen.confirmSaved()
  assert.deepEqual(calls.at(-1), ['app_lock_status', {}])
  assert.deepEqual(recovered, [status])
  assert.equal(screen.result.value, null)
})

async function recoverPassword(screen) {
  await screen.switchForm()
  screen.recoveryCode.value = 'abcd abcd abcd abcd'
  screen.newPassword.value = screen.confirmation.value = 'new-password'
  await screen.submit()
  assert.equal(screen.result.value.recovery_code, 'ABCD-ABCD-ABCD-ABCD')
  screen.saved.value = true
  screen.copyMessage.value = '已复制恢复码'
}

function assertRecoveryCleared(screen) {
  assert.equal(screen.result.value, null)
  assert.equal(screen.recovering.value, false)
  assert.equal(screen.saved.value, false)
  assert.equal(screen.copyMessage.value, '')
  assert.equal(screen.password.value, '')
}

test('recovery code display resets its idle timer on activity and clears immediately when locking', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const status = { ...unlocked, idle_timeout_minutes: 5 }
  const pending = Promise.withResolvers()
  const calls = []
  const screen = await mount(t, LockScreen, { status: locked }, command => {
    calls.push(command)
    if (command === 'lock_app') return pending.promise
    if (command === 'unlock_app') return status
    return { status, recovery_code: 'ABCD-ABCD-ABCD-ABCD' }
  })
  await recoverPassword(screen)
  t.mock.timers.tick(299_000)
  window.dispatchEvent(new Event('wheel'))
  t.mock.timers.tick(299_000)
  assert.ok(screen.result.value)
  assert.deepEqual(calls, ['recover_app_lock'])
  t.mock.timers.tick(1000)
  assert.deepEqual(calls, ['recover_app_lock', 'lock_app'])
  assertRecoveryCleared(screen)
  assert.equal(screen.busy.value, true)
  pending.resolve(locked)
  await setImmediate()
  screen.password.value = 'new-password'
  await screen.submit()
  assert.equal(calls.at(-1), 'unlock_app')
})

test('acknowledging a recovery code keeps the workspace closed when the latest status is locked', async t => {
  const calls = []
  const recovered = []
  const screen = await mount(t, LockScreen, { status: locked, onUnlocked: status => recovered.push(status) }, command => {
    calls.push(command)
    if (command === 'app_lock_status') return locked
    return { status: unlocked, recovery_code: 'ABCD-ABCD-ABCD-ABCD' }
  })
  await recoverPassword(screen)
  await screen.confirmSaved()
  assert.deepEqual(calls, ['recover_app_lock', 'app_lock_status'])
  assert.deepEqual(recovered, [])
  assertRecoveryCleared(screen)
})

test('recovery shortcut clears the code and prevents a concurrent status response from unlocking', async t => {
  const pending = Promise.withResolvers()
  const calls = []
  const recovered = []
  const screen = await mount(t, LockScreen, { status: locked, onUnlocked: status => recovered.push(status) }, command => {
    calls.push(command)
    if (command === 'app_lock_status') return pending.promise
    if (command === 'lock_app') return locked
    return { status: unlocked, recovery_code: 'ABCD-ABCD-ABCD-ABCD' }
  })
  await recoverPassword(screen)
  const confirming = screen.confirmSaved()
  const shortcut = Object.assign(new Event('keydown', { cancelable: true }), {
    code: 'KeyL', ctrlKey: true, shiftKey: true,
  })
  window.dispatchEvent(shortcut)
  assert.ok(shortcut.defaultPrevented)
  assertRecoveryCleared(screen)
  pending.resolve(unlocked)
  await confirming
  assert.deepEqual(calls, ['recover_app_lock', 'app_lock_status', 'lock_app'])
  assert.deepEqual(recovered, [])
})

test('security settings send password confirmations and show the returned recovery code once', async t => {
  const calls = []
  const statusChanges = []
  const state = await mount(t, SecurityLock, {
    desktop: true, status: { ...unlocked, enabled: false }, onStatusChange: status => statusChanges.push(status),
  }, (command, args) => {
    calls.push([command, args])
    if (command === 'setup_app_lock') return { status: unlocked, recovery_code: 'ABCD-ABCD-ABCD-ABCD' }
    return unlocked
  })
  state.newPassword.value = '設定したパスワード'
  await state.setup()
  assert.equal(calls.length, 0)
  assert.equal(state.hasUnsavedChanges(), true)
  state.confirmation.value = state.newPassword.value
  state.setupTimeout.value = 10
  await state.setup()
  assert.deepEqual(calls[0], ['setup_app_lock', { password: '設定したパスワード', idleTimeoutMinutes: 10 }])
  assert.equal(state.newPassword.value, '')
  assert.equal(state.setupTimeout.value, 0)
  state.saved.value = true
  state.confirmSaved()
  assert.equal(state.recoveryCode.value, '')
  state.openAction('change')
  state.currentPassword.value = '設定したパスワード'
  state.newPassword.value = state.confirmation.value = 'new-password'
  await state.submitAction()
  assert.deepEqual(calls[1], ['change_app_lock_password', {
    currentPassword: '設定したパスワード', newPassword: 'new-password',
  }])
  assert.equal(state.currentPassword.value, '')
  assert.deepEqual(statusChanges, [unlocked, unlocked])
})

test('app lock errors localize cooldown arguments and corruption guidance across five locales', t => {
  t.after(() => setLocale('zh-Hans'))
  const template = '密码错误次数过多，请在 {0} 秒后重试'
  const message = '密码错误次数过多，请在 15 秒后重试'
  const corrupted = '应用锁配置损坏。请检查或移除应用数据目录中的 app-lock.json，再重新启动。'
  const closeBlocked = '当前存在未保存的修改，请先解锁后再关闭窗口。'
  for (const language of languages) {
    setLocale(language.id)
    assert.equal(localizeMessage(message), translate(template, 15))
    assert.ok(localizeMessage(message).includes('15'))
    assert.ok(localizeMessage(corrupted).includes('app-lock.json'))
    if (language.id !== 'zh-Hans') {
      assert.notEqual(localizeMessage(message), message)
      assert.notEqual(localizeMessage(corrupted), corrupted)
      assert.notEqual(translate(closeBlocked), closeBlocked)
      assert.notEqual(translate('应用锁'), '应用锁')
    }
  }
})

test('model discovery, connection test and save use the current endpoint', async t => {
  const calls = []
  const profiles = { profiles: [], default_id: null }
  t.mock.method(ElMessage, 'info', () => {})
  t.mock.method(ElMessage, 'success', () => {})
  const form = await mount(t, DataTools, { mode: 'ai' }, (cmd, args) => {
    calls.push([cmd, args])
    if (cmd === 'fetch_ai_models') return []
    return profiles
  })
  await form.openProfile()
  const profile = form.editor.value
  profile.name = '测试配置'
  profile.provider = 'OLLAMA'
  form.applyPreset()
  form.key.value = 'fixture-A'
  profile.provider = 'CUSTOM'
  form.applyPreset()
  assert.equal(form.key.value, '')
  form.key.value = 'fixture-A'
  profile.settings.endpoint = 'http://127.0.0.1:9002/v1/chat/completions'
  profile.settings.model = 'demo'
  await form.fetchModels()
  assert.equal(calls.at(-1)[0], 'fetch_ai_models')
  assert.equal(calls.at(-1)[1].key, null)
  assert.equal(calls.at(-1)[1].useSavedKey, false)
  await form.testConnection()
  assert.equal(calls.at(-1)[1].key, null)
  form.key.value = 'fixture-B'
  await form.saveSettings()
  assert.equal(calls.at(-1)[0], 'save_ai_profile')
  assert.equal(calls.at(-1)[1].key.endpoint, profile.settings.endpoint)
  assert.equal(calls.at(-1)[1].key.value, 'fixture-B')
})

test('restore results use distinct notifications and refresh the actual database state', async t => {
  let status
  let refreshes = 0
  const notices = []
  for (const kind of ['success', 'warning', 'error']) t.mock.method(ElMessage, kind, () => notices.push(kind))
  t.mock.method(ElMessageBox, 'confirm', async () => {})
  const form = await mount(t, DataTools, { mode: 'backup', onRecoveryChanged: () => refreshes++ }, cmd => {
    if (cmd === 'apply_backup') return { status, message: status }
    if (cmd === 'recovery_status') return { pending: status === 'blocked' }
    return []
  })
  for (status of ['restored', 'rolled_back', 'blocked']) {
    form.summary.value = { token: 'fixture' }
    await form.restore()
    assert.equal(form.recovery.value.pending, status === 'blocked')
  }
  assert.deepEqual(notices, ['success', 'warning', 'error'])
  assert.equal(refreshes, 3)
})

test('score, exam and template drawers preserve edits on cancel and guard pending saves', async t => {
  let discard = false
  let prompts = 0
  t.mock.method(ElMessageBox, 'confirm', async () => { prompts++; if (!discard) throw new Error('cancel') })
  const exam = { id: 1, class_id: 1, name: '考试', is_current: true, subjects: [{ id: 1, name: '数学', full_score: 10000 }] }
  const rows = [1, 2].map(id => ({ student_id: id, student_no: String(id), name: String(id), details: [], remark: '', active: true }))
  let saves = 0
  const form = await mount(t, Scores, { classId: 1, classes: [{ id: 1, subjects: '数学' }] }, cmd => {
    if (cmd === 'list_exams') return [exam]
    if (cmd === 'list_scores') return rows
    if (cmd === 'save_scores') saves++
    return []
  })
  for (const [open, draft, field] of [
    [() => form.editScore(rows[0]), form.scoreDraft, 'remark'],
    [() => form.newExam(), form.editor, 'name'],
    [() => form.editExam(), form.editor, 'name'],
    [() => form.editTemplate(), form.templateEditor, 'name'],
  ]) {
    await open()
    assert.equal(form.dirty.value, false)
    const before = prompts
    await form.closeDrawer()
    assert.equal(prompts, before)
    await open()
    draft.value[field] = '已修改'
    discard = false
    await form.closeDrawer()
    assert.equal(prompts, before + 1)
    assert.equal(draft.value[field], '已修改')
    discard = true
    form.saving.value = true
    await form.closeDrawer()
    assert.ok(draft.value)
    form.saving.value = false
    await form.closeDrawer()
    assert.equal(draft.value, null)
  }
  t.mock.method(ElMessage, 'success', () => {})
  await form.editScore(rows[0])
  form.scoreDraft.value.values[1] = '0'
  await form.saveScore(true)
  assert.equal(saves, 1)
  assert.equal(form.scoreDraft.value.student_id, 2)
  assert.equal(form.dirty.value, false)
})

test('language preferences persist and localize nested messages without rewriting file paths or names', async t => {
  const settings = new Map()
  window.localStorage = {
    getItem: key => settings.get(key) ?? null,
    setItem: (key, value) => settings.set(key, value),
  }
  globalThis.document = { documentElement: { lang: 'zh-Hans' } }
  t.after(() => {
    setLocale('zh-Hans')
    delete window.localStorage
    delete globalThis.document
  })
  assert.deepEqual(languages.map(({ id }) => id), ['zh-Hans', 'en', 'zh-Hant', 'ja', 'ko'])
  for (const [id, label, elementName] of [
    ['zh-Hans', '智能排座', 'zh-cn'],
    ['en', 'Seating', 'en'],
    ['zh-Hant', '智能排座', 'zh-tw'],
    ['ja', '座席配置', 'ja'],
    ['ko', '좌석 배정', 'ko'],
  ]) {
    setLocale(id)
    assert.equal(translate('智能排座'), label)
    assert.equal(elementLocale().name, elementName)
    assert.equal(document.documentElement.lang, id)
  }
  setLocale('es')
  assert.equal(locale.value, 'ko')
  assert.equal(settings.get('classmatehub.locale'), 'ko')
  const reopened = await import('../src/i18n.js?test-reopen-language')
  assert.equal(reopened.locale.value, 'ko')

  setLocale('en')
  assert.equal(subjectLabel('数学'), 'Mathematics')
  assert.equal(subjectLabel('学号'), '学号')
  assert.equal(
    localizeMessage('第 3 行第 5 列：分数超过科目满分'),
    "Row 3, column 5: The score exceeds the subject's maximum.",
  )
  assert.equal(
    localizeMessage('锁座冲突：「工作台」与「学生」不能同桌'),
    'Seat lock conflict: “工作台” and “学生” cannot share a desk.',
  )
  const path = 'E:/Synthetic/成绩资料.exe'
  assert.ok(localizeMessage(`新版安装包已保存到：${path}。请先关闭班伴，再运行安装包覆盖升级。`).includes(path))
})

test('localized absent input keeps the existing score command value', async t => {
  const exam = { id: 1, class_id: 1, name: 'Test exam', is_current: true, subjects: [{ id: 1, name: '数学', full_score: 10000 }] }
  const row = { student_id: 1, student_no: '01', name: 'Test student', details: [], remark: '', active: true }
  let saved
  t.mock.method(ElMessage, 'success', () => {})
  const form = await mount(t, Scores, { classId: 1 }, (command, args) => {
    if (command === 'list_exams') return [exam]
    if (command === 'list_scores') return [row]
    if (command === 'save_scores') saved = args.input
    return []
  })
  setLocale('ja')
  t.after(() => setLocale('zh-Hans'))
  await form.editScore(row)
  form.updateScoreInput(1, '欠席')
  assert.equal(form.scoreDraft.value.values[1], '缺考')
  setLocale('ko')
  assert.equal(form.scoreDraft.value.values[1], '缺考')
  await form.saveScore()
  assert.deepEqual(saved, [{ student_id: 1, subject_id: 1, value: '缺考' }])
})

test('score export and score template send native save arguments and only report success after saving', async t => {
  setLocale('ja')
  t.after(() => setLocale('zh-Hans'))
  const success = t.mock.method(ElMessage, 'success', () => {})
  const exports = []
  const templates = []
  const form = await mount(t, Scores, { classId: 1 }, (command, args) => {
    if (command === 'list_exams') return [{ id: 7, is_current: true, subjects: [] }]
    if (command === 'export_scores') return exports.push(args) > 1
    if (command === 'score_template') return templates.push(args) > 1
    return []
  })
  form.exportByStudentNo.value = true
  await form.download(true)
  assert.deepEqual(exports, [{ examId: 7, byStudentNo: true, locale: 'ja' }])
  assert.equal(success.mock.callCount(), 0)
  await form.download(true)
  assert.equal(success.mock.callCount(), 1)
  await form.download(false)
  assert.deepEqual(templates, [{ examId: 7, locale: 'ja' }])
  assert.equal(success.mock.callCount(), 1)
  await form.download(false)
  assert.equal(success.mock.callCount(), 2)
})

test('records export sends the localized default name and only reports success after saving', async t => {
  setLocale('ja')
  t.after(() => setLocale('zh-Hans'))
  const success = t.mock.method(ElMessage, 'success', () => {})
  const exports = []
  const form = await mount(t, Management, { section: 'classes', classId: 1 }, (command, args) => {
    if (command === 'list_records' && args.resource === 'classes') return [{ id: 1, name: 'Fixture class' }]
    if (command === 'export_records') return exports.push(args) > 1
    return []
  })
  await form.exportRecords()
  assert.deepEqual(exports, [{ resource: 'classes', classId: 1, ids: [1], locale: 'ja', filename: 'クラスの情報.xlsx' }])
  assert.equal(success.mock.callCount(), 0)
  await form.exportRecords()
  assert.equal(success.mock.callCount(), 1)
})

test('seating views reverse the display while keeping the original seats and assignments', async t => {
  const requests = []
  const positions = [
    { id: 11, row: 1, column: 1, kind: 'seat' },
    { id: 12, row: 1, column: 2, kind: 'aisle' },
    { id: 13, row: 1, column: 3, kind: 'unavailable' },
    { id: 23, row: 2, column: 3, kind: 'seat' },
  ]
  const assignments = [{ position_id: 11, student_id: 1 }, { position_id: 23, student_id: 2 }]
  const snapshot = {
    rows: 2, columns: 3, positions,
    students: [{ id: 1, name: '测试甲' }, { id: 2, name: '测试乙' }],
  }
  const form = await mount(t, Seating, {}, (command, args) => {
    requests.push([command, args])
    if (command === 'adjust_plan') return args.plan
    if (command === 'list_ai_profiles') return { profiles: [] }
  })
  for (const [side, front, studentPodium, teacherPodium] of [
    [null, true, 'front', 'back'],
    [null, false, 'back', 'front'],
    ['left', false, 'left', 'right'],
    ['right', false, 'right', 'left'],
  ]) {
    form.setPlan({ id: 1, assignments, snapshot: { ...snapshot, podium_side: side, podium_front: front } })
    form.teacher.value = false
    const studentGrid = form.grid.value
    assert.deepEqual(studentGrid.map(cell => cell.position?.id), [11, 12, 13, undefined, undefined, 23])
    assert.deepEqual(form.displayColumns.value, [1, 2, 3])
    assert.deepEqual(form.gridRows.value.map(entry => entry.row), [1, 2])
    await form.exportFile('xlsx')
    assert.equal(requests.at(-1)[1].teacher, false)
    form.chooseCell(studentGrid[0])
    const beforeSwitch = requests.length
    form.teacher.value = true
    const teacherGrid = form.grid.value
    assert.deepEqual(teacherGrid, [...studentGrid].reverse())
    assert.deepEqual(form.displayColumns.value, [3, 2, 1])
    assert.deepEqual(form.gridRows.value.map(entry => entry.row), [2, 1])
    assert.equal(teacherGrid[0].student.name, '测试乙')
    assert.equal(form.chosen.value.position.id, 11)
    assert.equal(form.podium.value, teacherPodium)
    assert.equal(form.dirty.value, false)
    assert.equal(requests.length, beforeSwitch)
    await form.exportFile('xlsx')
    assert.equal(requests.at(-1)[1].teacher, true)
    form.teacher.value = false
    assert.equal(form.podium.value, studentPodium)
    assert.deepEqual(form.grid.value, studentGrid)
    form.teacher.value = true
    form.chooseCell(form.grid.value[0])
    await setImmediate()
    assert.deepEqual(requests.at(-1)[1].adjustment, { kind: 'move', from: 11, to: 23 })
  }
})

test('PNG and single-page PDF use white-background table headers with centered names and no ratings', async t => {
  // Record Canvas layout and let jsPDF embed a valid one-pixel fixture on the single page.
  const pixel = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAAXNSR0IArs4c6QAAAARnQU1BAACxjwv8YQUAAAAJcEhZcwAADsMAAA7DAcdvqGQAAAANSURBVBhXY/j///9/AAn7A/0FQ0XKAAAAAElFTkSuQmCC'
  const pages = []
  globalThis.document = {
    fonts: { ready: Promise.resolve() },
    createElement() {
      const labels = new Map()
      const fills = []
      const strokes = []
      pages.push({ labels, fills, strokes })
      const ctx = {
        fillStyle: '#ffffff',
        strokeStyle: '#000000',
        lineWidth: 1,
        font: '',
        textAlign: 'left',
        textBaseline: 'top',
        scale() {},
        fillRect(x, y, w, h) { fills.push({ color: ctx.fillStyle, x, y, w, h }) },
        strokeRect(x, y, w, h) { strokes.push({ color: ctx.strokeStyle, x, y, w, h }) },
        measureText: value => ({ width: value.length * 10 }),
        fillText: (value, x, y) => {
          const list = labels.get(value) ?? []
          list.push({ x, y, align: ctx.textAlign, baseline: ctx.textBaseline })
          labels.set(value, list)
        },
      }
      return {
        getContext: () => ctx,
        toBlob: callback => callback(new Blob([Buffer.from(pixel, 'base64')])),
        toDataURL: () => 'data:image/png;base64,' + pixel,
      }
    },
  }
  t.after(() => { delete globalThis.document })

  const sheet = {
    class_name: '测试班', rows: 9, columns: 8,
    cells: [
      { row: 1, column: 1, kind: 'seat', name: '测试甲', number: '202601' },
      { row: 9, column: 8, kind: 'seat', name: '测试乙', number: '202602' },
    ],
    ratings: [{ label: '男女搭配均衡', score: 2086, maximum: 4000 }],
  }
  const studentPng = await renderPlan({ ...sheet, podium: 'front', podium_front: true, teacher: false }, 'png')
  assert.equal(Buffer.from(studentPng).toString('ascii', 1, 4), 'PNG')
  const student = pages.shift()
  assert.ok(student.fills.every(item => item.color === '#ffffff'))
  assert.ok(student.strokes.length > 0)
  assert.ok(!student.labels.has('规则评分'))
  assert.ok(!student.labels.has('1排 1座'))
  assert.ok([...student.labels.keys()].every(text => !text.includes('视角')))
  assert.ok(student.labels.has('排 \\ 列'))
  assert.equal(student.labels.get('测试甲')[0].align, 'center')
  assert.ok(student.labels.get('讲台')[0].y < student.labels.get('测试甲')[0].y)
  assert.ok(student.labels.get('测试甲')[0].x < student.labels.get('测试乙')[0].x)
  assert.ok(student.labels.get('测试甲')[0].y < student.labels.get('测试乙')[0].y)

  const teacherSheet = { ...sheet, podium: 'back', podium_front: false, teacher: true }
  await renderPlan(teacherSheet, 'png')
  const teacher = pages.shift()
  assert.ok(teacher.fills.every(item => item.color === '#ffffff'))
  assert.ok(!teacher.labels.has('规则评分'))
  assert.ok(!teacher.labels.has('1排 1座'))
  assert.ok([...teacher.labels.keys()].every(text => !text.includes('视角')))
  assert.ok(teacher.labels.get('讲台')[0].y > teacher.labels.get('测试甲')[0].y)
  assert.ok(teacher.labels.get('测试乙')[0].x < teacher.labels.get('测试甲')[0].x)
  assert.ok(teacher.labels.get('测试乙')[0].y < teacher.labels.get('测试甲')[0].y)

  const pdf = await renderPlan(teacherSheet, 'pdf')
  assert.equal(Buffer.from(pdf).toString('ascii', 0, 5), '%PDF-')
  assert.equal(pages.length, 1)
  assert.ok(pages[0].labels.has('测试甲') && pages[0].labels.has('测试乙'))
  assert.ok(!pages[0].labels.has('规则评分'))
})

test('seating opens plan list by default and guards returning to list when unsaved', async t => {
  let discard = false
  let prompts = 0
  t.mock.method(ElMessageBox, 'confirm', async () => {
    prompts++
    if (!discard) throw new Error('cancel')
  })
  const entries = [
    { id: 10, name: '第一次智能排座', confirmed: true, archived: false, source: 'offline', updated_at: '2026-11-24T10:00:00' },
    { id: 11, name: 'AI 备选方案', confirmed: false, archived: false, source: 'ai', updated_at: '2026-11-24T10:30:00' },
  ]
  const detail = id => ({
    id,
    name: entries.find(item => item.id === id)?.name ?? '方案',
    confirmed: id === 10,
    archived: false,
    source: id === 11 ? 'ai' : 'offline',
    seed: 1,
    assignments: [],
    ratings: [],
    snapshot: { rows: 1, columns: 1, podium_side: 'front', podium_front: true, classroom_name: '默认教室', positions: [], students: [], warnings: [] },
  })
  const form = await mount(t, Seating, { classId: 1, classes: [{ id: 1, name: '一年级' }] }, (command, args) => {
    if (command === 'list_records') return [{ id: 1, name: '默认教室', active: true, is_default: true }]
    if (command === 'list_exams') return []
    if (command === 'list_plans') return entries
    if (command === 'inspect_plan_inputs') return []
    if (command === 'open_plan') return detail(args.id)
    if (command === 'list_ai_profiles') return { profiles: [], default_id: null }
    return []
  })
  assert.equal(form.plan.value, null)
  assert.equal(form.history.value.length, 2)
  await form.openHistoryItem(entries[1])
  assert.equal(form.plan.value.id, 11)
  await form.backToList()
  assert.equal(form.plan.value, null)
  assert.equal(prompts, 0)

  await form.openHistoryItem(entries[1])
  form.dirty.value = true
  discard = false
  await form.backToList()
  assert.equal(prompts, 1)
  assert.equal(form.plan.value.id, 11)
  discard = true
  await form.backToList()
  assert.equal(prompts, 2)
  assert.equal(form.plan.value, null)
  assert.equal(form.dirty.value, false)
})

async function mountRotation(t) {
  const calls = []
  const entries = [
    { id: 10, name: '本轮', confirmed: true, archived: false, classroom_id: 1 },
    { id: 11, name: '同教室历史', confirmed: true, archived: true, classroom_id: 1 },
    { id: 12, name: '其他教室历史', confirmed: true, archived: true, classroom_id: 2 },
    { id: 13, name: '普通草稿', confirmed: false, archived: false, classroom_id: 1 },
    { id: 14, name: '其他班历史', confirmed: true, archived: true, classroom_id: 1, class_id: 2 },
  ]
  const context = { base_plan_id: 10, base_plan_revision: 3, base_plan_name: '本轮', reference_plan_ids: [10, 11] }
  const detail = (id = null) => ({
    id,
    revision: id == null ? 0 : 3,
    name: '本轮',
    confirmed: id === 10,
    archived: false,
    source: 'offline',
    seed: 7,
    assignments: [{ student_id: 1, position_id: 1, locked: false }, { student_id: 2, position_id: 2, locked: false }],
    ratings: [],
    snapshot: { class_id: 1, classroom_id: 1, exam_id: 8, rows: 1, columns: 2, podium_front: true, classroom_name: '一楼教室', positions: [], students: [], warnings: [] },
  })
  const report = (changed = 0) => ({
    comparison_status: changed ? 'improved' : 'not_improved',
    seated_count: 2,
    total_students: 2,
    comparable_students: 2,
    changed_count: changed,
    consecutive_back_count: changed ? 0 : 1,
    consecutive_back_student_ids: changed ? [] : [1],
    repeated_deskmate_pairs: 1,
    repeated_deskmate_occurrences: 3,
    repeated_pairs: [{ first_student_id: 1, second_student_id: 2, first_name: '测试甲', second_name: '测试乙', count: 3 }],
    baseline_soft_score: 100,
    current_soft_score: 100,
  })
  const drafts = (plan, result = report()) => ({ plan, context, report: result, skipped_locks: ['已跳过「测试甲」的锁座：原座位不可用'] })
  const handlers = {
    list_records: () => [{ id: 1, name: '一楼教室', active: true, is_default: true }],
    list_exams: () => [{ id: 8, name: '基准考试' }, { id: 9, name: '当前考试', rank_grading: true, is_current: true }],
    list_plans: () => entries,
    inspect_plan_inputs: () => [],
    list_ai_profiles: () => ({ profiles: [], default_id: null }),
    open_plan: ({ id }) => detail(id),
    generate_rotation_plan: () => drafts(detail()),
    regenerate_rotation_plan: ({ plan, seed }) => drafts({ ...plan, seed }, report(2)),
    evaluate_rotation: ({ plan }) => ({ ...report(plan.assignments[0].position_id === 1 ? 0 : 2), baseline_soft_score: null }),
    adjust_plan: ({ plan }) => ({
      ...plan,
      assignments: plan.assignments.map(item => ({ ...item, position_id: 3 - item.position_id })),
    }),
    save_plan: ({ plan, confirm }) => ({ ...plan, id: 20, revision: 1, confirmed: confirm }),
    prepare_ai: () => ({ id: 99 }),
    cancel_ai: () => null,
    run_ai: () => ({ status: 'success', plan: { ...detail(), source: 'ai' } }),
    fallback_ai: () => detail(),
    new_manual_plan: () => detail(),
  }
  t.mock.method(ElMessageBox, 'confirm', async () => {})
  for (const method of ['warning', 'success', 'info', 'error']) t.mock.method(ElMessage, method, () => {})
  const form = await mount(t, Seating, { classId: 1 }, (command, args) => {
    calls.push([command, JSON.parse(JSON.stringify(args ?? {}))])
    return handlers[command]?.(args)
  })
  const generate = async () => {
    await form.openRotation(entries[0])
    await form.generateRotation()
  }
  return { form, calls, handlers, entries, context, report, detail, generate }
}

test('rotation setup is restricted to the active plan and filters confirmed history by class and room', async t => {
  const { form, calls, entries, handlers, detail } = await mountRotation(t)
  for (const item of entries.slice(1)) {
    assert.equal(form.canGenerateRotation(item), false)
    await form.openRotation(item)
    assert.equal(form.rotationBase.value, null)
  }
  await form.openHistoryItem(entries[0])
  assert.equal(form.canGenerateRotation(form.plan.value), true)
  form.editingActive.value = true
  await form.openRotation(form.plan.value)
  assert.equal(form.rotationBase.value, null)
  form.editingActive.value = false
  await form.openRotation(form.plan.value)
  assert.equal(form.rotationBase.value.snapshot.classroom_name, '一楼教室')
  assert.deepEqual(form.rotationHistory.value.map(item => item.id), [11])
  assert.equal(form.rotationExamId.value, 8)
  handlers.open_plan = ({ id }) => {
    const plan = detail(id)
    plan.snapshot.exam_id = 100
    return plan
  }
  await form.openRotation(entries[0])
  assert.equal(form.rotationExamId.value, null)
  form.rotationExamId.value = 9
  form.rotationHistoryIds.value = [11]
  await form.generateRotation()
  assert.deepEqual(calls.find(([command]) => command === 'generate_rotation_plan')[1], {
    basePlanId: 10, historyPlanIds: [11], examId: 9, keepLocks: true, seed: 7,
  })
  assert.equal(form.plan.value.name, '本轮 · 轮换草稿')
  assert.equal(form.rotationBase.value, null)
  assert.equal(form.rotationReport.value.repeated_deskmate_occurrences, 3)
  assert.match(form.rotationStatus.value[1], /当前条件下未找到更优方案/)
  assert.equal(form.rotationSkippedLocks.value.length, 1)
  form.toggleRotationHighlight('back')
  assert.deepEqual([...form.rotationHighlightedIds.value], [1])
  form.toggleRotationHighlight('repeat')
  assert.deepEqual([...form.rotationHighlightedIds.value], [1, 2])
  form.toggleRotationHighlight('repeat')
  assert.equal(form.rotationHighlightedIds.value.size, 0)
})

test('rotation statistics follow adjust, undo and redo and ignore out-of-order evaluations', async t => {
  const { form, calls, handlers, report, context, generate } = await mountRotation(t)
  await generate()
  await form.adjust({ kind: 'move', from: 1, to: 2 })
  await setImmediate()
  assert.equal(form.rotationReport.value.changed_count, 2)
  assert.equal(form.rotationReport.value.baseline_soft_score, 100)
  const pending = []
  handlers.evaluate_rotation = () => new Promise(resolve => pending.push(resolve))
  form.restoreAdjustment(form.undoStack.value, form.redoStack.value)
  form.restoreAdjustment(form.redoStack.value, form.undoStack.value)
  pending[1](report(2))
  await setImmediate()
  pending[0](report(0))
  await setImmediate()
  assert.equal(form.rotationReport.value.changed_count, 2)
  const evaluations = calls.filter(([command]) => command === 'evaluate_rotation').map(([, args]) => args)
  assert.deepEqual(evaluations.map(args => args.plan.assignments[0].position_id), [2, 1, 2])
  assert.ok(evaluations.every(args => JSON.stringify(args.context) === JSON.stringify(context)))
})

test('failed rotation evaluation clears stale status, blocks activation, and recovers on retry', async t => {
  const { form, calls, handlers, report, context, generate } = await mountRotation(t)
  await generate()
  handlers.evaluate_rotation = () => ({ ...report(2), consecutive_back_count: 1, consecutive_back_student_ids: [1], baseline_soft_score: null })
  await form.adjust({ kind: 'move', from: 1, to: 2 })
  await setImmediate()
  assert.equal(form.rotationReport.value.changed_count, 2)
  assert.equal(form.rotationStatus.value[1], '轮换已改善')
  form.toggleRotationHighlight('back')
  assert.deepEqual([...form.rotationHighlightedIds.value], [1])

  handlers.evaluate_rotation = () => Promise.reject(new Error('应用已锁定，请先输入密码解锁'))
  form.restoreAdjustment(form.undoStack.value, form.redoStack.value)
  assert.equal(form.rotationReport.value, null)
  assert.equal(form.rotationStatus.value, undefined)
  assert.equal(form.rotationHighlightedIds.value.size, 0)
  assert.equal(form.rotationRefreshing.value, true)
  await setImmediate()
  assert.equal(form.rotationReport.value, null)
  assert.equal(form.rotationStatus.value, undefined)
  assert.equal(form.rotationRefreshing.value, false)
  assert.match(form.rotationReportError.value, /应用已锁定/)
  assert.deepEqual(form.rotationContext.value, context)
  assert.equal(form.plan.value.assignments[0].position_id, 1)

  const savesBefore = calls.filter(([command]) => command === 'save_plan').length
  await form.save(true)
  assert.equal(calls.filter(([command]) => command === 'save_plan').length, savesBefore)

  handlers.evaluate_rotation = () => report(0)
  await form.refreshRotationReport()
  assert.equal(form.rotationReportError.value, '')
  assert.equal(form.rotationReport.value.changed_count, 0)
  assert.equal(form.rotationReport.value.baseline_soft_score, 100)
})

test('rotation regeneration and draft saves carry the frozen context until activation or reopening', async t => {
  const { form, calls, handlers, context, generate } = await mountRotation(t)
  await generate()
  form.plan.value.assignments[0].locked = true
  await form.shuffleBatch()
  await form.regenerate()
  assert.equal(calls.filter(([command]) => command === 'regenerate_plan').length, 0)
  const regenerations = calls.filter(([command]) => command === 'regenerate_rotation_plan')
  assert.equal(regenerations.length, 2)
  for (const [, args] of regenerations) {
    assert.deepEqual(args.context, context)
    assert.equal(args.plan.assignments[0].locked, true)
  }
  assert.equal(form.rotationSkippedLocks.value.length, 1)
  await form.save(false)
  assert.equal(form.plan.value.id, 20)
  assert.deepEqual(form.rotationContext.value, context)
  assert.equal(calls.find(([command]) => command === 'save_plan')[1].expectedActive, undefined)
  const save = handlers.save_plan
  handlers.save_plan = () => { throw new Error('当前启用方案已变更，请重新生成轮换草稿后再确认启用') }
  await form.save(true)
  assert.deepEqual(form.rotationContext.value, context)
  handlers.save_plan = save
  await form.save(true)
  assert.deepEqual(calls.filter(([command]) => command === 'save_plan').at(-1)[1].expectedActive, { id: 10, revision: 3 })
  assert.equal(form.rotationContext.value, null)
  assert.equal(form.rotationReport.value, null)
  await generate()
  await form.save(false)
  await form.backToList()
  await form.openHistoryItem({ id: 20 })
  assert.equal(form.plan.value.id, 20)
  assert.equal(form.rotationContext.value, null)
})

test('rotation stays on AI cancellation and failure and clears when AI or ordinary generation replaces the draft', async t => {
  const { form, calls, handlers, context, detail, generate } = await mountRotation(t)
  await generate()
  await form.prepareAi(true)
  assert.deepEqual(calls.find(([command]) => command === 'prepare_ai')[1].prior, JSON.parse(JSON.stringify(form.plan.value)))
  await form.cancelAi()
  assert.deepEqual(form.rotationContext.value, context)
  const success = handlers.run_ai
  handlers.run_ai = () => ({ status: 'failed', reason: '测试失败' })
  await form.prepareAi(true)
  await form.confirmAi()
  assert.deepEqual(form.rotationContext.value, context)
  await form.manualFallback()
  assert.equal(form.rotationContext.value, null)
  await generate()
  handlers.run_ai = success
  await form.prepareAi(true)
  await form.confirmAi()
  assert.equal(form.rotationContext.value, null)
  assert.equal(form.plan.value.source, 'ai')
  await generate()
  handlers.new_manual_plan = () => ({ ...detail(), assignments: [] })
  await form.generate(true)
  assert.equal(form.rotationContext.value, null)
})

test('rotation statistics, configuration and errors are translated across the five languages', t => {
  const previous = locale.value
  t.after(() => setLocale(previous))
  const messages = [
    '生成轮换草稿', '基准方案', '历史参考方案', '保留当前方案的已锁定座位', '轮换统计概览',
    '正在更新轮换统计…', '统计暂不可用', '重试统计', '轮换统计暂不可用，请重试刷新后再确认启用',
    '轮换已改善',
    '当前条件下未找到更优方案，已保留符合硬约束与软规则的合法排座方案',
    '因名单、布局或规则变化，无法与原方案整班对比，已展示当前实测统计',
    '当前为部分入座状态，全部入座后再评估整班轮换效果',
    '当前启用方案已变更，请重新生成轮换草稿后再确认启用',
    '排座资料已变化，请重新生成轮换草稿',
    '请基于当前已启用的方案生成轮换草稿',
    '轮换参考方案须为同班、同教室的已确认方案',
  ]
  for (const { id } of languages) {
    setLocale(id)
    const localized = localizeMessage('已跳过「Test student」的锁座：原座位不可用')
    assert.equal(localized, translate('已跳过「{0}」的锁座：原座位不可用', 'Test student'))
    assert.ok(localized.includes('Test student'))
    assert.equal(localizeMessage('2 对 / 累计 3 次'), translate('{0} 对 / 累计 {1} 次', 2, 3))
    for (const message of messages) {
      assert.equal(localizeMessage(message), translate(message), id)
      if (id !== 'zh-Hans') assert.notEqual(translate(message), message, id)
    }
  }
})

test('classroom receives only valid projected seats from a draft and changing the plan ends the session', async t => {
  t.mock.method(ElMessageBox, 'confirm', async () => {})
  const plan = {
    id: null, name: '私有方案名称', confirmed: false, seed: 1,
    assignments: [
      { student_id: 1, position_id: 1, locked: true },
      { student_id: 2, position_id: 3, locked: false },
      { student_id: 1, position_id: 2, locked: false },
    ],
    snapshot: {
      class_id: 1, rows: 1, columns: 3, podium_side: 'left', podium_front: true, classroom_name: '私有教室',
      students: [
        { id: 1, name: '测试同名', student_no: 'private-id', gender: 'M', vision: 2, discipline: 3, score_level: 'A' },
        { id: 2, name: '走道同学', student_no: 'private-other-id' },
      ],
      positions: projectionFixture.positions.map(position => ({ ...position, desk: 'private-group' })),
    },
  }
  const state = await mount(t, Seating, { classId: 1 }, command => {
    if (command === 'list_ai_profiles') return { profiles: [], default_id: null }
    if (command === 'open_plan') return plan
    return []
  })
  await state.openHistoryItem({ id: 11 })
  state.dirty.value = true
  state.openClassroom()
  assert.equal(state.classroomOpen.value, true)
  assert.deepEqual(state.classroomProjection.value, { ...projectionFixture, seatedStudents: projectionFixture.seatedStudents.slice(0, 1) })
  state.classroomOpen.value = false
  assert.equal(state.dirty.value, true)
  state.openClassroom()
  await state.openHistoryItem({ id: 12 })
  assert.equal(state.classroomOpen.value, false)
  state.plan.value.snapshot.class_id = 2
  state.openClassroom()
  assert.equal(state.classroomOpen.value, false)
})

test('classroom search, keyboard, focus, and last non-repeated pick work in the rendered session', async t => {
  const dom = createTestDom(t)
  const origin = dom.element('button')
  origin.parent = dom.root
  origin.focus()
  const open = ref(true)
  let state
  const component = withTemplateState(ClassroomView, value => { state = value }, classroomControls)
  dom.mount({ setup: () => () => open.value ? h(component, {
    projection: projectionFixture, randomFn: () => 0, onClose: () => { open.value = false },
  }) : null })
  await nextTick()
  const dialog = state.root.value
  assert.equal(dom.doc.activeElement, dialog)
  origin.focus()
  assert.equal(dom.doc.activeElement, dialog)
  assert.equal(findNodes(dialog, node => node.props['data-classroom-student'] != null).length, 2)
  assert.doesNotMatch(contentOf(dialog), /私有|private/)
  const first = pressKey('Tab', dialog)
  assert.ok(first.defaultPrevented)
  const firstControl = dom.doc.activeElement
  const reverse = pressKey('Tab', firstControl, { shiftKey: true })
  assert.ok(reverse.defaultPrevented)
  assert.notEqual(dom.doc.activeElement, firstControl)
  const button = findNodes(dialog, node => node.tag === 'button' && contentOf(node) === '随机点名')[0]
  assert.ok(button)
  assert.equal(pressKey(' ', button).defaultPrevented, false)
  assert.equal(pressKey(' ', dialog, { repeat: true }).defaultPrevented, false)
  assert.deepEqual(state.calledIds.value, [])

  state.locateQuery.value = '002'
  assert.equal(state.matchedIds.value.size, 0)
  state.locateQuery.value = '测试同名'
  assert.deepEqual([...state.matchedIds.value], [1, 2])
  state.teacher.value = true
  await nextTick()
  assert.deepEqual(findNodes(dialog, node => node.props['data-classroom-student'] != null)
    .map(node => node.props['data-classroom-student']), [2, 1])
  pressKey(' ', dialog)
  pressKey(' ', dialog)
  await nextTick()
  assert.deepEqual(state.calledIds.value, [1, 2])
  assert.match(contentOf(dialog), /当前点名测试同名第 1 排 第 2 座/)
  assert.match(contentOf(dialog), /本节课全班已点完/)
  assert.equal(state.pickRandom(), null)
  assert.equal(state.currentPicked.value.id, 2)
  state.resetRollCall()
  await nextTick()
  assert.doesNotMatch(contentOf(dialog), /本节课全班已点完|当前点名/)
  state.pickRandom()
  pressKey('Escape', dialog)
  await setImmediate()
  assert.equal(open.value, false)
  assert.equal(dom.doc.activeElement, origin)
  dom.doc.fullscreenEnabled = false
  open.value = true
  await nextTick()
  assert.deepEqual(state.calledIds.value, [])
  assert.doesNotMatch(contentOf(state.root.value), /切换全屏/)
  assert.match(contentOf(state.root.value), /随机点名/)
})

test('pending App lock hides the rendered shell before exiting classroom fullscreen and resumes the same session', async t => {
  desktopWindow(t)
  const dom = createTestDom(t)
  const pending = Promise.withResolvers()
  const failed = Promise.withResolvers()
  const lateLock = Promise.withResolvers()
  const lockAttempts = [pending, failed, lateLock]
  let app, classroom
  const notices = t.mock.method(ElMessage, 'error', () => {})
  mockIPC(command => {
    if (command === 'app_lock_status') return unlocked
    if (command === 'lock_app') {
      assert.equal(app.workspaceConcealed.value, true)
      return lockAttempts.shift().promise
    }
    return []
  }, { shouldMockEvents: true })
  const classroomView = withTemplateState(ClassroomView, value => { classroom = value }, classroomControls)
  dom.mount(withTemplateState(AppView, value => { app = value }, {
    ElConfigProvider: 'div', ElButton: 'button', ElIcon: 'span', ElOption: 'option', ElSelect: 'select', ElTag: 'span',
    UiThemeSwitcher: 'div', DashboardInsights: 'div', UiSectionHeader: 'header', GlobalSearchDialog: 'div',
    Seating: { setup(_props, { expose }) {
      expose({ isBusy: () => false, hasUnsavedChanges: () => true })
      return () => h(classroomView, { projection: projectionFixture, randomFn: () => 0 })
    } },
    LockScreen: 'div',
  }))
  t.after(clearMocks)
  await setImmediate()
  app.page.value = 'seating'
  await nextTick()
  const shell = findNodes(dom.root, node => node.props.class === 'app-shell')[0]
  const dialog = classroom.root.value
  const fullscreenExits = []
  dom.doc.exitFullscreen = async () => {
    fullscreenExits.push([dom.doc.fullscreenElement, shell.style.display, shell.props.inert, dialog.style.display])
    dom.setFullscreen(null)
  }
  await classroom.toggleFullscreen()
  assert.equal(dom.doc.fullscreenElement, dialog)
  assert.equal(pressKey('Escape', dialog).defaultPrevented, false)
  await classroom.toggleFullscreen()
  assert.equal(dom.doc.fullscreenElement, null)
  assert.equal(classroom.root.value, dialog)
  fullscreenExits.length = 0
  await classroom.toggleFullscreen()
  classroom.pickRandom()
  const lockShortcut = pressKey('L', dialog, { code: 'KeyL', ctrlKey: true, shiftKey: true })
  assert.ok(lockShortcut.defaultPrevented)
  assert.equal(pressKey(' ', dialog).defaultPrevented, false)
  await setImmediate()
  assert.equal(app.lockPending.value, true)
  assert.equal(app.appLock.value.locked, false)
  assert.deepEqual(fullscreenExits, [[dialog, 'none', true, 'none']])
  assert.deepEqual(classroom.calledIds.value, [1])
  pending.resolve(locked)
  await setImmediate()
  assert.equal(shell.style.display, 'none')
  await app.enterWorkspace(unlocked)
  await setImmediate()
  assert.equal(shell.style.display, undefined)
  assert.equal(classroom.root.value, dialog)
  assert.equal(dom.doc.activeElement, dialog)
  assert.deepEqual(classroom.calledIds.value, [1])

  const other = dom.element('div')
  dom.setFullscreen(other)
  const lockFailure = app.lockWorkspace()
  await setImmediate()
  assert.equal(shell.style.display, 'none')
  assert.equal(fullscreenExits.length, 1)
  assert.equal(dom.doc.fullscreenElement, other)
  failed.reject('锁定失败')
  await lockFailure
  await setImmediate()
  assert.equal(shell.style.display, undefined)
  assert.equal(notices.mock.callCount(), 1)
  assert.equal(classroom.root.value, dialog)
  assert.match(contentOf(dialog), /锁定失败，请重试/)

  dom.setFullscreen(null)
  const lateFullscreen = Promise.withResolvers()
  dialog.requestFullscreen = async () => {
    await lateFullscreen.promise
    dom.setFullscreen(dialog)
  }
  const entering = classroom.toggleFullscreen()
  const locking = app.lockWorkspace()
  await setImmediate()
  assert.equal(fullscreenExits.length, 1)
  lateFullscreen.resolve()
  await entering
  assert.deepEqual(fullscreenExits[1], [dialog, 'none', true, 'none'])
  lateLock.resolve(locked)
  await locking
})

function reviewExam(id, classId = 1, date = '2026-9-5') {
  return {
    id, class_id: classId, name: `测试考试 ${id}`, exam_date: date,
    subjects: [{ id: id * 10, name: '数学', full_score: 10000 }],
  }
}

const reviewStudent = { student_id: 1, student_no: '001', name: '历史学生', active: false }

function distributionFixture(average = 8800) {
  return {
    status: 'scored', full_score: 10000, roster_count: 1, inactive_in_roster_count: 1,
    scored_count: 1, absent_count: 0, unentered_count: 0, incomplete_total_count: 0,
    zero_score_count: 0, partial_total_count: 0, average, median: average, maximum: average, minimum: average,
    reach_60_count: 1, reach_60_bp: 10000, reach_90_count: 0, reach_90_bp: 0,
    bands: [{ minimum_percent: 80, minimum_score: 8000, maximum_score: 8999, count: 1, ratio_bp: 10000 }],
    grade_counts: { A: 1 },
  }
}

test('review renders the three views, ranks by scored samples, and draws independent trend gaps', async t => {
  const dom = createTestDom(t)
  const calls = []
  const examList = ref([reviewExam(3, 1, '2026-10-01'), reviewExam(2)])
  const comparison = {
    comparable_scale: 'limited', full_score_changed: true, scoring_subjects_changed: true, grading_mode_changed: true,
    base_full_score: 10000, target_full_score: 15000, base_average: 6000, target_average: 9000,
    base_scored_count: 40, target_scored_count: 18, both_scored_count: 1,
    cohort_base_average: 6000, cohort_target_average: 10000, cohort_average_delta: 4000,
    rows: [{ ...reviewStudent, base_status: 'scored', target_status: 'scored',
      base_score: 6000, base_rate_bp: 6000, base_rank: 3, base_grade: 'D',
      target_score: 10000, target_rate_bp: 6667, target_rank: 2, target_grade: 'C', rank_delta: 1 }],
  }
  const points = [
    { status: 'scored', score: 0, score_rate_bp: 0, class_average_rate_bp: 7000 },
    { status: 'absent', score: null, score_rate_bp: null, class_average_rate_bp: 8000 },
    { status: 'unentered', score: null, score_rate_bp: null, class_average_rate_bp: null },
    { status: 'scored', score: 8500, score_rate_bp: 8500, class_average_rate_bp: 8000 },
  ].map((point, index) => ({ ...point, exam_id: index + 1, exam_name: `考试 ${index + 1}`, exam_date: '', full_score: 10000 }))
  mockIPC((command, args) => {
    calls.push([command, args])
    if (command === 'score_distribution') return distributionFixture()
    if (command === 'compare_exams') return comparison
    if (command === 'list_review_students') return [reviewStudent]
    if (command === 'student_score_trend') return { points }
    throw new Error(command)
  })
  t.after(clearMocks)
  let review
  const component = withTemplateState(ReviewView, value => { review = value })
  dom.mount({ setup: () => () => h(component, { active: true, classId: 1, exams: examList.value, currentExamId: 3 }) })
  await setImmediate()
  assert.deepEqual(calls.at(-1), ['score_distribution', { examId: 3, subjectId: null }])
  assert.match(contentOf(dom.root), /最高分／最低分88 \/ 88.*达 60%1 · 100%/)
  review.distributionSubjectId.value = 30
  await setImmediate()
  assert.deepEqual(calls.at(-1), ['score_distribution', { examId: 3, subjectId: 30 }])

  review.view.value = 'comparison'
  await setImmediate()
  assert.deepEqual(calls.at(-1), ['compare_exams', { classId: 1, baseExamId: 2, targetExamId: 3, subjectName: null }])
  const compareText = contentOf(dom.root)
  assert.match(compareText, /计分科目不同.*3 \/ 40.*2 \/ 18/)
  assert.doesNotMatch(compareText, /按分差统计进退步/)
  review.comparisonSubjectName.value = '数学'
  await setImmediate()
  assert.equal(calls.at(-1)[1].subjectName, '数学')
  review.search.value = '无此学生'
  await nextTick()
  assert.match(contentOf(dom.root), /当前筛选条件下暂无学生记录/)

  review.view.value = 'trend'
  await setImmediate()
  assert.deepEqual(calls.slice(-2), [
    ['list_review_students', { classId: 1 }],
    ['student_score_trend', { classId: 1, studentId: 1, subjectName: null }],
  ])
  const svg = findNodes(dom.root, node => node.tag === 'svg')[0]
  assert.equal(svg.props['aria-label'], '历次考试学生与班级均分得分率折线图')
  const student = findNodes(svg, node => node.props.class === 'student-rate')[0]
  const classAverage = findNodes(svg, node => node.props.class === 'class-rate')[0]
  assert.deepEqual(student.props.d.match(/[ML]/g), ['M', 'M'])
  assert.match(student.props.d, /^M \d+ 208/)
  assert.deepEqual(classAverage.props.d.match(/[ML]/g), ['M', 'L', 'M'])
  assert.equal(findNodes(svg, node => node.tag === 'circle').length, 5)
  assert.match(contentOf(dom.root), /历史学生（停用）.*缺考.*未录入/)

  examList.value = [reviewExam(3)]
  review.view.value = 'comparison'
  const priorComparisons = calls.filter(([command]) => command === 'compare_exams').length
  await setImmediate()
  assert.match(contentOf(dom.root), /请先为本班录入至少两场考试/)
  assert.equal(calls.filter(([command]) => command === 'compare_exams').length, priorComparisons)
})

test('review ignores stale responses and errors across class, subject, and tab changes', async t => {
  const dom = createTestDom(t)
  const classId = ref(1)
  const active = ref(true)
  const exams = [reviewExam(1), reviewExam(2, 2)]
  const requests = []
  mockIPC((command, args) => {
    assert.equal(command, 'score_distribution')
    const pending = Promise.withResolvers()
    requests.push({ ...pending, args })
    return pending.promise
  })
  t.after(clearMocks)
  let review
  const component = withTemplateState(ReviewView, value => { review = value })
  dom.mount({ setup: () => () => h(component, { active: active.value, classId: classId.value, exams }) })
  await setImmediate()
  assert.equal(requests[0].args.examId, 1)
  classId.value = 2
  await setImmediate()
  assert.equal(requests[1].args.examId, 2)
  requests[0].reject('过期班级错误')
  await setImmediate()
  assert.equal(review.distributionLoading.value, true)
  assert.equal(review.distributionError.value, '')
  requests[1].resolve(distributionFixture(5500))
  await setImmediate()
  assert.equal(review.distribution.value.average, 5500)

  review.distributionSubjectId.value = 20
  await setImmediate()
  assert.equal(review.distribution.value, null)
  assert.equal(requests[2].args.subjectId, 20)
  active.value = false
  await setImmediate()
  requests[2].resolve(distributionFixture(1200))
  await setImmediate()
  assert.equal(review.distribution.value, null)
  assert.equal(review.distributionLoading.value, false)
  active.value = true
  await setImmediate()
  requests[3].resolve(distributionFixture(7100))
  await setImmediate()
  assert.equal(review.distribution.value.average, 7100)
})

test('scores ignores out-of-order exams and rows when changing class and exam', async t => {
  const dom = createTestDom(t)
  const classId = ref(1)
  const slowExams = Promise.withResolvers()
  const slowRows = Promise.withResolvers()
  const oldRows = Promise.withResolvers()
  const errors = t.mock.method(ElMessage, 'error', () => {})
  mockIPC((command, args) => {
    if (command === 'list_exams') {
      if (args.classId === 1) return slowExams.promise
      return args.classId === 2 ? [reviewExam(21, 2), reviewExam(22, 2), reviewExam(23, 2)] : [reviewExam(31, 3)]
    }
    if (command === 'list_scores') {
      if (args.examId === 21) return slowRows.promise
      if (args.examId === 23) return oldRows.promise
      return [{ student_id: args.examId, details: [] }]
    }
    return []
  })
  t.after(clearMocks)
  let scores
  const editor = { ...Scores, setup(props, context) {
    scores = Scores.setup(props, context)
    return () => null
  } }
  dom.mount({ setup: () => () => h(editor, { classId: classId.value }) })
  await setImmediate()
  classId.value = 2
  await setImmediate()
  await scores.changeExam(22)
  slowExams.resolve([reviewExam(1)])
  slowRows.resolve([{ student_id: 21, details: [] }])
  await setImmediate()
  assert.deepEqual(scores.exams.value.map(exam => exam.id), [21, 22, 23])
  assert.equal(scores.rows.value[0].student_id, 22)
  const changing = scores.changeExam(23)
  await setImmediate()
  assert.deepEqual(scores.rows.value, [])
  assert.equal(scores.scoreSnapshot.value, null)
  classId.value = 3
  await setImmediate()
  oldRows.reject('过期考试错误')
  await changing
  assert.equal(scores.examId.value, 31)
  assert.equal(scores.rows.value[0].student_id, 31)
  assert.equal(errors.mock.callCount(), 0)
})

test('saving and importing scores refreshes review when returning to the tab', async t => {
  const dom = createTestDom(t)
  const exam = reviewExam(1)
  const row = { ...reviewStudent, active: true, details: [], remark: '' }
  const reviewScores = []
  let recordedScore = 0
  mockIPC((command, args) => {
    if (command === 'list_exams') return [exam]
    if (command === 'list_scores') return [row]
    if (command === 'save_scores') {
      recordedScore = Number(args.input[0].value) * 100
      return null
    }
    if (command === 'score_distribution') {
      reviewScores.push(recordedScore)
      return distributionFixture(recordedScore)
    }
    return []
  })
  t.after(clearMocks)
  t.mock.method(ElMessage, 'success', () => {})
  let scores
  const editor = { ...Scores, setup(props, context) {
    scores = Scores.setup(props, context)
    return () => h(ReviewView, {
      classId: props.classId, exams: scores.exams.value, currentExamId: scores.examId.value,
      active: scores.activeTab.value === 'review', revision: scores.reviewRevision.value,
    })
  } }
  dom.mount(editor, { classId: 1 })
  await setImmediate()
  scores.activeTab.value = 'review'
  await setImmediate()
  assert.deepEqual(reviewScores, [0])
  scores.activeTab.value = 'scores'
  await scores.editScore(row)
  scores.updateScoreInput(10, '80')
  await scores.saveScore()
  scores.activeTab.value = 'review'
  await setImmediate()
  assert.deepEqual(reviewScores, [0, 8000])
  scores.activeTab.value = 'io'
  recordedScore = 9000
  await scores.finishImport()
  assert.equal(scores.reviewRevision.value, 2)
  scores.activeTab.value = 'review'
  await setImmediate()
  assert.deepEqual(reviewScores, [0, 8000, 9000])
  const source = readFileSync(new URL('../src/Scores.vue', import.meta.url), 'utf8')
  assert.match(source, /<ScoreReview\s+:active="activeTab === 'review'"[\s\S]*?:revision="reviewRevision"/)
})


const importWorkbookFixture = (token, automatic = true) => ({
  session_token: token, file_name: 'test.xlsx', sheet_index: 0, header_row: 1, auto_template_matched: automatic,
  sheets: [{ index: 0, name: 'Sheet1' }, { index: 1, name: 'Sheet2' }],
})
const importInspectionFixture = (args) => ({
  sheet_name: 'Sheet' + (args.sheetIndex + 1), header_row: args.headerRow, template_compatible: true,
  columns: [], sample_rows: [], suggested_mappings: [{ col_index: 3, field: 'student_no' }, { col_index: 4, field: 'subject:10' }],
})
const importPreviewFixture = (token, errors = []) => ({
  preview_token: token, errors, total_errors: errors.length,
  stats: { students: 1, affected_students: 1, additions: 1, replacements: 0, clears: 0, remark_changes: 0 },
})

test('score import follows score readiness, rejects a protected student, and revalidates any changes', async t => {
  const dom = createTestDom(t)
  const slowRows = Promise.withResolvers()
  const calls = []
  let importState, scores
  let failRefresh = false
  mockIPC((command, args) => {
    calls.push([command, args])
    if (command === 'list_exams') return [reviewExam(1), reviewExam(2)]
    if (command === 'list_scores') {
      if (failRefresh) return Promise.reject('刷新失败')
      if (args.examId === 2) return slowRows.promise
      return []
    }
    if (command === 'open_import_workbook') return importWorkbookFixture('score-' + args.examId)
    if (command === 'inspect_import_sheet') return importInspectionFixture(args)
    if (command === 'preview_mapped_import') {
      return args.updateExisting ? importPreviewFixture('ready') : importPreviewFixture(null, [
        { coordinate: 'Sheet1!D7', message: '该学生已有成绩或备注，请启用覆盖已有成绩' },
      ])
    }
    return []
  })
  t.after(clearMocks)
  t.mock.method(ElMessage, 'error', () => {})
  t.mock.method(ElMessage, 'success', () => {})
  const assistant = { ...ImportAssistant, setup(props, context) {
    importState = ImportAssistant.setup(props, context)
    return () => null
  } }
  const editor = { ...Scores, setup(props, context) {
    scores = Scores.setup(props, context)
    return () => h(assistant, {
      mode: 'scores', classId: props.classId, examId: scores.examId.value,
      disabled: !scores.scoresReady.value || scores.saving.value,
      beforeOpen: scores.canLeave, onOpened: scores.closeEditorsForImport, onCommitted: scores.finishImport,
    })
  } }
  dom.mount(editor, { classId: 1 })
  await setImmediate()
  const switching = scores.changeExam(2)
  await nextTick()
  assert.equal(scores.scoresReady.value, false)
  await importState.chooseFile()
  assert.ok(!calls.some(([command]) => command === 'open_import_workbook'))
  slowRows.resolve([])
  await switching
  await nextTick()
  await importState.chooseFile()
  assert.equal(importState.expanded.value, false)
  assert.equal(importState.preview.value.errors[0].coordinate, 'Sheet1!D7')
  await importState.commit()
  assert.ok(!calls.some(([command]) => command === 'commit_mapped_import'))

  importState.changeUpdate(true)
  assert.equal(importState.preview.value, null)
  await importState.runPreview()
  importState.changeMapping(4, 'subject:11')
  assert.equal(importState.preview.value, null)
  await importState.runPreview()
  assert.equal(calls.filter(([command]) => command === 'preview_mapped_import').at(-1)[1].mappings[1].field, 'subject:11')
  failRefresh = true
  await Promise.all([importState.commit(), importState.commit()])
  await setImmediate()
  assert.deepEqual(calls.filter(([command]) => command === 'commit_mapped_import').map(([, args]) => args), [
    { sessionToken: 'score-2', previewToken: 'ready' },
  ])
  assert.equal(scores.reviewRevision.value, 1)
  assert.equal(scores.scoresReady.value, false)
  const source = readFileSync(new URL('../src/Scores.vue', import.meta.url), 'utf8')
  assert.match(source, /<ExcelImportAssistant[\s\S]*?:disabled="saving \|\| !scoresReady"[\s\S]*?@committed="finishImport"/)
})

test('import assistant drops late previews and native picks on exam or class changes', async t => {
  const dom = createTestDom(t)
  const delayedPreview = Promise.withResolvers()
  const delayedOpen = Promise.withResolvers()
  const classId = ref(1)
  const examId = ref(10)
  const calls = []
  let state
  mockIPC((command, args) => {
    calls.push([command, args])
    if (command === 'open_import_workbook') {
      if (args.examId === 20) return delayedOpen.promise
      return importWorkbookFixture('multi-sheet', false)
    }
    if (command === 'inspect_import_sheet') return importInspectionFixture(args)
    if (command === 'preview_mapped_import') return delayedPreview.promise
    return null
  })
  t.after(clearMocks)
  const assistant = { ...ImportAssistant, setup(props, context) {
    state = ImportAssistant.setup(props, context)
    return () => null
  } }
  dom.mount({ setup: () => () => h(assistant, { mode: 'scores', classId: classId.value, examId: examId.value }) })
  await state.chooseFile()
  assert.equal(state.expanded.value, true)
  assert.equal(state.preview.value, null)
  state.changeSheet(1)
  await setImmediate()
  state.changeHeader(5)
  await setImmediate()
  assert.deepEqual(calls.filter(([command]) => command === 'inspect_import_sheet').at(-1)[1], {
    sessionToken: 'multi-sheet', sheetIndex: 1, headerRow: 5,
  })
  const previewing = state.runPreview()
  await nextTick()
  examId.value = 20
  await nextTick()
  delayedPreview.resolve(importPreviewFixture('obsolete'))
  await previewing
  assert.equal(state.workbook.value, null)
  assert.equal(state.preview.value, null)
  const opening = state.chooseFile()
  await setImmediate()
  classId.value = 2
  await nextTick()
  delayedOpen.resolve(importWorkbookFixture('late-picker'))
  await opening
  assert.equal(state.workbook.value, null)
  assert.deepEqual(calls.filter(([command]) => command === 'discard_import_session').map(([, args]) => args.sessionToken), [
    'multi-sheet', 'late-picker',
  ])
})

const groupRosterFixture = {
  students: [1, 2, 3, 4].map(id => ({
    id, name: id <= 2 ? '同名' : '学生 ' + id, student_no: 'secret-' + id,
    gender: '女', score_level: 'A', discipline: '重点关注',
  })),
  relations: [{ first: 1, second: 3, kind: 'avoid_pair' }], avoid_pair_count: 1, prefer_pair_count: 0,
}

test('group draft supports guarded moves, leader swaps, recovery of generation, and safe exports', async t => {
  const calls = []
  const drafts = reactive(new Map())
  const confirms = []
  const responses = [false, true]
  t.mock.method(ElMessageBox, 'confirm', message => {
    confirms.push(message)
    return responses.shift() ? Promise.resolve() : Promise.reject('cancel')
  })
  t.mock.method(ElMessage, 'success', () => {})
  const state = await mount(t, ClassroomGroups, { classId: 1, className: '测试班', drafts }, (command, args) => {
    calls.push([command, args])
    if (command === 'list_group_inputs') return groupRosterFixture
    if (command === 'generate_groups') return {
      groups: [{ member_ids: [1, 2], leader_id: null }, { member_ids: [3, 4], leader_id: null }],
      max_group_size: 2,
    }
    return true
  })
  assert.equal(state.state.value.config.apply_relations, false)
  Object.assign(state.state.value.config, { apply_relations: true, sizing: 'by_max_size', maxSize: 2 })
  await state.generate()
  assert.equal(calls.at(-1)[1].request.apply_relations, true)
  state.moveStudent(1, 2)
  assert.equal(state.error.value, '目标组已达到人数上限')
  state.removeGroup(1)
  assert.equal(state.error.value, '只能删除空组')
  state.toggleLeader(1, 1)
  state.toggleLeader(2, 3)
  state.selectSwap(1)
  state.selectSwap(3)
  assert.deepEqual(state.groups.value.map(group => [group.member_ids, group.leader_id]), [[[3, 2], null], [[1, 4], null]])
  state.undo()
  assert.deepEqual(state.groups.value.map(group => [group.member_ids, group.leader_id]), [[[1, 2], 1], [[3, 4], 3]])
  state.moveStudent(4, 0)
  state.moveStudent(1, 2)
  assert.equal(state.error.value, '这次移动或交换违反禁止同组关系')
  assert.deepEqual(state.unassigned.value, [4])
  state.renameStudent(1, '同名甲')
  state.renameGroup(1, '讨论组')
  state.addGroup()
  assert.equal(state.groups.value.length, 3)
  state.removeGroup(3)
  await state.share('export')
  assert.ok(!calls.some(([command]) => command === 'export_groups'))
  await state.share('export')
  assert.equal(confirms.length, 2)
  assert.match(confirms[0], /1 名学生未分组/)
  const exportPayload = calls.at(-1)[1]
  assert.deepEqual(exportPayload.groups, [
    { name: '讨论组', members: [{ display_name: '同名甲', is_leader: true }, { display_name: '同名', is_leader: false }] },
    { name: '第 2 组', members: [{ display_name: '学生 3', is_leader: true }] },
  ])
  assert.doesNotMatch(JSON.stringify(exportPayload), /secret|student_no|score_level|discipline|重点关注/)
  state.restoreGenerated()
  assert.deepEqual(state.unassigned.value, [])
  assert.deepEqual(state.groups.value.map(group => group.leader_id), [null, null])
  assert.equal(state.groups.value[0].name, '')
  state.undo()
  assert.deepEqual(state.unassigned.value, [4])
})

test('group drafts persist by class across component mounts, prune missing IDs, and clear after recovery', async t => {
  const dom = createTestDom(t)
  const active = ref(true)
  const classId = ref(1)
  const drafts = reactive(new Map())
  let phase = 0
  let groups
  mockIPC((command, args) => {
    if (command === 'list_group_inputs') return args.classId === 1
      ? { ...groupRosterFixture, students: groupRosterFixture.students.slice(phase) }
      : { students: [], relations: [] }
    if (command === 'generate_groups') return { groups: [{ member_ids: [1, 2, 3, 4] }], max_group_size: null }
    return []
  })
  t.after(clearMocks)
  const view = { ...ClassroomGroups, setup(props, context) {
    groups = ClassroomGroups.setup(props, context)
    return () => null
  } }
  dom.mount({ setup: () => () => active.value ? h(view, { classId: classId.value, drafts }) : null })
  await setImmediate()
  groups.state.value.config.groupCount = 1
  await groups.generate()
  groups.renameGroup(1, '留存的组名')
  classId.value = 2
  await setImmediate()
  assert.equal(groups.draft.value, null)
  active.value = false
  await nextTick()
  classId.value = 1
  phase = 1
  active.value = true
  await setImmediate()
  assert.equal(groups.groups.value[0].name, '留存的组名')
  assert.deepEqual(groups.groups.value[0].member_ids, [2, 3, 4])
  assert.equal(groups.rosterChanged.value, true)
  groups.undo()
  assert.ok(!groups.groups.value[0].member_ids.includes(1))

  const app = await mount(t, App, {}, () => [])
  app.groupDrafts.set(1, drafts.get(1))
  app.groupDrafts.set(2, drafts.get(2))
  await app.handleRecoveryChanged()
  assert.equal(app.groupDrafts.size, 0)
  const source = readFileSync(new URL('../src/App.vue', import.meta.url), 'utf8')
  assert.match(source, /@recovery-changed="handleRecoveryChanged"/)
  assert.match(source, /<ClassroomGroups[\s\S]*?:drafts="groupDrafts"/)
})

test('group projection hides before delayed fullscreen exits and restores focus with Escape', async t => {
  const dom = createTestDom(t)
  const origin = dom.element('button')
  origin.parent = dom.root
  origin.focus()
  const hidden = ref(false)
  const lockFailed = ref(false)
  const open = ref(true)
  const pending = Promise.withResolvers()
  let state
  const view = withTemplateState(GroupProjectionView, value => { state = value }, { ElButton: 'button', ElTag: 'span' })
  const shell = () => open.value ? h(view, {
    groups: [{ name: '甲组', members: [{ display_name: '同名甲', is_leader: true, student_no: 'secret' }] }],
    onClose: () => { open.value = false },
  }) : null
  dom.doc.fullscreenEnabled = false
  dom.mount({ setup() {
    provide('workspaceConcealed', hidden)
    provide('workspaceLockFailed', lockFailed)
    return shell
  } })
  await nextTick()
  const dialog = state.root.value
  const exits = []
  dialog.requestFullscreen = async () => {
    await pending.promise
    dom.setFullscreen(dialog)
  }
  dom.doc.exitFullscreen = async () => {
    exits.push([dialog.style.display, dialog.props.inert])
    dom.setFullscreen(null)
  }
  state.canFullscreen.value = true
  const fullscreen = state.enterFullscreen()
  hidden.value = true
  await nextTick()
  assert.equal(dialog.style.display, 'none')
  pending.resolve()
  await fullscreen
  assert.equal(dom.doc.fullscreenElement, null)
  assert.deepEqual(exits, [['none', true]])
  hidden.value = false
  lockFailed.value = true
  await nextTick()
  assert.match(contentOf(dialog), /锁定失败/)
  assert.match(contentOf(dialog), /同名甲/)
  assert.doesNotMatch(contentOf(dialog), /secret/)
  assert.ok(pressKey('Escape', dialog).defaultPrevented)
  await setImmediate()
  assert.equal(open.value, false)
  assert.equal(dom.doc.activeElement, origin)

  dom.doc.fullscreenEnabled = true
  open.value = true
  await setImmediate()
  assert.equal(dom.doc.fullscreenElement, state.root.value)
  dom.setFullscreen(null)
  await setImmediate()
  assert.equal(open.value, false)
  assert.equal(dom.doc.activeElement, origin)
})

test('third phase dictionaries match and localize Excel addresses and dynamic group notices', t => {
  t.after(() => setLocale('zh-Hans'))
  const messages = JSON.parse(readFileSync(new URL('../src/locales/messages.json', import.meta.url), 'utf8'))
  const keys = Object.keys(messages.en).sort()
  for (const { id } of languages) {
    setLocale(id)
    if (id !== 'zh-Hans') assert.deepEqual(Object.keys(messages[id]).sort(), keys)
    assert.equal(localizeMessage('工作表「Math!D7」超过 10000 行或 200 列'), translate('工作表「{0}」超过 10000 行或 200 列', 'Math!D7'))
    assert.match(translate('工作表「{0}」超过 10000 行或 200 列', 'Math!D7'), /Math!D7/)
    assert.match(translate('显示前 {0} 项错误，共 {1} 项', 200, 250), /200/)
    assert.match(translate('还有 {0} 名学生未分组，确定排除这些学生并继续吗？', 4), /4/)
    assert.ok(translate('另存为课堂分组表').length)
  }
})

test('classroom and review controls, placeholders, and backend errors are localized across five languages', t => {
  t.after(() => setLocale('zh-Hans'))
  const words = [
    ['课堂模式', 'Classroom mode', '課堂模式', '授業モード', '교실 모드'],
    ['成绩复盘', 'Score review', '成績回顧', '成績分析', '성적 분석'],
    ['第 {0} 排 第 {1} 座', 'Row 2, seat 3', '第 2 排第 3 座', '2 列目・座席 3', '2열 3번 좌석'],
    ['两场考试均须开设所选科目', 'Both exams must offer the selected subject.', '兩場考試均須開設所選科目。', '選択した科目は両方の試験に設定されている必要があります。', '두 시험 모두 선택한 과목을 포함해야 합니다.'],
  ]
  for (const [index, language] of languages.entries()) {
    setLocale(language.id)
    assert.equal(translate(words[0][0]), words[0][index])
    assert.equal(translate(words[1][0]), words[1][index])
    assert.equal(translate(words[2][0], 2, 3), index === 0 ? '第 2 排 第 3 座' : words[2][index])
    assert.equal(localizeMessage(words[3][0]), words[3][index])
    assert.match(translate('两场考试满分不同（{0} → {1}）', 100, 150), /100 → 150/)
    assert.doesNotMatch(translate('进步 {0} · 退步 {1} · 持平 {2}', 1, 2, 3), /\{\d+\}/)
  }
})
const examPositions = Array.from({ length: 4 }, (_, i) => ({
  row: Math.floor(i / 2) + 1, column: i % 2 + 1, kind: 'seat', disabled: false,
}))
const examSources = {
  db_generation: 7,
  classes: [
    { id: 1, name: '合成班甲', students: [{ id: 11, class_id: 1, class_name: '合成班甲', student_no: '001', name: '同名考生' }] },
    { id: 2, name: '合成班乙', students: [{ id: 21, class_id: 2, class_name: '合成班乙', student_no: '001', name: '同名考生' }] },
  ],
  classrooms: [{ classroom_id: 10, class_id: 1, class_name: '合成班甲', name: '考场模板',
    rows: 2, columns: 2, podium: 'left', seat_count: 4, positions: examPositions }],
}

function examStats(plan) {
  const active = plan.candidates.filter(candidate => !candidate.excluded)
  const rooms = plan.rooms.map(room => {
    const seats = room.positions.filter(p => p.kind === 'seat' && !p.disabled)
      .sort((a, b) => plan.numbering_mode === 'row_major' ? a.row - b.row || a.column - b.column
        : a.column - b.column || (a.column % 2 ? a.row - b.row : b.row - a.row))
      .map(({ row, column }, i) => ({ row, column, seat_no: String(i + 1).padStart(2, '0') }))
    return { room_id: room.id, assigned_count: plan.assignments.filter(a => a.room_id === room.id).length,
      capacity: seats.length, conflict_count: 0, seats }
  })
  return { candidate_count: active.length, excluded_count: plan.candidates.length - active.length,
    assigned_count: plan.assignments.length, capacity: rooms.reduce((total, room) => total + room.capacity, 0),
    unassigned_candidate_ids: active.filter(c => !plan.assignments.some(a => a.candidate_id === c.id)).map(c => c.id),
    rooms, conflicts: [] }
}

function examDetail() {
  const data = {
    id: '10', name: '合成考场方案', note: '', confirmed: false, revision: 1,
    strategy: 'spread_class', fill_mode: 'sequential', numbering_mode: 'snake_column',
    exam_no_prefix: 'E', next_exam_no: 3, seed: '42', source_class_ids: [1, 2],
    candidates: examSources.classes.map(({ students: [student] }, i) => ({
      id: i + 5, student_id: student.id, class_id: student.class_id, student_no: student.student_no,
      class_name: student.class_name, student_name: student.name, excluded: false, exam_no: `E000${i + 1}`,
    })),
    rooms: [1, 2].map(id => ({
      id, room_order: id, room_code: `0${id}`, room_name: '考场模板', rows: 2, columns: 2, podium: 'left',
      positions: examPositions,
    })),
    assignments: [
      { candidate_id: 5, room_id: 1, row: 1, column: 1, locked: false },
      { candidate_id: 6, room_id: 2, row: 1, column: 1, locked: false },
    ],
  }
  return JSON.parse(JSON.stringify({ ...data, evaluation: examStats(data) }))
}

test('exam navigation is cross-class and the editor guards discarded changes', async t => {
  const app = await mount(t, App, {}, () => [])
  assert.equal(app.showGlobalClassPicker.value, true)
  await app.navigate('examRooms')
  assert.equal(app.page.value, 'examRooms')
  assert.equal(app.showGlobalClassPicker.value, false)
  await app.handleRecoveryChanged()
  assert.equal(app.recoveryVersion.value, 1)

  let discard = false
  const confirmation = t.mock.method(ElMessageBox, 'confirm', async () => {
    if (!discard) throw 'cancel'
  })
  const state = await mount(t, ExamRooms, { recoveryVersion: 1 }, command =>
    command === 'list_exam_room_sources' ? examSources : [])
  state.newPlan()
  state.draft.value.name = '未保存考场'
  await state.returnToList()
  assert.equal(state.draft.value.name, '未保存考场')
  discard = true
  await state.returnToList()
  assert.equal(state.draft.value, null)
  assert.equal(confirmation.mock.callCount(), 2)
})

test('exam workbench keeps duplicate student numbers distinct and edits cloned templates independently', async t => {
  const calls = []
  const state = await mount(t, ExamRooms, { recoveryVersion: 0 }, (command, args) => {
    calls.push(command)
    if (command === 'list_exam_room_sources') return examSources
    if (command === 'list_exam_arrangements') return []
    if (command === 'validate_exam_arrangement') return examStats(args.arrangement)
    assert.fail(command)
  })
  state.newPlan()
  await state.setClasses([1, 2])
  assert.equal(state.evaluation.value.candidate_count, 2)
  assert.deepEqual(state.draft.value.candidates.map(c => [c.student_id, c.student_no, c.student_name]), [
    [11, '001', '同名考生'], [21, '001', '同名考生'],
  ])
  const [a, b] = state.draft.value.candidates
  await state.toggleExcluded(a.id)
  assert.deepEqual(state.evaluation.value.unassigned_candidate_ids, [b.id])
  await state.toggleExcluded(a.id)
  state.classroomId.value = 10
  await state.addRoom()
  await state.addRoom()
  assert.equal(state.draft.value.rooms.length, 2)
  state.sealing.value = true
  await state.clickSeat(state.slotsByKey.value.get('1:1'))
  assert.equal(state.currentStats.value.capacity, 3)
  assert.equal(state.draft.value.rooms[0].positions[0].disabled, false)
  assert.equal(examSources.classrooms[0].positions[0].disabled, false)
  await state.setOption('numbering_mode', 'row_major')
  assert.equal(state.slotsByKey.value.get('1:2').seat_no, '01')
  state.undo()
  assert.equal(state.draft.value.numbering_mode, 'snake_column')
  assert.equal(calls.filter(command => command === 'validate_exam_arrangement').length, 7)
})

test('exam draft deletion sends the exact ID of the draft shown in the confirmation', async t => {
  const first = { id: '9007199254740992', name: '草稿甲', revision: 1 }
  const second = { id: '9007199254740993', name: '草稿乙', revision: 1 }
  let plans = [first, second]
  const confirm = t.mock.method(ElMessageBox, 'confirm', async () => {})
  const deleteCalls = []
  const state = await mount(t, ExamRooms, { recoveryVersion: 0 }, (command, args) => {
    if (command === 'list_exam_room_sources') return examSources
    if (command === 'list_exam_arrangements') return plans
    if (command === 'delete_exam_arrangement') {
      deleteCalls.push(args)
      plans = plans.filter(plan => plan.id !== args.id)
      return
    }
    assert.fail(command)
  })
  await state.remove(state.list.value[1])
  assert.equal(confirm.mock.callCount(), 1)
  assert.equal(confirm.mock.calls[0].arguments[0], '删除草稿「草稿乙」？')
  assert.deepEqual(deleteCalls, [{ id: second.id, expectedRevision: 1, expectedDbGeneration: 7 }])
  assert.deepEqual(state.list.value, [first])
})

test('exam workbench swaps and moves across rooms, blocks locked assignments, and undoes the last move', async t => {
  const validation = []
  const state = await mount(t, ExamRooms, { recoveryVersion: 0 }, (command, args) => {
    if (command === 'list_exam_room_sources') return examSources
    if (command === 'list_exam_arrangements') return []
    if (command === 'get_exam_arrangement') return examDetail()
    if (command === 'validate_exam_arrangement') {
      validation.push(args)
      return examStats(args.arrangement)
    }
    assert.fail(command)
  })
  await state.openPlan('10')
  assert.equal(state.dirty.value, false)
  const seat = coordinate => state.slotsByKey.value.get(coordinate)
  const placements = () => state.draft.value.assignments.map(a => [a.candidate_id, a.room_id, a.row, a.column])
  await state.clickSeat(seat('1:1'))
  await state.toggleLock()
  await state.clickSeat(seat('2:1'))
  assert.match(state.error.value, /01.*01/)
  assert.equal(validation.length, 1)
  assert.equal(state.selectedLocked.value, true)
  await state.toggleLock()
  await state.clickSeat(seat('2:1'))
  assert.deepEqual(placements(), [[5, 1, 2, 1], [6, 2, 1, 1]])

  await state.clickSeat(seat('2:1'))
  state.roomId.value = 2
  await state.clickSeat(seat('1:1'))
  assert.deepEqual(placements(), [[5, 2, 1, 1], [6, 1, 2, 1]])
  await state.clickSeat(seat('1:1'))
  state.roomId.value = 1
  await state.clickSeat(seat('1:2'))
  assert.deepEqual(placements(), [[5, 1, 1, 2], [6, 1, 2, 1]])
  assert.equal(state.currentStats.value.assigned_count, 2)
  assert.equal(state.statsById.value.get(2).assigned_count, 0)
  assert.deepEqual(state.draft.value.candidates.map(c => c.exam_no), ['E0001', 'E0002'])
  state.undo()
  assert.deepEqual(placements(), [[5, 2, 1, 1], [6, 1, 2, 1]])
  assert.equal(state.previous.value, null)
  assert.equal(state.dirty.value, true)

  state.roomId.value = 1
  await state.clickSeat(seat('2:1'))
  await state.toggleLock()
  state.sealing.value = true
  await state.clickSeat(seat('2:1'))
  assert.match(state.error.value, /解锁考场 01 的座位 02/)
  assert.equal(seat('2:1').disabled, false)
  assert.ok(validation.every(item => Array.isArray(item.previousAssignments)))
})

test('exam generation keeps the database generation from loaded sources and enforces the room limit', async t => {
  const calls = []
  const state = await mount(t, ExamRooms, { recoveryVersion: 0 }, (command, args) => {
    calls.push([command, args])
    if (command === 'list_exam_room_sources') return examSources
    if (command === 'list_exam_arrangements') return []
    if (command === 'get_exam_arrangement') return { ...examDetail(), db_generation: 7 }
    if (command === 'generate_exam_arrangement') return { ...examDetail(), db_generation: 0 }
    if (command === 'save_exam_arrangement') return { ...examDetail(), db_generation: 7, revision: 2 }
    assert.fail(command)
  })
  t.mock.method(ElMessage, 'success', () => {})
  await state.openPlan('10')
  await state.generate()
  await state.save()
  for (const command of ['list_exam_arrangements', 'get_exam_arrangement', 'save_exam_arrangement']) {
    assert.equal(calls.find(([name]) => name === command)?.[1].expectedDbGeneration, 7, command)
  }
  state.classroomId.value = 10
  state.draft.value.rooms[1].room_order = 10_000
  await state.addRoom()
  assert.equal(state.draft.value.rooms.length, 2)
  assert.equal(state.error.value, '考场数量或顺序超出上限')
})

test('exam fullscreen is concealed before native exit and a restore revokes pending plan and export responses', async t => {
  const dom = createTestDom(t)
  const hidden = ref(false)
  const recoveryVersion = ref(0)
  const nativeEnter = Promise.withResolvers()
  const pendingOpen = Promise.withResolvers()
  let lateOpen = false
  let state
  let exports = 0
  mockIPC(command => {
    if (command === 'list_exam_room_sources') return examSources
    if (command === 'list_exam_arrangements') return []
    if (command === 'get_exam_arrangement') return lateOpen ? pendingOpen.promise : examDetail()
    if (command === 'export_exam_room_image') { exports++; return true }
    assert.fail(command)
  })
  t.after(clearMocks)
  const view = withTemplateState(ExamRoomsView, value => { state = value }, {
    WorkflowHelp: withTemplateState((await import('../src/WorkflowHelp.vue?render')).default, () => {}, { ElDialog: 'div' }),
    ElButton: 'button', ElInput: 'input', ElOption: 'option', ElSelect: 'select', ElTag: 'span',
  })
  dom.mount({ setup() {
    provide('workspaceConcealed', hidden)
    return () => h(view, { recoveryVersion: recoveryVersion.value })
  } })
  await setImmediate()
  await state.openPlan('10')
  const dialog = state.previewRoot.value
  dialog.requestFullscreen = async () => {
    await nativeEnter.promise
    dom.setFullscreen(dialog)
  }
  const exits = []
  dom.doc.exitFullscreen = async () => {
    exits.push([dialog.style.display, dialog.props.inert])
    dom.setFullscreen(null)
  }
  const entering = state.openPreview()
  await nextTick()
  assert.equal(dialog.props.role, 'dialog')
  hidden.value = true
  await nextTick()
  assert.equal(dialog.style.display, 'none')
  nativeEnter.resolve()
  await entering
  await setImmediate()
  assert.equal(dom.doc.fullscreenElement, null)
  assert.deepEqual(exits, [['none', true]])
  assert.equal(state.preview.value, false)
  hidden.value = false
  await nextTick()

  const pendingFonts = Promise.withResolvers()
  installExamCanvas(t, dom.doc, pendingFonts.promise)
  state.previous.value = { prior: true }
  const pendingImage = state.exportImage('png')
  recoveryVersion.value++
  await nextTick()
  assert.equal(state.draft.value, null)
  assert.equal(state.previous.value, null)
  assert.equal(state.selection.value, null)
  pendingFonts.resolve()
  await pendingImage
  assert.equal(exports, 0)

  await setImmediate()
  lateOpen = true
  const reopening = state.openPlan('10')
  recoveryVersion.value++
  await nextTick()
  pendingOpen.resolve(examDetail())
  await reopening
  await setImmediate()
  assert.equal(state.draft.value, null)
  assert.equal(state.operation.value, '')
})

function installExamCanvas(t, doc = {}, fonts = Promise.resolve()) {
  const pages = []
  const pixel = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAAXNSR0IArs4c6QAAAARnQU1BAACxjwv8YQUAAAAJcEhZcwAADsMAAA7DAcdvqGQAAAANSURBVBhXY/j///9/AAn7A/0FQ0XKAAAAAElFTkSuQmCC'
  doc.fonts = { ready: fonts }
  doc.createElement = () => {
    const page = { text: [], fills: [], strokes: [] }
    pages.push(page)
    const context = {
      scale() {},
      measureText: value => ({ width: value.length * 5 }),
      fillRect: () => page.fills.push(context.fillStyle),
      strokeRect: () => page.strokes.push(context.strokeStyle),
      fillText: (text, x, y) => page.text.push({ text, x, y }),
    }
    return {
      getContext: () => context,
      toBlob: callback => callback(new Blob([Buffer.from(pixel, 'base64')])),
      toDataURL: () => 'data:image/png;base64,' + pixel,
    }
  }
  globalThis.document = doc
  t.after(() => { delete globalThis.document })
  return pages
}

function examPrintLabels() {
  return {
    title: translate('考场平面图'), podium: translate('讲台'), coordinates: translate('排／列'),
    page: translate('第 {0}／{1} 页'), seat: translate('座号'), empty: translate('空座'),
    aisle: translate('过道'), unavailable: translate('不可用'), closed: translate('封座'),
    imageTooLarge: translate('布局超出 PNG 尺寸限制，请使用 PDF 或 Excel'), pngFailed: translate('无法生成 PNG'),
  }
}

test('printed exam seat numbers stay with seats across all podium directions and both views', async t => {
  const pages = installExamCanvas(t)
  t.after(() => setLocale('zh-Hans'))
  const sheet = {
    rows: 3, columns: 4, room_code: '01', room_name: 'Test',
    cells: [
      { row: 1, column: 1, seat_no: '01', kind: 'seat', name: 'Alpha', exam_no: 'E0001', class_name: 'Class A' },
      { row: 3, column: 4, seat_no: '07', kind: 'seat', name: 'Beta', exam_no: 'E0002', class_name: 'Class B' },
      { row: 1, column: 2, kind: 'aisle' },
      { row: 1, column: 3, kind: 'seat', disabled: true },
      { row: 2, column: 4, seat_no: '06', kind: 'seat' },
    ],
  }
  for (const { id } of languages) {
    setLocale(id)
    const labels = examPrintLabels()
    const at = (page, label) => page.text.find(item => item.text === label)
    for (const podium of ['front', 'back', 'left', 'right']) {
      for (const teacher of [false, true]) {
        const png = await renderExamRoom({ ...sheet, podium, teacher }, 'png', labels)
        assert.equal(Buffer.from(png).toString('ascii', 1, 4), 'PNG')
        const page = pages.pop()
        const a = at(page, 'Alpha')
        const b = at(page, 'Beta')
        const p = at(page, labels.podium)
        assert.equal(a.x, at(page, `${labels.seat} 01`).x)
        assert.equal(b.x, at(page, `${labels.seat} 07`).x)
        assert.equal(a.x < b.x, !teacher)
        assert.equal(a.y < b.y, !teacher)
        const axis = podium === 'front' || podium === 'back' ? 'y' : 'x'
        const low = podium === 'front' || podium === 'left'
        assert.equal(p[axis] < Math.min(a[axis], b[axis]), low !== teacher, `${id}: ${podium}, ${teacher}`)
        assert.ok(at(page, labels.aisle) && at(page, labels.closed) && at(page, labels.empty))
        assert.ok(page.fills.every(color => color === '#ffffff') && page.strokes.every(color => color === '#000'))
      }
    }
  }
})

test('a 50 by 50 exam chart prints readable A4 tiles with coordinates and rejects oversized PNG', async t => {
  const pages = installExamCanvas(t)
  const labels = examPrintLabels()
  const sheet = {
    rows: 50, columns: 50, podium: 'right', teacher: false, room_code: '01', room_name: 'Large room',
    cells: [
      { row: 1, column: 1, kind: 'seat', seat_no: '01', name: 'First student', exam_no: 'E0001', class_name: 'A' },
      { row: 50, column: 50, kind: 'seat', seat_no: '2451', name: 'Last student', exam_no: 'E0002', class_name: 'B' },
    ],
  }
  const bytes = await renderExamRoom(sheet, 'pdf', labels)
  const pdf = Buffer.from(bytes).toString('latin1')
  assert.ok(pdf.startsWith('%PDF-'))
  assert.equal([...pdf.matchAll(/\/Type \/Page\b/g)].length, pages.length)
  assert.equal(pages.length, 25)
  for (const [index, page] of pages.entries()) {
    const words = page.text.map(item => item.text)
    assert.ok(words.includes(`${labels.title} · 01 · Large room`))
    assert.ok(words.includes(labels.podium))
    assert.ok(words.includes(translate('第 {0}／{1} 页', index + 1, pages.length)))
  }
  assert.ok(pages[0].text.some(item => item.text === 'First student'))
  assert.ok(pages.at(-1).text.some(item => item.text === 'Last student'))
  assert.equal(pages.at(-1).text.filter(item => item.text === '50').length, 2)
  await assert.rejects(renderExamRoom({ ...sheet, columns: 400 }, 'png', labels), { message: labels.imageTooLarge })
  const single = await renderExamRoom({ ...sheet, rows: 8, columns: 10 }, 'pdf', labels)
  assert.equal([...Buffer.from(single).toString('latin1').matchAll(/\/Type \/Page\b/g)].length, 1)
})

test('all exam translation keys match across four dictionaries and cover the five UI languages', t => {
  t.after(() => setLocale('zh-Hans'))
  const messages = JSON.parse(readFileSync(new URL('../src/locales/messages.json', import.meta.url), 'utf8'))
  const sources = ['../src/ExamRooms.vue', '../src-tauri/src/exam_rooms.rs']
    .map(file => readFileSync(new URL(file, import.meta.url), 'utf8').split('#[cfg(test)]')[0])
  const keys = [...new Set(sources.flatMap(source => [...source.matchAll(/(['"])([^'"\r\n]*\p{Script=Han}[^'"\r\n]*)\1/gu)]
    .map(match => match[2]).filter(text => !text.includes('{}'))))]
  keys.push('跨班选择考生，编排考场并打印座位表', '备份中有不完整或违反约束的考场方案')
  for (const { id } of languages) {
    setLocale(id)
    if (id !== 'zh-Hans') {
      assert.deepEqual(Object.keys(messages[id]).sort(), Object.keys(messages.en).sort())
      for (const key of keys) assert.ok(messages[id][key], `${id}: ${key}`)
    }
    assert.equal(localizeMessage('参考 17 人、可用 12 座、缺 5 席'), translate('参考 {0} 人、可用 {1} 座、缺 {2} 席', 17, 12, 5))
  }
})

test('dashboard insights loads class data, clears on conceal, and emits focus navigation payloads', async t => {
  t.after(() => clearMocks())
  const calls = []
  mockIPC((cmd, args) => {
    calls.push([cmd, args])
    if (cmd === 'class_dashboard_insights') {
      return {
        db_generation: 4,
        class_id: args.classId,
        class_active: true,
        latest_exam_distribution: {
          exam_id: 101,
          exam_name: '2026 期中考试',
          exam_date: '2026-11-12',
          rank_grading: true,
          roster_count: 6,
          scored_count: 6,
          absent_count: 0,
          unentered_count: 0,
          grades: [
            { grade: 'A', count: 2, ratio_bp: 3333 },
            { grade: 'B', count: 2, ratio_bp: 3333 },
            { grade: 'C', count: 1, ratio_bp: 1667 },
            { grade: 'D', count: 1, ratio_bp: 1667 },
          ],
        },
        academic_alerts: {
          low_grade_students: [{ student_id: 6, student_no: '0006', name: '陆景行', grade: 'D', total_rank: 6, total_score: 6200 }],
          declined_students: [],
          comparison_status: 'comparable',
          base_exam_name: '月考一',
          target_exam_name: '2026 期中考试',
        },
        profile_alerts: {
          discipline_students: [],
          vision_students: [{ student_id: 2, student_no: '0002', name: '周明远', detail: '近视' }],
          special_needs_students: [],
        },
        seating_gaps: {
          has_active_plan: true,
          active_plan_id: 501,
          active_plan_name: '十一月启用方案',
          uncovered_front_students: [{ student_id: 2, student_no: '0002', name: '周明远', reasons: ['视力关注'], seated: true, current_depth: 4, max_depth: 5 }],
          back_row_low_grade_students: [],
        },
        reminders: [
          { kind: 'score_level_unsynced', level: 'important', count: 2, extra_count: null, target_page: 'scores', target_section: null, target_exam_id: 101, target_plan_id: null, target_arrangement_id: null, target_name: '2026 期中考试' },
        ],
      }
    }
    return null
  })

  const concealed = ref(false)
  const emitted = []
  let state
  const WrappedInsights = { ...withTemplateState(DashboardInsights, s => { state = s }), render: () => null }
  const host = renderer.createApp({
    setup() {
      const props = reactive({
        classId: 1,
        dashboard: [
          { id: 1, name: '七年级一班', school_year: '2026-2027', term: '上学期', students: 6, exams: 2, layouts: 1, max_seats: 9, rules: 1, plans: 1, draft_plans: 0, active_plan_name: '十一月启用方案', latest_exam_name: '2026 期中考试' },
          { id: 2, name: '七年级二班', school_year: '2026-2027', term: '上学期', students: 3, exams: 0, layouts: 1, max_seats: 9, rules: 0, plans: 0, draft_plans: 0, active_plan_name: null, latest_exam_name: null },
        ],
        recoveryVersion: 0,
        disabled: false,
      })
      return () => h(WrappedInsights, {
        ...props,
        concealed: concealed.value,
        onNavigateFocus: payload => emitted.push(['focus', payload]),
        onGenerationUpdate: gen => emitted.push(['gen', gen]),
      })
    },
  })
  host.mount({})
  t.after(() => host.unmount())
  await setImmediate()
  await nextTick()

  assert.equal(calls.filter(([cmd]) => cmd === 'class_dashboard_insights').length, 1)
  assert.equal(state.insights.value.latest_exam_distribution.exam_id, 101)
  assert.equal(state.seatingRiskCount.value, 1)
  assert.ok(emitted.some(([type, value]) => type === 'gen' && value === 4))

  state.openFrontRule(2)
  state.openStudentSeat(2)
  state.openStudentTrend(6)
  assert.deepEqual(emitted.filter(([type]) => type === 'focus').map(([, v]) => [v.target, v.section ?? v.tab ?? null, v.studentId]), [
    ['management', 'rules', 2],
    ['seating', null, 2],
    ['scores', 'review', 6],
  ])

  concealed.value = true
  await nextTick()
  assert.equal(state.insights.value, null)
})

test('global search dialog executes search, routes primary/secondary actions, and wipes state on conceal', async t => {
  t.after(() => clearMocks())
  const searchCalls = []
  mockIPC((cmd, args) => {
    if (cmd === 'global_search') {
      searchCalls.push(args)
      return {
        db_generation: 2,
        query: args.query,
        students: [{ id: 2, class_id: 1, class_name: '七年级一班', student_no: '20260102', name: '周明远', active: true, score_level: 'B', notes: '前排需求', remark: '' }],
        classes: [],
        exams: [],
        seating_plans: [],
        exam_arrangements: [{ id: '9007199254740993', name: '期中统考考场', confirmed: false }],
      }
    }
    return null
  })

  const open = ref(true)
  const concealed = ref(false)
  const selected = []
  let closedCount = 0
  let state
  const WrappedSearch = { ...withTemplateState(GlobalSearchDialog, s => { state = s }), render: () => null }
  const host = renderer.createApp({
    setup() {
      return () => h(WrappedSearch, {
        open: open.value,
        concealed: concealed.value,
        recoveryVersion: 0,
        dbGeneration: 2,
        onClose: () => { closedCount += 1; open.value = false },
        onSelectResult: payload => selected.push(payload),
      })
    },
  })
  host.mount({})
  t.after(() => host.unmount())
  await nextTick()

  await state.executeSearch('周明')
  assert.equal(searchCalls.length, 1)
  assert.equal(searchCalls[0].expectedDbGeneration, 2)
  assert.equal(state.flatItems.value.length, 2)

  // Secondary action on student navigates to score trend review
  state.triggerEntry(state.flatItems.value[0], true)
  assert.deepEqual(selected[0], {
    target: 'scores',
    classId: 1,
    tab: 'review',
    reviewView: 'trend',
    studentId: 2,
  })
  assert.equal(state.results.value, null)
  assert.equal(state.query.value, '')
  assert.equal(closedCount, 1)

  // Reopen, populate search, then lock -> must immediately wipe memory and close
  open.value = true
  await nextTick()
  state.query.value = '期中'
  await state.executeSearch('期中')
  assert.equal(state.results.value.exam_arrangements[0].id, '9007199254740993')
  concealed.value = true
  await nextTick()
  assert.equal(state.query.value, '')
  assert.equal(state.results.value, null)
  assert.equal(open.value, false)
})

test('dashboard insights and global search translation keys are complete across all five UI languages', t => {
  t.after(() => setLocale('zh-Hans'))
  const messages = JSON.parse(readFileSync(new URL('../src/locales/messages.json', import.meta.url), 'utf8'))
  const sources = ['../src/DashboardInsights.vue', '../src/GlobalSearchDialog.vue']
    .map(file => readFileSync(new URL(file, import.meta.url), 'utf8'))
  const keys = [...new Set(sources.flatMap(source => [...source.matchAll(/\bt\(\s*'([^']+)'/gu)].map(match => match[1])))]
  keys.push('搜索关键字不能超过 64 个字符', '加载学情数据失败', '检索失败', '未找到对应学生记录', '该学生暂未在当前方案中入座')
  for (const { id } of languages) {
    setLocale(id)
    if (id !== 'zh-Hans') {
      assert.deepEqual(Object.keys(messages[id]).sort(), Object.keys(messages.en).sort())
      for (const key of keys) assert.ok(messages[id][key], `${id}: ${key}`)
    }
  }
})

test('global search shortcut responds to Ctrl+F and Ctrl+K and blocks native find while locked', async t => {
  t.after(() => clearMocks())
  mockIPC(cmd => {
    if (cmd === 'app_lock_status') return { enabled: true, locked: false, idle_timeout_minutes: 0 }
    if (cmd === 'desktop_status') return '本地服务已连接'
    if (cmd === 'dashboard_summary') return []
    if (cmd === 'list_records') return []
    return null
  })
  let state
  const WrappedApp = { ...withTemplateState(App, s => { state = s }), render: () => null }
  const host = renderer.createApp(WrappedApp)
  host.mount({})
  t.after(() => host.unmount())
  await setImmediate()
  await nextTick()

  assert.equal(state.searchShortcutLabel, 'Ctrl+F')
  assert.equal(state.searchOpen.value, false)

  const makeKeyEvent = (code, key) => {
    let prevented = false
    return {
      ctrlKey: true, metaKey: false, shiftKey: false, altKey: false,
      repeat: false, isComposing: false, code, key,
      preventDefault() { prevented = true },
      get defaultPrevented() { return prevented },
    }
  }

  const ctrlF = makeKeyEvent('KeyF', 'f')
  state.globalSearchShortcut(ctrlF)
  assert.equal(ctrlF.defaultPrevented, true)
  assert.equal(state.searchOpen.value, true)

  const ctrlK = makeKeyEvent('KeyK', 'k')
  state.globalSearchShortcut(ctrlK)
  assert.equal(ctrlK.defaultPrevented, true)
  assert.equal(state.searchOpen.value, false)

  state.appLock.value = { enabled: true, locked: true, idle_timeout_minutes: 0 }
  await nextTick()
  const lockedCtrlF = makeKeyEvent('KeyF', 'f')
  state.globalSearchShortcut(lockedCtrlF)
  assert.equal(lockedCtrlF.defaultPrevented, true)
  assert.equal(state.searchOpen.value, false)
})

test('student memo panel loads, creates, deletes, wipes on conceal, and has complete 5-locale keys', async t => {
  t.after(() => { clearMocks(); setLocale('zh-Hans') })
  let nextId = 10
  let store = [{ id: 1, class_id: 1, student_id: 2, category: 'seating', content: '视力近视靠前坐', created_at: '2026-12-15 08:00:00' }]
  const originalConfirm = ElMessageBox.confirm
  const originalSuccess = ElMessage.success
  const originalError = ElMessage.error
  ElMessageBox.confirm = async () => 'confirm'
  ElMessage.success = () => {}
  ElMessage.error = () => {}
  t.after(() => {
    ElMessageBox.confirm = originalConfirm
    ElMessage.success = originalSuccess
    ElMessage.error = originalError
  })

  mockIPC((cmd, args) => {
    if (cmd === 'list_student_memos') return { db_generation: 5, items: [...store] }
    if (cmd === 'add_student_memo') {
      const created = { id: ++nextId, class_id: args.classId, student_id: args.studentId, category: args.category, content: args.content, created_at: '2026-12-15 09:00:00' }
      store = [created, ...store]
      return created
    }
    if (cmd === 'delete_student_memo') {
      store = store.filter(item => item.id !== args.memoId)
      return null
    }
    return null
  })

  const concealed = ref(false)
  let state
  const WrappedMemo = { ...withTemplateState(StudentMemoPanel, s => { state = s }), render: () => null }
  const host = renderer.createApp({
    setup() {
      provide('workspaceConcealed', concealed)
      return () => h(WrappedMemo, { classId: 1, studentId: 2, disabled: false })
    },
  })
  host.mount({})
  t.after(() => host.unmount())
  await setImmediate()
  await nextTick()

  assert.equal(state.memos.value.length, 1)
  state.category.value = 'care'
  state.content.value = '期中后谈心沟通'
  await state.addMemo()
  assert.equal(state.memos.value.length, 2)
  assert.equal(state.content.value, '')
  assert.equal(state.memos.value[0].category, 'care')

  await state.removeMemo(state.memos.value[0])
  assert.equal(state.memos.value.length, 1)

  state.content.value = '未提交草稿'
  concealed.value = true
  await nextTick()
  assert.equal(state.memos.value.length, 0)
  assert.equal(state.content.value, '')

  const messages = JSON.parse(readFileSync(new URL('../src/locales/messages.json', import.meta.url), 'utf8'))
  const source = readFileSync(new URL('../src/StudentMemoPanel.vue', import.meta.url), 'utf8')
  const keys = [...new Set([...source.matchAll(/\bt\(\s*'([^']+)'/gu)].map(match => match[1]))]
  keys.push('换座原因', '学业辅导', '谈心关怀', '其他', '保存学生档案后可在此记录换座原因、谈心关怀等跟进备忘。', '备份中有无效的学生跟进备忘记录')
  for (const { id } of languages) {
    setLocale(id)
    if (id !== 'zh-Hans') {
      assert.deepEqual(Object.keys(messages[id]).sort(), Object.keys(messages.en).sort())
      for (const key of keys) assert.ok(messages[id][key], `${id}: ${key}`)
    }
  }
})

test('SQLite timestamps render in local time including date rollover', async () => {
  const { formatLocalTime } = await import('../src/ui.js')
  for (const raw of ['2026-12-15 00:30:00', '2026-12-31 23:59:00']) {
    const expected = new Date(raw.replace(' ', 'T') + 'Z')
    const pad = n => String(n).padStart(2, '0')
    const local = `${expected.getFullYear()}-${pad(expected.getMonth() + 1)}-${pad(expected.getDate())} ${pad(expected.getHours())}:${pad(expected.getMinutes())}`
    assert.equal(formatLocalTime(raw), local)
    assert.equal(formatLocalTime(expected.toISOString()), local)
  }
  assert.equal(formatLocalTime(''), '')
})

test('classroom mode blocks global navigation until closed', async t => {
  t.after(() => clearMocks())
  const snapshot = {
    snapshot_version: 1,
    engine_version: 1,
    class_id: 1,
    class_name: '一班',
    classroom_id: 10,
    classroom_name: '主教室',
    rows: 1,
    columns: 2,
    podium_front: true,
    podium_side: null,
    students: [{ id: 1, number: '001', name: '林知夏' }],
    positions: [{ id: 100, row: 1, column: 1, kind: 'seat', desk: '' }],
    front_rules: [],
    soft_rules: [],
    relations: [],
    warnings: [],
  }
  const plan = { id: 1, name: '方案一', confirmed: true, archived: false, revision: 1, seed: 1, source: 'offline', snapshot, assignments: [{ student_id: 1, position_id: 100, locked: false }], ratings: [] }
  mockIPC((cmd) => {
    if (cmd === 'list_records') return [{ id: 10, class_id: 1, name: '主教室', rows: 1, columns: 2, podium: 'front', is_default: 1, active: 1 }]
    if (cmd === 'list_exams') return []
    if (cmd === 'list_plans') return [{ id: 1, name: '方案一', classroom_id: 10, classroom_name: '主教室', confirmed: true, archived: false, source: 'offline', updated_at: '2026-12-15 00:30:00' }]
    if (cmd === 'inspect_plan_inputs') return []
    if (cmd === 'open_plan') return plan
    return null
  })

  let seatingState
  let exposed
  const WrappedSeating = { ...withTemplateState(Seating, s => { seatingState = s }), render: () => null }
  const app = renderer.createApp({
    setup() {
      const refComp = ref(null)
      exposed = refComp
      return () => h(WrappedSeating, { ref: refComp, classId: 1, classes: [{ id: 1, name: '一班', active: 1 }] })
    },
  })
  app.mount({})
  t.after(() => app.unmount())
  await setImmediate()
  await nextTick()
  await seatingState.openHistoryItem({ id: 1 })
  await nextTick()

  assert.equal(exposed.value.isBusy(), false)
  seatingState.openClassroom()
  assert.equal(seatingState.classroomOpen.value, true)
  assert.equal(exposed.value.isBusy(), true)
  seatingState.classroomOpen.value = false
  assert.equal(exposed.value.isBusy(), false)
})

test('classroom find shortcut focuses the rendered search field even after app capture', async t => {
  const dom = createTestDom(t)
  const component = withTemplateState(ClassroomView, () => {}, classroomControls)
  dom.mount(component, { projection: projectionFixture })
  await nextTick()
  const input = findNodes(dom.root, node => node.tag === 'input' && node.props['aria-label'] === '按姓名定位学生')[0]
  assert.ok(input)
  const dialog = dom.doc.activeElement
  for (const [code, key] of [['KeyF', 'f'], ['KeyK', 'k']]) {
    for (const modifier of ['ctrlKey', 'metaKey']) {
      const event = Object.assign(new Event('keydown', { cancelable: true }), { code, key, [modifier]: true })
      event.preventDefault()
      window.dispatchEvent(event)
      assert.ok(toRaw(dom.doc.activeElement) === toRaw(input))
      dialog.focus()
    }
  }
  for (const guard of ['shiftKey', 'altKey', 'repeat', 'isComposing']) {
    pressKey('f', dialog, { ctrlKey: true, [guard]: true })
    assert.ok(toRaw(dom.doc.activeElement) === toRaw(dialog))
  }
})

test('student forms normalize blank order, reject invalid changes and allow unchanged legacy heights', async t => {
  const saves = []
  t.mock.method(ElMessage, 'error', () => {})
  t.mock.method(ElMessage, 'success', () => {})
  const state = await mount(t, Management, { section: 'students', classId: 1 }, (cmd, args) => {
    if (cmd === 'save_record') { saves.push({ ...args.data }); return 1 }
    return []
  })
  await state.edit()
  Object.assign(state.form.value, { student_no: '001', name: '测试', sort_no: '', height: '250.1' })
  await state.save()
  assert.equal(state.formErrors.value.height, '身高须为 50 至 250 厘米')
  state.clearError(state.formErrors.value, 'height')
  assert.equal(state.formErrors.value.height, undefined)
  Object.assign(state.form.value, { height: '50', sort_no: '1.1' })
  await state.save()
  assert.ok(state.formErrors.value.sort_no)
  state.clearError(state.formErrors, 'sort_no')
  assert.equal(state.formErrors.value.sort_no, undefined)
  assert.equal(saves.length, 0)
  state.form.value.sort_no = ''
  await state.save()
  assert.equal(saves[0].sort_no, 0)
  assert.equal(saves[0].height, 50)
  await state.edit({ ...saves[0], id: 1, height: 300, sort_no: 2 })
  Object.assign(state.form.value, { height: '301', sort_no: '' })
  await state.save()
  assert.ok(state.formErrors.value.height)
  state.form.value.height = '300'
  await state.save()
  assert.equal(saves[1].height, 300)
  assert.equal(saves[1].sort_no, 0)
})

test('copy switches to the returned class and reports omitted and adjusted rules', async t => {
  const warnings = t.mock.method(ElMessage, 'warning', () => {})
  t.mock.method(ElMessage, 'success', () => {})
  let switched
  const state = await mount(t, Management, { section: 'classes', classId: 1, onClassesChanged: id => { switched = id } },
    cmd => cmd === 'copy_class' ? { class_id: 27, adjusted_rules: 1, skipped_rules: 2 } : [])
  await state.beginCopy({ id: 1, term: '上学期' })
  state.copyOptions.value.name = '新班'
  await state.copy()
  assert.equal(switched, 27)
  assert.equal(warnings.mock.calls[0].arguments[0].message, '因学生已停用，已调整 1 条规则，跳过 2 条规则。')
})

test('semantic tag and grade tokens are defined', () => {
  const tokensCss = readFileSync(new URL('../src/theme/tokens.css', import.meta.url), 'utf8')
  assert.match(tokensCss, /\.el-tag--success\.el-tag--dark\s*\{\s*--el-tag-bg-color:\s*var\(--status-ok\);/)
  assert.match(tokensCss, /\.el-tag--warning\.el-tag--dark/)
  assert.match(tokensCss, /\.el-tag--danger\.el-tag--dark/)
  assert.match(tokensCss, /--grade-a:/)
  assert.match(tokensCss, /--grade-e:/)
})

test('validation and copy feedback are available in each language', () => {
  const messages = JSON.parse(readFileSync(new URL('../src/locales/messages.json', import.meta.url), 'utf8'))
  for (const { id } of languages) {
    if (id !== 'zh-Hans') {
      assert.deepEqual(Object.keys(messages[id]).sort(), Object.keys(messages.en).sort())
      for (const key of [
        '排序号须为 0 至 9999 的整数',
        '身高须为 50 至 250 厘米',
        '原身高超出范围，可保留、清空或改为 50 至 250 厘米。',
        '因学生已停用，已调整 {0} 条规则，跳过 {1} 条规则。',
        '原班级规则引用了不存在或其他班级的学生，无法复制',
        '原班级规则缺少学生，无法复制',
        '当前平台没有匹配的安装包，请前往发布页查看。',
      ]) assert.ok(messages[id][key], `${id} missing ${key}`)
    }
  }
})
