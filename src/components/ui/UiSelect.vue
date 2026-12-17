<script>
import { computed, defineComponent, h, onBeforeUnmount, onMounted, ref } from 'vue'

export default defineComponent({
  name: 'UiSelect',
  props: {
    modelValue: { type: [String, Number], default: '' },
    options: { type: Array, default: () => [] },
    placeholder: { type: String, default: '' },
    disabled: { type: Boolean, default: false },
    size: { type: String, default: 'default' },
    ariaLabel: { type: String, default: '' },
  },
  emits: ['update:modelValue', 'change'],
  setup(props, { emit }) {
    const open = ref(false)
    const rootRef = ref(null)
    const dropUp = ref(false)
    const activeIndex = ref(-1)

    const selectedOption = computed(() =>
      props.options.find(item => item.value === props.modelValue) ?? null,
    )
    const displayText = computed(() => selectedOption.value?.label ?? props.placeholder ?? '')

    function computeDirection() {
      const el = rootRef.value
      if (!el || typeof el.getBoundingClientRect !== 'function' || !globalThis.window?.innerHeight) {
        dropUp.value = false
        return
      }
      const rect = el.getBoundingClientRect()
      const spaceBelow = globalThis.window.innerHeight - rect.bottom
      dropUp.value = spaceBelow < 220 && rect.top > spaceBelow
    }

    function toggle() {
      if (props.disabled) return
      if (open.value) {
        open.value = false
        return
      }
      computeDirection()
      open.value = true
      activeIndex.value = props.options.findIndex(item => item.value === props.modelValue)
    }

    function close() {
      open.value = false
    }

    function choose(option) {
      if (!option || option.disabled) return
      open.value = false
      if (option.value !== props.modelValue) {
        emit('update:modelValue', option.value)
      }
      emit('change', option.value)
    }

    function onKeydown(event) {
      if (props.disabled) return
      if (event.key === 'Escape') {
        if (open.value) {
          event.preventDefault()
          event.stopPropagation()
          close()
        }
        return
      }
      if (event.key === 'Enter' || event.key === ' ') {
        event.preventDefault()
        if (!open.value) {
          toggle()
        } else if (activeIndex.value >= 0 && props.options[activeIndex.value]) {
          choose(props.options[activeIndex.value])
        }
        return
      }
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
        event.preventDefault()
        if (!open.value) {
          toggle()
          return
        }
        const total = props.options.length
        if (!total) return
        const step = event.key === 'ArrowDown' ? 1 : -1
        let next = activeIndex.value
        for (let i = 0; i < total; i++) {
          next = (next + step + total) % total
          if (!props.options[next]?.disabled) {
            activeIndex.value = next
            break
          }
        }
      }
    }

    function handleOutside(event) {
      if (!open.value) return
      const el = rootRef.value
      if (el && typeof el.contains === 'function' && !el.contains(event.target)) {
        close()
      }
    }

    onMounted(() => {
      globalThis.document?.addEventListener?.('pointerdown', handleOutside, true)
    })

    onBeforeUnmount(() => {
      globalThis.document?.removeEventListener?.('pointerdown', handleOutside, true)
    })

    return () =>
      h(
        'div',
        {
          ref: rootRef,
          class: [
            'ui-select',
            `is-${props.size}`,
            { 'is-open': open.value, 'is-disabled': props.disabled, 'is-up': dropUp.value },
          ],
        },
        [
          h(
            'button',
            {
              type: 'button',
              class: 'ui-select-trigger',
              role: 'combobox',
              'aria-label': props.ariaLabel || undefined,
              'aria-expanded': open.value,
              'aria-haspopup': 'listbox',
              disabled: props.disabled,
              onClick: toggle,
              onKeydown,
            },
            [
              h(
                'span',
                { class: ['ui-select-text', { 'is-placeholder': !selectedOption.value }] },
                displayText.value,
              ),
              h('span', { class: 'ui-select-caret', 'aria-hidden': 'true' }),
            ],
          ),
          h(
            'ul',
            {
              class: 'ui-select-menu',
              role: 'listbox',
              style: open.value ? undefined : { display: 'none' },
            },
            props.options.map((option, index) => {
              const selected = option.value === props.modelValue
              return h(
                'li',
                {
                  key: String(option.value),
                  role: 'option',
                  class: [
                    'ui-select-option',
                    {
                      'is-selected': selected,
                      'is-active': index === activeIndex.value,
                      'is-disabled': !!option.disabled,
                    },
                  ],
                  'aria-selected': selected,
                  'aria-disabled': option.disabled || undefined,
                  onMouseenter: () => { activeIndex.value = index },
                  onMousedown: event => event.preventDefault(),
                  onClick: event => {
                    event.preventDefault()
                    choose(option)
                  },
                },
                [
                  h('span', { class: 'ui-select-option-label' }, option.label),
                  selected ? h('span', { class: 'ui-select-check', 'aria-hidden': 'true' }) : null,
                ],
              )
            }),
          ),
        ],
      )
  },
})
</script>

