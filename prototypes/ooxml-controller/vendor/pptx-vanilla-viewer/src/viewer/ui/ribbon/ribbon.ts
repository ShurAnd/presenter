import type {
	AccountAuthConfig,
	FindReplaceMode,
	PptxUiRibbonAddInElement,
	RibbonAddInTab,
	ResolvedCustomization,
	RibbonContextualTabId,
	ToolbarActionId,
} from 'ooxml-ui/pptx';
import {
	attachRibbonOverflow,
	CONTEXTUAL_TAB_GROUPS,
	createRibbonDisplayController,
	EMPTY_RESOLVED_CUSTOMIZATION,
	HOME_LAUNCHER_SECTIONS,
	homeLaunchers,
	filterVisibleTabs,
	isActionHidden,
	isDialogAvailable,
	isPanelVisible,
	resolveActiveRibbonAddIn,
	resolveActiveRibbonTab,
	visibleContextualTabs,
	visibleRibbonAddIns,
} from 'ooxml-ui/pptx';
import type { PptxElement } from 'pptx-viewer-core';

import type { Translator } from '../../i18n';
import { createEl } from '../../render';
import { MOBILE_CHROME_MEDIA } from '../../styles/mobile-sheet-css';
import { createEquationPanel } from './equation-panel';
import { createFindReplacePanel } from './find-replace-panel';
import { createFormatBackgroundPanel } from './format-background-panel';
import { createChartSelectionStrip } from './gallery/chart-selection-strip';
import { createContextualTabPanes, mountVisibleContextualPanes } from './gallery/contextual-tabs';
import { createRibbonGalleryHub } from './gallery/gallery-hub';
import { createPictureSizeStrip } from './gallery/picture-size-strip';
import { createContextualArrange } from './home/contextual-arrange';
import type { HomeTab } from './home/home-tab';
import { createHomeTab } from './home/home-tab';
import type { Ribbon } from './ribbon-api';
import { createRibbonDisplay } from './ribbon-display';
import { buildHomeSyncState } from './ribbon-home-sync';
import { createRibbonPrimaryRow } from './ribbon-primary-row';
import { createRibbonTabBar } from './ribbon-tab-bar';
import { DEFAULT_RIBBON_TAB, RIBBON_TABS } from './ribbon-tabs';
import type { RibbonHandlers, RibbonSelectionState, RibbonTabId } from './ribbon-types';
import type { AnimationsTab } from './tabs/animations-tab';
import { createAnimationsTab } from './tabs/animations-tab';
import type { DesignTab } from './tabs/design-tab';
import { createDesignTab } from './tabs/design-tab';
import type { DrawTab } from './tabs/draw-tab';
import { createDrawTab } from './tabs/draw-tab';
import { createFileTab } from './tabs/file-tab';
import { createHelpTab } from './tabs/help-tab';
import type { InsertTab } from './tabs/insert-tab';
import { createInsertTab } from './tabs/insert-tab';
import { createRecordTab } from './tabs/record-tab';
import { createReviewTab } from './tabs/review-tab';
import { createSlideShowTab } from './tabs/slide-show-tab';
import type { TransitionsTab } from './tabs/transitions-tab';
import { createTransitionsTab } from './tabs/transitions-tab';
import { createViewTab } from './tabs/view-tab';

export type { Ribbon } from './ribbon-api';

/**
 * The tabbed editing ribbon: a React-aligned command row, tab bar, and
 * swappable tab content. Slide navigation and zoom live in the status bar,
 * avoiding the duplicate counter row that used to sit above the tabs.
 *
 * `hiddenActions` (from the host's `hiddenActions` viewer option) gates DOM
 * construction, not just visibility: a hidden ribbon tab's content module is
 * never called, and a hidden button/cluster inside a tab is never built by
 * that tab's own module (see `ribbon-types.ts` handlers vs. this file).
 */
