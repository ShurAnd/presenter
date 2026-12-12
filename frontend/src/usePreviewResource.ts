import { useEffect, useRef, useState } from 'react';
import type { ApplicationClient } from './api';
import { fetchPreviewBytes, PreviewUrlManager, previewResourceKey } from './preview';
import type { PreviewRef } from './types';

export interface PreviewResourceState {
  key: string;
  url: string | null;
  loading: boolean;
  error: string | null;
  reload: () => void;
}

export function usePreviewResource(
  client: ApplicationClient,
  resource: PreviewRef | null,
): PreviewResourceState {
  const managerRef = useRef<PreviewUrlManager | null>(null);
  if (!managerRef.current) {
    managerRef.current = new PreviewUrlManager();
  }
  const manager = managerRef.current;
  const key = resource ? previewResourceKey(resource) : '';
  const [retryToken, setRetryToken] = useState(0);
  const [state, setState] = useState<Omit<PreviewResourceState, 'reload'>>({
    key,
    url: manager.currentUrl,
    loading: Boolean(resource),
    error: null,
  });

  useEffect(() => {
    let cancelled = false;
    if (!resource) {
      manager.clear();
      setState({ key: '', url: null, loading: false, error: null });
      return;
    }
    setState((previous) => ({
      key,
      url: previous.key === key ? previous.url : null,
      loading: true,
      error: null,
    }));
    void manager
      .ensure(resource, fetchPreviewBytes(client))
      .then((url) => {
        if (cancelled) {
          return;
        }
        setState({ key, url, loading: false, error: null });
      })
      .catch((error) => {
        if (cancelled) {
          return;
        }
        setState({
          key,
          url: manager.currentUrl,
          loading: false,
          error: String(error),
        });
      });
    return () => {
      cancelled = true;
    };
    // Only stable resource identity and explicit retry may restart the fetch.
    // A new Snapshot with the same key must not cancel an in-flight request.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, retryToken, client, manager]);

  useEffect(
    () => () => {
      manager.clear();
    },
    [manager],
  );

  return {
    ...state,
    reload: () => setRetryToken((current) => current + 1),
  };
}
