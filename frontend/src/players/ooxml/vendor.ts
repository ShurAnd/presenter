import {
  advanceMainSequence as upstreamAdvanceMainSequence,
  shouldSeekAnimationGroup,
  type ActiveAnimationGroup,
  type PlaybackContext,
  type SeekableAnimationController,
} from 'ooxml-ui/pptx-upstream';

export * from 'ooxml-ui/pptx-upstream';

export function advanceMainSequence(
  controller: SeekableAnimationController | null,
  ctx: PlaybackContext,
  active: ActiveAnimationGroup,
  nowMs: number = performance.now(),
): boolean {
  if (!controller) return false;
  if (!shouldSeekAnimationGroup(active.group, active.endAtMs, nowMs)) {
    return upstreamAdvanceMainSequence(controller, ctx, active, nowMs);
  }
  const proxy = new Proxy(controller, {
    get(target, property) {
      if (property === 'hasMoreSteps') return () => true;
      const value = Reflect.get(target, property, target);
      return typeof value === 'function' ? value.bind(target) : value;
    },
  }) as SeekableAnimationController;
  return upstreamAdvanceMainSequence(proxy, ctx, active, nowMs);
}
