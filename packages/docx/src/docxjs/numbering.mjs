import { levelAlignment, ignoredLevelRunOptions, check, DocxJSCompatError, enumValue, options } from './contract.mjs';

const bullet = 'default-bullet-numbering'; // src/file/numbering/list-key.ts
const levelKey = 'numbering.config[].levels[]';
const levelIndex = (v, api, path) => check(Number.isInteger(v) && v >= 0 && v <= 8, api, path, v);
const reference = (v, api, path) => check(typeof v === 'string' && v.length, api, path, v);

// src/file/paragraph/properties.ts:438-451
export function listRequest(o) {
  if (o.bullet === undefined && o.numbering === undefined) return;
  const key = o.bullet === undefined ? 'numbering' : 'bullet';
  // upstream writes numId 0 for `numbering: false` (properties.ts:438-441); no plan field
  if (o.numbering === false) throw new DocxJSCompatError('UNSUPPORTED_OPTION', 'Paragraph', 'numbering', false);
  const n = options('Paragraph', o[key], 'Paragraph.' + key, key + '.');
  if (!Object.keys(n).length || (o.bullet !== undefined && o.numbering !== undefined)) {
    throw new DocxJSCompatError('UNSUPPORTED_OPTION', 'Paragraph', key, o[key]);
  }
  const level = levelIndex(n.level, 'Paragraph', key + '.level');
  if (key === 'bullet') return { reference: bullet, level, bullet: true };
  // an inline definition (upstream's paragraph-level reference object) has no plan field
  if (n.reference && typeof n.reference === 'object') throw new DocxJSCompatError('UNSUPPORTED_OPTION', 'Paragraph', 'numbering.reference', n.reference);
  reference(n.reference, 'Paragraph', 'numbering.reference');
  for (const k of ['restart', 'custom']) {
    if (n[k] !== undefined) check(typeof n[k] === 'boolean', 'Paragraph', 'numbering.' + k, n[k]);
  }
  if (n.instance !== undefined) check(Number.isSafeInteger(n.instance), 'Paragraph', 'numbering.instance', n.instance);
  return n;
}

// src/file/numbering/level.ts:401-447, src/util/values.ts:99-104
function level(input, path, formats) {
  const api = 'Document';
  const o = options(api, input, levelKey, path);
  const ilvl = levelIndex(o.level, api, path + 'level');
  const fmt = o.format === undefined ? 'decimal' : enumValue('LevelFormat', o.format, api, path + 'format');
  const text = o.text === undefined ? '' : check(typeof o.text === 'string', api, path + 'text', o.text);
  const start = o.start === undefined ? 1 : Math.floor(check(Number.isFinite(o.start), api, path + 'start', o.start));
  check(start >= 0 && start <= 2147483647, api, path + 'start', start);
  const alignment = o.alignment === undefined ? 'left'
    : check(typeof o.alignment === 'string', api, path + 'alignment', o.alignment);
  if (!Object.hasOwn(levelAlignment, alignment)) {
    throw new DocxJSCompatError('UNSUPPORTED_OPTION', api, path + 'alignment', alignment);
  }
  const jc = levelAlignment[alignment];
  const result = { ilvl, fmt, text, start, jc };
  if (o.style !== undefined) {
    const style = options(api, o.style, levelKey + '.style', path + 'style.');
    for (const k of ['paragraph', 'run']) {
      if (style[k] === undefined) continue;
      const prefix = path + 'style.' + k + '.';
      const props = options(api, style[k], levelKey + '.style.' + k, prefix);
      if (k === 'run') for (const key of ignoredLevelRunOptions) delete props[key];
      try {
        result[k === 'paragraph' ? 'pPr' : 'rPr'] = formats[k](props, api);
      } catch (e) {
        if (e instanceof DocxJSCompatError) throw new DocxJSCompatError(e.code, api, prefix + e.option, e.value);
        throw e;
      }
    }
  }
  return result;
}

// Whether a block is, or holds in a cell, a paragraph with a list request. Once per record, because
// a reused table is one record at many places.
const holdsList = new WeakMap();
function hasList(block) {
  if (block.kind !== 'table') return Boolean(block.list);
  if (!holdsList.has(block)) holdsList.set(block, block.rows.some(r => r.cells.some(c => c.blocks.some(hasList))));
  return holdsList.get(block);
}

