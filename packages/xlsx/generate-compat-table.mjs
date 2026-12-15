import { readFileSync, writeFileSync } from 'node:fs';
import { contracts as exceljs } from './exceljs-option-contracts.mjs';
import {
  contracts as sheetjs, fileOutputFormats, readOptionsByFormat, writeOptionsByFormat, writeOutputTypes,
} from './sheetjs-option-contracts.mjs';

const read = path => readFileSync(new URL(path, import.meta.url), 'utf8');
const code = name => '`' + name.replaceAll('|', '\\|') + '`';
const list = names => [...new Set(names)].map(code).join(', ');
const keys = object => Object.keys(object ?? {});

function table(headers, rows) {
  return [headers, headers.map(() => '---'), ...rows]
    .map(row => '| ' + row.join(' | ') + ' |').join('\n');
}

// Semicolons inside inline objects and callbacks belong to the nested type.
// Namespace interfaces can end without a semicolon.
function splitMembers(body) {
  const items = [];
  let start = 0;
  let depth = 0;
  for (let i = 0; i < body.length; i++) {
    if ('({['.includes(body[i])) depth++;
    if (')}]'.includes(body[i])) depth--;
    if (depth) continue;
    if (body[i] === ';' || (body[i] === '}' && body.slice(start, i).trimStart().startsWith('interface '))) {
      items.push(body.slice(start, body[i] === ';' ? i : i + 1).trim());
      start = i + 1;
    }
  }
  if (depth) throw new Error('Unbalanced declaration members');
  items.push(body.slice(start).trim());
  return items;
}

