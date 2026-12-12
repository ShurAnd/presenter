import type { ApplicationClient } from './api';
import type { PreviewRef } from './types';

export type PreviewFetch = (resource: PreviewRef) => Promise<ArrayBuffer>;

/** Stable identity for a preview bitmap. Snapshot objects may change while the
 * logical preview resource stays the same. */
export function previewResourceKey(resource: PreviewRef): string {
  return [
    resource.runtime_instance_id,
    resource.resource_id,
    resource.preview_generation,
    resource.material_sha256,
    resource.page ?? '',
    resource.kind ?? '',
    resource.engine_generation ?? '',
  ].join('|');
}

type UrlFactory = (bytes: ArrayBuffer) => string;
type UrlRevoker = (url: string) => void;

/**
 * Loads one preview resource and owns its Blob URL.
 *
 * - repeated ensure() for the same key reuses the in-flight request;
 * - a newer resource invalidates the old request by epoch;
 * - late results are revoked and never published;
 * - clear()/unmount releases the current URL;
 * - retries are bounded.
 */
export class PreviewUrlManager {
  private epoch = 0;
  private key = '';
  private url: string | null = null;
  private inflight: { key: string; promise: Promise<string | null> } | null = null;

  constructor(
    private readonly createUrl: UrlFactory = (bytes) =>
      URL.createObjectURL(new Blob([bytes], { type: 'image/jpeg' })),
    private readonly revokeUrl: UrlRevoker = (url) => URL.revokeObjectURL(url),
  ) {}

  get currentUrl(): string | null {
    return this.url;
  }

  get currentKey(): string {
    return this.key;
  }

  async ensure(
    resource: PreviewRef,
    fetch: PreviewFetch,
    retries = 2,
    retryDelayMs = 350,
  ): Promise<string | null> {
    const key = previewResourceKey(resource);
    if (key === this.key && this.url) {
      return this.url;
    }
    if (this.inflight?.key === key) {
      return this.inflight.promise;
    }
    const epoch = ++this.epoch;
    this.replace(null, key);
    const promise = (async () => {
      let lastError: unknown = null;
      for (let attempt = 0; attempt <= retries; attempt += 1) {
        if (epoch !== this.epoch) {
          return null;
        }
        try {
          const bytes = await fetch(resource);
          if (epoch !== this.epoch) {
            return null;
          }
          const url = this.createUrl(bytes);
          if (epoch !== this.epoch) {
            this.revokeUrl(url);
            return null;
          }
          this.replace(url, key);
          return url;
        } catch (error) {
          lastError = error;
          if (attempt >= retries) {
            break;
          }
          await new Promise((resolve) => setTimeout(resolve, retryDelayMs));
        }
      }
      if (epoch !== this.epoch) {
        return null;
      }
      throw lastError ?? new Error('preview fetch failed');
    })();
    this.inflight = { key, promise };
    try {
      return await promise;
    } finally {
      if (this.inflight?.promise === promise) {
        this.inflight = null;
      }
    }
  }

  clear(): void {
    this.epoch += 1;
    this.inflight = null;
    this.replace(null, '');
  }

  /** Development helper: release the current Blob URL without changing epoch. */
  release(): void {
    this.replace(null, this.key);
  }

  private replace(url: string | null, key: string): void {
    if (this.url && this.url !== url) {
      this.revokeUrl(this.url);
    }
    this.url = url;
    this.key = key;
  }
}

export function fetchPreviewBytes(
  client: ApplicationClient,
): PreviewFetch {
  return (resource) => client.previewBytes(resource);
}
