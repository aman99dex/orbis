#!/usr/bin/env node
// Smoke test for a built Orbis: `version`, then an MCP handshake over stdio.
// With --gui, also open the app and fail if it exits within 10 seconds
// (on Linux without a display: xvfb-run -a node scripts/build-smoke.mjs <bin> --gui).
//
//   node scripts/build-smoke.mjs <path-to-orbis> [--gui]
import { spawn, spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const args = process.argv.slice(2);
const gui = args.includes('--gui');
const file = args.find((a) => !a.startsWith('--'));
if (!file) {
  console.error('usage: node scripts/build-smoke.mjs <path-to-orbis> [--gui]');
  process.exit(2);
}
const bin = resolve(file);
// Lets an AppImage run where FUSE is missing; anything else ignores it.
const env = { ...process.env, APPIMAGE_EXTRACT_AND_RUN: '1' };
const root = mkdtempSync(join(tmpdir(), 'orbis-smoke-'));
// Own process group on Unix, so an AppImage's children die with it.
const unix = process.platform !== 'win32';
const kill = (child) => {
  try {
    if (unix) process.kill(-child.pid, 'SIGKILL');
    else child.kill();
  } catch {
    // already gone
  }
};

function version() {
  const r = spawnSync(bin, ['version'], { env, encoding: 'utf8', timeout: 60_000 });
  const out = (r.stdout ?? '').trim();
  if (r.status !== 0 || !/^\d+\.\d+\.\d+$/.test(out)) {
    throw new Error(`version: status ${r.status}, stdout ${JSON.stringify(out)}\n${r.error ?? r.stderr}`);
  }
  console.log(`ok version ${out}`);
}

function mcp() {
  return new Promise((done, fail) => {
    const child = spawn(bin, ['mcp', '-root', root], { env, detached: unix });
    let buf = '';
    let err = '';
    const finish = (error) => {
      clearTimeout(timer);
      kill(child);
      error ? fail(new Error(`mcp: ${error}\n${err}`)) : done();
    };
    const timer = setTimeout(() => finish('no tools/list reply within 60 s'), 60_000);
    const send = (msg) => child.stdin.write(JSON.stringify({ jsonrpc: '2.0', ...msg }) + '\n');
    child.stderr.on('data', (d) => (err += d));
    child.stdin.on('error', () => {}); // reported by 'exit'
    child.on('error', finish);
    child.on('exit', (code) => finish(`exited with ${code} before replying`));
    child.stdout.on('data', (d) => {
      const lines = (buf + d).split('\n');
      buf = lines.pop();
      for (const line of lines.filter((l) => l.trim())) {
        let msg;
        try {
          msg = JSON.parse(line);
        } catch {
          return finish(`stdout has a non-JSON line: ${line}`);
        }
        if (msg.id === 1) {
          if (!msg.result) return finish(`initialize failed: ${line}`);
          send({ method: 'notifications/initialized' });
          send({ id: 2, method: 'tools/list' });
        } else if (msg.id === 2) {
          const names = (msg.result?.tools ?? []).map((t) => t.name);
          const missing = ['orbis_search', 'orbis_read', 'orbis_write', 'orbis_edit'].filter((n) => !names.includes(n));
          if (missing.length) return finish(`tools/list is missing ${missing}: ${line}`);
          console.log(`ok mcp, ${names.length} tools`);
          return finish();
        }
      }
    });
    send({
      id: 1,
      method: 'initialize',
      params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'smoke', version: '1' } },
    });
  });
}

function window_() {
  return new Promise((done, fail) => {
    const child = spawn(bin, ['-root', root], { env, detached: unix, stdio: ['ignore', 'inherit', 'inherit'] });
    const timer = setTimeout(() => {
      child.removeAllListeners('exit');
      kill(child);
      console.log('ok gui stayed open');
      done();
    }, 10_000);
    child.on('error', fail);
    child.on('exit', (code, signal) => {
      clearTimeout(timer);
      kill(child);
      fail(new Error(`gui exited early (${signal ?? code})`));
    });
  });
}

try {
  version();
  await mcp();
  if (gui) await window_();
} catch (e) {
  console.error(e.message);
  process.exitCode = 1;
} finally {
  try {
    rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  } catch {
    // a temp folder left behind isn't a failure
  }
}