export function createRibbon(
	doc: Document,
	t: Translator,
	handlers: RibbonHandlers,
	hiddenActions?: readonly ToolbarActionId[],
	accountAuth?: AccountAuthConfig,
): Ribbon {
	const el = createEl(doc, 'div', 'pptxv-ribbon');
	el.dataset.pptxChrome = 'ribbon';
	el.setAttribute('role', 'toolbar');
	el.setAttribute('aria-label', t('pptx.toolbar.presentationToolbarAria'));

	// A short window collapses the ribbon while it is still being built, before the panes and the
	// active tab exist; the first `setActiveTab` below applies that layout instead.
	let panesReady = false;
	const primary = createRibbonPrimaryRow(doc, t, handlers, hiddenActions);
	el.append(primary.el);

	const tabBar = createRibbonTabBar(
		doc,
		t,
		(tab) => {
			setActiveTab(tab);
			displayState.tabChosen(tab);
		},
		hiddenActions,
		{
			startRecording: () => handlers.slideShow.startRehearsal(),
			openComments: () => handlers.nav.openComments(true),
		},
	);
	tabBar.el.hidden = true;
	el.appendChild(tabBar.el);
	// Ribbon Display Options sit at the right end of the tab row, as in PowerPoint. The viewer
	// owns the state (it survives a chrome rebuild); a ribbon built on its own gets a private one.
	const displayState = handlers.nav.getRibbonDisplay?.() ?? createRibbonDisplayController();
	const display = createRibbonDisplay(doc, t, {
		controller: displayState,
		ribbon: el,
		tabBar: tabBar.el,
		onLayout: () => {
			if (panesReady) {
				applyPanes();
			}
		},
	});
	(tabBar.el.querySelector('.pptxv-tabrow-actions') ?? tabBar.el).appendChild(display.button);
	el.appendChild(display.menuAnchor);

	// The host can remove the Find and Equation panels outright; every path that
	// opens them (ribbon, keyboard, context menu) goes through these guards.
	const resolved = (): ResolvedCustomization =>
		handlers.nav.getCustomization?.() ?? EMPTY_RESOLVED_CUSTOMIZATION;
	const findReplace = createFindReplacePanel(doc, t, handlers.findReplace);
	el.appendChild(findReplace.el);
	const toggleFindReplace = (mode?: FindReplaceMode): void => {
		if (isPanelVisible(resolved(), 'findReplace')) {
			findReplace.toggle(mode);
		}
	};

	const equationPanel = createEquationPanel(doc, t, (omml, id) =>
		id ? handlers.edit.updateEquation(id, omml) : handlers.insert.insertEquation(omml),
	);
	el.appendChild(equationPanel.el);
	/**
	 * The ribbon is hidden on phones, so a panel left inside it would open invisibly (the phone
	 * Insert sheet's Equation tile, or editing an equation). Move it to the viewer root first, as
	 * the SmartArt and Slide Templates dialogs do.
	 */
	const attachEquationPanel = (): void => {
		const root = el.closest<HTMLElement>('.pptxv');
		if (root && equationPanel.el.parentElement !== root) {
			root.appendChild(equationPanel.el);
		}
	};
	const equationAvailable = (): boolean => isDialogAvailable(resolved(), 'equation');

	const formatBackgroundPanel = createFormatBackgroundPanel(doc, t, handlers.edit);
	el.appendChild(formatBackgroundPanel.el);

	const galleryHub = createRibbonGalleryHub(
		(result) => {
			if (result.kind === 'command' && result.command === 'smartArtTextPane') {
				handlers.nav.toggleInspector?.();
				return;
			}
			handlers.edit.applyRibbonGalleryResult(result);
		},
		{
			preview: (result) => handlers.edit.previewRibbonGalleryResult(result),
			end: () => handlers.edit.endRibbonGalleryPreview(),
		},
	);
	const hidden = (id: RibbonTabId): boolean => isActionHidden(id, hiddenActions);
	const fileTab = hidden('file')
		? null
		: createFileTab(doc, t, handlers.file, () => setActiveTab('home'), hiddenActions, accountAuth);
	const homeTab: HomeTab | null = hidden('home')
		? null
		: createHomeTab(doc, t, {
				edit: handlers.edit,
				onToggleFindReplace: toggleFindReplace,
				openSelectionPane: () => handlers.nav.openSelectionPane(),
				openPositionPane: () => handlers.nav.requestFormatPane?.('sizePosition'),
				isSlideTemplatesAvailable: () => isDialogAvailable(resolved(), 'slideTemplates'),
				hiddenActions,
				galleryHub,
			});
	const insertTab: InsertTab | null = hidden('insert')
		? null
		: createInsertTab(
				doc,
				t,
				handlers.insert,
				() => {
					if (equationAvailable()) {
						attachEquationPanel();
						equationPanel.toggle();
					}
				},
				() => handlers.nav.openHeaderFooter(),
				() => handlers.nav.openHyperlink(),
				() => handlers.nav.openComments(),
				{
					insert: (templateId) => handlers.edit.insertSlideFromTemplate(templateId),
					scheme: () => handlers.edit.getTemplateScheme(),
					available: () => isDialogAvailable(resolved(), 'slideTemplates'),
				},
			);
	const drawTab: DrawTab | null = hidden('draw') ? null : createDrawTab(doc, t, handlers.draw);
	let inspectorOpen = false;
	const openInspector = (): void => handlers.nav.toggleInspector?.();
	/**
	 * Design > Slide Size. The only slide-size control this binding has is the
	 * inspector's SLIDE SIZE card (`inspector/deck-panel.ts`), and the deck panel
	 * only renders with nothing selected, so reach it by dropping the selection
	 * and opening the inspector. It used to open Document Properties, a dialog
	 * with no slide-size control in it at all.
	 */
	const openSlideSize = (): void => {
		handlers.nav.clearSelection?.();
		if (!inspectorOpen) {
			openInspector();
		}
	};
	const designTab: DesignTab | null = hidden('design')
		? null
		: createDesignTab(
				doc,
				t,
				handlers.design,
				() => formatBackgroundPanel.toggle(),
				openSlideSize,
				galleryHub,
			);
	const transitionsTab: TransitionsTab | null = hidden('transitions')
		? null
		: createTransitionsTab(doc, t, handlers.transitions, openInspector);
	const animationsTab: AnimationsTab | null = hidden('animations')
		? null
		: createAnimationsTab(doc, t, handlers.edit, openInspector);
	const slideShowTab = hidden('slideShow')
		? null
		: createSlideShowTab(doc, t, handlers.slideShow, hiddenActions);
	const recordTab = hidden('record')
		? null
		: createRecordTab(doc, t, handlers.slideShow, handlers.insert.getGraphicTarget);
	const reviewTab = hidden('review') ? null : createReviewTab(doc, t, handlers.nav);
	const viewTab = hidden('view') ? null : createViewTab(doc, t, handlers.nav, hiddenActions);
	const helpTab = hidden('help') ? null : createHelpTab(doc, t, handlers.nav);

	// A host's add-in tab (`setRibbonAddIns`) is any other id.
	type AnyTabId = RibbonTabId | RibbonContextualTabId | string;
	const panes: Partial<Record<AnyTabId, HTMLElement>> = {
		file: fileTab?.el,
		home: homeTab?.el,
		insert: insertTab?.el,
		draw: drawTab?.el,
		design: designTab?.el,
		transitions: transitionsTab?.el,
		animations: animationsTab?.el,
		slideShow: slideShowTab?.el,
		record: recordTab ?? undefined,
		review: reviewTab?.el,
		view: viewTab?.el,
		help: helpTab ?? undefined,
	};
	// Detach functions for every pane's overflow listeners; `destroy()` releases them.
	const detachOverflow: Array<() => void> = [];
	// Font, Paragraph and Drawing launchers open the Properties pane (there are no modal dialogs).
	const launchers = homeLaunchers(
		() => t('pptx.inspector.properties'),
		(group) => {
			// Switch to Properties and reveal the group's section (Font, Paragraph, Fill);
			// the request opens the inspector when it is closed.
			if (handlers.nav.requestFormatPane) {
				handlers.nav.requestFormatPane(HOME_LAUNCHER_SECTIONS[group]);
			} else if (!inspectorOpen) {
				openInspector();
			}
		},
	);
	const visibleTabs = filterVisibleTabs(RIBBON_TABS, hiddenActions);
	for (const tab of visibleTabs) {
		const pane = panes[tab.id];
		if (pane) {
			pane.hidden = true;
			pane.dataset.pptxChrome = 'ribbon-content';
			el.appendChild(pane);
			// Groups collapse into popup buttons when the window is too narrow, as in Office.
			detachOverflow.push(attachRibbonOverflow(pane, { launchers }));
		}
	}

	// Contextual tabs (Shape Format, ...) sit after the fixed tabs, mounted only
	// while the selection brings them up (`mountVisibleContextualPanes`).
	const pictureSize = createPictureSizeStrip(doc, t, handlers.edit, hiddenActions);
	const chartSelection = createChartSelectionStrip(doc, t, handlers.edit);
	const contextualPanes = createContextualTabPanes(doc, t, galleryHub, {
		'picture-size': pictureSize.el,
		'chart-selection': chartSelection.el,
	});
	const picturePane = contextualPanes.get('pictureFormat');
	const pictureStrips = picturePane?.querySelectorAll('pptx-ui-picture-ribbon') ?? [];
	const contextualArranges = new Map<string, Element>();
	for (const [tab, pane] of contextualPanes) {
		const placement = CONTEXTUAL_TAB_GROUPS[tab].find(
			(group) => group.arrange || group.pictureStrip === 'picture-arrange',
		);
		const group = placement && pane.querySelector(`[data-ribbon-group="${placement.group}"]`);
		if (group) {
			contextualArranges.set(tab, group);
		}
	}
	const contextualArrange = createContextualArrange(doc, t, handlers.edit, hiddenActions);
	const contextualArrangeRow = contextualArrange.el.querySelector(
		'[data-pptx-chrome="arrange-controls"]',
	);
	for (const [id, pane] of contextualPanes) {
		pane.hidden = true;
		detachOverflow.push(attachRibbonOverflow(pane, { launchers }));
		panes[id] = pane;
	}

	const defaultVisibleTab: RibbonTabId =
		visibleTabs.find((tab) => tab.id === DEFAULT_RIBBON_TAB)?.id ??
		visibleTabs[0]?.id ??
		DEFAULT_RIBBON_TAB;
	let activeTab: AnyTabId = defaultVisibleTab;
	function setActiveTab(tab: AnyTabId): void {
		if (!panes[tab]) {
			return;
		}
		if (tab !== activeTab) {
			galleryHub.closeAll();
		}
		activeTab = tab;
		const arrangeHost = contextualArranges.get(tab);
		if (contextualArrangeRow && contextualArrangeRow.parentElement !== arrangeHost) {
			if (arrangeHost) arrangeHost.prepend(contextualArrangeRow);
			else contextualArrangeRow.remove();
		}
		tabBar.setActive(tab);
		fileTab?.setVisible(tab === 'file');
		// "Show tabs only" keeps the commands away until a tab is chosen, then lays them over the
		// slide; the File backstage is never part of that.
		const { effectiveMode, layout } = displayState.getSnapshot();
		const commands = layout.commands;
		for (const id of Object.keys(panes) as AnyTabId[]) {
			const pane = panes[id];
			if (pane) {
				const collapsible = id !== 'file';
				pane.hidden = id !== tab || (collapsible && commands === 'hidden');
				pane.toggleAttribute(
					'data-ribbon-overlay',
					id === tab && collapsible && commands === 'overlay' && effectiveMode === 'tabs',
				);
			}
		}
		if (drawTab) drawTab.el.hidden = tab !== 'draw' || commands === 'hidden';
		// The galleries of the tab now showing build the tiles they put off while it was hidden.
		galleryHub.reveal();
	}
	setActiveTab(activeTab);
	panesReady = true;
	function applyPanes(): void {
		setActiveTab(activeTab);
	}

	// A gallery out of sight puts off building its tiles; the desktop layout brings the ribbon back.
	const revealGalleries = (): void => galleryHub.reveal();
	const phoneLayout = doc.defaultView?.matchMedia?.(MOBILE_CHROME_MEDIA);
	phoneLayout?.addEventListener('change', revealGalleries);

	let latestSelected: PptxElement | undefined;
	let latestExtra: RibbonSelectionState = { hasClipboard: false, slideCount: 0, selectedCount: 0 };

	const syncContextual = (): void => {
		const visible = visibleContextualTabs(
			latestSelected ?? null,
			handlers.nav.getCustomization?.(),
		);
		tabBar.setContextualTabs(visible);
		mountVisibleContextualPanes(el, contextualPanes, visible);
		const next = resolveActiveRibbonTab(activeTab, visible, defaultVisibleTab);
		if (next !== activeTab) {
			setActiveTab(next);
		}
	};
	const syncHome = (): void => {
		galleryHub.sync(latestExtra.galleryContext, lastEditable);
		syncContextual();
		// A contextual pane just mounted, or the ribbon itself just entered the document.
		galleryHub.reveal();
		const homeState = buildHomeSyncState(lastEditable, latestSelected, latestExtra);
		homeTab?.update(homeState);
		contextualArrange.update({
			...homeState,
			hasSelection: latestSelected !== undefined,
			canMergeShapes: Boolean(homeState.canMergeShapes),
			canCrop: Boolean(homeState.canCrop),
			cropActive: Boolean(homeState.cropActive),
		});
		insertTab?.setLayouts(latestExtra.layouts ?? [], latestExtra.currentLayoutPath);
		pictureSize.update({ ...latestExtra, editable: lastEditable });
		for (const strip of [...pictureStrips, ...el.querySelectorAll('pptx-ui-contextual-ribbon')]) {
			strip.state = {
				...latestExtra.picture,
				element: latestSelected,
				editable: lastEditable,
				translate: t,
				patch: (elementId, patch) =>
					handlers.edit.applyRibbonGalleryResult({ kind: 'element', elementId, patch }),
				altText: handlers.nav.requestFormatPane
					? () => handlers.nav.requestFormatPane?.('picture')
					: undefined,
				selectionPane: handlers.nav.openSelectionPane,
			};
		}
		chartSelection.update({
			editable: lastEditable,
			element: latestSelected,
			chartFormatTarget: latestExtra.chartFormatTarget,
		});
	};
	const syncAnimations = (): void => {
		animationsTab?.update({
			editable: lastEditable,
			hasSelection: latestSelected !== undefined,
			selectedElementId: latestExtra.selectedElementId,
			animationSlideId: latestExtra.animationSlideId,
			animationSlide: latestExtra.animationSlide,
			animations: latestExtra.animations ?? [],
			animationTimelineAnchors: latestExtra.animationTimelineAnchors ?? [],
			paneOpen: inspectorOpen,
		});
	};

	// Host tabs: one pane per tab, each holding the shared `pptx-ui-ribbon-add-in` element.
	const addInPanes = new Map<string, { pane: HTMLElement; body: PptxUiRibbonAddInElement }>();
	const setRibbonAddIns = (tabs: readonly RibbonAddInTab[]): void => {
		const visible = visibleRibbonAddIns(tabs);
		for (const [id, entry] of addInPanes) {
			if (!visible.some((tab) => tab.id === id)) {
				entry.pane.remove();
				addInPanes.delete(id);
				delete panes[id];
			}
		}
		for (const tab of visible) {
			let entry = addInPanes.get(tab.id);
			if (!entry) {
				const pane = createEl(doc, 'div', 'pptxv-ribbon-tab-content');
				pane.dataset.pptxChrome = 'ribbon-content';
				pane.hidden = true;
				const body = doc.createElement('pptx-ui-ribbon-add-in');
				pane.appendChild(body);
				el.appendChild(pane);
				entry = { pane, body };
				addInPanes.set(tab.id, entry);
				panes[tab.id] = pane;
			}
			entry.body.tab = tab;
		}
		tabBar.setAddInTabs(visible);
		// A removed tab that was showing falls back, as a contextual tab does.
		const next = resolveActiveRibbonAddIn(
			activeTab,
			visible,
			(id) => !addInPanes.has(id) && panes[id] !== undefined,
			defaultVisibleTab,
		);
		if (next !== activeTab || !panes[activeTab]) {
			setActiveTab(panes[next] ? next : defaultVisibleTab);
		}
	};

	let lastEditable = false;
	let optionHiddenTabs = new Set<string>();

	const setHiddenOptionTabs = (tabIds: readonly string[]): void => {
		optionHiddenTabs = new Set(tabIds.filter((id) => id !== 'file'));
		tabBar.setHiddenTabs(optionHiddenTabs);
		if (optionHiddenTabs.has(activeTab)) {
			const fallback = optionHiddenTabs.has('home')
				? visibleTabs.find((tab) => !optionHiddenTabs.has(tab.id))?.id
				: 'home';
			if (fallback) {
				setActiveTab(fallback);
			}
		}
	};

	return {
		el,
		destroy() {
			phoneLayout?.removeEventListener('change', revealGalleries);
			display.destroy();
			for (const detach of detachOverflow.splice(0)) {
				detach();
			}
			reviewTab?.destroy();
		},
		update() {},
		setSpellCheck(enabled) {
			reviewTab?.setSpellCheck(enabled);
		},
		setEditState(state) {
			primary.setEditState(state);
			// Read-only too: the File tab is how another (editable) file is opened.
			tabBar.el.hidden = false;
		},
		setNotesExpanded() {},
		setAutosaveStatus: (label, kind) => primary.setAutosaveStatus(label, kind),
		setCommentsOpen(open) {
			reviewTab?.setCommentsOpen(open);
			tabBar.el.querySelector('pptx-ui-ribbon-actions')?.toggleAttribute('comments-pressed', open);
		},
		setEditable(editable) {
			lastEditable = editable;
			reviewTab?.setEditable(editable);
			viewTab?.setEditable(editable);
			insertTab?.setEditable(editable);
			drawTab?.setEditable(editable);
			findReplace.setEditable(editable);
			equationPanel.setEditable(editable);
			formatBackgroundPanel.setEditable(editable);
			designTab?.setEditable(editable);
			transitionsTab?.setEditable(editable);
			// `setEditable` runs on every store change (see `editing-chrome-sync`),
			// which is what keeps these two tabs reading the deck: the Transitions
			// draft follows the active slide, and the Slide Show Options checkboxes
			// follow the show settings even when the Set Up dialog changed them.
			transitionsTab?.sync();
			slideShowTab?.syncOptions();
			recordTab?.sync(editable);
			syncHome();
			syncAnimations();
		},
		setDrawState: (state) => {
			drawTab?.update(state);
			insertTab?.setFreeformTool(state.freeformTool ?? null);
		},
		setTemplateEditing: (active) => viewTab?.setTemplateEditing(active),
		setViewOptions: (options) => viewTab?.setViewOptions(options),
		setFileName: (fileName) => fileTab?.setFileName(fileName),
		setHasMacros: (hasMacros) => fileTab?.setHasMacros(hasMacros),
		setSubtitlesVisible: (visible) => slideShowTab?.setSubtitlesVisible(visible),
		setHideSlideActive: (active) => slideShowTab?.setHideSlideActive(active),
		setInspectorOpen: (open) => {
			inspectorOpen = open;
			primary.setInspectorOpen(open);
			syncAnimations();
		},
		toggleFindReplace,
		openEquationEditor: (id, omml) => {
			if (equationAvailable()) {
				attachEquationPanel();
				equationPanel.openEdit(id, omml);
			}
		},
		toggleEquationPanel: () => {
			if (equationAvailable()) {
				attachEquationPanel();
				equationPanel.toggle();
			}
		},
		openSmartArtDialog: () => insertTab?.openSmartArt(),
		openSlideSize,
		toggleThemeGallery: () => {
			if (designTab) {
				setActiveTab('design');
				designTab.toggleThemes();
			}
		},
		showDefaultTab: () => setActiveTab(defaultVisibleTab),
		setHiddenOptionTabs,
		setRibbonAddIns,
		syncRibbonDisplay: () => display.sync(),
		applyScreenTips: (tip) => tabBar.applyScreenTips(tip),
		updateSelection(selectedElement, extra) {
			latestSelected = selectedElement;
			latestExtra = extra;
			insertTab?.setHasSelection(selectedElement !== undefined);
			syncHome();
			syncAnimations();
		},
	};
}
