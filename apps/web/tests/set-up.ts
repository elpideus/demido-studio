/* What a browser has and the test's page does not. */
import { afterEach } from 'vitest'
import { cleanup } from '@testing-library/react'

class Watcher { observe() {} unobserve() {} disconnect() {} }
Object.assign(globalThis, { ResizeObserver: globalThis.ResizeObserver ?? Watcher, IntersectionObserver: globalThis.IntersectionObserver ?? Watcher })
window.matchMedia ??= ((query: string) => ({ matches: false, media: query, addEventListener() {}, removeEventListener() {} })) as unknown as typeof window.matchMedia
Element.prototype.scrollTo ??= () => {}
Element.prototype.scrollIntoView ??= () => {}
Element.prototype.getAnimations ??= () => []
CSS.supports ??= () => false
// The parts of a formula (MathML) have a style in every browser.
const styles = new WeakMap<Element, CSSStyleDeclaration>()
Object.defineProperty(Element.prototype, 'style', { configurable: true, get(this: Element) { return styles.get(this) ?? styles.set(this, document.createElement('span').style).get(this) } })
// The person is at this page: a test that is about being elsewhere says so itself.
document.hasFocus = () => true

afterEach(() => { cleanup(); localStorage.clear() })
