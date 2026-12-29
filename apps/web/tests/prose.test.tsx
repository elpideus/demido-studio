// A model's words as they are drawn: tables that keep their words whole, and formulas, found among ordinary dollars and
// brackets, drawn from their source and safe whatever the model wrote.
import { act, cleanup, fireEvent, render, waitFor } from '@testing-library/react'
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest'
import { Prose } from '@/ui/prose'
import { setApart } from '@/ui/formulas'
import { draw } from '@/ui/formula'
import { selectedWithin } from '@/ui'

/** The formulas found in a text, as they would be drawn. */
const found = (text: string, writing = false) => setApart(text, writing).formulas.map((f) => f.tex)
const shown = async (text: string, writing = false) => {
  const { container } = render(<Prose text={text} writing={writing} />)
  await act(async () => { await import('@/ui/formula') })
  return container
}
beforeAll(() => import('@/ui/formula').then(() => {}))
afterEach(cleanup)

describe('what is a formula', () => {
  it('is found in each way models write one', () => {
    const { formulas } = setApart('Of $x^2$ and \\(a_1 + b\\):\n\n$$\nE = mc^2\n$$\n\nand\n\n\\[\n\\frac{1}{2}\n\\]\n\nor $$y$$ here.')
    expect(formulas.map((f) => [f.tex, f.display])).toEqual([['x^2', false], ['a_1 + b', false], ['E = mc^2', true], ['\\frac{1}{2}', true], ['y', false]])
    expect(formulas[2].source).toBe('$$\nE = mc^2\n$$')
  })

  it.each([
    'It costs $5 and $10.', 'Between $5 and 10$ a month.', 'From $5-$10, or $20/$30.', '| $5 | $6 |\n|---|---|\n|$5|$6|', 'US$5, CA$7 and A$9$.', 'In $, e.g. 5$ or 6$.',
    '$1,000 to $2,000 (about $1.5k)', 'Set $HOME and $PATH, or $HOME/$USER:$SHELL.', 'It is $5 million$ or so.', 'Escaped: \\$x^2\\$.', 'The shell is $$ and its parent $$ too.', '$$$x$$$',
    'Code: `$x^2$` and ``a ` $y^2$``.', '```\n$x^2$\n```', '~~~sh\necho $A_1$\n~~~', '1. ```\n   $$a_1$$\n   ```', '````\n```\n$x^2$\n```\n$y^2$\n````', 'No end: $x^2', '\\[no end', 'A blank line: $x_1\n\n+ y$.',
    'A note \\[1\\] and \\[2, 3\\].', 'Brackets \\(not a formula\\), and \\[see here\\](https://a.example).',
  ])('leaves alone: %s', (text) => {
    expect(found(text)).toEqual([])
    expect(setApart(text).text).toBe(text)
  })

  it.each([
    ['The $n$th of $k$s, $O(n log n)$, $5$, $x + y$ and ($z$).', ['n', 'k', 'O(n log n)', '5', 'x + y', 'z']],
    ['It costs $5, and $x^2$ is a formula; $7 is not.', ['x^2']],
    ['设$x$为整数。', ['x']],
    ['| $|x|$ | $a_1$ |', ['|x|', 'a_1']],
    ['> $$\n> a_1\n> + b\n> $$', ['a_1\n+ b']],
    ['- one\n- $$x_1$$\n  $$\n  y_1\n  $$', ['x_1', 'y_1']],
    ['\\(\\text{cost } \\$5\\) and $\\$5 = x$', ['\\text{cost } \\$5', '\\$5 = x']],
    ['`a` $x_1$ `b` $x_2$\n```\n$no_1$\n```\n$x_3$', ['x_1', 'x_2', 'x_3']],
    ['$$\\begin{aligned} a &= b \\\\[2pt] c &= d \\end{aligned}$$', ['\\begin{aligned} a &= b \\\\[2pt] c &= d \\end{aligned}']],
  ])('finds in: %s', (text, formulas) => expect(found(text)).toEqual(formulas))

  it('is shown as its text until its end is written', () => {
    const text = 'So\n\n\\[\nx\n= y_1'
    expect(setApart(text, true).formulas).toMatchObject([{ whole: false, display: true, source: '\\[\nx\n= y_1' }])
    expect(found(text)).toEqual([])
    expect(setApart('$$\na_1', true).formulas).toMatchObject([{ whole: false }])
    // Ten thousand words behind a bracket that nothing closes are no formula being written.
    expect(found(`\\[ ${'word '.repeat(2000)}`, true)).toEqual([])
  })

  it('costs little in a long answer, also one made to be slow', () => {
    const real = 'Some words with $x_1$ and `code`, costing $5.\n\n```js\nlet a = `$b`\n```\n\n\\[\\frac{a}{b}\\]\n\n'.repeat(2000)
    for (const text of [real, '$'.repeat(100_000), '$a '.repeat(50_000), '\\['.repeat(50_000), '\\('.repeat(50_000), '$$ '.repeat(50_000), '` `` '.repeat(30_000), '> '.repeat(50_000) + '$$a', '\n```'.repeat(30_000), Array.from({ length: 400 }, (_, i) => '`'.repeat(i + 1)).join(' ')]) {
      const from = performance.now()
      setApart(text, true)
      expect(performance.now() - from, text.slice(0, 20)).toBeLessThan(400)
    }
  })
})

