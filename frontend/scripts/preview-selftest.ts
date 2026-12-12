import { PreviewUrlManager, previewResourceKey } from '../src/preview.js';
import type { PreviewRef } from '../src/types.js';

declare const process: { exit: (code: number) => never };

const resource = (page: number, generation: string): PreviewRef => ({
  resource_id: `r-${page}`,
  runtime_instance_id: '1',
  preview_generation: generation,
  material_sha256: 'a'.repeat(64),
  page,
  kind: 'pdf',
});

function require(condition: unknown, message: string): void {
  if (!condition) {
    throw new Error(message);
  }
}

async function wait(ms: number): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, ms));
}

function managerWithUrls(): {
  manager: PreviewUrlManager;
  created: string[];
  revoked: string[];
} {
  const created: string[] = [];
  const revoked: string[] = [];
  let next = 0;
  const manager = new PreviewUrlManager(
    () => {
      const url = `blob:preview-${next++}`;
      created.push(url);
      return url;
    },
    (url) => revoked.push(url),
  );
  return { manager, created, revoked };
}

async function sameResourceDoesNotDuplicateFetch(): Promise<void> {
  const { manager } = managerWithUrls();
  let calls = 0;
  let release!: (bytes: ArrayBuffer) => void;
  const bytes = new Promise<ArrayBuffer>((resolve) => {
    release = resolve;
  });
  const fetch = async () => {
    calls += 1;
    return bytes;
  };
  const first = manager.ensure(resource(1, '1'), fetch);
  const second = manager.ensure(resource(1, '1'), fetch);
  release(new ArrayBuffer(8));
  const [a, b] = await Promise.all([first, second]);
  require(calls === 1, 'same resource started duplicate fetch');
  require(a === b, 'same resource returned different URL');
  manager.clear();
}

async function switchingResourceRejectsLateResult(): Promise<void> {
  const { manager, revoked } = managerWithUrls();
  let releaseFirst!: (bytes: ArrayBuffer) => void;
  const firstBytes = new Promise<ArrayBuffer>((resolve) => {
    releaseFirst = resolve;
  });
  const first = manager.ensure(resource(1, '1'), () => firstBytes);
  const second = await manager.ensure(resource(2, '2'), async () => new ArrayBuffer(8));
  require(second !== null, 'second resource did not load');
  releaseFirst(new ArrayBuffer(8));
  const late = await first;
  require(late === null, 'late result was published for old resource');
  require(manager.currentKey === previewResourceKey(resource(2, '2')), 'new key was overwritten');
  require(revoked.length === 0, 'late result leaked a Blob URL');
  manager.clear();
}

async function retryAfterError(): Promise<void> {
  const { manager } = managerWithUrls();
  let calls = 0;
  const url = await manager.ensure(
    resource(1, '1'),
    async () => {
      calls += 1;
      if (calls < 3) {
        throw new Error('temporary');
      }
      return new ArrayBuffer(8);
    },
    2,
    30,
  );
  require(calls === 3, `unexpected retry count ${calls}`);
  require(url !== null, 'retry did not produce URL');
  manager.clear();
}

async function clearRevokesAndRemountReloads(): Promise<void> {
  const { manager, revoked } = managerWithUrls();
  let calls = 0;
  const fetch = async () => {
    calls += 1;
    return new ArrayBuffer(8);
  };
  const first = await manager.ensure(resource(1, '1'), fetch);
  require(first !== null, 'initial URL missing');
  manager.clear();
  require(revoked.includes(first), 'clear did not revoke Blob URL');
  const second = await manager.ensure(resource(1, '1'), fetch);
  require(second !== null && second !== first, 'remount did not reload');
  require(calls === 2, 'remount did not fetch again');
  manager.clear();
}

async function main(): Promise<void> {
  await sameResourceDoesNotDuplicateFetch();
  await wait(10);
  await switchingResourceRejectsLateResult();
  await retryAfterError();
  await clearRevokesAndRemountReloads();
  console.log('PREVIEW_RESOURCE_SELFTEST OK');
}

void main().catch((error) => {
  console.error(`PREVIEW_RESOURCE_SELFTEST FAIL: ${String(error)}`);
  process.exit(1);
});
