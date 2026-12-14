import { findPresentationActionTarget } from 'ooxml-ui/pptx';
import type { PptxAction, PptxElement } from 'ooxml-core/pptx';
import type { PptxViewerInstance } from 'pptx-vanilla-viewer';
import type { InteractiveRegion, InteractiveRegionId, OoxmlProbeRegion } from './types';

export class OoxmlInteractionMap {
  private anchorRegions = new WeakMap<Element, InteractiveRegion>();
  private shapeRegions = new Map<string, InteractiveRegion>();
  private shapeElements = new Map<string, HTMLElement>();
  resolutionReason = 'not_evaluated';

  constructor(
    private readonly viewer: PptxViewerInstance,
    private readonly host: HTMLElement,
    private readonly regions: readonly InteractiveRegion[],
  ) {}

  rebuild(): void {
    this.anchorRegions = new WeakMap();
    this.shapeRegions.clear();
    this.shapeElements.clear();
    const slideNumber = this.viewer.getCurrentSlide() + 1;
    for (const node of this.host.querySelectorAll<HTMLElement>('[data-element-id]')) {
      const elementId = node.dataset.elementId;
      const element = elementId ? this.viewer.getElementById(elementId) : undefined;
      const shapeId = nativeShapeId(element);
      const sourceShapeIndex = positionalShapeIndex(element);
      if (!elementId) continue;
      const action = element?.actionClick;
      if (!action) continue;
      const candidates = this.regions.filter(
        (region) =>
          region.id.slide_number === slideNumber &&
          sourceMatches(region, shapeId, sourceShapeIndex) &&
          region.id.action.trigger === 'click' &&
          region.id.action.text === undefined &&
          actionMatches(region, action),
      );
      if (candidates.length === 1) {
        this.shapeRegions.set(elementId, candidates[0]);
        this.shapeElements.set(elementId, node);
        node.style.pointerEvents = 'auto';
        node.style.cursor = 'pointer';
        for (const child of node.querySelectorAll<SVGElement>('*')) {
          child.style.pointerEvents = 'auto';
        }
      }
    }

    const used = new Set<string>();
    for (const anchor of this.host.querySelectorAll<HTMLElement>('[data-pptx-hyperlink]')) {
      const elementId = anchor.closest<HTMLElement>('[data-element-id]')?.dataset.elementId;
      const element = elementId ? this.viewer.getElementById(elementId) : undefined;
      const shapeId = nativeShapeId(element);
      const sourceShapeIndex = positionalShapeIndex(element);
      const rawTarget = anchor.getAttribute('data-pptx-hyperlink') ?? '';
      const region = this.regions.find(
        (candidate) =>
          candidate.id.slide_number === slideNumber &&
          sourceMatches(candidate, shapeId, sourceShapeIndex) &&
          candidate.id.action.trigger === 'click' &&
          candidate.id.action.text !== undefined &&
          !used.has(regionKey(candidate)) &&
          anchorMatches(candidate, rawTarget),
      );
      if (region) {
        used.add(regionKey(region));
        this.anchorRegions.set(anchor, region);
        anchor.style.cursor = 'pointer';
      }
    }
  }

  resolve(target: EventTarget | null, clientX?: number, clientY?: number): InteractiveRegionId | null {
    this.resolutionReason = 'not_evaluated';
    if (!(target instanceof Element) || !this.host.contains(target)) {
      this.resolutionReason = 'outside_host';
      return null;
    }
    const anchor = target.closest<HTMLElement>('[data-pptx-hyperlink]');
    if (anchor) {
      if (anchor.closest('[aria-hidden="true"]') || !isVisible(anchor)) {
        this.resolutionReason = 'anchor_hidden';
        return null;
      }
      const region = this.anchorRegions.get(anchor);
      this.resolutionReason = region ? 'anchor_matched' : 'anchor_not_indexed';
      return region?.id ?? null;
    }
    const action = findPresentationActionTarget(target, this.viewer.getActiveSlide());
    if (action) {
      const node = target.closest<HTMLElement>('[data-element-id]');
      if (node && !isVisible(node)) return null;
      const region = this.shapeRegions.get(action.elementId);
      if (region) return region.id;
    }
    if (clientX === undefined || clientY === undefined) return null;
    for (const [elementId, node] of Array.from(this.shapeElements).reverse()) {
      const bounds = node.getBoundingClientRect();
      if (
        clientX >= bounds.left &&
        clientX <= bounds.right &&
        clientY >= bounds.top &&
        clientY <= bounds.bottom &&
        isVisible(node)
      ) {
        return this.shapeRegions.get(elementId)?.id ?? null;
      }
    }
    return null;
  }

