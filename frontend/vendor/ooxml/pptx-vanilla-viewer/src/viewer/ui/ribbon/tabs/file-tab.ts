import { Settings } from 'lucide';
import {
	activateBackstage,
	BACKSTAGE_NAV,
	BACKSTAGE_TEMPLATES,
	backstageNavEntries,
	EMPTY_RESOLVED_CUSTOMIZATION,
	formatBackstageDate,
	formatBackstageSize,
	listBackstageRecentFiles,
} from 'ooxml-ui/pptx';
import type {
	AccountAuthConfig,
	BackstagePage,
	BackstageRecentFile,
	HostBackstagePage,
	ToolbarActionId,
} from 'ooxml-ui/pptx';

import type { Translator } from '../../../i18n';
import { createEl } from '../../../render';
import { NO_REGIONS } from '../../region-set';
import type { RegionHandle } from '../../region-set';
import type { RibbonFileHandlers } from '../ribbon-types';
import { renderAccountPage } from './file-tab-account';
import { createFileActionGrid } from './file-tab-actions';
import { button, iconButton, labeledIconButton } from './file-tab-dom';
import { createLucideIcon } from './file-tab-icons';
import { createOpenPlaces } from './file-tab-places';

export interface FileTab {
	el: HTMLElement;
	setFileName(fileName: string | undefined): void;
	setHasMacros(hasMacros: boolean): void;
	/**
	 * The File tab was shown or left. Host-supplied page renderers are mounted
	 * only while it is shown, and released when it is left.
	 */
	setVisible(visible: boolean): void;
}

/** A `<span>` carrying translated text, built as a node so the label is never
 * interpolated into an HTML string. */
function span(doc: Document, text: string): HTMLSpanElement {
	const el = doc.createElement('span');
	el.textContent = text;
	return el;
}

