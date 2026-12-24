// Code files: which files they are, how they are coloured, and how they indent.
import { HighlightStyle, LanguageDescription, LanguageSupport, StreamLanguage, indentUnit } from '@codemirror/language'
import { languages } from '@codemirror/language-data'
import type { Extension } from '@codemirror/state'
import { tags as t } from '@lezer/highlight'

/** Text files with no reading view of their own: they open straight in the editor. */
export const isCode = (path: string) => !/\.(md|markdown|txt|html?|svg|excalidraw|view\.json)$/i.test(path)

// Names language-data doesn't know, and the language that colours them.
const also: [RegExp, string][] = [
  [/\.(jsonc|json5|ipynb|webmanifest|map)$/i, 'JSON'],
  [/\.(svelte|astro)$/i, 'HTML'],
  [/\.(zsh|fish|bashrc|zshrc|profile)$/i, 'Shell'],
  [/\.(env|conf|cnf|editorconfig|gitconfig|npmrc|service|desktop)(\.\w+)?$/i, 'Properties files'],
  [/(^|\/)(cargo|poetry|uv)\.lock$/i, 'TOML'],
  [/\.lock$/i, 'YAML'],
]
const named = (path: string) => also.find(([re]) => re.test(path))?.[1]
const find = (path: string) =>
  LanguageDescription.matchFilename(languages, path.slice(path.lastIndexOf('/') + 1)) ?? LanguageDescription.matchLanguageName(languages, named(path) ?? '', false)

// ponytail: one rough set of rules for languages with no parser (batch, Makefile, Zig, Elixir…); add a parser if one matters
const words = new Set(('and as asm async await break call case catch class const continue contract def default defer defmodule defp do done echo elif else elsif end endif enum error exit export extends extern false fi final finally fn for from fun func function goto if impl implements import in include inherit input interface is let library local loop match mod module mut namespace new nil none not null of or output override package pragma private proc protected provider pub public query raise rec rem require resource return returns self set static struct super switch template test then this throw trait true try type typedef union unless unsafe until use using val var variable void when where while with yield').split(' '))
const rough = StreamLanguage.define<{ block: boolean }>({
  name: 'code',
  startState: () => ({ block: false }),
  token(s, state) {
    if (state.block) { if (s.skipTo('*/')) { s.match('*/'); state.block = false } else s.skipToEnd(); return 'comment' }
    if (s.eatSpace()) return null
    if (s.match('/*')) { state.block = true; return 'comment' }
    if (s.match(/^(\/\/|#(?![0-9a-f]{3,8}\b)|::|;|rem\s)/i)) { s.skipToEnd(); return 'comment' }
    if (s.match(/^(["'`])(?:\\.|(?!\1)[^\\])*\1/)) return 'string'
    if (s.match(/^(0x[\da-f_]+|\d[\d_]*(\.\d+)?)/i)) return 'number'
    if (s.match(/^(\$[({]?[\w@<^]+[)}]?|%~?\w+%?|@\w+)/)) return 'variableName.special'
    const word = s.match(/^[a-z_]\w*/i) as RegExpMatchArray | null
    if (word) return words.has(word[0].toLowerCase()) ? 'keyword' : /^\s*\(/.test(s.string.slice(s.pos)) ? 'variableName.function' : null
    s.next()
    return null
  },
})
const data = /\.(csv|tsv|log)$/i // rows, not a language

/** What the file is written in, for people: "TypeScript". */
export const languageName = (path: string) =>
  /\.svelte$/i.test(path) ? 'Svelte' : /\.astro$/i.test(path) ? 'Astro' : find(path)?.name ?? (data.test(path) ? 'Data' : path.match(/\.(\w+)$/)?.[1].toUpperCase() ?? path.slice(path.lastIndexOf('/') + 1))

/** Loads the colours for a file; each language is its own download from the app. */
export async function language(path: string): Promise<Extension> {
  const known = find(path)
  if (known) return known.load()
  return data.test(path) ? [] : new LanguageSupport(rough)
}

/** The indentation a file already uses, so Tab matches it. */
export function indentOf(text: string): Extension {
  const lead = text.slice(0, 50_000).match(/^(\t| {2,8})(?=\S)/m)?.[1]
  return lead ? indentUnit.of(lead) : []
}

// Every colour is a token in style.css, readable on the sheet in both themes.
export const codeColours = HighlightStyle.define([
  { tag: [t.keyword, t.operatorKeyword, t.modifier, t.self], color: 'var(--code-word)', fontWeight: '600' },
  { tag: [t.string, t.special(t.string), t.regexp, t.character, t.attributeValue], color: 'var(--code-text)' },
  { tag: [t.number, t.bool, t.null, t.atom, t.constant(t.variableName), t.color, t.unit], color: 'var(--code-value)' },
  { tag: [t.function(t.variableName), t.function(t.propertyName), t.definition(t.function(t.variableName)), t.macroName], color: 'var(--code-call)' },
  { tag: [t.typeName, t.className, t.namespace, t.tagName, t.standard(t.name)], color: 'var(--code-type)' },
  { tag: [t.propertyName, t.attributeName, t.labelName], color: 'var(--code-name)' },
  { tag: [t.special(t.variableName), t.meta, t.escape, t.annotation], color: 'var(--code-value)' },
  { tag: [t.comment], color: 'var(--ink-3)', fontStyle: 'italic' },
  { tag: [t.punctuation, t.operator, t.bracket], color: 'var(--ink-2)' },
  { tag: [t.heading], color: 'var(--code-word)', fontWeight: '700' },
  { tag: [t.link, t.url], color: 'var(--agent)' },
  { tag: [t.inserted], color: 'var(--code-text)' },
  { tag: [t.deleted, t.invalid], color: 'var(--danger)' },
])
