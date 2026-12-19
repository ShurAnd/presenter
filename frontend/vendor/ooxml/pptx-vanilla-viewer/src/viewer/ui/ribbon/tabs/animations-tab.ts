import type {
	AnimationEditingSlide,
	RibbonAnimationsRequestEvent,
	RibbonAnimationsViewState,
} from 'ooxml-ui/pptx';
import { registerPptxWebControls } from 'ooxml-ui/pptx';
import type {
	PptxAnimationPreset,
	PptxAnimationTimelineAnchor,
	PptxElementAnimation,
} from 'pptx-viewer-core';

import { playAnimationPreview } from '../../../animation';
import type { AnimationActions } from '../../../editor/editor-animation-actions';
import type { DeckActions } from '../../../editor/editor-deck-actions';
import type { Translator } from '../../../i18n';
import { createEl } from '../../../render';

export interface AnimationsTabState {
	editable: boolean;
	/** Whether an element is currently selected on the slide (Add/Remove need a target). */
	hasSelection: boolean;
	selectedElementId?: string;
	animationSlideId?: string | undefined;
	animationSlide?: AnimationEditingSlide | undefined;
	animations: readonly PptxElementAnimation[];
	/** Whether the inspector is open (the Animation Pane command's pressed state). */
	paneOpen?: boolean;
	/** Read-only anchors for the deck's own effect groups; see {@link PptxAnimationTimelineAnchor}. */
	animationTimelineAnchors?: readonly PptxAnimationTimelineAnchor[];
}

export interface AnimationsTab {
	el: HTMLElement;
	update(state: AnimationsTabState): void;
}

/**
 * The Animations ribbon tab: the shared `pptx-ui-ribbon-animations` view
 * (Preview, the preset and motion-path galleries, Advanced Animation and the
 * Timing group), as in the other bindings. The play order and the per-effect
 * options live in the inspector's Animation panel, not in the ribbon row.
 *
 * Every applier routes through {@link AnimationActions}, which writes
 * `PptxSlide.animations` (keyed by `elementId`), the exact field the
 * presentation-mode click-stepped playback already reads (see
 * `buildClickGroups` in `animation/presentation-playback.ts`).
 */
export function createAnimationsTab(
	doc: Document,
	t: Translator,
	handlers: Pick<AnimationActions, 'addAnimation' | 'applyMotionPath' | 'removeAnimation'> &
		Pick<DeckActions, 'updateActiveSlide'>,
	onOpenAnimationPanel: () => void,
): AnimationsTab {
	registerPptxWebControls();
	const el = createEl(doc, 'div', 'pptxv-ribbon-tab-content');
	const shell = doc.createElement('pptx-ui-ribbon-animations');
	el.appendChild(shell);

	let selectedAnimation: PptxElementAnimation | undefined;
	let view: RibbonAnimationsViewState = {
		editable: false,
		hasSelection: false,
		translate: t,
	};
	const syncShell = (): void => {
		shell.state = view;
	};
	/**
	 * Preview the selected element's effect on the canvas through the SAME shared
	 * descriptor the inspector's Preview button plays, motion path included.
	 */
	shell.addEventListener('animations-request', (event) => {
		const intent = (event as RibbonAnimationsRequestEvent).detail;
		if (intent.kind === 'add') {
			if (intent.group === 'motionPath') {
				handlers.applyMotionPath(intent.preset);
			} else {
				handlers.addAnimation(intent.group, intent.preset as PptxAnimationPreset);
			}
		} else if (intent.value === 'preview') {
			playAnimationPreview(doc, selectedAnimation);
		} else if (intent.value === 'remove') {
			handlers.removeAnimation();
		} else {
			onOpenAnimationPanel();
		}
	});
	syncShell();

	return {
		el,
		update({
			editable,
			hasSelection,
			selectedElementId,
			animationSlideId,
			animationSlide,
			animations,
			animationTimelineAnchors,
			paneOpen,
		}) {
			view = {
				...view,
				editable,
				hasSelection,
				paneOpen,
				editing: {
					slide: animationSlide ?? { id: animationSlideId, animations, animationTimelineAnchors },
					elementId: selectedElementId,
					commit: (next, nativeTiming) =>
						handlers.updateActiveSlide({ animations: next, ...nativeTiming }),
				},
			};
			syncShell();
			selectedAnimation = animations.find(({ elementId }) => elementId === selectedElementId);
		},
	};
}