export function createFileTab(
	doc: Document,
	t: Translator,
	handlers: RibbonFileHandlers,
	onClose: () => void,
	hiddenActions?: readonly ToolbarActionId[],
	accountAuth?: AccountAuthConfig,
): FileTab {
	const el = createEl(doc, 'div', 'pptxv-backstage');
	el.setAttribute('role', 'dialog');
	el.setAttribute('aria-modal', 'true');
	el.setAttribute('aria-label', t('pptx.backstage.title'));
	const aside = doc.createElement('aside');
	const backRow = createEl(doc, 'div', 'pptxv-bs-back-row');
	const back = iconButton(doc, 'back', onClose, 'pptxv-bs-back');
	back.setAttribute('aria-label', t('pptx.backstage.back'));
	backRow.append(back);
	const nav = doc.createElement('nav');
	aside.append(backRow, nav);
	const main = doc.createElement('main');
	const footer = doc.createElement('footer');
	function setFileName(fileName: string | undefined): void {
		const name = fileName || t('pptx.backstage.untitled');
		footer.textContent = `${name} · ${t('pptx.backstage.savedToBrowser')}`;
	}
	el.append(aside, main);
	// The host's customisation removes pages; the chrome is rebuilt when it
	// changes, so resolving once per build is enough.
	const customization = handlers.getCustomization?.() ?? EMPTY_RESOLVED_CUSTOMIZATION;
	const navItems = backstageNavEntries(BACKSTAGE_NAV, customization);
	const regions = handlers.getRegionSet?.() ?? NO_REGIONS;
	let page: string = navItems.some((item) => item.id === 'home')
		? 'home'
		: (navItems[0]?.id ?? 'home');
	let visible = false;
	let releaseFocus = (): void => {};
	let regionHandle: RegionHandle | null = null;
	let hasMacros = false;
	let query = '';
	// File > Open's selected place (the shared `<pptx-ui-open-places>` draws the tabs).
	let placeId: string | undefined;
	let recent: BackstageRecentFile[] = [];
	void (async () => {
		recent = await listBackstageRecentFiles(
			t,
			handlers.getRecentPresentationsCount(),
			handlers.getStorage?.(),
		);
		const list = main.querySelector<HTMLElement>('.pptxv-bs-recent');
		if (list) {
			renderRecentItems(list);
		}
	})();

	function run(callback: (() => void) | undefined): void {
		callback?.();
		if (callback) {
			onClose();
		}
	}
	function setPage(next: string): void {
		if (next === 'close') {
			return onClose();
		}
		if (next === 'save') {
			return run(handlers.save);
		}
		if (next === 'options') {
			return run(handlers.openSettings);
		}
		page = next;
		render();
	}
	function releaseRegion(): void {
		regionHandle?.destroy();
		regionHandle = null;
	}
	function renderNav(): void {
		nav.replaceChildren();
		for (const item of navItems) {
			if (item.group === 'footer' && !nav.querySelector('i')) {
				nav.appendChild(doc.createElement('i'));
			}
			// A host page's label is used as given; a built-in page's is translated.
			const label = item.host || !item.labelKey ? item.label : t(item.labelKey);
			const itemButton = labeledIconButton(
				doc,
				item.host ? undefined : (item.id as BackstagePage),
				label,
				() => setPage(item.id),
			);
			itemButton.setAttribute('data-pptx-backstage-nav-item', '');
			itemButton.classList.toggle('active', page === item.id);
			if (page === item.id) {
				itemButton.setAttribute('aria-current', 'page');
			}
			nav.appendChild(itemButton);
		}
	}
	function renderTemplates(): void {
		const heading = doc.createElement('h2');
		heading.textContent = t('pptx.backstage.newHeading');
		const grid = createEl(doc, 'div', 'pptxv-bs-templates');
		for (const template of BACKSTAGE_TEMPLATES) {
			const item = button(doc, '', () => run(() => handlers.createPresentation(template.id)));
			const preview = doc.createElement('b');
			preview.style.background = template.preview;
			const name = doc.createElement('strong');
			name.textContent = t(template.nameKey);
			const description = doc.createElement('small');
			description.textContent = t(template.descriptionKey);
			item.append(preview, name, description);
			grid.appendChild(item);
		}
		main.append(heading, grid);
	}
	function renderRecent(target: HTMLElement): void {
		const list = createEl(doc, 'div', 'pptxv-bs-recent');
		const search = doc.createElement('pptx-ui-search') as HTMLElement & {
			value: string;
			placeholder: string;
		};
		search.className = 'pptxv-bs-search';
		search.setAttribute('data-pptx-search-surface', '');
		search.setAttribute('data-pptx-search-input', '');
		search.placeholder = t('pptx.backstage.searchPlaceholder');
		search.setAttribute('aria-label', search.placeholder);
		search.value = query;
		search.addEventListener('input', () => {
			query = search.value;
			renderRecentItems(list);
		});
		target.appendChild(search);
		if (page === 'open') {
			target.appendChild(
				button(
					doc,
					t('pptx.backstage.browseDevice'),
					() => run(handlers.openFile),
					'pptxv-bs-primary',
				),
			);
		}
		const heading = doc.createElement('h2');
		heading.textContent = t('pptx.backstage.recentHeading');
		renderRecentItems(list);
		target.append(heading, list);
	}
	function renderRecentItems(list: HTMLElement): void {
		const header = doc.createElement('header');
		header.replaceChildren(
			span(doc, t('pptx.backstage.columnName')),
			span(doc, t('pptx.backstage.columnModified')),
			span(doc, t('pptx.backstage.columnSize')),
		);
		list.replaceChildren(header);
		const needle = query.trim().toLowerCase();
		const files = needle
			? recent.filter((file) => `${file.name} ${file.location}`.toLowerCase().includes(needle))
			: recent;
		for (const file of files) {
			const row = button(doc, '', () => run(() => handlers.openRecentFile(file.key)));
			const name = createEl(doc, 'span', 'name');
			const badge = doc.createElement('b');
			badge.textContent = 'P';
			const labels = doc.createElement('span');
			const strong = doc.createElement('strong');
			strong.textContent = file.name;
			const small = doc.createElement('small');
			small.textContent = file.location;
			labels.append(strong, small);
			name.append(badge, labels);
			const date = doc.createElement('span');
			date.textContent = formatBackstageDate(file.timestamp, Date.now(), t);
			const size = doc.createElement('span');
			size.textContent = formatBackstageSize(file.size);
			row.append(name, date, size);
			list.appendChild(row);
		}
		if (!files.length) {
			const empty = doc.createElement('p');
			empty.textContent = t('pptx.backstage.noRecent');
			list.appendChild(empty);
		}
	}
	function renderActions(): void {
		main.appendChild(
			createFileActionGrid(
				doc,
				page as BackstagePage,
				handlers,
				hasMacros,
				run,
				t,
				hiddenActions,
				customization,
			),
		);
	}
	function renderOptionsCard(): void {
		const card = createEl(doc, 'section', 'pptxv-bs-card');
		const avatar = doc.createElement('b');
		avatar.appendChild(createLucideIcon(doc, Settings, 24));
		const heading = doc.createElement('h2');
		heading.textContent = t('pptx.backstage.optionsTitle');
		const copy = doc.createElement('p');
		copy.textContent = t('pptx.backstage.optionsBody');
		card.append(avatar, heading, copy);
		card.appendChild(
			button(
				doc,
				t('pptx.backstage.openOptions'),
				() => run(handlers.openSettings),
				'pptxv-bs-primary',
			),
		);
		main.appendChild(card);
	}
	/** The host page behind the current nav entry, if it is one. */
	function currentHostPage(): HostBackstagePage | undefined {
		return navItems.find((item) => item.id === page)?.host;
	}
	function hostPageOrReplaced(): boolean {
		return (
			currentHostPage() !== undefined || regions.isReplaced(`backstage.${page as BackstagePage}`)
		);
	}
	function render(): void {
		releaseRegion();
		renderNav();
		main.replaceChildren();
		const hostPage = currentHostPage();
		const heading = doc.createElement('h1');
		heading.textContent = hostPage
			? hostPage.label
			: page === 'home'
				? t('pptx.backstage.greeting')
				: t(BACKSTAGE_NAV.find((item) => item.id === page)?.labelKey ?? 'pptx.backstage.nav.home');
		main.appendChild(heading);
		// A host page, or a built-in page the host replaced, fills the page body
		// (nav, title and back button stay). Mounted only while the tab is shown.
		const replaced = hostPage ? true : regions.isReplaced(`backstage.${page as BackstagePage}`);
		if (replaced) {
			if (visible) {
				regionHandle = hostPage
					? regions.mountHostPage(hostPage, main, { close: onClose })
					: regions.mount(`backstage.${page as BackstagePage}`, main, { close: onClose });
			}
			return;
		}
		if (page === 'home' || page === 'new') {
			renderTemplates();
		}
		if (page === 'home' || page === 'open') {
			// Home lists the device files alone; Open adds a tab per host cloud provider.
			const cloud = handlers.getCloudFiles?.() ?? {
				providers: [],
				locale: undefined,
				open: () => {},
			};
			const places = createOpenPlaces(doc, t, {
				cloud: page === 'open' ? cloud : { ...cloud, providers: [] },
				selectedId: placeId,
				onSelect: (id) => {
					placeId = id;
				},
				onOpen: (file) => run(() => handlers.getCloudFiles?.().open(file)),
			});
			main.appendChild(places);
			renderRecent(places);
		}
		if (['info', 'saveAs', 'print', 'share', 'export'].includes(page)) {
			renderActions();
		}
		if (page === 'options') {
			renderOptionsCard();
		}
		if (page === 'account') {
			renderAccountPage(
				doc,
				t,
				main,
				accountAuth,
				handlers.getStorage?.(),
				handlers.getCloudFiles?.().providers,
			);
		}
		main.appendChild(footer);
	}
	setFileName(undefined);
	render();
	return {
		el,
		setFileName,
		setHasMacros(value) {
			hasMacros = value;
			if (page === 'saveAs') {
				render();
			}
		},
		setVisible(next) {
			if (next === visible) {
				return;
			}
			visible = next;
			// The backstage covers the viewer: focus goes in, stays in, and Escape goes back to File.
			releaseFocus();
			releaseFocus = next ? activateBackstage(el, onClose) : () => {};
			if (!next) {
				releaseRegion();
			} else if (hostPageOrReplaced()) {
				render();
			}
		},
	};
}
