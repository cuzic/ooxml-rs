import test from 'node:test';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

// ADR-0037 M1 unit 14: the committed compat table must match the generator.
// The plan schema's own check is the Rust test `schema_file_matches_the_types`.
test('generated compat table is up to date', () => {
  execFileSync(process.execPath, [fileURLToPath(new URL('./generate-compat-table.mjs', import.meta.url)), '--check'], {
    stdio: 'pipe',
  });
});
