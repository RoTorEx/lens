// Reads the DESIGN.md front matter of the dashboard board and renders it as
// CSS custom properties named the way Frameground names them, so its live
// token preview (T on the board) overrides them. The `dark` group overrides
// colours for the dark theme. Run directly to rewrite tokens.css.
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

export const BOARD = new URL('../design/dashboard/', import.meta.url);

const META_KEYS = new Set(['version', 'name', 'description']);
const HEX = /^#([0-9a-f]{6}|[0-9a-f]{8})$/i;
const LENGTH = /^(-?\d*\.?\d+px|0)$/;
const RULES = {
  colors: (v) => HEX.test(v),
  dark: (v) => HEX.test(v),
  rounded: (v) => LENGTH.test(v),
  spacing: (v) => LENGTH.test(v),
  text: (v) => /^\d*\.?\d+px$/.test(v),
  weight: (v) => /^[1-9]00$/.test(v),
  font: (v) => v.length > 0 && !/[;{}]/.test(v),
  shadow: (v) => /px/.test(v) && !/#[0-9a-f]{3,8}\b/i.test(v),
  motion: (v) => /^\d+ms$/.test(v) || /^cubic-bezier\([\d., ]+\)$/.test(v),
};

const cssName = (key) => key.replace(/([a-z0-9])([A-Z])/g, '$1-$2').toLowerCase();
const unquote = (value) => value.replace(/^'(.*)'$/, '$1').replace(/^"(.*)"$/, '$1');

export const readTokens = (designUrl = new URL('DESIGN.md', BOARD)) => {
  const text = readFileSync(designUrl, 'utf8');
  const match = text.match(/^---\n([\s\S]*?)\n---\n/);
  if (!match) throw new Error('DESIGN.md has no front matter');
  const light = new Map();
  const dark = new Map();
  const errors = [];
  let group = null;
  for (const line of match[1].split('\n')) {
    const top = line.match(/^([a-zA-Z]+):\s*(.*)$/);
    if (top) {
      group = META_KEYS.has(top[1]) ? null : top[1];
      if (group && !RULES[group]) errors.push(`unknown token group ${group}`);
      continue;
    }
    const entry = line.match(/^ {2}([a-zA-Z0-9]+):\s*(.+)$/);
    if (!entry || !group) continue;
    const value = unquote(entry[2].trim());
    const name = `--${cssName(group === 'dark' ? 'colors' : group)}-${cssName(entry[1])}`;
    const target = group === 'dark' ? dark : light;
    if (target.has(name)) errors.push(`duplicate token ${name}${group === 'dark' ? ' (dark)' : ''}`);
    if (!RULES[group]?.(value)) errors.push(`invalid ${group} value for ${name}: ${value}`);
    target.set(name, value);
  }
  for (const name of dark.keys()) if (!light.has(name)) errors.push(`dark ${name} has no light colour`);
  for (const name of light.keys()) {
    if (name.startsWith('--colors-') && !dark.has(name)) errors.push(`${name} has no dark colour`);
  }
  if (errors.length) throw new Error(`DESIGN.md tokens:\n${errors.join('\n')}`);
  return { light, dark };
};

const block = (selector, tokens, extra = '') =>
  `${selector} {\n${extra}${[...tokens].map(([name, value]) => `  ${name}: ${value};`).join('\n')}\n}\n`;

export const renderTokens = ({ light, dark }) =>
  '/* Generated from DESIGN.md by scripts/design-tokens.mjs. Do not edit. */\n' +
  block(':root', light, '  color-scheme: light;\n') +
  block(':root[data-theme="dark"]', dark, '  color-scheme: dark;\n') +
  '@media (prefers-color-scheme: dark) {\n' +
  block(':root:not([data-theme="light"])', dark, '  color-scheme: dark;\n')
    .split('\n')
    .map((line) => (line ? `  ${line}` : line))
    .join('\n') +
  '}\n';

export const tokenNames = ({ light }) => new Set(light.keys());

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const tokens = readTokens();
  writeFileSync(new URL('tokens.css', BOARD), renderTokens(tokens));
  console.log(`Wrote ${tokens.light.size} tokens (${tokens.dark.size} dark) to design/dashboard/tokens.css`);
}