describe('a formula in an answer', () => {
  it('is drawn, and its source is one press away', async () => {
    const write = vi.fn(async () => {})
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: write } })
    const page = await shown('With $x^2$:\n\n$$\n\\frac{a}{b}\n$$')
    await waitFor(() => expect(page.querySelectorAll('math')).toHaveLength(2))
    expect(page.querySelector('msup')!.textContent).toBe('x2')
    expect(page.querySelector('math')!.namespaceURI).toBe('http://www.w3.org/1998/Math/MathML')
    fireEvent.click(page.querySelector('p .d-formula')!)
    await waitFor(() => expect(write).toHaveBeenLastCalledWith('$x^2$'))
    fireEvent.click(page.querySelector('[aria-label="Copy the formula"]')!)
    await waitFor(() => expect(write).toHaveBeenLastCalledWith('$$\n\\frac{a}{b}\n$$'))
  })

  it('stands in bold words, in a table and in a list, and gives the rest back as it was', async () => {
    const page = await shown('**So $a_1$**, *and $b_1$*\n\n| a | b |\n|---|---|\n| $|x|$ | 2 |\n\n- $c_1$\n\n[the $d_1$ page](https://a.example/$e_1$/f) `$g_1$`\n\n![a $h_1$](https://a.example/$i_1$.png)')
    await waitFor(() => expect(page.querySelectorAll('math')).toHaveLength(4))
    expect(page.querySelector('strong math')).not.toBeNull()
    expect(page.querySelector('td math')!.textContent).toContain('x')
    const link = page.querySelector('a')!
    expect([link.getAttribute('href'), link.textContent]).toEqual(['https://a.example/$e_1$/f', 'the $d_1$ page'])
    expect(page.textContent).toContain('$g_1$')
    expect(page.textContent).toContain('(a $h_1$) that Demido did not load: https://a.example/$i_1$.png')
    expect(page.innerHTML).not.toMatch(/[\uE000\uE001]/)
  })

  it('is shown as it was written when it cannot be read, and says why', async () => {
    const page = await shown('Of $\\nosuch{x}$ and\n\n$$\\frac{a$$')
    await waitFor(() => expect(page.querySelector('code[title]')).not.toBeNull())
    expect(page.querySelector('math')).toBeNull()
    expect([...page.querySelectorAll('code')].map((c) => c.textContent)).toEqual(['$\\nosuch{x}$', '$$\\frac{a$$'])
    expect(page.querySelector('code')!.title).toContain('\\nosuch')
  })

  it('is not taken down and drawn anew while the words after it are written', async () => {
    const { container, rerender } = render(<Prose text={'So $x_1$ is'} writing />)
    await waitFor(() => expect(container.querySelector('math')).not.toBeNull())
    const first = container.querySelector('math')
    rerender(<Prose text={'So $x_1$ is what $y_1$ and $$ \n\n$$\nz_'} writing />)
    expect(container.querySelector('math')).toBe(first)
    expect(container.querySelector('[data-state="written"]')!.textContent).toBe('$$\nz_')
  })

  it('is copied as it was written when it is among selected words', async () => {
    Object.defineProperty(HTMLElement.prototype, 'innerText', { configurable: true, get() { return this.textContent } })
    const page = await shown('With $x^2$ and more.')
    await waitFor(() => expect(page.querySelector('math')).not.toBeNull())
    const p = page.querySelector('p')!
    document.getSelection()!.selectAllChildren(p)
    const data = new Map<string, string>()
    fireEvent.copy(p, { clipboardData: { setData: (kind: string, text: string) => data.set(kind, text) } })
    expect(data.get('text/plain')).toBe('With $x^2$ and more.')
    expect(selectedWithin(page)).toBe('With $x^2$ and more.')
    document.getSelection()!.removeAllRanges()
    Reflect.deleteProperty(HTMLElement.prototype, 'innerText')
  })
})

