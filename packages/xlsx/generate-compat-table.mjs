import ts from 'typescript';
import { basename } from 'node:path';
import { fileURLToPath } from 'node:url';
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

const sections = new Map([
  ['./exceljs', { version: 'ExcelJS 4.4.0', contracts: exceljs }],
  ['./sheetjs', { version: 'SheetJS CE 0.20.3', contracts: sheetjs }],
]);
const manifest = JSON.parse(read('./package.json'));
const entries = Object.entries(manifest.exports).map(([key, conditions]) => {
  if (!sections.has(key)) throw new Error('Unsupported package export ' + key);
  const browser = conditions.import?.types;
  const node = conditions.import?.node?.types;
  if (typeof browser !== 'string' || typeof node !== 'string') throw new Error('Missing types for ' + key);
  const path = target => fileURLToPath(new URL(target, import.meta.url));
  return { key, ...sections.get(key), browser: path(browser), node: path(node) };
});
const program = ts.createProgram(entries.flatMap(entry => [entry.browser, entry.node]), {
  module: ts.ModuleKind.NodeNext, types: [], strict: true,
});
const checker = program.getTypeChecker();
function source(path) {
  const file = program.getSourceFile(path);
  if (!file) throw new Error('Missing declaration file ' + path);
  return file;
}
function report(file, position, message) {
  const { line } = file.getLineAndCharacterOfPosition(position);
  throw new Error(basename(file.fileName) + ':' + (line + 1) + ': ' + message);
}
function fail(node, message) {
  report(node.getSourceFile(), node.getStart(), message);
}
for (const error of program.getSyntacticDiagnostics()) {
  report(error.file, error.start, ts.flattenDiagnosticMessageText(error.messageText, '\n'));
}

const resolve = symbol => symbol.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(symbol) : symbol;
function exportsOf(file) {
  const module = checker.getSymbolAtLocation(file);
  return module ? checker.getExportsOfModule(module) : [];
}
function isAdapterFile(file) {
  return !program.isSourceFileDefaultLibrary(file) && !program.isSourceFileFromExternalLibrary(file);
}
// An unresolved star export contributes no symbols, so check the edge itself.
for (const file of program.getSourceFiles()) {
  if (!isAdapterFile(file)) continue;
  for (const node of file.statements) {
    if (ts.isExportDeclaration(node) && node.moduleSpecifier && !checker.getSymbolAtLocation(node.moduleSpecifier)) {
      fail(node, 'Unsupported export from ' + node.moduleSpecifier.getText());
    }
  }
}
const optionType = node => node.parameters.find(p => p.name.getText() === 'options')?.type;
function visit(node, callback) {
  if (node && callback(node) !== false) ts.forEachChild(node, child => visit(child, callback));
}

