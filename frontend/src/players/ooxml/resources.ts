import type { ApplicationClient } from '../../api';
import type { OoxmlPlayback } from './OoxmlPlayer';
import type { OoxmlResourceRef } from './types';

export function makeOoxmlResourceRef(
  runtimeInstanceId: string,
  playback: OoxmlPlayback,
): OoxmlResourceRef {
  if (!playback.material_id) throw new Error('OOXML playback не содержит MaterialId');
  const sha = playback.material_sha256.toLowerCase();
  return {
    resource_id: `ooxml1:${runtimeInstanceId}:${playback.material_id}:${sha}:${playback.engine_generation}:${playback.group_id}`,
    runtime_instance_id: runtimeInstanceId,
    material_id: playback.material_id,
    material_sha256: sha,
    engine_generation: playback.engine_generation,
    group_id: playback.group_id,
  };
}

export async function loadOoxmlBytes(
  client: Pick<ApplicationClient, 'ooxmlResourceBytes'>,
  runtimeInstanceId: string,
  playerInstance: string,
  playback: OoxmlPlayback,
): Promise<Uint8Array> {
  const resource = makeOoxmlResourceRef(runtimeInstanceId, playback);
  const bytes = await client.ooxmlResourceBytes(playerInstance, resource);
  if (bytes.byteLength === 0 || bytes.byteLength > 256 * 1024 * 1024) {
    throw new Error('PPTX resource имеет недопустимый размер');
  }
  return new Uint8Array(bytes);
}