  probeRegions(): OoxmlProbeRegion[] {
    const result: OoxmlProbeRegion[] = [];
    for (const anchor of this.host.querySelectorAll<HTMLElement>('[data-pptx-hyperlink]')) {
      const region = this.anchorRegions.get(anchor);
      if (region) addProbeRegion(result, region, anchor);
    }
    for (const node of this.host.querySelectorAll<HTMLElement>('[data-element-id]')) {
      const elementId = node.dataset.elementId;
      const region = elementId ? this.shapeRegions.get(elementId) : undefined;
      if (region) {
        addProbeRegion(result, region, node);
      } else {
        addUnmatchedProbeRegion(result, node, elementId ? this.viewer.getElementById(elementId) : undefined);
      }
    }
    return result;
  }
}

function addProbeRegion(
  output: OoxmlProbeRegion[],
  region: InteractiveRegion,
  element: HTMLElement,
): void {
  if (!isVisible(element)) return;
  const bounds = element.getBoundingClientRect();
  output.push({
    shape_id: region.id.shape_id,
    matched: true,
    action: region.id.action.action,
    target: region.target.kind,
    text: (element.textContent ?? '').trim().slice(0, 200),
    x: bounds.left + bounds.width / 2,
    y: bounds.top + bounds.height / 2,
  });
}

function addUnmatchedProbeRegion(
  output: OoxmlProbeRegion[],
  element: HTMLElement,
  model: PptxElement | undefined,
): void {
  if (!isVisible(element)) return;
  const bounds = element.getBoundingClientRect();
  const native = model && 'nativeId' in model
    ? model.nativeId
    : model && 'shapeId' in model
      ? model.shapeId
      : undefined;
  const action = model && 'actionClick' in model ? model.actionClick : undefined;
  output.push({
    shape_id: 0,
    matched: false,
    action: action?.action ?? '',
    target: `unmatched:native=${String(native)}:source=${String(positionalShapeIndex(model))}:id=${model?.id ?? ''}:rId=${String(action?.rId)}:target=${String(action?.targetSlideIndex)}:keys=${model ? Object.keys(model).join('.') : ''}`,
    text: (element.textContent ?? '').trim().slice(0, 200),
    x: bounds.left + bounds.width / 2,
    y: bounds.top + bounds.height / 2,
  });
}

function positionalShapeIndex(element: PptxElement | undefined): number | null {
  if (!element) return null;
  const matches = [...element.id.matchAll(/-shape-(\d+)/g)];
  if (matches.length === 0) return null;
  const value = Number(matches[matches.length - 1][1]);
  return Number.isSafeInteger(value) ? value : null;
}

function sourceMatches(
  region: InteractiveRegion,
  shapeId: number | null,
  sourceShapeIndex: number | null,
): boolean {
  if (shapeId !== null) return region.id.shape_id === shapeId;
  return sourceShapeIndex !== null && region.source_shape_index === sourceShapeIndex;
}

function nativeShapeId(element: PptxElement | undefined): number | null {
  const native =
    element && 'nativeId' in element && typeof element.nativeId === 'string'
      ? element.nativeId
      : undefined;
  const shape = element && 'shapeId' in element ? element.shapeId : undefined;
  const value = native ?? (typeof shape === 'string' || typeof shape === 'number' ? String(shape) : undefined);
  if (!value || !/^[1-9][0-9]*$/.test(value)) return null;
  const parsed = Number(value);
  return Number.isSafeInteger(parsed) && parsed <= 0xffff_ffff ? parsed : null;
}

function actionMatches(region: InteractiveRegion, action: PptxAction): boolean {
  if ((region.id.action.relationship_id ?? undefined) !== action.rId) return false;
  if (region.id.action.action !== (action.action ?? '').trim().toLowerCase()) return false;
  if (region.target.kind === 'slide') {
    return action.targetSlideIndex === region.target.slide_number - 1;
  }
  if (region.target.kind === 'external' && action.url) {
    return region.target.target === action.url;
  }
  return true;
}

function anchorMatches(region: InteractiveRegion, rawTarget: string): boolean {
  const normalized = rawTarget.trim().toLowerCase();
  if (region.target.kind === 'external') return region.target.target === rawTarget;
  if (region.target.kind === 'slide') {
    if (!normalized.startsWith('ppaction://hlinksldjump')) return false;
    try {
      return Number(new URL(rawTarget).searchParams.get('slideIndex')) === region.target.slide_number - 1;
    } catch {
      return false;
    }
  }
  const action = region.id.action.action;
  return normalized === action || normalized.startsWith(`${action}?`);
}

function isVisible(element: HTMLElement): boolean {
  if (element.getClientRects().length === 0) return false;
  for (let current: HTMLElement | null = element; current; current = current.parentElement) {
    const style = window.getComputedStyle(current);
    if (style.display === 'none' || style.visibility !== 'visible') return false;
    if (current.classList.contains('pptxv-stage')) break;
  }
  return true;
}

function regionKey(region: InteractiveRegion): string {
  return JSON.stringify(region.id);
}
