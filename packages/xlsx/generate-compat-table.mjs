import { readFileSync, writeFileSync } from 'node:fs';
import { contracts as exceljs } from './exceljs-option-contracts.mjs';
import {
  contracts as sheetjs, fileOutputFormats, readFormats, readOptionsByFormat, writeOptionsByFormat, writeOutputTypes,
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
function splitMembers(body, offset, fail) {
  const items = [];
  let start = 0;
  function push(end) {
    const part = body.slice(start, end);
    const item = part.trim();
    if (item) items.push({ item, index: offset + start + part.search(/\S/) });
  }
  let depth = 0;
  for (let i = 0; i < body.length; i++) {
    if ('({['.includes(body[i])) depth++;
    if (')}]'.includes(body[i])) depth--;
    if (depth) continue;
    if (body[i] === ';' || (body[i] === '}' && body.slice(start, i).trimStart().startsWith('interface '))) {
      push(body[i] === ';' ? i : i + 1);
      start = i + 1;
    }
  }
  if (depth) fail(offset + start, 'Unbalanced declaration members');
  push(body.length);
  return items;
}

function declarations(...files) {
  const locations = [];
  let source = '';
  for (const file of files) {
    locations.push({ file, start: source.length });
    source += read('./src/' + file) + '\n';
  }
  function fail(index, message) {
    const { file, start } = locations.findLast(location => location.start <= index);
    const line = source.slice(start, index).split('\n').length;
    throw new Error(file + ':' + line + ': ' + message);
  }
  // Preserve offsets and newlines for diagnostics. Recover quoted property
  // names from the original source after scanning.
  const tokens = /\/\/[^\n]*|\/\*[\s\S]*?\*\/|'(?:\\[\s\S]|[^'\\])*'|"(?:\\[\s\S]|[^"\\])*"|`(?:\\[\s\S]|[^`\\])*`/g;
  const masked = source.replace(tokens, token => token.startsWith('/')
    ? token.replace(/[^\n]/g, ' ')
    : token[0] + token.slice(1, -1).replace(/[^\n]/g, '_') + token.at(-1));
  const parentheses = [];
  // Join wrapped parameter lists without shifting any source offsets.
  const signatures = masked.replace(/[()\n]/g, (char, index) => {
    if (char === '\n') return parentheses.length ? ' ' : char;
    if (char === '(') parentheses.push(index);
    else if (!parentheses.length) fail(index, 'Unexpected closing parenthesis');
    else parentheses.pop();
    return char;
  });
  if (parentheses.length) fail(parentheses.at(-1), 'Unclosed parenthesis');

  const options = new Map();
  function collectOptions(api, signature) {
    const parameters = signature.slice(signature.indexOf('('), signature.lastIndexOf(')')).replace(/\s+/g, ' ');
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
  const groups = new Map();
  function add(group, name) {
    if (!groups.has(group)) groups.set(group, new Set());
    groups.get(group).add(name);
  }
  const exports = new Set();
  let hasDefault = false;
  for (const match of signatures.matchAll(/(?<=^|[;}])[ \t]*export\s+(?=([^\n]*))/gm)) {
    const declaration = match[1];
    const named = declaration.match(/^(?:declare\s+)?(function|const|type|interface|class|namespace)\s+([\w$]+)/);
    if (named) {
      const [, kind, name] = named;
      add(kind, name);
      if (kind === 'function') collectOptions(name, declaration);
      continue;
    }
    const single = declaration.match(/^\{\s*([\w$]+)\s*\}\s*;?\s*$/);
    if (single) exports.add(single[1]);
    else if (/^(?:\* as default from |default [\w$]+\s*;?\s*$)/.test(declaration)) hasDefault = true;
    else if (!declaration.startsWith('* from ')) fail(match.index, 'Unsupported export');
  }

  if (hasDefault) exports.add('default');
  for (const name of exports) add('export', name);

  // Match a member only at its own nesting level. In particular, callback
  // parameters and object types inside method arguments are not properties.
  function members(owner, { body, start }, resolveIO = false) {
    for (const member of splitMembers(body, start, fail)) {
      const prefix = member.item.match(/^static\s+/)?.[0] ?? '';
      const item = member.item.slice(prefix.length);
      const index = member.index + prefix.length;
      const group = prefix ? owner + ' static' : owner;
      const namespaceMember = item.match(/^(function|const|interface|type) (\w+)/);
      if (namespaceMember) {
        const [, kind, member] = namespaceMember;
        add(owner, member);
        if (kind === 'function') collectOptions(owner + '.' + member, item);
        if (kind === 'interface') {
          const open = item.indexOf('{') + 1;
          members(owner + '.' + member, { body: item.slice(open, item.lastIndexOf('}')), start: index + open });
        }
        continue;
      }
      const method = item.match(/^([\w$]+)\??(?:<.*>)?\s*\(/s);
      if (method) {
        const api = method[1] === 'new' ? owner : owner + '.' + method[1];
        collectOptions(api, item);
        add(group, method[1] + (item.endsWith(': never') ? '(): never' : '()'));
        continue;
      }
      const field = item.match(/^(?:readonly )?([\w$]+|'[^']+'|"[^"]+")\??:\s*(.*)$/ds);
      const accessor = item.match(/^(?:get|set) ([\w$]+)\(/);
      if (accessor) {
        add(group + ' accessors', accessor[1]);
        continue;
      }
      // Index signatures and mapped types have no individual API name.
      if (/^(?:readonly\s+)?\[\w+\s*(?::|\bin\b)/.test(item)) continue;
      if (!field) fail(index, 'Unsupported member of ' + owner);
      const [, name, type] = field;
      const keyStart = index + field.indices[1][0];
      const key = source.slice(keyStart, keyStart + name.length);
      add(group + ' properties', key);
      const inline = type.match(/(?:^| & )\{([\s\S]*)\}$/);
      if (inline) members(owner + '.' + key, { body: inline[1], start: index + item.length - inline[1].length - 1 });
      // Node workbook I/O is declared through named interfaces.
      const target = type.match(/^(\w+)(?:<|$)/)?.[1];
      if (resolveIO && interfaces.has(target) && /\b(?:read|write)\(/.test(interfaces.get(target).body)) {
        members(owner + '.' + key, interfaces.get(target));
      }
    }
  }
  const blocks = [];
  let blockEnd = 0;
  for (const match of signatures.matchAll(/(?<=^|[;}])[ \t]*(export\s+)?(?:declare\s+)?(class|interface|namespace|const)\s+([\w$]+)[^{;]*\{/gm)) {
    if (match.index < blockEnd) continue; // Nested interfaces are visited by members().
    const start = match.index + match[0].length;
    let end = start;
    let braces = 1;
    while (end < signatures.length && braces) {
      if (signatures[end] === '{') braces++;
      if (signatures[end] === '}') braces--;
      end++;
    }
    if (braces) fail(match.index, 'Unclosed declaration ' + match[3]);
    const [, exported, kind, name] = match;
    blockEnd = end;
    blocks.push({ exported, kind, name, start, body: signatures.slice(start, end - 1) });
  }
  const interfaces = new Map(blocks.filter(({ kind }) => kind === 'interface')
    .map(block => [block.name, block]));
  for (const block of blocks) {
    const { exported, kind, name } = block;
    if (exported || kind === 'interface') members(name, block, kind === 'class');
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
  for (const [format, profile] of Object.entries(readFormats)) {
    if (!Object.hasOwn(readOptionsByFormat, profile)) {
      const { fields, variants } = sheetjs.textReadSettings;
      rows.push(['Read', format, list([...keys(fields), ...(variants[profile].prefix ?? [])])]);
      continue;
    }
    const options = readOptionsByFormat[profile];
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
  return [
    '<details>\n<summary><strong>' + version + '</strong> · <code>@ooxml-rs/xlsx/' + entry + '</code></summary>',
    '#### Shared declarations',
    declarations(entry + '.d.ts', entry === 'exceljs' ? 'exceljs-entry.d.ts' : 'sheetjs-browser.d.ts'),
    '#### Node.js declarations',
    'These rows show Node.js additions and overrides. Shared names can have different signatures in Node.js.',
    declarations(entry + '-node.d.ts', ...(entry === 'exceljs' ? ['exceljs-node-entry.d.ts'] : [])),
    ...(entry === 'sheetjs' ? ['#### Book types',
      'Read rows list accepted keys. Some keys apply only to specific inputs. Book type rows show literals declared directly on each type. Read results may omit the input format. Rows marked “no effect” list keys accepted without effect for that format. See the contracts below for other options.',
      formats(read('./src/sheetjs.d.ts'))] : []),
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
