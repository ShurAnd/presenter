import { findPresentationActionTarget } from 'ooxml-ui/pptx';
import type { PptxAction, PptxElement } from 'ooxml-core/pptx';
import type { PptxViewerInstance } from 'pptx-vanilla-viewer';
import type {
  EmbeddedMedia,
  InteractiveRegion,
  InteractiveRegionId,
  InteractiveTrigger,
  MediaIdentity,
  OoxmlProbeRegion,
  TriggerIdentity,
} from './types';

export class OoxmlInteractionMap {
  private anchorRegions = new WeakMap<Element, InteractiveRegion>();
  private shapeRegions = new Map<string, InteractiveRegion>();
  private shapeElements = new Map<string, HTMLElement>();
  private triggerRegions = new Map<string, InteractiveTrigger>();
  private triggerElements = new Map<string, HTMLElement>();
  private mediaRegions = new Map<string, EmbeddedMedia>();
  private mediaElements = new Map<string, HTMLElement>();
  resolutionReason = 'not_evaluated';

  constructor(
    private readonly viewer: PptxViewerInstance,
    private readonly host: HTMLElement,
    private readonly regions: readonly InteractiveRegion[],
    private readonly triggers: readonly InteractiveTrigger[] = [],
    private readonly media: readonly EmbeddedMedia[] = [],
  ) {}

