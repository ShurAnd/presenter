import type {
	BuildRafHandle,
	ElementAnimationState,
	PlaybackContext,
	ZoomExcursion,
	ZoomNavigationTarget,
} from 'ooxml-ui/pptx';
import {
	advanceMainSequence,
	applySlideTransitionSound,
	beginZoomExcursion,
	buildZoomTransitionOverride,
	clearPlaybackTimers,
	createActiveAnimationGroup,
	finishDomAnimationsForGroup,
	markAnimationGroupActive,
	playDeckSound,
	playGroup,
	resolveForwardSlideWithZoomReturn,
	resolveMediaBookmarkTimesMs,
	resolveMediaTimeNodeElementIds,
	scheduleAutoAdvanceChain,
	shouldSeekAnimationGroup,
	stopDeckSound,
} from 'ooxml-ui/pptx';
import type { PptxSlide, PptxSlideTransition } from 'pptx-viewer-core';

import {
	applyElementAnimationStyles,
	ensurePresentationKeyframes,
	injectSlideKeyframes,
} from './animation-dom';
import { attachTriggerListeners } from './presentation-triggers';
import { TrackedPresentationAnimationController as PresentationAnimationController } from './tracked-animation-controller';
import { playTransitionOverlay } from './transition-overlay';

/** Everything the controller needs after a stage (re)render. */
export interface SyncStageParams {
	doc: Document;
	/** The stage host (position: relative), for layering a transition overlay. */
	stageWrap: HTMLElement;
	/** The freshly rendered, fully-visible main stage node. */
	stage: HTMLElement;
	/** The slide the stage renders, or `undefined` when empty. */
	slide: PptxSlide | undefined;
	/** Zero-based index of the rendered slide. */
	slideIndex: number;
	/** True only when the live (fullscreen) presentation stage is active. */
	presenting: boolean;
	/** Presentation-level switch parsed from `p:showPr`. */
	showWithAnimation?: boolean;
	/** Archive-path to data-URL map, used to resolve action-sound sources. */
	mediaDataUrls?: ReadonlyMap<string, string>;
	/**
	 * Whether this viewer allows the deck's linked content, read when a sound plays: a
	 * linked sound plays only then. Unset withholds linked sounds.
	 */
	getLinkedContentAllowed?: () => boolean;
	/**
	 * Re-render the given tracked elements in place against the current element
	 * states, so staged chart / SmartArt builds and `p:animClr` fill / stroke
	 * relinquish surface structurally. Supplied by the render controller.
	 */
	reRenderElements?: (ids: readonly string[]) => void;
	/**
	 * Seed the incoming slide as fully built rather than replaying it. Set when
	 * stepping BACKWARD onto a slide, which PowerPoint shows with its builds
	 * already complete.
	 */
	seedCompleted?: boolean;
	/**
	 * The slide canvas size (px), in the same unit the elements' own
	 * `x`/`y`/`width`/`height` are authored in. Lets `PresentationAnimationController
	 * .fromSlide` resolve a `p:anim` formula that needs the animated shape's real
	 * box (e.g. Grow And Turn's `-#ppt_w/2` fly-in) instead of falling back.
	 */
	canvasSize?: { width: number; height: number };
	/** The deck's resolved theme colour map, for a scheme-colour (`a:schemeClr`) animation stop. */
	themeColorMap?: Readonly<Record<string, string>>;
	/**
	 * `viewerOptions.advanced.pixelateMosaicAnimation`. `true` plays the
	 * blocky mosaic reveal for `p:animEffect/@filter="pixelate"`; omitted or
	 * `false` (the default, matching PowerPoint's own behaviour) snaps the
	 * element to its end state. See `resolveFilterEffect`'s doc in
	 * `pptx-viewer-shared`'s `animation-filter-effects.ts`.
	 */
	pixelateMosaicAnimation?: boolean;
}

/**
 * Host-facing runtime state. `stepIndex` counts started click-groups (0 at the
 * initial slide state); `stepCount` is the exact total, probed once per slide.
 * The phase distinguishes "ready for the next click" from "an effect is still
 * visually running" and from "all groups started".
 */
export type PresentationPhase = 'idle' | 'ready' | 'running' | 'complete' | 'seeded';

export interface PresentationPlaybackState {
	stepIndex: number;
	stepCount: number | null;
	phase: PresentationPhase;
	animationRunning: boolean;
	isComplete: boolean;
	isSeededCompleted: boolean;
}