<style>
.ui-select {
  position: relative;
  display: inline-block;
  min-width: 112px;
  max-width: 100%;
  vertical-align: middle;
}

.ui-select-trigger {
  width: 100%;
  height: 34px;
  padding: 0 10px 0 12px;
  display: inline-flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  background: var(--bg-surface);
  color: var(--ink-primary);
  font: inherit;
  font-size: var(--fs-body);
  text-align: left;
  cursor: pointer;
  transition: border-color 140ms var(--ease), background-color 140ms var(--ease);
}

.ui-select.is-small .ui-select-trigger {
  height: 30px;
  padding: 0 8px 0 10px;
  font-size: var(--fs-meta);
}

.ui-select-trigger:hover:not(:disabled) {
  border-color: var(--primary-border);
}

.ui-select.is-open .ui-select-trigger,
.ui-select-trigger:focus-visible {
  outline: none;
  border-color: var(--primary);
}

.ui-select-trigger:disabled {
  background: var(--bg-subtle);
  color: var(--ink-muted);
  cursor: not-allowed;
  opacity: 0.72;
}

.ui-select-text {
  min-width: 0;
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.ui-select-text.is-placeholder {
  color: var(--ink-muted);
}

.ui-select-caret {
  width: 6px;
  height: 6px;
  margin-right: 2px;
  margin-top: -2px;
  flex: none;
  border-right: 1.6px solid var(--ink-muted);
  border-bottom: 1.6px solid var(--ink-muted);
  transform: rotate(45deg);
  transition: transform 140ms var(--ease), border-color 140ms var(--ease);
}

.ui-select.is-open .ui-select-caret {
  margin-top: 2px;
  transform: rotate(-135deg);
  border-color: var(--primary);
}

.ui-select-menu {
  position: absolute;
  left: 0;
  top: calc(100% + 5px);
  z-index: 2600;
  min-width: 100%;
  max-width: min(340px, 85vw);
  max-height: 260px;
  overflow-y: auto;
  margin: 0;
  padding: 5px;
  list-style: none;
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  box-shadow: 0 8px 24px rgba(15, 23, 42, 0.1);
}

.ui-select.is-up .ui-select-menu {
  top: auto;
  bottom: calc(100% + 5px);
}

.ui-select-option {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 7px 10px;
  border-radius: 6px;
  font-size: var(--fs-body);
  color: var(--ink-primary);
  cursor: pointer;
  white-space: nowrap;
  transition: background-color 120ms var(--ease), color 120ms var(--ease);
}

.ui-select.is-small .ui-select-option {
  padding: 6px 9px;
  font-size: var(--fs-meta);
}

.ui-select-option-label {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}

.ui-select-option.is-active:not(.is-disabled),
.ui-select-option:hover:not(.is-disabled) {
  background: var(--primary-tint);
  color: var(--primary);
}

.ui-select-option.is-selected {
  background: var(--primary-tint);
  color: var(--primary);
  font-weight: 600;
}

.ui-select-option.is-disabled {
  color: var(--ink-muted);
  opacity: 0.55;
  cursor: not-allowed;
}

.ui-select-check {
  width: 5px;
  height: 9px;
  margin-right: 2px;
  margin-top: -2px;
  flex: none;
  border-right: 1.8px solid var(--primary);
  border-bottom: 1.8px solid var(--primary);
  transform: rotate(42deg);
}
</style>
