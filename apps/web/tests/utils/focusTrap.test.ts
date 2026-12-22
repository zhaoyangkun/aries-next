import { afterEach, describe, expect, it, vi } from 'vitest'
import { getFocusableElements, resolveTrapTargetIndex, trapTabFocus } from '../../app/utils/focusTrap'

interface FakeElement {
  hidden?: boolean
  ariaHidden?: string | null
  focus: ReturnType<typeof vi.fn>
  getAttribute: (name: string) => string | null
  hasAttribute: (name: string) => boolean
}

function makeFakeElement(options: { hidden?: boolean, ariaHidden?: string } = {}): FakeElement {
  return {
    hidden: options.hidden ?? false,
    ariaHidden: options.ariaHidden ?? null,
    focus: vi.fn(),
    getAttribute: (name: string) => (name === 'aria-hidden' ? options.ariaHidden ?? null : null),
    hasAttribute: (name: string) => (name === 'hidden' ? Boolean(options.hidden) : false),
  }
}

function makeFakeContainer(elements: FakeElement[]): HTMLElement {
  return {
    querySelectorAll: () => elements,
  } as unknown as HTMLElement
}

function makeTabEvent(shiftKey = false, key = 'Tab') {
  let prevented = false
  return {
    key,
    shiftKey,
    get defaultPrevented() {
      return prevented
    },
    preventDefault() {
      prevented = true
    },
  } as unknown as KeyboardEvent
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('focusTrap', () => {
  it('filters hidden and aria-hidden elements', () => {
    const first = makeFakeElement()
    const hidden = makeFakeElement({ hidden: true })
    const ariaHidden = makeFakeElement({ ariaHidden: 'true' })
    const last = makeFakeElement()

    const container = makeFakeContainer([first, hidden, ariaHidden, last])
    expect(getFocusableElements(container)).toEqual([first, last])
  })

  it('resolves wrap target indices for Tab and Shift+Tab', () => {
    expect(resolveTrapTargetIndex(2, 3, false)).toBe(0)
    expect(resolveTrapTargetIndex(0, 3, true)).toBe(2)
    expect(resolveTrapTargetIndex(-1, 3, false)).toBe(0)
    expect(resolveTrapTargetIndex(-1, 3, true)).toBe(2)
    expect(resolveTrapTargetIndex(0, 3, false)).toBeNull()
    expect(resolveTrapTargetIndex(2, 3, true)).toBeNull()
    expect(resolveTrapTargetIndex(1, 3, false)).toBeNull()
    expect(resolveTrapTargetIndex(-1, 0, false)).toBeNull()
  })

  it('wraps Tab from last element to first and Shift+Tab from first to last', () => {
    const first = makeFakeElement()
    const last = makeFakeElement()
    const container = makeFakeContainer([first, last])

    vi.stubGlobal('document', { activeElement: last })
    const tabEvent = makeTabEvent(false)
    expect(trapTabFocus(tabEvent, container)).toBe(true)
    expect(tabEvent.defaultPrevented).toBe(true)
    expect(first.focus).toHaveBeenCalledOnce()

    vi.stubGlobal('document', { activeElement: first })
    const shiftTabEvent = makeTabEvent(true)
    expect(trapTabFocus(shiftTabEvent, container)).toBe(true)
    expect(shiftTabEvent.defaultPrevented).toBe(true)
    expect(last.focus).toHaveBeenCalledOnce()
  })

  it('pulls focus inside when activeElement is outside and ignores non-Tab keys', () => {
    const first = makeFakeElement()
    const last = makeFakeElement()
    const outside = makeFakeElement()
    const container = makeFakeContainer([first, last])

    vi.stubGlobal('document', { activeElement: outside })
    const tabEvent = makeTabEvent(false)
    expect(trapTabFocus(tabEvent, container)).toBe(true)
    expect(first.focus).toHaveBeenCalledOnce()

    const escEvent = makeTabEvent(false, 'Escape')
    expect(trapTabFocus(escEvent, container)).toBe(false)
    expect(escEvent.defaultPrevented).toBe(false)
  })
})
