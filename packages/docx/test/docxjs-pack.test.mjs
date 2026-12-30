// ADR-0038 criterion 8: import from an installed tarball, without the network.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const pkg = fileURLToPath(new URL('..', import.meta.url));

test('npm pack tarball imports and packs a document', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'docxjs-pack-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const out = join(dir, 'pack');
  await mkdir(out);
  const tarball = execFileSync('npm', ['pack', pkg, '--quiet', '--pack-destination', out], { encoding: 'utf8' }).trim().split('\n').pop();
  const root = join(dir, 'app');
  await mkdir(join(root, 'node_modules/@ooxml-rs/docx'), { recursive: true });
  execFileSync('tar', ['-xzf', join(out, tarball), '-C', join(root, 'node_modules/@ooxml-rs/docx'), '--strip-components=1']);
  await writeFile(join(root, 'package.json'), '{"private":true,"type":"module"}');
  await writeFile(join(root, 'main.mjs'), `
    import { Document, Packer, Paragraph } from '@ooxml-rs/docx/docxjs';
    const bytes = await Packer.toBuffer(new Document({ sections: [{ children: [new Paragraph('hi')] }] }));
    console.log(bytes.subarray(0, 2).toString());`);
  assert.equal(execFileSync('node', ['main.mjs'], { cwd: root, encoding: 'utf8' }).trim(), 'PK');
});