/**
 * The presentation-mode playback state machine for the vanilla binding, driven
 * by the shared native-timing {@link PresentationAnimationController} (mirrors
 * the React / Vue `useAnimationPlayback`, but drives the DOM imperatively).
 *
 * The controller builds a timeline engine from the slide's `nativeAnimations`
 * (expanding staged text builds) and can represent native staged chart /
 * SmartArt builds (`p:bldChart` / `p:bldDgm`) and colour animations
 * (`p:animClr`) that the older preset click-group model could not.
 */
export interface PresentationPlayback {
	/**
	 * Reveal the next click-group. Returns `true` if a group was revealed (stay on
	 * the slide); `false` when the timeline is exhausted or animations are disabled
	 * (the caller should advance to the next slide).
	 */
	advance(): boolean;
	/** True when every click-group on the current slide has been revealed. */
	isComplete(): boolean;
	/**
	 * Revert the last started click-group to its previous visual state without
	 * leaving the slide. Returns false at the initial state (the caller then
	 * navigates to the previous slide).
	 */
	retreat(): boolean;
	/**
	 * Complete the active click-group in place (its authored end state), without
	 * starting another group and without leaving the slide. Returns false when
	 * no group is active.
	 */
	completeCurrentStep(): boolean;
	/** Run one expected shape-click group without advancing the main sequence. */
	activateInteractiveTrigger(
		elementId: string,
		groupIndex: number,
		groupCount: number,
		restartable: boolean,
	): 'played' | 'held' | 'unsupported';
	/** Current interactive group used to bind a trusted request to actual playback state. */
	getInteractiveTriggerGroup(
		elementId: string,
		groupCount: number,
		restartable: boolean,
	): number | null;
	/** Truthful step/runtime snapshot for the host API. */
	getState(): PresentationPlaybackState;
	/**
	 * True while the active slide shows its builds as already complete because
	 * the presenter stepped BACKWARD onto it. The next back press replays it.
	 */
	isSeededCompleted(): boolean;
	/** Replay the active slide's builds from the start. */
	replayCurrentSlide(doc: Document): void;
	/** Sync playback + transitions after a stage (re)render. */
	syncStage(params: SyncStageParams): void;
	/**
	 * Handle a Slide Zoom / Section Zoom / Summary Zoom tile click: arms an
	 * excursion (when `returnToParent` is set) and a one-shot transition
	 * override for the upcoming `syncStage` call, then returns the slide
	 * index the caller should navigate to.
	 */
	navigateToZoomTarget(
		target: ZoomNavigationTarget,
		returnSlideIndex: number,
		slides: readonly PptxSlide[],
	): number;
	/**
	 * Consulted by a forward advance BEFORE it computes the natural next
	 * slide: once the show reaches the end of a pending zoom excursion's
	 * range, returns the slide index to jump back to (arming that jump's own
	 * one-shot transition override) instead of continuing linearly through
	 * the deck. `undefined` when there is no excursion to consume, so the
	 * caller falls through to its normal show-order advance.
	 */
	consumeZoomReturnOnAdvance(currentSlideIndex: number): number | undefined;
	/** The pending zoom excursion, read by the shared show step without consuming it. */
	peekZoomExcursion(): ZoomExcursion | undefined;
	/** Cancel any running transition/timers and forget all per-slide state. */
	reset(): void;
	/**
	 * The stable per-element native-animation state map, mutated in place as the
	 * timeline plays. Threaded into the render context so element renderers can
	 * reveal staged builds and relinquish animated fill / stroke.
	 */
	readonly elementStates: ReadonlyMap<string, ElementAnimationState>;
}