describe('a formula is not trusted', () => {
  it.each([
    '\\href{https://evil.example}{x}', '\\url{https://evil.example}', '\\includegraphics{https://evil.example/a.png}', '\\htmlId{root}{x}', '\\class{app-scrim}{x}', '\\style{position:fixed}{x}', '\\ref{a}', '\\eqref{a}',
    '\\def\\a{\\a\\a}\\a', '\\newcommand{\\a}{x}\\a', '\\let\\a=b', '\\gdef\\a{x}', '{'.repeat(3000) + 'x' + '}'.repeat(3000), 'x' + '^{x'.repeat(200) + '}'.repeat(200), '\\color{url(https://evil.example)}x', '\\frac{a}',
  ])('not drawn: %.40s', (tex) => {
    const { formula, why } = draw(tex, true)
    expect(formula).toBeUndefined()
    expect(why).toBeTruthy()
  })

  it('is drawn with no address, name or script in it', () => {
    for (const tex of ['\\text{<img src=x onerror=alert(1)>}', '\\label{root} x', '\\begin{equation} x \\tag{1} \\end{equation}', '\\text{</math><script>alert(1)</script>}', '\\mathrm{javascript:alert(1)}']) {
      const { formula } = draw(tex, true)
      expect(formula, tex).toBeTruthy()
      const { container } = render(<>{formula}</>)
      expect(container.querySelector('a, img, script, [id], [href], [src], [onerror]'), tex).toBeNull()
      cleanup()
    }
  })

  it('reads what models write', () => {
    for (const tex of [
      'T^2 = \\frac{4\\pi^2}{G M} a^3', '\\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix}', 'f(x)=\\begin{cases} x^2 & x>0 \\\\ 0 & \\text{otherwise}\\end{cases}', '\\begin{align} a &= b \\\\ c &= d \\end{align}', '\\sum_{i=1}^{n} \\int_0^\\infty e^{-x^2}\\,dx',
      '\\left( \\frac{\\partial f}{\\partial x} \\right)^{2}', '\\boxed{E=mc^2}', '\\cancel{x}', '\\mathbb{R} \\mathcal{L} \\hat{x} \\vec{v} \\overline{AB}', '\\ce{2H2 + O2 -> 2H2O}', '\\underbrace{a+b}_{\\text{sum}}', '\\operatorname{softmax}(z)_i', '\\color{red}{x}', '\\begin{array}{|c|c|}\\hline a&b\\\\\\hline\\end{array}', '\\sqrt[3]{x}', '\\lim_{x \\to 0} \\sin x', '\\Huge x', '\\xrightarrow{f} \\iff \\therefore', 'a \\bmod b \\pmod{n}', '\\hspace{1em} \\rule{1em}{1em}', '\\binom{n}{k} \\dots \\cdots', "f'(x) = f''",
    ]) expect(draw(tex, true), tex).not.toHaveProperty('why')
  })

  it('keeps the percent sign behind a number', () => {
    const { container } = render(<>{draw('50% \\times 2', false).formula}</>)
    expect(container.textContent).toContain('50%')
    expect(container.textContent).toContain('2')
  })
})

describe('a table', () => {
  it('says how much room the words of each cell need', async () => {
    const page = await shown(`| Date | Place | What was said |\n|---|---|---|\n| 2026-12-29 | A town in the north of it | ${'Many words. '.repeat(20)}|\n| $x_1$ | 日本語日本語日本 | ok |`)
    const needs = (row: number) => [...page.querySelectorAll('tr')[row].children].map((c) => (c as HTMLElement).dataset.needs)
    expect(needs(0)).toEqual(['line', 'line', 'words'])
    expect(needs(1)).toEqual(['line', 'words', 'text'])
    expect(needs(2)).toEqual(['line', 'words', 'line'])
  })

  it('scrolls in a box of its own, which the keyboard reaches only when there is more in it', async () => {
    const page = await shown('| a | b |\n|:--|--:|\n| 1 | 2 |')
    const box = page.querySelector<HTMLElement>('.d-table')!
    expect([box.tabIndex, box.getAttribute('role'), box.dataset.more]).toEqual([-1, null, undefined])
    expect((page.querySelectorAll('td')[1] as HTMLElement).style.textAlign).toBe('right')
    Object.defineProperties(box, { scrollWidth: { value: 900 }, clientWidth: { value: 300 } })
    act(() => { fireEvent.scroll(box) })
    expect([box.tabIndex, box.getAttribute('role'), box.dataset.more]).toEqual([0, 'region', 'after'])
    box.scrollLeft = 200; fireEvent.scroll(box)
    expect(box.dataset.more).toBe('both')
    box.scrollLeft = 600; fireEvent.scroll(box)
    expect(box.dataset.more).toBe('before')
  })
})

describe('what Obsidian and GitHub write', () => {
  it('draws a callout with its kind as a word, and its title', async () => {
    const page = await shown('> [!tip] Keep a **label** of $x_1$\n> in every pot.\n>\n> - one\n\n> [!WARNING]\n> Hot.\n\n> [!note]- Folded  \n> below\n\n> A quote, [!tip] in it.')
    const parts = [...page.querySelectorAll('blockquote')].map((q) => [q.className, q.dataset.tone, ...[...q.children].map((c) => c.textContent)])
    expect(parts).toEqual([
      ['d-callout', 'good', expect.stringMatching(/^Tip Keep a label of x1$/), 'in every pot.', '\none\n'],
      ['d-callout', 'caution', 'Warning ', 'Hot.'],
      ['d-callout', undefined, 'Note Folded', 'below'],
      ['', undefined, 'A quote, [!tip] in it.'],
    ])
    expect(page.querySelector('.d-callout__title strong')!.textContent).toBe('label')
  })

  it('draws a task as its box', async () => {
    const page = await shown('- [ ] sow\n- [x] dig\n- plain')
    expect([...page.querySelectorAll('li')].map((l) => [l.className, l.querySelector('input')?.checked])).toEqual([['task-list-item', false], ['task-list-item', true], ['', undefined]])
  })
})
