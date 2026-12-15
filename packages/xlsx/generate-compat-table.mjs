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

// The two declarations use top-level exports and two-space indentation for
// members. Keep overloads together and qualify methods on inline objects.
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
  for (const [, kind, name, body] of signatures.matchAll(/^export (class|interface|namespace) (\w+)[^{]*\{\n([\s\S]*?)^}/gm)) {
    if (kind === 'namespace') {
      for (const [, member, signature] of body.matchAll(/^  (?:function|const|interface|type) (\w+)(.*)/gm)) {
        add(name, member);
        collectOptions(name + '.' + member, signature);
      }
    }
    let owner = name;
    for (const line of body.split('\n')) {
      const nested = line.match(/^  (?:(?:readonly )?(\w+)\??:|interface (\w+)) \{$/);
      if (nested) owner = name + '.' + (nested[1] ?? nested[2]);
      if (/^  \S/.test(line) && !nested) owner = name;
      const method = line.match(/^( {2}| {4})(\w+)\??(?:<[^()]*>)?\(/);
      if (method && (method[1].length === 2 || owner !== name)) {
        collectOptions(owner + '.' + method[2], line);
        add(owner, method[2] + (line.endsWith(': never;') ? '(): never' : '()'));
      }
      const accessor = line.match(/^  (?:get|set) (\w+)\(/);
      if (accessor) add(name + ' accessors', accessor[1]);
    }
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
    table(['API', 'Named option types', 'Inline option keys across overloads'], optionRows),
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
    const errors = [contract.ownKeysCode, contract.scalarArgument?.code,
      ...Object.values(fields ?? {}).map(field => field.code)].filter(Boolean);
    if (common.length || errors.some(error => error.startsWith('UNSUPPORTED_'))) {
      rows.push([code(name), list(common) || '—', list(errors) || '—']);
    }
    // Group formats with identical additional keys, including file variants.
    const additions = new Map();
    for (const [variant, value] of Object.entries(variants ?? variantOwnKeys?.variants ?? {})) {
      const extra = list(Array.isArray(value) ? value : [...(value.prefix ?? []), ...(value.suffix ?? [])]);
      if (!extra) continue;
      if (!additions.has(extra)) additions.set(extra, []);
      additions.get(extra).push(variant);
    }
    for (const [extra, names] of additions) rows.push(['↳ ' + list(names), extra, '—']);
  }
  return rows;
}

function formats(source) {
  const rows = Object.entries(readOptionsByFormat).map(([format, options]) =>
    ['Read', format, list(keys(options))]);
  for (const [, name, body] of source.matchAll(/^(?:export )?interface (\w+)[^{]*\{\n([\s\S]*?)^}/gm)) {
    const type = body.match(/^  (?:readonly )?bookType\??: (.+);/m);
    if (!type) continue;
    const direction = name.endsWith('WriteOptions') ? 'Write book type' : 'Read result';
    rows.push([direction, code(name), list([...type[1].matchAll(/'([^']+)'/g)].map(match => match[1]))]);
  }
  for (const [, name, body] of source.matchAll(/^(?:export )?type (\w+) = ([^\n]*(?:\n +[^\n]*)*)/gm)) {
    const literals = name === 'XmlWorkbookFormat' ? [body] :
      [...body.matchAll(/\bbookType\??: ([^;}]+)/g)].map(match => match[1]);
    if (literals.length) {
      rows.push(['Write book type', code(name), list([...literals.join(' ').matchAll(/'([^']+)'/g)].map(match => match[1]))]);
    }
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
    '#### Public declarations',
    declarations(source),
    ...(entry === 'sheetjs' ? ['#### Book types',
      'Book type rows show literals declared directly on each type. Read results may omit the input format. “Write (no effect)” lists keys accepted without effect for that format. See the contracts below for other options.',
      formats(source)] : []),
    '#### Option and input contracts',
    'These are validation rule names. Indented rows add variant-specific keys. A listed key can have value restrictions. The last column shows explicit error codes only.',
    table(['Contract or variant', 'Keys checked', 'Explicit errors'], contractRows(contracts)),
    '</details>',
  ].join('\n\n');
}

const begin = '<!-- compat-table:begin -->';
const end = '<!-- compat-table:end -->';
const original = read('./README.md');
if (original.split(begin).length !== 2 || original.split(end).length !== 2 ||
    original.indexOf(begin) >= original.indexOf(end)) throw new Error('Expected one compatibility table region');

const generated = [
  'Unsupported options are rejected with `UNSUPPORTED_OPTIONS`. The tables cover the shared declarations and the option contracts for each entry point.',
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
