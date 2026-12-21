import { describe, expect, it } from 'vitest'
import { extractCodeDirectives, normalizeCodeLang, parseCodeMeta } from '../../app/utils/codeBlock'

describe('codeBlock helpers', () => {
  it('normalizes common language aliases and lowercases names', () => {
    expect(normalizeCodeLang('RS')).toBe('rust')
    expect(normalizeCodeLang('ts')).toBe('typescript')
    expect(normalizeCodeLang('sh')).toBe('bash')
    expect(normalizeCodeLang('yml')).toBe('yaml')
    expect(normalizeCodeLang('Dockerfile')).toBe('docker')
    expect(normalizeCodeLang('  ')).toBe('')
    expect(normalizeCodeLang('sql')).toBe('sql')
  })

  it('parses quoted/unquoted title and line highlight ranges', () => {
    const meta = parseCodeMeta('title="src/main.rs" {1, 3-5}')
    expect(meta.title).toBe('src/main.rs')
    expect(Array.from(meta.highlightedLines).sort((a, b) => a - b)).toEqual([1, 3, 4, 5])

    expect(parseCodeMeta("title='compose.yaml'").title).toBe('compose.yaml')
    expect(parseCodeMeta('title=app.ts {2}').title).toBe('app.ts')
    expect(Array.from(parseCodeMeta('title=app.ts {2}').highlightedLines)).toEqual([2])
  })

  it('extracts [!code ...] directives and strips comment annotations from clean output', () => {
    const input = [
      'const a = 1 // [!code --]',
      'const b = 2 // [!code ++]',
      'const c = 3 # [!code highlight]',
      'const d = 4',
    ].join('\n')

    const { cleanCode, lineKinds } = extractCodeDirectives(input, 'typescript', new Set([4]))
    expect(cleanCode).toBe([
      'const a = 1',
      'const b = 2',
      'const c = 3',
      'const d = 4',
    ].join('\n'))
    expect(lineKinds.get(1)).toBe('diff-remove')
    expect(lineKinds.get(2)).toBe('diff-add')
    expect(lineKinds.get(3)).toBe('highlight')
    expect(lineKinds.get(4)).toBe('highlight')
  })

  it('classifies unified diff lines while ignoring file headers', () => {
    const input = [
      '--- a/foo.ts',
      '+++ b/foo.ts',
      '-oldValue()',
      '+newValue()',
      ' unchanged()',
    ].join('\n')

    const { cleanCode, lineKinds } = extractCodeDirectives(input, 'diff')
    expect(cleanCode).toBe(input)
    expect(lineKinds.has(1)).toBe(false)
    expect(lineKinds.has(2)).toBe(false)
    expect(lineKinds.get(3)).toBe('diff-remove')
    expect(lineKinds.get(4)).toBe('diff-add')
    expect(lineKinds.has(5)).toBe(false)
  })
})
