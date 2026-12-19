import { HIDDEN_SLIDE_SLASH_GRADIENT } from 'ooxml-ui/pptx';

export const PARITY_DIALOG_CSS = `
/* Hidden slide in the sorter: the card is already dimmed by \`.is-hidden\`, so
   this adds the two signals dimming cannot carry, because opacity is a
   colour-only cue: the shared diagonal slash across the slide number, and the
   state spelled out in words. */
.pptxv-sorter-num { display: inline-block; padding: 0 3px; }
.pptxv-sorter-card[data-pptx-slide-hidden] .pptxv-sorter-num { background-image: ${HIDDEN_SLIDE_SLASH_GRADIENT}; }
.pptxv-sorter-hidden { display: block; margin-top: 4px; font-size: 9px; text-transform: uppercase; letter-spacing: .05em; color: var(--pptx-muted-foreground); }
.pptxv-parity-backdrop { position: fixed; inset: 0; z-index: 1200; border: 0; background: rgb(0 0 0 / .55); }
.pptxv-parity-dialog { position: fixed; z-index: 1201; top: 50%; left: 50%; display: flex; flex-direction: column; width: min(440px, calc(100vw - 32px)); max-height: 88vh; transform: translate(-50%, -50%); overflow: hidden; border: 1px solid var(--pptx-border); border-radius: 10px; background: var(--pptx-background); color: var(--pptx-foreground); box-shadow: 0 24px 70px rgb(0 0 0 / .34); }
.pptxv-parity-header, .pptxv-parity-footer { display: flex; align-items: center; padding: 12px 16px; border-color: var(--pptx-border); }
.pptxv-parity-header { justify-content: space-between; border-bottom: 1px solid var(--pptx-border); }
.pptxv-parity-header h2 { margin: 0; font-size: 14px; }
.pptxv-parity-header button { border: 0; background: transparent; color: inherit; font-size: 20px; cursor: pointer; }
.pptxv-parity-body { display: flex; flex-direction: column; gap: 12px; overflow: auto; padding: 16px; font-size: 12px; }
.pptxv-parity-body fieldset { display: flex; flex-direction: column; gap: 7px; margin: 0; padding: 10px 12px; border: 1px solid var(--pptx-border); border-radius: 6px; }
.pptxv-parity-body legend { padding: 0 4px; color: var(--pptx-muted-foreground); font-size: 10px; font-weight: 700; text-transform: uppercase; letter-spacing: .04em; }
.pptxv-parity-body input[type='text'], .pptxv-parity-body input[type='number'] { min-width: 0; padding: 7px 8px; border: 1px solid var(--pptx-border); border-radius: 4px; background: var(--pptx-muted); color: inherit; }
.pptxv-parity-check, .pptxv-parity-range { display: flex; align-items: center; gap: 8px; min-height: 28px; cursor: pointer; }
.pptxv-parity-select { display: grid; grid-template-columns: 130px 1fr; align-items: center; gap: 10px; }
.pptxv-parity-select select { padding: 7px 8px; border: 1px solid var(--pptx-border); border-radius: 4px; background: var(--pptx-muted); color: inherit; }
.pptxv-parity-range input[type='number'] { width: 58px; }
.pptxv-parity-footer { justify-content: flex-end; gap: 8px; border-top: 1px solid var(--pptx-border); }
.pptxv-parity-footer button, .pptxv-parity-tabs button, .pptxv-compare-panel button { padding: 7px 11px; border: 1px solid var(--pptx-border); border-radius: 4px; background: var(--pptx-muted); color: inherit; cursor: pointer; }
.pptxv-parity-footer .is-primary, .pptxv-parity-tabs .is-active, .pptxv-compare-actions button { border-color: var(--pptx-primary); background: var(--pptx-primary); color: #fff; }
.pptxv-parity-tabs { display: flex; gap: 4px; border-bottom: 1px solid var(--pptx-border); flex-wrap: wrap; }
.pptxv-parity-swatch-row { display: flex; flex-wrap: wrap; gap: 8px; }
.pptxv-parity-swatch { display: flex; flex-direction: column; align-items: center; gap: 6px; padding: 8px; border: 2px solid transparent; border-radius: 6px; background: var(--pptx-muted); color: inherit; font-size: 11px; cursor: pointer; }
.pptxv-parity-swatch:hover { border-color: var(--pptx-border); }
.pptxv-parity-swatch.is-active { border-color: var(--pptx-primary); }
.pptxv-parity-swatch-preview { display: block; width: 44px; height: 30px; border: 1px solid var(--pptx-border); border-radius: 4px; }
.pptxv-shortcut-list { display: flex; flex-direction: column; gap: 3px; }
.pptxv-shortcut-list > div { display: flex; justify-content: space-between; gap: 14px; padding: 7px 8px; border-radius: 4px; background: var(--pptx-muted); }
.pptxv-shortcut-list kbd { color: var(--pptx-muted-foreground); white-space: nowrap; }
.pptxv-compare-panel { position: absolute; z-index: 45; inset: 0 0 0 auto; display: flex; flex-direction: column; width: min(440px, 100%); border-left: 1px solid var(--pptx-border); background: var(--pptx-card); color: var(--pptx-foreground); box-shadow: -16px 0 38px rgb(0 0 0 / .2); }
.pptxv-compare-panel > header { display: flex; justify-content: space-between; padding: 14px 16px; border-bottom: 1px solid var(--pptx-border); }
.pptxv-compare-panel h2, .pptxv-compare-panel p { margin: 0; } .pptxv-compare-panel header p { margin-top: 3px; color: var(--pptx-muted-foreground); font-size: 11px; }
.pptxv-compare-actions { padding: 9px 16px; border-bottom: 1px solid var(--pptx-border); }
.pptxv-compare-list { display: flex; flex-direction: column; gap: 8px; overflow: auto; padding: 12px; }
.pptxv-compare-row { padding: 10px; border: 1px solid var(--pptx-border); border-radius: 6px; background: var(--pptx-muted); font-size: 11px; }
.pptxv-compare-row p { margin: 6px 0; color: var(--pptx-muted-foreground); } .pptxv-compare-row div { display: flex; justify-content: flex-end; gap: 6px; } .pptxv-compare-row.is-resolved { opacity: .55; }
.pptxv-rehearse { position: absolute; z-index: 130; top: 8px; left: 50%; display: flex; align-items: center; gap: 8px; padding: 8px 10px; transform: translateX(-50%); border: 1px solid #ffffff2b; border-radius: 7px; background: #020617ee; color: #f8fafc; box-shadow: 0 10px 28px rgb(0 0 0 / .35); font-size: 11px; }
.pptxv-rehearse button { padding: 5px 8px; border: 0; border-radius: 4px; background: #ffffff16; color: inherit; cursor: pointer; }
.pptxv-workspace-pane { position: relative; flex: 0 0 min(300px, 38%); min-width: 0; display: flex; flex-direction: column; border-left: 1px solid var(--pptx-border); background: var(--pptx-card); color: var(--pptx-foreground); }
.pptxv-workspace-pane > header, .pptxv-slide-sorter > header { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 11px 13px; min-height: 36px; border-bottom: 1px solid var(--pptx-border); }
.pptxv-workspace-pane h2, .pptxv-slide-sorter h2 { margin: 0; font-size: 13px; } .pptxv-workspace-pane header button, .pptxv-slide-sorter header button { border: 0; background: transparent; color: inherit; font-size: 18px; cursor: pointer; }
.pptxv-workspace-list { display: flex; flex-direction: column; gap: 5px; overflow: auto; padding: 8px; }
.pptxv-selection-row { display: grid; grid-template-columns: 18px 1fr 28px; align-items: center; border-radius: 4px; background: var(--pptx-muted); } .pptxv-selection-row.is-selected { color: var(--pptx-primary); box-shadow: inset 3px 0 var(--pptx-primary); } .pptxv-selection-row button { padding: 7px; border: 0; background: transparent; color: inherit; text-align: left; cursor: pointer; }
.pptxv-comment-card { display: flex; flex-direction: column; gap: 6px; padding: 8px; border: 1px solid var(--pptx-border); border-radius: 6px; } .pptxv-comment-card.is-resolved { opacity: .6; } .pptxv-comment-card textarea, .pptxv-workspace-list > textarea { min-height: 58px; padding: 6px; border: 1px solid var(--pptx-border); border-radius: 4px; background: var(--pptx-muted); color: inherit; resize: vertical; } .pptxv-comment-card div { display: flex; gap: 4px; }
.pptxv-slide-sorter { position: absolute; z-index: 50; inset: 0; display: flex; flex-direction: column; background: var(--pptx-background); color: var(--pptx-foreground); }
.pptxv-sorter-grid { flex: 1; min-height: 0; display: grid; grid-template-columns: repeat(auto-fill, minmax(150px, 1fr)); align-content: start; gap: 14px; overflow: auto; padding: 18px; } .pptxv-sorter-card { overflow: hidden; border: 2px solid var(--pptx-border); border-radius: 7px; background: var(--pptx-card); } .pptxv-sorter-card.is-current { border-color: var(--pptx-primary); } .pptxv-sorter-card.is-hidden { opacity: .5; } .pptxv-sorter-card > button { display: flex; flex-direction: column; align-items: stretch; gap: 4px; width: 100%; padding: 6px; border: 0; background: var(--pptx-muted); color: inherit; font: inherit; font-size: 11px; text-align: left; cursor: pointer; } .pptxv-sorter-card > button > .pptxv-sorter-num { order: 2; } .pptxv-sorter-thumb { position: relative; display: block; width: 100%; aspect-ratio: 16 / 9; overflow: hidden; background: #fff; box-shadow: 0 0 0 1px var(--pptx-border); } .pptxv-sorter-thumb > * { position: absolute; top: 0; left: 0; transform-origin: 0 0; pointer-events: none; } .pptxv-sorter-footer { display: flex; align-items: center; justify-content: flex-end; min-height: 28px; padding: 2px 12px; border-top: 1px solid var(--pptx-border); background: var(--pptx-card); } .pptxv-sorter-card div { display: flex; gap: 3px; padding: 5px; } .pptxv-sorter-card div button { flex: 1; padding: 4px; border: 0; background: transparent; color: inherit; font-size: 9px; cursor: pointer; }
.pptxv-custom-shows-active { display: flex; align-items: center; gap: 8px; } .pptxv-custom-shows-active select { flex: 1; min-width: 0; padding: 6px 8px; border: 1px solid var(--pptx-border); border-radius: 4px; background: var(--pptx-muted); color: inherit; }
.pptxv-custom-shows { display: grid; grid-template-columns: 180px 1fr; gap: 12px; } .pptxv-custom-shows ul { margin: 0; padding: 0; list-style: none; max-height: 220px; overflow: auto; border: 1px solid var(--pptx-border); border-radius: 4px; } .pptxv-custom-shows li { padding: 5px 8px; cursor: pointer; } .pptxv-custom-shows li[aria-selected="true"] { background: var(--pptx-primary); color: var(--pptx-primary-foreground, #fff); } .pptxv-custom-shows-list, .pptxv-custom-shows-editor { display: flex; flex-direction: column; gap: 6px; } .pptxv-custom-shows-lists { display: grid; grid-template-columns: 1fr auto 1fr auto; gap: 8px; } .pptxv-custom-shows-actions { display: flex; flex-direction: column; justify-content: center; gap: 6px; } .pptxv-custom-shows input { padding: 6px 8px; border: 1px solid var(--pptx-border); border-radius: 4px; background: var(--pptx-muted); color: inherit; }
@media (max-width: 767px) {
	.pptxv-parity-dialog { top: auto; bottom: 0; width: 100%; max-height: 88dvh; transform: translateX(-50%); border-radius: 16px 16px 0 0; }
	.pptxv-parity-header button { display: flex; align-items: center; justify-content: center; min-width: 44px; min-height: 44px; }
	/* Touch target: matches MIN_TOUCH_TARGET_PX (44) from pptx-viewer-shared's
	   render/responsive module. The Print/Share/Sorter/etc "parity" dialogs
	   share this shell (parity-dialog-shell.ts); the header close button was
	   already sized, but the footer action buttons (Cancel/OK/Print) and any
	   select dropdown were left at their mouse-sized padding. */
	.pptxv-parity-footer button { min-width: 44px; min-height: 44px; }
	.pptxv-parity-select select, .pptxv-custom-shows-active select { min-height: 44px; }
	.pptxv-parity-check, .pptxv-parity-range { min-height: 44px; }
	.pptxv-custom-shows { grid-template-columns: 1fr; } .pptxv-custom-shows-lists { grid-template-columns: 1fr; }
	.pptxv-parity-tabs button { min-height: 44px; }
}
.pptxv-ole-edit-dialog { width: min(600px, calc(100vw - 32px)); }
.pptxv-ole-edit-loading, .pptxv-ole-edit-empty { color: var(--pptx-muted-foreground); }
.pptxv-ole-edit-error { color: var(--pptx-destructive); }
.pptxv-ole-edit-table-wrap { max-height: 50vh; overflow: auto; border: 1px solid var(--pptx-border); border-radius: 4px; }
.pptxv-ole-edit-table { width: 100%; border-collapse: collapse; }
.pptxv-ole-edit-table td { border: 1px solid var(--pptx-border); padding: 0; }
.pptxv-ole-edit-table input { width: 100%; padding: 5px 6px; border: 0; background: transparent; color: inherit; }
.pptxv-ole-edit-table input:focus { background: var(--pptx-accent); outline: none; }
.pptxv-ole-edit-paragraphs, .pptxv-ole-edit-deck { display: flex; flex-direction: column; gap: 8px; }
.pptxv-ole-edit-paragraphs textarea { padding: 6px 8px; border: 1px solid var(--pptx-border); border-radius: 4px; background: var(--pptx-muted); color: inherit; resize: vertical; }
/* Touch target: matches MIN_TOUCH_TARGET_PX (44) from pptx-viewer-shared's
   render/responsive module, below MOBILE_BREAKPOINT (768). The workspace
   Comments pane's "Add Comment" button (comments-panel.ts) carries no class
   of its own; \`!important\` beats css.ts's baseline
   \`.pptxv :is(button, [role='button'])... { min-height: 24px; }\`, whose
   chained :not() pseudo-classes out-specificity a plain class selector. */
@media (max-width: 767px) {
	.pptxv-workspace-list button, .pptxv-workspace-pane header button { min-height: 44px !important; }
}
`;
