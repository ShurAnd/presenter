/**
 * Presentator-local override of the shared `advanceMainSequence` runtime.
 *
 * Upstream bug (ooxml-ui 2.13.1 / commit f9cd986): the function returned false
 * as soon as `hasMoreSteps()` was false, BEFORE checking whether the last
 * started click-group was still playing. `hasMoreSteps()` means "groups after
 * the active one", so on a slide whose last group is currently animating it is
 * already false. The click then fell through to slide navigation: the animation
 * was finished AND the next slide opened on the same Next.
 *
 * The fix is deliberately minimal and source-visible: when a seek is pending we
 * call the upstream function through a proxy whose `hasMoreSteps()` reports
 * true for that one call. The upstream seek branch then runs unchanged, so all
 * of its opacity/timer/media cleanup remains authoritative. No timers, sleeps
 * or debouncing are added.
 */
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
	if (!controller) {
		return false;
	}
	if (!shouldSeekAnimationGroup(active.group, active.endAtMs, nowMs)) {
		return upstreamAdvanceMainSequence(controller, ctx, active, nowMs);
	}
	const proxy = new Proxy(controller, {
		get(target, property) {
			if (property === 'hasMoreSteps') {
				return () => true;
			}
			const value = Reflect.get(target, property, target);
			return typeof value === 'function' ? value.bind(target) : value;
		},
	}) as SeekableAnimationController;
	return upstreamAdvanceMainSequence(proxy, ctx, active, nowMs);
}
