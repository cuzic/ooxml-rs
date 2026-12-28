import test from 'node:test';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

// ADR-0037 M1 unit 14: the committed generator outputs must match what the
// generators produce. The same `--check` commands double as the human workflow.
test('generated plan schema is up to date', () => {
  execFileSync('cargo', ['xtask', 'pptxgenjs-schema', '--check'], {
    cwd: fileURLToPath(new URL('../../..', import.meta.url)),
    stdio: 'pipe',
  });
});

test('generated compat table is up to date', () => {
  execFileSync(process.execPath, [fileURLToPath(new URL('./generate-compat-table.mjs', import.meta.url)), '--check'], {
    stdio: 'pipe',
  });
});