// A table with a list is copied once per occurrence by resolveLists, so the caller bounds its size first.
// `test` over each list request, at every depth, once per table record.
function anyList(blocks, test) {
  const seen = new Set();
  const walk = list => list.some(b => {
    if (b.kind !== 'table') return b.list ? test(b.list) : false;
    if (seen.has(b) || !hasList(b)) return false;
    seen.add(b);
    return b.rows.some(r => r.cells.some(c => walk(c.blocks)));
  });
  return walk(blocks);
}

// Expanded cell -> its index in the user's TableRow (rowSpan adds cells the user never wrote); keeps error paths honest.
export const userCell = new WeakMap();

export const copiesTables = blocks => blocks.some(b => b.kind === 'table' && hasList(b));

// `sections` is one list of blocks per section (then per note, named by `prefixes`); a reference names one list across all of them.
export function resolveLists(input, sections, formats, prefixes = []) {
  const blocks = sections.flat();
  const api = 'Document';
  const abstractNums = [], nums = [], definitions = new Map();
  // src/file/numbering/numbering.ts:235-356. Only request the built-in when used, by `bullet` or by its reference name.
  if (anyList(blocks, l => l.bullet || l.reference === bullet)) {
    const levels = Array.from('●○■●○■●●●', (text, ilvl) => ({
      ilvl, fmt: 'bullet', text, start: 1, jc: 'left', pPr: { ind: { left: 720 * (ilvl + 1), hanging: 360 } },
    }));
    abstractNums.push({ ref: bullet, levels });
    nums.push({ abstract: 0, startOverrides: [[0, 1]] });
    definitions.set(bullet, { index: 0, instances: new Map([[0, 0]]) });
  }
  if (input !== undefined) {
    const { config } = options(api, input, 'Document.numbering', 'numbering.');
    check(Array.isArray(config), api, 'numbering.config', config);
    for (const [i, item] of config.entries()) {
      const path = 'numbering.config[' + i + '].';
      const o = options(api, item, 'numbering.config[]', path);
      const ref = reference(o.reference, api, path + 'reference');
      check(ref !== bullet && !definitions.has(ref), api, path + 'reference', ref);
      check(Array.isArray(o.levels) && o.levels.length && o.levels.length <= 9, api, path + 'levels', o.levels);
      const seen = new Set();
      const levels = Array.from(o.levels, (v, j) => {
        const prefix = path + 'levels[' + j + '].';
        const l = level(v, prefix, formats);
        check(!seen.has(l.ilvl), api, prefix + 'level', l.ilvl);
        seen.add(l.ilvl);
        return l;
      });
      definitions.set(ref, { index: abstractNums.length, instances: new Map() });
      abstractNums.push({ ref, levels });
    }
  }
  // src/file/paragraph/properties.ts:592-617 and src/file/numbering/numbering.ts:404-447.
  // A restart belongs to the paragraph, so reusing that paragraph reuses its list.
  // Tables are copied, never changed: their cells' block lists belong to records that other documents may share.
  const visit = (list, prefix) => list.map((block, i) => {
    if (block.kind === 'table') {
      if (!hasList(block)) return block;
      const at = prefix + '[' + i + '].rows[';
      return { ...block, rows: block.rows.map((row, r) => ({ ...row, cells: row.cells.map((cell, c) =>
        ({ ...cell, blocks: visit(cell.blocks, at + r + '].children[' + (userCell.get(cell) ?? c) + '].children') })) })) };
    }
    if (!block.list) return block;
    const { list, ...paragraph } = block;
    const def = definitions.get(list.reference);
    const path = prefix + '[' + i + '].numbering.';
    if (!def) throw new DocxJSCompatError('UNKNOWN_NUMBERING', api, path + 'reference', list.reference);
    const levels = abstractNums[def.index].levels;
    check(levels.some(l => l.ilvl === list.level), api, path + 'level', list.level);
    if (list.restart && list.instance === undefined) def.current = list;
    const key = list.bullet ? 0 : list.instance ?? def.current ?? 0;
    if (!def.instances.has(key)) {
      def.instances.set(key, nums.length);
      const startOverrides = list.reference === bullet ? [[0, 1]] : levels.map(l => [l.ilvl, l.start]);
      nums.push({ abstract: def.index, startOverrides });
    }
    const numbering = { num: def.instances.get(key), ilvl: list.level };
    return { ...paragraph, pPr: { ...paragraph.pPr, numbering } };
  });
  // Assign by index: spreading every block into splice overflows the stack on huge bodies.
  sections.forEach((list, s) => { for (const [i, b] of visit(list, prefixes[s] ?? 'sections[' + s + '].children').entries()) list[i] = b; });
  return abstractNums.length ? { abstractNums, nums } : {};
}
