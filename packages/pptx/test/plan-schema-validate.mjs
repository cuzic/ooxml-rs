import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

// The schema is generated from the Rust plan types (cargo test -p ooxml-pptx-wasm schema).
export const planSchema = JSON.parse(readFileSync(new URL('../../../crates/ooxml-pptx-wasm/plan.schema.json', import.meta.url), 'utf8'));

// Just enough JSON Schema for plan.schema.json: $ref, anyOf, oneOf, const, enum, type, bounds,
// required, properties, additionalProperties, items, prefixItems, minItems, maxItems.
export function validatePlan(value, schema = planSchema) { check(schema, value, schema); }

function check(schema, value, s, path = '') {
  if (s.$ref) return check(schema, value, schema.$defs[s.$ref.replace('#/$defs/', '')], path);
  if (s.anyOf) {
    assert.ok(s.anyOf.some(alt => { try { check(schema, value, alt, path); return true; } catch { return false; } }), path + ': anyOf');
    return;
  }
  if (s.oneOf) {
    const hits = s.oneOf.filter(alt => { try { check(schema, value, alt, path); return true; } catch { return false; } });
    assert.equal(hits.length, 1, path + ': oneOf');
    return;
  }
  if ('const' in s) assert.equal(value, s.const, path);
  if (s.enum) assert.ok(s.enum.includes(value), path + ': enum ' + value);
  const types = [].concat(s.type ?? []);
  const kind = value === null ? 'null' : Array.isArray(value) ? 'array' : Number.isInteger(value) ? 'integer' : typeof value;
  if (types.length) assert.ok(types.includes(kind) || (kind === 'integer' && types.includes('number')), path + ': type ' + kind);
  if (typeof value === 'number') {
    if (s.minimum !== undefined) assert.ok(value >= s.minimum, path + ': minimum');
    if (s.maximum !== undefined) assert.ok(value <= s.maximum, path + ': maximum');
  }
  if (Array.isArray(value)) {
    if (s.minItems !== undefined) assert.ok(value.length >= s.minItems, path + ': minItems');
    if (s.maxItems !== undefined) assert.ok(value.length <= s.maxItems, path + ': maxItems');
    (s.prefixItems ?? []).forEach((alt, i) => i < value.length && check(schema, value[i], alt, path + '/' + i));
  }
  if (Array.isArray(value) && s.items) value.forEach((v, i) => check(schema, v, s.items, path + '/' + i));
  if (kind === 'object') {
    for (const k of s.required ?? []) assert.ok(k in value, path + ': missing ' + k);
    for (const [k, v] of Object.entries(value)) {
      assert.ok(s.properties?.[k], path + '/' + k + ': unknown field');
      check(schema, v, s.properties[k], path + '/' + k);
    }
  }
}