function declarations(source) {
  const options = new Map();
  function collectOptions(api, signature) {
    const parameters = signature.slice(signature.indexOf('('), signature.lastIndexOf(')'));
    const parameter = parameters.match(/(?:^\(|, )options\??: (.*)/)?.[1];
    if (!parameter) return;
    // Nested objects (e.g. table style) have their own contracts.
    const topLevel = parameter.replace(/(\w+\??:)\s*\{[^{}]*\}/g, '$1 {}');
    const types = topLevel.match(/\b\w+Options\b|Partial<\w+>/g) ?? [];
    const fields = [...topLevel.matchAll(/(?:\{|;)\s*(\w+)\??:/g)].map(match => match[1]);
    if (types.length || fields.length) {
      const row = options.get(api) ?? { types: [], fields: [] };
      row.types.push(...types);
      row.fields.push(...fields);
      options.set(api, row);
    }
  }
  // Join continuation lines in signatures before collecting option references.
  const lines = [];
  let depth = 0;
  for (const line of source.replace(/\/\*[\s\S]*?\*\//g, '').split('\n')) {
    if (depth) lines[lines.length - 1] += ' ' + line.trim();
    else lines.push(line);
    depth += line.split('(').length - line.split(')').length;
  }
  if (depth !== 0) throw new Error('Unbalanced declaration parentheses');
  const signatures = lines.join('\n');
  for (const [, name, signature] of signatures.matchAll(/^export function (\w+)(.*)/gm)) {
    collectOptions(name, signature);
  }
  const groups = new Map();
  function add(group, name) {
    if (!groups.has(group)) groups.set(group, new Set());
    groups.get(group).add(name);
  }
  for (const [, kind, name] of source.matchAll(/^export (function|const|type|interface|class|namespace) (\w+)/gm)) {
    add(kind, name);
  }
  for (const [, name] of signatures.matchAll(/^export \{ (\w+) \}/gm)) add('export', name);
  if (/^export (?:\* as default from|default )/m.test(signatures)) add('export', 'default');

  // Match a member only at its own nesting level. In particular, callback
  // parameters and object types inside method arguments are not properties.
  function members(owner, body, resolveIO = false) {
    for (const item of splitMembers(body)) {
      const namespaceMember = item.match(/^(function|const|interface|type) (\w+)/);
      if (namespaceMember) {
        const [, kind, member] = namespaceMember;
        add(owner, member);
        if (kind === 'function') collectOptions(owner + '.' + member, item);
        if (kind === 'interface') members(owner + '.' + member, item.slice(item.indexOf('{') + 1, item.lastIndexOf('}')));
        continue;
      }
      const method = item.match(/^([\w$]+)\??(?:<[^()]*>)?\s*\(/);
      if (method) {
        const api = method[1] === 'new' ? owner : owner + '.' + method[1];
        collectOptions(api, item);
        add(owner, method[1] + (item.endsWith(': never') ? '(): never' : '()'));
        continue;
      }
      const field = item.match(/^(?:readonly )?([\w$]+|'[^']+')\??:\s*(.*)$/s);
      const accessor = item.match(/^(?:get|set) ([\w$]+)\(/);
      if (accessor) add(owner + ' accessors', accessor[1]);
      if (!field) continue;
      const [, key, type] = field;
      add(owner + ' properties', key);
      const inline = type.match(/(?:^| & )\{([\s\S]*)\}$/);
      if (inline) members(owner + '.' + key, inline[1]);
      // Node workbook I/O is declared through named interfaces.
      const target = type.match(/^(\w+)(?:<|$)/)?.[1];
      if (resolveIO && interfaces.has(target) && /\b(?:read|write)\(/.test(interfaces.get(target))) {
        members(owner + '.' + key, interfaces.get(target));
      }
    }
  }
  const blocks = [];
  for (const match of signatures.matchAll(/^(export )?(class|interface|namespace|const) (\w+)[^{;]*\{/gm)) {
    const start = match.index + match[0].length;
    let end = start;
    let braces = 1;
    while (end < signatures.length && braces) {
      if (signatures[end] === '{') braces++;
      if (signatures[end] === '}') braces--;
      end++;
    }
    if (braces) throw new Error('Unclosed declaration ' + match[3]);
    const [, exported, kind, name] = match;
    blocks.push({ exported, kind, name, body: signatures.slice(start, end - 1) });
  }
  const interfaces = new Map(blocks.filter(({ kind }) => kind === 'interface')
    .map(({ name, body }) => [name, body]));
  for (const { exported, kind, name, body } of blocks) {
    if (exported || kind === 'interface') members(name, body, kind === 'class');
  }
  const apiRows = [...groups].flatMap(([group, values]) => {
    const rows = [];
    const names = [...values];
    for (let i = 0; i < names.length; i += 10) rows.push([code(group), list(names.slice(i, i + 10))]);
    return rows;
  });
  const optionRows = [...options].map(([api, { types, fields }]) =>
    [code(api), list(types) || '—', list(fields) || '—']);
  return [
    table(['Export kind or owner', 'Names (overloads grouped)'], apiRows),
    ...(optionRows.length ? [table(['API', 'Named option types', 'Inline option keys across overloads'], optionRows)] : []),
  ].join('\n\n');
}

function contractRows(contracts) {
  const rows = [];
  for (const [name, contract] of Object.entries(contracts)) {
    const { fields, properties, propertyGroups, descriptorFields, variantOwnKeys, variants } = contract;
    const common = [
      ...keys(fields), ...(properties ?? []), ...Object.values(propertyGroups ?? {}).flat(),
      ...(descriptorFields?.required ?? []), ...(descriptorFields?.optional ?? []),
      ...(variantOwnKeys?.common ?? []),
    ];
    // Mirror the checks in generate-sheetjs-options.mjs. Partial matches
    // and descriptor extraction pass unconsumed keys to the caller.
    const rejectsKeys = contract.ownKeysError !== undefined || variantOwnKeys ||
      (contract.matchOptions && !contract.partial);
    const unknown = rejectsKeys ? code(contract.ownKeysCode ?? 'UNSUPPORTED_OPTIONS') : '—';
    const errors = Object.values({ ...fields, ...contract.variantFields })
      .filter(field => field.check || field.type)
      .map(field => field.code ?? 'UNSUPPORTED_OPTIONS');
    if (descriptorFields?.message || variantOwnKeys?.readDataProperty) errors.push('UNSUPPORTED_OPTIONS');
    if (contract.exactlyOne) errors.push('INVALID_VALUE');
    if (contract.scalarArgument) errors.push(contract.scalarArgument.code ?? 'INVALID_VALUE');
    if (contract.enumArgument) errors.push('UNSUPPORTED_OPTIONS');
    if (common.length || errors.length || rejectsKeys) {
      rows.push([code(name), list(common) || '—', unknown, list(errors) || '—']);
    }
    // Group formats with identical additional keys, including file variants.
    const additions = new Map();
    for (const [variant, value] of Object.entries(variants ?? variantOwnKeys?.variants ?? {})) {
      const extra = list(Array.isArray(value) ? value : [...(value.prefix ?? []), ...(value.suffix ?? [])]);
      if (!extra) continue;
      if (!additions.has(extra)) additions.set(extra, []);
      additions.get(extra).push(variant);
    }
    for (const [extra, names] of additions) rows.push(['↳ ' + list(names), extra, unknown, '↑']);
  }
  return rows;
}

function formats(source) {
  const rows = [];
  for (const [format, options] of Object.entries(readOptionsByFormat)) {
    const ignored = keys(options).filter(key => /\bNo effect\b/i.test(options[key].referenceNote));
    rows.push(['Read', format, list(keys(options).filter(key => !ignored.includes(key)))]);
    if (ignored.length) rows.push(['Read (no effect)', format, list(ignored)]);
  }
  // Classify declarations by where the API uses them, including the
  // inherited metadata of read results and aliases used as bookType.
  const readTypes = new Set();
  const writeTypes = new Set();
  const names = text => text.match(/\b\w+\b/g) ?? [];
  for (const [, api, args, result] of source.matchAll(/^export function (read\w*|write\w*)\((.*?)\): (.*?);$/gms)) {
    if (api.startsWith('read')) {
      for (const name of names(result)) readTypes.add(name);
    } else {
      const options = args.split(/\boptions\??:/)[1] ?? '';
      for (const name of names(options)) writeTypes.add(name);
    }
  }
  for (const [, name, base] of source.matchAll(/^export interface (\w+) extends (\w+)/gm)) {
    if (readTypes.has(name)) readTypes.add(base);
  }
  const aliases = new Set([...source.matchAll(/\bbookType\??:\s*(\w+)/g)].map(match => match[1]));
  for (const [, name, body] of source.matchAll(/^(?:export )?(?:type|interface) (\w+)\b([^\n]*(?:\n[ \t]+[^\n]*)*)/gm)) {
    const literals = aliases.has(name) ? [body] :
      [...body.matchAll(/\bbookType\??:\s*([^;}]+)/g)].map(match => match[1]);
    if (!literals.length) continue;
    const values = [...literals.join(' ').matchAll(/'([^']+)'/g)].map(match => match[1]);
    if (!values.length || readTypes.has(name) === writeTypes.has(name)) {
      throw new Error('Cannot classify bookType declaration ' + name);
    }
    rows.push([readTypes.has(name) ? 'Read result' : 'Write book type', code(name), list(values)]);
  }
  for (const [format, options] of Object.entries(writeOptionsByFormat)) {
    rows.push(['Write (no effect)', format, list(keys(options))]);
  }
  for (const key of ['writeAliases', 'asyncWriteAliases']) {
    for (const [alias, format] of Object.entries(fileOutputFormats[key])) {
      rows.push([code(key), code(alias), '→ ' + code(format)]);
    }
  }
  for (const [format, output] of Object.entries(writeOutputTypes)) {
    rows.push(['Write output type', code(format), list(output.types)]);
  }
  return table(['Direction', 'Format or declaration', 'Keys or values'], rows);
}

function section(entry, version, contracts) {
  const source = read('./src/' + entry + '.d.ts');
  return [
    '<details>\n<summary><strong>' + version + '</strong> · <code>@ooxml-rs/xlsx/' + entry + '</code></summary>',
    '#### Shared declarations',
    declarations(source + '\n' + read(entry === 'exceljs' ? './src/exceljs-entry.d.ts' : './src/sheetjs-browser.d.ts')),
    '#### Node.js declarations',
    'These rows show Node.js additions and overrides. Shared names can have different signatures in Node.js.',
    declarations(read('./src/' + entry + '-node.d.ts') +
      (entry === 'exceljs' ? '\n' + read('./src/exceljs-node-entry.d.ts') : '')),
    ...(entry === 'sheetjs' ? ['#### Book types',
      'Book type rows show literals declared directly on each type. Read results may omit the input format. Rows marked “no effect” list keys accepted without effect for that format. See the contracts below for other options.',
      formats(source)] : []),
    '#### Option and input contracts',
    'These are validation rule names. Indented rows add variant-specific keys. A listed key can have value restrictions. The unknown-key column covers checks made by that contract. A dash means no check is listed here. An arrow refers to the parent contract.',
    table(['Contract or variant', 'Keys checked', 'Unknown key', 'Value or descriptor errors'], contractRows(contracts)),
    '</details>',
  ].join('\n\n');
}

const begin = '<!-- compat-table:begin -->';
const end = '<!-- compat-table:end -->';
const original = read('./README.md');
if (original.split(begin).length !== 2 || original.split(end).length !== 2 ||
    original.indexOf(begin) >= original.indexOf(end)) throw new Error('Expected one compatibility table region');

const generated = [
  'Rejection codes depend on the contract and the failed check. Each entry point lists its declarations and validation rules below.',
  section('exceljs', 'ExcelJS 4.4.0', exceljs),
  section('sheetjs', 'SheetJS CE 0.20.3', sheetjs),
].join('\n\n');
const updated = original.slice(0, original.indexOf(begin) + begin.length) + '\n' + generated + '\n' +
  original.slice(original.indexOf(end));
if (process.argv.includes('--check')) {
  if (original !== updated) {
    console.error('Stale compatibility tables. Run node packages/xlsx/generate-compat-table.mjs');
    process.exitCode = 1;
  }
} else if (original !== updated) {
  writeFileSync(new URL('./README.md', import.meta.url), updated);
}
