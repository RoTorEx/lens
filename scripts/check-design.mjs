// Verifies the dashboard design board: frame registration, canvas layout,
// generated tokens and token-only styling. Read-only.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { BOARD, readTokens, renderTokens, tokenNames } from './design-tokens.mjs';

const read = (name) => readFileSync(new URL(name, BOARD), 'utf8');
const { frames } = JSON.parse(read('frames.json'));
const layout = JSON.parse(read('.opendesign/layout.json'));
const FRAME_WIDTH = 1440;

// Frames, files and canvas layout stay in step.
assert.ok(Array.isArray(frames) && frames.length > 0, 'The board needs a frame in frames.json');
const ids = new Set();
for (const { id, name, file } of frames) {
  assert.match(id, /^[a-z0-9][a-z0-9-]{0,63}$/, `Invalid frame ID: ${id}`);
  assert.ok(!ids.has(id), `Duplicate frame ID: ${id}`);
  assert.ok(typeof name === 'string' && name.trim(), `Missing frame name: ${id}`);
  assert.equal(file, `${id}.html`, `Frameground matches live file changes to the frame ID: ${id}`);
  const bounds = layout[id];
  assert.ok(bounds, `Missing layout for ${id}`);
  assert.ok([bounds.x, bounds.y, bounds.w, bounds.h].every(Number.isFinite), `Invalid layout for ${id}`);
  assert.equal(bounds.w, FRAME_WIDTH, `${id}: dashboard frames are ${FRAME_WIDTH}px wide`);
  assert.ok(bounds.h > 0, `Invalid frame height for ${id}`);
  ids.add(id);
}
const htmlFiles = readdirSync(BOARD, { withFileTypes: true })
  .filter((entry) => entry.isFile() && entry.name.endsWith('.html'))
  .map((entry) => entry.name);
assert.deepEqual(frames.map((f) => f.file).sort(), htmlFiles.sort(), 'Frame files and frames.json must match');
assert.deepEqual(Object.keys(layout).sort(), [...ids].sort(), 'Layout and frames.json must match');

// tokens.css is generated from DESIGN.md and must be current.
const tokens = readTokens();
assert.equal(read('tokens.css'), renderTokens(tokens), 'tokens.css is stale: run make design-tokens');
const names = tokenNames(tokens);

// Components and scripts use tokens only.
const problems = [];
const styles = ['components.css', 'beta.css', 'dash.css'];
const scripts = ['lens.js', 'beta.js', 'dash.js', 'home.js'];
for (const file of styles) {
  const css = read(file).replace(/\/\*[\s\S]*?\*\//g, '');
  for (const [, literal] of css.matchAll(/(#[0-9a-fA-F]{3,8}\b|\b(?:rgba?|hsla?|oklch)\()/g)) problems.push(`${file}: raw colour ${literal}`);
  for (const [, prop, value] of css.matchAll(/(?:^|[;{\s])(color|background[a-z-]*|border[a-z-]*|fill|stroke|outline[a-z-]*):\s*([^;}]+)/g)) {
    if (/\b(white|black|red|green|blue|gr[ae]y|orange|yellow|purple)\b/.test(value.replace(/var\([^)]*\)/g, ''))) problems.push(`${file}: named colour in ${prop}: ${value.trim()}`);
  }
  for (const [, prop, value] of css.matchAll(/(font-size|font-weight|font-family|border-radius|box-shadow):\s*([^;}]+)/g)) {
    if (!/var\(--/.test(value) && !/^(0|none|inherit|50%)$/.test(value.trim())) problems.push(`${file}: ${prop}: ${value.trim()} is not a token`);
  }
}
for (const file of scripts) {
  for (const [, literal] of read(file).matchAll(/['"`](#[0-9a-fA-F]{3,8})\b/g)) problems.push(`${file}: raw colour ${literal}`);
}
for (const file of [...styles, ...scripts]) {
  for (const [, name] of read(file).matchAll(/var\((--[a-z0-9-]+)/g)) {
    if (!names.has(name)) problems.push(`${file}: unknown token ${name}`);
  }
}

// Frames load the shared sources in order and carry no colours of their own.
for (const file of htmlFiles) {
  const html = read(file);
  const at = (needle) => html.indexOf(needle);
  assert.ok(at('href="tokens.css"') > 0 && at('href="components.css"') > at('href="tokens.css"'), `${file} must load tokens.css before components.css`);
  assert.ok(at('src="fixture.js"') > 0 && at('src="lens.js"') > at('src="fixture.js"'), `${file} must load fixture.js before lens.js`);
  if (file.startsWith('beta-')) {
    assert.ok(at('href="beta.css"') > at('href="components.css"'), `${file} must load beta.css after components.css`);
    assert.ok(at('src="beta.js"') > at('src="lens.js"'), `${file} must load beta.js after lens.js`);
  }
  for (const [, literal] of html.matchAll(/(#[0-9a-fA-F]{6}\b|rgba?\()/g)) problems.push(`${file}: raw colour ${literal}`);
}

assert.deepEqual(problems, [], `Design violations:\n${problems.join('\n')}`);
console.log(`Checked ${ids.size} frames and ${names.size} tokens`);