function declarations(file, shared) {
  const options = new Map();
  function collectOptions(api, signature) {
    const row = options.get(api) ?? { types: [], fields: [] };
    visit(optionType(signature), node => {
      if (ts.isPropertySignature(node)) {
        row.fields.push(node.name.getText());
        if (node.type && ts.isTypeLiteralNode(node.type)) return false;
      }
      if (ts.isTypeReferenceNode(node)) {
        const name = node.typeName.getText();
        if (name.endsWith('Options')) row.types.push(name);
        if (name === 'Partial') {
          row.types.push(node.getText());
          return false;
        }
      }
    });
    if (row.types.length || row.fields.length) options.set(api, row);
  }
  const groups = new Map();
  const exportGroups = new Map();
  function add(group, name, rows = groups) {
    if (!rows.has(group)) rows.set(group, new Set());
    rows.get(group).add(name);
  }

  function members(owner, type, container = {}) {
    const unsupported = 'Unsupported member of ' + owner;
    for (const node of container.members ?? []) {
      if (ts.isConstructorDeclaration(node) || ts.isConstructSignatureDeclaration(node)) {
        add(owner, ts.isConstructorDeclaration(node) ? 'constructor()' : 'new()');
        collectOptions(owner, node);
      } else if (ts.isCallSignatureDeclaration(node) || node.name && ts.isComputedPropertyName(node.name)) {
        fail(node, unsupported);
      }
    }
    for (const symbol of checker.getPropertiesOfType(type)) {
      for (const node of symbol.declarations ?? []) {
        // Only document members declared by the adapter, including inherited ones.
        const file = node.getSourceFile();
        if (!isAdapterFile(file)) continue;
        if (ts.getCombinedModifierFlags(node) & (ts.ModifierFlags.Private | ts.ModifierFlags.Protected) ||
            !node.name || ts.isPrivateIdentifier(node.name) || ts.isComputedPropertyName(node.name)) fail(node, unsupported);
        const key = node.name.getText();
        if (ts.isMethodDeclaration(node) || ts.isMethodSignature(node)) {
          collectOptions(owner + '.' + key, node);
          add(owner, key + (node.type?.kind === ts.SyntaxKind.NeverKeyword ? '(): never' : '()'));
        } else if (ts.isAccessor(node)) {
          add(owner + ' accessors', key);
        } else if (ts.isPropertySignature(node) || ts.isPropertyDeclaration(node)) {
          add(owner + ' properties', key);
          inline(owner + '.' + key, node.type);
          // Workbook I/O can be an interface intersected with extra methods.
          if (ts.isClassDeclaration(container) && node.type) {
            const field = checker.getTypeAtLocation(node.type);
            if (field.getProperty('read') || field.getProperty('write')) {
              members(owner + '.' + key, field, node);
            }
          }
        } else fail(node, unsupported);
      }
    }
  }
  function inline(owner, node) {
    if (!node) return;
    if (ts.isTypeLiteralNode(node)) members(owner, checker.getTypeAtLocation(node), node);
    if (ts.isIntersectionTypeNode(node)) node.types.forEach(part => inline(owner, part));
  }

  function publish(symbol, owner = '') {
    const target = resolve(symbol);
    const name = symbol.name;
    const api = owner ? owner + '.' + name : name;
    const node = target.declarations?.[0];
    if (!node) fail(symbol.declarations[0], 'Unsupported export');
    if (name === 'default' && ts.isSourceFile(node)) return add('export', name, exportGroups);
    const kind = ts.isClassDeclaration(node) ? 'class' : ts.isInterfaceDeclaration(node) ? 'interface' :
      ts.isFunctionDeclaration(node) ? 'function' : ts.isModuleDeclaration(node) ? 'namespace' :
      ts.isTypeAliasDeclaration(node) ? 'type' :
      ts.isVariableDeclaration(node) && node.parent.flags & ts.NodeFlags.Const ? 'const' : undefined;
    if (!kind) fail(node, 'Unsupported export ' + name);
    if (owner) add(owner, name);
    else add(name === 'default' ? 'export' : kind, name, exportGroups);
    if (kind === 'function') target.declarations.forEach(d => collectOptions(api, d));
    if (kind === 'namespace') checker.getExportsOfModule(target).forEach(child => publish(child, api));
    if (kind === 'const') inline(api, node.type);
    if (kind === 'interface' || kind === 'class') members(api, checker.getDeclaredTypeOfSymbol(target), node);
    if (kind === 'class') members(api + ' static', checker.getTypeOfSymbolAtLocation(target, node));
  }
  // Node tables only repeat a shared name when it resolves to a different declaration.
  const common = new Map(shared ? exportsOf(shared).map(s => [s.name, resolve(s)]) : []);
  for (const symbol of exportsOf(file)) {
    if (common.get(symbol.name) !== resolve(symbol) || symbol.name === 'default') publish(symbol);
  }
  for (const module of checker.getAmbientModules()) {
    if (module.declarations.some(d => d.getSourceFile() === file)) publish(module);
  }
  const apiRows = [...exportGroups, ...groups].flatMap(([group, values]) => {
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

function formats(browser) {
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
  const aliases = new Set();
  const publicTypes = new Map();
  for (const symbol of exportsOf(browser)) {
    publicTypes.set(symbol.name, resolve(symbol));
    for (const fn of resolve(symbol).declarations ?? []) {
      if (!ts.isFunctionDeclaration(fn)) continue;
      const reading = symbol.name.startsWith('read');
      if (!reading && !symbol.name.startsWith('write')) continue;
      visit(reading ? fn.type : optionType(fn), node => {
        if (!ts.isTypeReferenceNode(node)) return;
        const type = checker.getSymbolAtLocation(node.typeName);
        if (!type) return;
        (reading ? readTypes : writeTypes).add(resolve(type));
        if (ts.isPropertySignature(node.parent) && node.parent.name.getText() === 'bookType') aliases.add(resolve(type));
      });
    }
  }
  for (const type of readTypes) {
    for (const base of checker.getDeclaredTypeOfSymbol(type).getBaseTypes() ?? []) readTypes.add(base.symbol);
  }
  const files = new Set([...readTypes, ...writeTypes].flatMap(type =>
    type.declarations?.map(node => node.getSourceFile()) ?? []));
  for (const node of [...files].filter(isAdapterFile).flatMap(file => file.statements)) {
    if (!ts.isTypeAliasDeclaration(node) && !ts.isInterfaceDeclaration(node)) continue;
    const type = checker.getSymbolAtLocation(node.name);
    const values = [];
    visit(node, child => {
      if (!aliases.has(type) && !(ts.isPropertySignature(child) && child.name.getText() === 'bookType')) return;
      visit(child.type, part => {
        if (ts.isStringLiteral(part)) values.push(part.text);
      });
      return false;
    });
    if (!values.length) continue;
    if (readTypes.has(type) === writeTypes.has(type)) fail(node, 'Cannot classify bookType declaration ' + type.name);
    const label = code(type.name) + (publicTypes.get(type.name) === type ? '' : ' (internal, not importable)');
    rows.push([readTypes.has(type) ? 'Read result' : 'Write book type', label, list(values)]);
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

function section({ key, version, contracts, browser: browserPath, node: nodePath }) {
  const browser = source(browserPath);
  const node = source(nodePath);
  return [
    '<details>\n<summary><strong>' + version + '</strong> · <code>@ooxml-rs/xlsx/' + key.slice(2) + '</code></summary>',
    '#### Shared declarations',
    declarations(browser),
    '#### Node.js declarations',
    'These rows show Node.js additions and overrides. Shared names can have different signatures in Node.js.',
    declarations(node, browser),
    ...(key === './sheetjs' ? ['#### Book types',
      'Read rows list accepted keys. Some keys apply only to specific inputs. Book type rows show literals declared directly on each type. Read results may omit the input format. Rows marked “no effect” list keys accepted without effect for that format. See the contracts below for other options.',
      formats(browser)] : []),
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
  ...entries.map(section),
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
