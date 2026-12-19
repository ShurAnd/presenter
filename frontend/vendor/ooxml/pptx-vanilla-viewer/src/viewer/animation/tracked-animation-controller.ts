import type { PptxSlide } from 'ooxml-core/pptx';
import {
	PresentationAnimationController,
	type ElementAnimationState,
	type PresentationAnimationControllerOptions,
	type PresentationStatesOptions,
	type TimelineClickGroup,
} from 'ooxml-ui/pptx';

/**
 * Presentator-local wrapper around the upstream animation controller.
 *
 * The upstream controller intentionally exposes only hasMoreSteps() (are there
 * groups AFTER the active one?) and not the current group index. That makes
 * "one animation on the last slide" indistinguishable from "no animation left"
 * for a host that wants to report step state. This wrapper tracks the played
 * groups by observing advance() and can rebuild the visual state of an earlier
 * step through reset() + advance() without replaying media or triggers.
 *
 * It is a wrapper, not a fork: all timing, gating and state computation stay in
 * the upstream TimelineEngine.
 */

const slideGroupCounts = new WeakMap<PptxSlide, number>();

function hasZeroAlpha(node: unknown): boolean {
	if (Array.isArray(node)) return node.some(hasZeroAlpha);
	if (!node || typeof node !== 'object') return false;
	for (const [key, value] of Object.entries(node)) {
		if (key.toLowerCase().endsWith(':alpha') && value && typeof value === 'object') {
			const alpha = (value as Record<string, unknown>)['@_val'];
			if (alpha !== undefined && Number(alpha) === 0) return true;
		}
		if (hasZeroAlpha(value)) return true;
	}
	return false;
}

function isZeroAlphaNoOpGroup(slide: PptxSlide, group: TimelineClickGroup): boolean {
	if (group.steps.length === 0) return false;
	return group.steps.every((step) => {
		if (step.command || step.soundPath || step.stopSound || step.presetClass !== 'entr') return false;
		const element = slide.elements.find((candidate) => candidate.id === step.elementId);
		if (!element || (element.text ?? '').trim().length > 0) return false;
		return hasZeroAlpha(element.rawXml);
	});
}

export class TrackedPresentationAnimationController {
	private played = 0;

	private constructor(
		private readonly inner: PresentationAnimationController,
		private readonly slide: PptxSlide,
		private readonly options: PresentationAnimationControllerOptions | undefined,
	) {}

	public static fromSlide(
		slide: PptxSlide,
		options?: PresentationAnimationControllerOptions,
	): TrackedPresentationAnimationController {
		return new TrackedPresentationAnimationController(
			PresentationAnimationController.fromSlide(slide, options),
			slide,
			options,
		);
	}

	public static collectBuildStepIds(group: TimelineClickGroup): string[] {
		return PresentationAnimationController.collectBuildStepIds(group);
	}

	public get keyframesCss(): string {
		return this.inner.keyframesCss;
	}

	public get interactiveTriggerShapeIds(): ReadonlySet<string> {
		return this.inner.interactiveTriggerShapeIds;
	}

	public get hoverTriggerShapeIds(): ReadonlySet<string> {
		return this.inner.hoverTriggerShapeIds;
	}

	public get elementIds(): readonly string[] {
		return this.inner.elementIds;
	}

	/** Number of click-groups actually started on this slide (0 = initial). */
	public get playedSteps(): number {
		return this.played;
	}

	/** Total click-groups, probed once per slide and cached. */
	public get stepCount(): number {
		const cached = slideGroupCounts.get(this.slide);
		if (cached !== undefined) {
			return cached;
		}
		// The upstream controller exposes no total. Probe a second controller
		// with far-apart clocks so each group settles before the next starts.
		const probe = PresentationAnimationController.fromSlide(this.slide, this.options);
		let count = 0;
		let now = performance.now() + 1_000_000;
		while (probe.hasMoreSteps() && count < 1000) {
			const group = probe.advance(now);
			if (!group) {
				break;
			}
			if (!isZeroAlphaNoOpGroup(this.slide, group)) count += 1;
			now += 1_000_000;
		}
		slideGroupCounts.set(this.slide, count);
		return count;
	}

	public hasMoreSteps(): boolean {
		return this.inner.hasMoreSteps();
	}

	public advance(nowMs?: number): TimelineClickGroup | null {
		let before = this.inner.peekNext();
		let group = this.inner.advance(nowMs);
		while (group && isZeroAlphaNoOpGroup(this.slide, group) && this.inner.hasMoreSteps()) {
			before = this.inner.peekNext();
			group = this.inner.advance(nowMs);
		}
		if (group && isZeroAlphaNoOpGroup(this.slide, group)) {
			return null;
		}
		if (group && before && this.inner.peekNext() !== before) {
			this.played += 1;
		}
		return group;
	}

	public peekNext(): TimelineClickGroup | null {
		return this.inner.peekNext();
	}

	public shouldAutoAdvance(): boolean {
		return this.inner.shouldAutoAdvance();
	}

	public getAutoAdvanceDelay(): number {
		return this.inner.getAutoAdvanceDelay();
	}

	public reset(): void {
		this.inner.reset();
		this.played = 0;
	}

	public completeAll(): void {
		this.inner.completeAll();
		this.played = this.stepCount;
	}

	/**
	 * Rebuild the visual state one click-group earlier. Returns false at the
	 * initial state. Media commands and triggers in the replayed groups are
	 * deliberately ignored: only element states are committed.
	 */
	public retreat(): boolean {
		if (this.played <= 0) {
			return false;
		}
		const target = this.played - 1;
		this.inner.reset();
		let now = performance.now() + 1_000_000;
		for (let index = 0; index < target; index += 1) {
			const group = this.inner.advance(now);
			if (!group) {
				break;
			}
			now += 1_000_000;
		}
		this.played = target;
		return true;
	}

	public hasInteractiveSequence(shapeId: string): boolean {
		return this.inner.hasInteractiveSequence(shapeId);
	}

	public advanceInteractive(shapeId: string, nowMs?: number): TimelineClickGroup | null {
		return this.inner.advanceInteractive(shapeId, nowMs);
	}

	public hasHoverSequence(shapeId: string): boolean {
		return this.inner.hasHoverSequence(shapeId);
	}

	public advanceHover(shapeId: string, nowMs?: number): TimelineClickGroup | null {
		return this.inner.advanceHover(shapeId, nowMs);
	}

	public resetHover(shapeId: string, nowMs?: number): void {
		this.inner.resetHover(shapeId, nowMs);
	}

	public computeStates(options?: PresentationStatesOptions): Map<string, ElementAnimationState> {
		return this.inner.computeStates(options);
	}

	public computeStatesFor(
		elementIds: readonly string[],
		options?: PresentationStatesOptions,
	): Map<string, ElementAnimationState> {
		return this.inner.computeStatesFor(elementIds, options);
	}
}