export function createPresentationPlayback(): PresentationPlayback {
	// Stable map instance, mutated in place so the render context's captured
	// reference always reads current state during a targeted element re-render.
	const elementStates = new Map<string, ElementAnimationState>();
	const timers: number[] = [];
	const buildHandle: BuildRafHandle = { current: null };

	let controller: PresentationAnimationController | null = null;
	const interactiveGroupIndexes = new Map<string, number>();
	let currentStage: HTMLElement | null = null;
	// The last presented stage node, kept as the outgoing snapshot for the next
	// slide's transition (detached by `replaceChildren`, re-attached on demand).
	let previousStage: HTMLElement | null = null;
	let lastIndex = -1;
	let wasPresenting = false;
	let cancelTransition: (() => void) | null = null;
	let mediaDataUrls: ReadonlyMap<string, string> = new Map();
	let linkedContentAllowed: () => boolean = () => false;
	const soundSources = () => ({ mediaUrls: mediaDataUrls, linkedContent: linkedContentAllowed() });
	let reRenderElements: ((ids: readonly string[]) => void) | null = null;
	/** Whether the active slide was seeded as fully built (backward entry). */
	let seededCompleted = false;
	/** The slide the stage currently renders, kept so a back press can replay it. */
	let lastSlide: PptxSlide | undefined;
	/**
	 * The slide canvas size + theme colour map from the most recent `syncStage`,
	 * kept so `replayCurrentSlide` (which has no `SyncStageParams` of its own)
	 * can still pass them to `enterSlide`.
	 */
	let lastCanvasSize: { width: number; height: number } | undefined;
	let lastThemeColorMap: Readonly<Record<string, string>> | undefined;
	let lastPixelateMosaicAnimation: boolean | undefined;
	/**
	 * A pending "return to zoom" excursion armed by `navigateToZoomTarget`,
	 * consumed by `consumeZoomReturnOnAdvance` once the show reaches the end
	 * of the target's range. See `pptx-viewer-shared`'s `zoom-return-navigation`.
	 */
	let zoomExcursion: ZoomExcursion | undefined;
	/**
	 * A one-shot override for the transition the very next `syncStage` should
	 * play, consumed there and cleared immediately after.
	 */
	let pendingTransitionOverride: PptxSlideTransition | undefined;

	const interactiveIds = (): ReadonlySet<string> =>
		controller?.interactiveTriggerShapeIds ?? new Set();
	const hoverIds = (): ReadonlySet<string> => controller?.hoverTriggerShapeIds ?? new Set();

	/** Overwrite the stable state map in place from a freshly computed snapshot. */
	const commitStates = (next: Map<string, ElementAnimationState>): void => {
		elementStates.clear();
		for (const [id, state] of next) {
			elementStates.set(id, state);
		}
		refreshDom();
	};

	/** Ids whose current state needs a structural re-render (build / animClr). */
	const structuralIds = (): string[] => {
		const ids = new Set<string>();
		for (const [id, state] of elementStates) {
			if (state.build || state.animatesFill || state.animatesStroke) {
				ids.add(id);
			}
			// A staged text build renders one span per paragraph / word / letter,
			// and those spans only exist once the element is rendered WITH its
			// sub-states. The stage is built before the timeline is seeded, so the
			// owning element has to be re-rendered or the build has no pieces to
			// animate at all (a slide entered backward showed none).
			const separator = id.indexOf('::');
			if (separator > 0) {
				ids.add(id.slice(0, separator));
			}
		}
		return Array.from(ids);
	};

	/** Re-render structural elements, then patch cheap per-node CSS styles. */
	const refreshDom = (): void => {
		if (!currentStage) {
			return;
		}
		const ids = structuralIds();
		if (ids.length > 0) {
			reRenderElements?.(ids);
		}
		applyElementAnimationStyles(currentStage, elementStates, interactiveIds(), hoverIds());
	};

	const ctx: PlaybackContext = {
		setStates: (updater) => {
			commitStates(updater(new Map(elementStates)));
		},
		timers,
		buildHandle,
		playSound: (soundPath) => playDeckSound(soundPath, soundSources()),
		stopSound: stopDeckSound,
		frameRoot: () => currentStage,
	};

	const stopTransition = (): void => {
		if (cancelTransition) {
			cancelTransition();
			cancelTransition = null;
		}
	};

	/**
	 * The click-group the last presenter click started, so a second click while
	 * it is still mid-flight fast-forwards it (`p:seq/@nextAc="seek"`) instead
	 * of skipping to the next group. Owned here, mutated by the shared helpers.
	 */
	const activeGroup = createActiveAnimationGroup();

	/**
	 * One controller boundary for every way a group can start: manual
	 * advanceMainSequence, the slide-entry auto-play timer, and the shared
	 * auto-advance chain all call `controller.advance()`. Recording the returned
	 * group here makes an automatically started effect visible to
	 * shouldSeekAnimationGroup()/completeCurrentStep()/getState() without a
	 * second animation control loop.
	 */
	const trackStartedGroups = (
		inner: PresentationAnimationController,
	): PresentationAnimationController =>
		new Proxy(inner, {
			get(target, property) {
				if (property === 'advance') {
					return (nowMs?: number) => {
						const group = target.advance(nowMs);
						if (group && group.steps.length > 0) {
							markAnimationGroupActive(activeGroup, group, nowMs ?? performance.now());
						}
						return group;
					};
				}
				const value = Reflect.get(target, property, target);
				return typeof value === 'function' ? value.bind(target) : value;
			},
		});

	const clearTimers = (): void => {
		clearPlaybackTimers(ctx, activeGroup);
	};

	/** True while a CSS/Web Animation owned by this group is still running. */
	const groupHasRunningCss = (group: NonNullable<typeof activeGroup.group>): boolean => {
		if (!currentStage) return false;
		const targetIds = new Set(
			group.steps.filter((step) => !step.command).map((step) => step.elementId),
		);
		if (targetIds.size === 0) return false;
		const candidates = currentStage.querySelectorAll<HTMLElement>(
			'[data-element-id], [data-anim-id], [data-pptx-animation-layer="background"]',
		);
		for (const element of candidates) {
			let id = element.dataset.animId ?? element.dataset.elementId;
			if (element.dataset.pptxAnimationLayer === 'background') {
				const hostId = element.closest<HTMLElement>('[data-element-id]')?.dataset.elementId;
				id = hostId ? `${hostId}::pptx-bg` : undefined;
			}
			if (!id || !targetIds.has(id) || typeof element.getAnimations !== 'function') continue;
			for (const animation of element.getAnimations()) {
				if (animation.playState === 'running' || animation.playState === 'pending') {
					return true;
				}
			}
		}
		return false;
	};

	/** Finish any active CSS animation belonging to the current click-group. */
	const settleActiveGroup = (): void => {
		if (activeGroup.group) {
			finishDomAnimationsForGroup(activeGroup.group, currentStage ?? document);
		}
	};

	const getState = (): PresentationPlaybackState => {
		const now = performance.now();
		const group = activeGroup.group;
		const cssRunning = group ? groupHasRunningCss(group) : false;
		const hasCss = Boolean(group?.steps.some((step) => step.cssAnimation));
		const timeRunning = Boolean(group && Number.isFinite(activeGroup.endAtMs) && now < activeGroup.endAtMs);
		// A finite CSS animation can finish before the group's conservative
		// timing estimate; an infinite loop remains running until the next click.
		const running = Boolean(group && (cssRunning || (!hasCss && timeRunning)));
		const total = controller?.stepCount ?? null;
		const stepIndex = controller?.playedSteps ?? 0;
		const complete = !controller || !controller.hasMoreSteps();
		const phase: PresentationPhase =
			!controller || total === 0
				? 'idle'
				: seededCompleted
					? 'seeded'
					: running
						? 'running'
						: complete
							? 'complete'
							: 'ready';
		return {
			stepIndex,
			stepCount: total,
			phase,
			animationRunning: running,
			isComplete: complete,
			isSeededCompleted: seededCompleted,
		};
	};

	const teardown = (): void => {
		stopTransition();
		clearTimers();
		controller = null;
		interactiveGroupIndexes.clear();
		ctx.mediaTimeNodeElementIds = new Map();
		ctx.mediaBookmarkTimesMs = new Map();
		elementStates.clear();
		currentStage = null;
		previousStage = null;
	};

	const enterSlide = (slide: PptxSlide, doc: Document, completed = false): void => {
		interactiveGroupIndexes.clear();
		// `lastCanvasSize`/`lastThemeColorMap` let the controller resolve a
		// `p:anim` formula that needs the animated shape's real box (Grow And
		// Turn's `-#ppt_w/2` fly-in) and a scheme-colour ramp stop instead of
		// falling back.
		controller = trackStartedGroups(
			PresentationAnimationController.fromSlide(slide, {
				slideHeightPx: lastCanvasSize?.height,
				slideWidthPx: lastCanvasSize?.width,
				themeColorMap: lastThemeColorMap,
				pixelateMosaic: lastPixelateMosaicAnimation,
			}),
		);
		// Lets a `p:cond/@evt="onStopAudio"`-gated step gate on the REAL media
		// element's `ended` event instead of only its estimated `delayMs`.
		ctx.mediaTimeNodeElementIds = resolveMediaTimeNodeElementIds(slide.nativeAnimations ?? []);
		// Lets a `p:cond/@evt="onMediaBookmark"`-gated step gate on the REAL
		// media element's playback position instead of never firing.
		ctx.mediaBookmarkTimesMs = resolveMediaBookmarkTimesMs(slide.elements);
		injectSlideKeyframes(doc, controller.keyframesCss);
		commitStates(controller.computeStates());
		seededCompleted = false;

		// Stepping backward onto a slide shows it with every build already
		// complete, the way PowerPoint does: nothing plays, nothing is scheduled,
		// and a further back press replays the slide from the start.
		if (completed) {
			seededCompleted = controller.hasMoreSteps();
			controller.completeAll();
			commitStates(controller.computeStates());
			return;
		}

		// Auto-play the first group when the slide opens with a withPrevious /
		// afterPrevious / afterDelay build (mirrors React / Vue entrance auto-play).
		if (controller.hasMoreSteps()) {
			const first = controller.peekNext();
			if (first?.autoAdvance) {
				const active = controller;
				const timer = window.setTimeout(() => {
					const group = active.advance();
					if (group) {
						playGroup(active, group, ctx);
						scheduleAutoAdvanceChain(active, ctx);
					}
				}, first.autoAdvanceDelayMs ?? 0);
				timers.push(timer);
			}
		}
	};

	return {
		elementStates,

		advance() {
			// Seek-or-advance (`p:seq/@nextAc="seek"`) plus the auto-advance chain
			// live in shared, so the branch is identical in all five bindings.
			return advanceMainSequence(controller, ctx, activeGroup);
		},

		retreat() {
			if (!controller || !controller.retreat()) {
				return false;
			}
			settleActiveGroup();
			clearTimers();
			commitStates(controller.computeStates());
			seededCompleted = false;
			return true;
		},

		completeCurrentStep() {
			if (
				!controller ||
				!shouldSeekAnimationGroup(activeGroup.group, activeGroup.endAtMs, performance.now())
			) {
				return false;
			}
			return advanceMainSequence(controller, ctx, activeGroup);
		},

		getInteractiveTriggerGroup(elementId, groupCount, restartable) {
			if (!controller?.hasInteractiveSequence(elementId) || groupCount <= 0) return null;
			const next = interactiveGroupIndexes.get(elementId) ?? 0;
			return next < groupCount || restartable ? next % groupCount : null;
		},

		activateInteractiveTrigger(elementId, groupIndex, groupCount, restartable) {
			if (!controller || !controller.hasInteractiveSequence(elementId) || groupCount <= 0) {
				return 'unsupported';
			}
			if (this.getInteractiveTriggerGroup(elementId, groupCount, restartable) !== groupIndex) {
				return 'held';
			}
			const group = controller.advanceInteractive(elementId);
			if (!group || group.steps.length === 0) return 'held';
			playGroup(controller, group, ctx);
			const next = groupIndex + 1;
			interactiveGroupIndexes.set(elementId, restartable && next >= groupCount ? 0 : next);
			return 'played';
		},

		getState,

		isComplete() {
			return !controller || !controller.hasMoreSteps();
		},

		isSeededCompleted() {
			return seededCompleted;
		},

		replayCurrentSlide(doc) {
			if (lastSlide) {
				clearTimers();
				enterSlide(lastSlide, doc);
			}
		},

		navigateToZoomTarget(target, returnSlideIndex, slides) {
			zoomExcursion = beginZoomExcursion(target, returnSlideIndex, slides);
			pendingTransitionOverride = buildZoomTransitionOverride(target.transitionDurationMs);
			return target.targetSlideIndex;
		},

		peekZoomExcursion() {
			return zoomExcursion;
		},

		consumeZoomReturnOnAdvance(currentSlideIndex) {
			const excursion = zoomExcursion;
			const step = resolveForwardSlideWithZoomReturn(currentSlideIndex, undefined, excursion);
			if (step.returnedToZoom && step.nextSlideIndex !== undefined) {
				zoomExcursion = step.excursion;
				pendingTransitionOverride = buildZoomTransitionOverride(excursion?.transitionDurationMs);
				return step.nextSlideIndex;
			}
			return undefined;
		},

		syncStage(params) {
			// The old stage DOM is gone (rebuilt), so any in-flight transition
			// overlay is orphaned.
			stopTransition();

			const animationsEnabled = params.showWithAnimation !== false;
			if (!params.presenting || !params.slide || !animationsEnabled) {
				clearTimers();
				controller = null;
				elementStates.clear();
				injectSlideKeyframes(params.doc, '');
				currentStage = params.presenting ? params.stage : null;
				previousStage = params.presenting ? params.stage : null;
				lastIndex = params.slideIndex;
				// Leaving the show (never merely a re-render while presenting): a
				// transition sound flagged "Loop Until Next Sound" must not keep
				// looping on the shared singleton behind the editor.
				if (wasPresenting && !params.presenting) {
					stopDeckSound();
					// Leaving the show for ANY reason drops a pending "return to zoom"
					// excursion: re-entering the show later should not silently jump
					// back to wherever a stale zoom click was clicked from.
					zoomExcursion = undefined;
					pendingTransitionOverride = undefined;
				}
				wasPresenting = params.presenting;
				return;
			}

			ensurePresentationKeyframes(params.doc);
			mediaDataUrls = params.mediaDataUrls ?? new Map();
			linkedContentAllowed = params.getLinkedContentAllowed ?? (() => false);
			reRenderElements = params.reRenderElements ?? null;
			currentStage = params.stage;
			lastCanvasSize = params.canvasSize;
			lastThemeColorMap = params.themeColorMap;
			lastPixelateMosaicAnimation = params.pixelateMosaicAnimation;

			const entering = !wasPresenting;
			const slideChanged = params.slideIndex !== lastIndex;

			// Captured before `lastSlide` advances: a morph needs BOTH slides to
			// match shapes between them.
			const outgoingSlide = lastSlide;
			lastSlide = params.slide;

			if (entering || slideChanged || !controller) {
				// A new slide owns a fresh timeline: drop the old slide's pending
				// auto-advance / build timers before seeding it.
				clearTimers();
				enterSlide(params.slide, params.doc, params.seedCompleted === true);
			} else {
				// Same slide re-rendered (e.g. resize, chrome hiding). Its timeline is
				// unchanged, so the pending timers MUST survive: clearing them here
				// cancelled the slide's own auto-play before its delay elapsed, and a
				// deck that opens with a "With Previous" build never animated at all.
				refreshDom();
			}

			// Play the incoming slide's transition when the slide changed mid-show
			// (never on the initial enter; only with an outgoing snapshot to animate).
			// A Slide Zoom / Section Zoom / Summary Zoom navigation's own
			// `zmPr/@transitionDur` takes priority over either slide's own authored
			// transition; it applies to this ONE jump only.
			const override = pendingTransitionOverride;
			pendingTransitionOverride = undefined;
			// A backward step replays the LEAVING slide's transition in reverse
			// (PowerPoint: a morph glides its shapes back to where they came from).
			const goingBack = params.slideIndex < lastIndex;
			const transition =
				override ?? (goingBack ? outgoingSlide?.transition : params.slide.transition);

			// The sound action (`p:sndAc/p:stSnd`/`p:endSnd`) fires the instant the
			// transition starts, independent of whether it also paints an overlay
			// (an instant "None" transition can still carry a "Stop Previous Sound"),
			// so this is not gated by `transition.type !== 'none'` below.
			if (!entering && slideChanged && previousStage) {
				applySlideTransitionSound(transition, soundSources());
			}

			if (
				!entering &&
				slideChanged &&
				previousStage &&
				transition &&
				transition.type &&
				transition.type !== 'none'
			) {
				const incoming = params.stage.cloneNode(true) as HTMLElement;
				cancelTransition = playTransitionOverlay({
					doc: params.doc,
					stageWrap: params.stageWrap,
					outgoing: previousStage,
					incoming,
					transition,
					outgoingSlide,
					incomingSlide: params.slide,
					...(params.canvasSize ? { slideSize: params.canvasSize } : {}),
					onDone: () => {
						cancelTransition = null;
					},
				});
			}

			attachTriggerListeners(params.stage, {
				getController: () => controller,
				play: (activeController, group) => {
					playGroup(activeController, group, ctx);
				},
				getSlide: () => params.slide,
			});

			previousStage = params.stage;
			lastIndex = params.slideIndex;
			wasPresenting = true;
		},

		reset() {
			teardown();
			lastIndex = -1;
			wasPresenting = false;
		},
	};
}