  rebuild(): void {
    this.anchorRegions = new WeakMap();
    this.shapeRegions.clear();
    this.shapeElements.clear();
    this.triggerRegions.clear();
    this.triggerElements.clear();
    this.mediaRegions.clear();
    this.mediaElements.clear();
    const slideNumber = this.viewer.getCurrentSlide() + 1;
    for (const node of this.host.querySelectorAll<HTMLElement>('[data-element-id]')) {
      const elementId = node.dataset.elementId;
      const element = elementId ? this.viewer.getElementById(elementId) : undefined;
      const shapeId = nativeShapeId(element);
      const sourceShapeIndex = positionalShapeIndex(element);
      if (!elementId) continue;
      if (element?.type === 'media') {
        const candidates = this.media.filter(
          (candidate) =>
            candidate.id.slide_number === slideNumber &&
            sourceMatches(candidate, shapeId, sourceShapeIndex) &&
            (!element.mediaPath || element.mediaPath === candidate.target),
        );
        if (candidates.length === 1) {
          this.mediaRegions.set(elementId, candidates[0]);
          this.mediaElements.set(elementId, node);
          node.dataset.pptxMedia = 'true';
          node.style.pointerEvents = 'auto';
          node.style.cursor = 'pointer';
        }
      }
      const action = element?.actionClick;
      if (action) {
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
      const sequenceTriggers = this.triggers.filter(
        (trigger) =>
          trigger.id.slide_number === slideNumber &&
          sourceMatches(trigger, shapeId, sourceShapeIndex),
      );
      const sequenceIds = new Set(sequenceTriggers.map((trigger) => trigger.id.sequence_id));
      if (sequenceIds.size === 1 && sequenceTriggers.length > 0) {
        const restartable = sequenceTriggers[0].restartable;
        const groupIndex = this.viewer.getInteractiveTriggerGroup(
          elementId,
          sequenceTriggers.length,
          restartable,
        );
        const trigger = sequenceTriggers.find((candidate) => candidate.id.group_index === groupIndex);
        if (trigger) {
          this.triggerRegions.set(elementId, trigger);
          this.triggerElements.set(elementId, node);
          node.style.pointerEvents = 'auto';
          node.style.cursor = 'pointer';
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
        isVisible(node) &&
        this.isTopmostAt(node, clientX, clientY)
      ) {
        return this.shapeRegions.get(elementId)?.id ?? null;
      }
    }
    return null;
  }

  resolveTrigger(target: EventTarget | null, clientX?: number, clientY?: number): TriggerIdentity | null {
    if (!(target instanceof Element) || !this.host.contains(target)) return null;
    const node = target.closest<HTMLElement>('[data-element-id]');
    const direct = node ? this.triggerRegions.get(node.dataset.elementId ?? '') : undefined;
    if (direct && node && isVisible(node)) {
      return clientX !== undefined && clientY !== undefined && this.isTopmostAt(node, clientX, clientY)
        ? direct.id
        : null;
    }
    if (clientX === undefined || clientY === undefined) return null;
    for (const [elementId, candidate] of Array.from(this.triggerElements).reverse()) {
      const bounds = candidate.getBoundingClientRect();
      if (
        clientX >= bounds.left && clientX <= bounds.right &&
        clientY >= bounds.top && clientY <= bounds.bottom &&
        isVisible(candidate) &&
        this.isTopmostAt(candidate, clientX, clientY)
      ) {
        return this.triggerRegions.get(elementId)?.id ?? null;
      }
    }
    return null;
  }

  hasTriggerTarget(target: EventTarget | null): boolean {
    if (!(target instanceof Element)) return false;
    const node = target.closest<HTMLElement>('[data-element-id]');
    return node ? this.triggerElements.has(node.dataset.elementId ?? '') : false;
  }

  triggerDiagnostics(target: EventTarget | null, clientX: number, clientY: number): string {
    const element = target instanceof Element ? target.closest<HTMLElement>('[data-element-id]') : null;
    const candidates = Array.from(this.triggerElements).map(([elementId, node]) => {
      const bounds = node.getBoundingClientRect();
      return `${elementId}:bounds=${Math.round(bounds.left)},${Math.round(bounds.top)},${Math.round(bounds.right)},${Math.round(bounds.bottom)}:visible=${isVisible(node)}:topmost=${this.isTopmostAt(node, clientX, clientY)}`;
    });
    return `target=${element?.dataset.elementId ?? 'none'};${candidates.join(';')}`;
  }

  elementIdForTrigger(identity: TriggerIdentity): string | null {
    for (const [elementId, trigger] of this.triggerRegions) {
      if (trigger.id === identity || triggerKey(trigger.id) === triggerKey(identity)) return elementId;
    }
    return null;
  }

  resolveMedia(target: EventTarget | null, clientX?: number, clientY?: number): EmbeddedMedia | null {
    if (!(target instanceof Element) || !this.host.contains(target)) return null;
    const node = target.closest<HTMLElement>('[data-element-id]');
    const direct = node ? this.mediaRegions.get(node.dataset.elementId ?? '') : undefined;
    if (direct && node && isVisible(node)) {
      return clientX !== undefined && clientY !== undefined && this.isTopmostAt(node, clientX, clientY)
        ? direct
        : null;
    }
    if (node) return null;
    if (clientX === undefined || clientY === undefined) return null;
    for (const [elementId, candidate] of Array.from(this.mediaElements).reverse()) {
      const bounds = candidate.getBoundingClientRect();
      if (
        clientX >= bounds.left && clientX <= bounds.right &&
        clientY >= bounds.top && clientY <= bounds.bottom &&
        isVisible(candidate) &&
        this.isTopmostAt(candidate, clientX, clientY)
      ) {
        return this.mediaRegions.get(elementId) ?? null;
      }
    }
    return null;
  }

  elementIdForMedia(identity: MediaIdentity): string | null {
    for (const [elementId, media] of this.mediaRegions) {
      if (media.id === identity || mediaKey(media.id) === mediaKey(identity)) return elementId;
    }
    return null;
  }

  mediaEntries(): Array<{ media: EmbeddedMedia; elementId: string; node: HTMLElement }> {
    const result: Array<{ media: EmbeddedMedia; elementId: string; node: HTMLElement }> = [];
    for (const [elementId, media] of this.mediaRegions) {
      const node = this.mediaElements.get(elementId);
      if (node) result.push({ media, elementId, node });
    }
    return result;
  }

  private isTopmostAt(node: HTMLElement, clientX: number, clientY: number): boolean {
    let topmost: HTMLElement | null = null;
    for (const candidate of this.host.querySelectorAll<HTMLElement>('[data-element-id]')) {
      const bounds = candidate.getBoundingClientRect();
      if (
        clientX >= bounds.left && clientX <= bounds.right &&
        clientY >= bounds.top && clientY <= bounds.bottom &&
        isVisible(candidate)
      ) {
        topmost = candidate;
      }
    }
    return topmost === node || (topmost !== null && node.contains(topmost));
  }

  probeRegions(): OoxmlProbeRegion[] {
    const result: OoxmlProbeRegion[] = [];
    const slideNumber = this.viewer.getCurrentSlide() + 1;
    for (const anchor of this.host.querySelectorAll<HTMLElement>('[data-pptx-hyperlink]')) {
      const region = this.anchorRegions.get(anchor);
      if (region) addProbeRegion(result, region, anchor);
    }
    for (const node of this.host.querySelectorAll<HTMLElement>('[data-element-id]')) {
      const elementId = node.dataset.elementId;
      const region = elementId ? this.shapeRegions.get(elementId) : undefined;
      if (elementId && this.mediaRegions.has(elementId)) {
        addProbeMedia(result, this.mediaRegions.get(elementId)!, node);
      } else if (region) {
        addProbeRegion(result, region, node);
      } else if (elementId && this.triggerRegions.has(elementId)) {
        const trigger = this.triggerRegions.get(elementId)!;
        addProbeTrigger(result, trigger, node);
      } else {
        addUnmatchedProbeRegion(result, node, elementId ? this.viewer.getElementById(elementId) : undefined, slideNumber);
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
    slide_id: region.id.slide_id,
    slide_number: region.id.slide_number,
    matched: true,
    action: region.id.action.action,
    target: region.target.kind,
    text: (element.textContent ?? '').trim().slice(0, 200),
    x: bounds.left + bounds.width / 2,
    y: bounds.top + bounds.height / 2,
  });
}

function addProbeTrigger(
  output: OoxmlProbeRegion[],
  trigger: InteractiveTrigger,
  element: HTMLElement,
): void {
  const visible = isVisible(element);
  const bounds = visible ? visibleBounds(element) : element.getBoundingClientRect();
  if (!bounds) return;
  output.push({
    shape_id: trigger.id.shape_id,
    slide_id: trigger.id.slide_id,
    slide_number: trigger.id.slide_number,
    matched: visible,
    action: visible ? 'trigger' : 'trigger_hidden',
    target: `sequence=${trigger.id.sequence_id}:group=${trigger.id.group_index}`,
    text: (element.textContent ?? '').trim().slice(0, 200),
    x: bounds.left + bounds.width / 2,
    y: bounds.top + bounds.height / 2,
    trigger: trigger.id,
  });
}

function addProbeMedia(
  output: OoxmlProbeRegion[],
  media: EmbeddedMedia,
  element: HTMLElement,
): void {
  const visible = isVisible(element);
  const bounds = visible ? visibleBounds(element) : element.getBoundingClientRect();
  if (!bounds) return;
  const player = element.querySelector<HTMLMediaElement>('video,audio');
  output.push({
    shape_id: media.id.shape_id,
    slide_id: media.id.slide_id,
    slide_number: media.id.slide_number,
    matched: visible && player !== null,
    action: visible ? 'media' : 'media_hidden',
    target: `${media.kind}:${media.start_mode}:playing=${player ? !player.paused : false}:position_ms=${player ? Math.round(player.currentTime * 1000) : 0}:duration_ms=${player && Number.isFinite(player.duration) ? Math.round(player.duration * 1000) : 'unknown'}:muted=${player?.muted ?? false}`,
    text: (element.textContent ?? '').trim().slice(0, 200),
    x: bounds.left + bounds.width / 2,
    y: bounds.top + bounds.height / 2,
    media: media.id,
  });
}

function addUnmatchedProbeRegion(
  output: OoxmlProbeRegion[],
  element: HTMLElement,
  model: PptxElement | undefined,
  slideNumber: number,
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
    slide_number: slideNumber,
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
  candidate: { id: { shape_id: number }; source_shape_index: number },
  shapeId: number | null,
  sourceShapeIndex: number | null,
): boolean {
  if (shapeId !== null) return candidate.id.shape_id === shapeId;
  return sourceShapeIndex !== null && candidate.source_shape_index === sourceShapeIndex;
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

function visibleBounds(element: HTMLElement): { left: number; right: number; top: number; bottom: number; width: number; height: number } | null {
  const initial = element.getBoundingClientRect();
  let left = initial.left;
  let right = initial.right;
  let top = initial.top;
  let bottom = initial.bottom;
  for (let current = element.parentElement; current; current = current.parentElement) {
    const bounds = current.getBoundingClientRect();
    left = Math.max(left, bounds.left);
    right = Math.min(right, bounds.right);
    top = Math.max(top, bounds.top);
    bottom = Math.min(bottom, bounds.bottom);
  }
  if (right <= left || bottom <= top) return null;
  return { left, right, top, bottom, width: right - left, height: bottom - top };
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

function triggerKey(identity: TriggerIdentity): string {
  return JSON.stringify(identity);
}

function mediaKey(identity: MediaIdentity): string {
  return JSON.stringify(identity);
}
