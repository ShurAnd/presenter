'use strict';var chunkPCF72CT4_cjs=require('./chunk-PCF72CT4.cjs'),chunkVV56WC6E_cjs=require('./chunk-VV56WC6E.cjs'),chunkLRW2J5GY_cjs=require('./chunk-LRW2J5GY.cjs'),chunkXCLRGHGD_cjs=require('./chunk-XCLRGHGD.cjs'),chunkQWQOQXPP_cjs=require('./chunk-QWQOQXPP.cjs'),chunkKEIQHBW3_cjs=require('./chunk-KEIQHBW3.cjs'),chunk7CETYXMR_cjs=require('./chunk-7CETYXMR.cjs'),chunkFRJYQEIV_cjs=require('./chunk-FRJYQEIV.cjs'),pptx=require('ooxml-ui/pptx'),host=require('ooxml-ui/pptx/ai/host'),textRunsStylePatch=require('ooxml-core/pptx/editor/render/text-runs-style-patch'),lucide=require('lucide'),dom=require('ooxml-ui/pptx/dom'),i18n=require('ooxml-ui/pptx/i18n');var ae={};chunkFRJYQEIV_cjs.a(ae,{DEFAULT_RIBBON_TAB:()=>ro,PptxViewer:()=>ft,RIBBON_TABS:()=>no,ViewerExportHost:()=>Lt,applyThemeVars:()=>Pt,attachKeyboardNavigation:()=>mn,attachTouchGestures:()=>un,buildViewerChrome:()=>nn,buildViewerCss:()=>yo,clampSlideIndex:()=>qe,createAccessibilityPanel:()=>ko,createAutosaveController:()=>So,createCollaborationController:()=>xt,createExportController:()=>fn,createExportLifecycle:()=>Cn,createExportProgressModal:()=>bn,createExportProgressUi:()=>vn,createFindReplacePanel:()=>qo,createIcon:()=>chunkLRW2J5GY_cjs.a,createInitialViewerState:()=>go,createInspector:()=>Xt,createMasterViewSidebar:()=>Fo,createMobileActionSheets:()=>Vo,createMobileToolbar:()=>Bo,createNotesPanel:()=>zo,createPptxViewer:()=>Aa,createPresentationController:()=>xn,createPresentationToolbar:()=>No,createPresentationTouchControls:()=>_o,createProtectedViewBanner:()=>Go,createRasterizeSlide:()=>yn,createRenderController:()=>Bn,createRibbon:()=>ao,createRibbonTabBar:()=>Xo,createRulerStrips:()=>gn,createShortcutPanel:()=>Jo,createSlidesPane:()=>co,createStateSync:()=>Un,createStore:()=>xo,createThumbnailRail:()=>Dt,createTranslator:()=>chunkQWQOQXPP_cjs.b,ensureViewerStyles:()=>qn,exportAllSlidesToSvg:()=>chunkQWQOQXPP_cjs.d,exportAllSlidesToSvgBlobs:()=>chunkQWQOQXPP_cjs.f,exportSlideToSvg:()=>chunkQWQOQXPP_cjs.c,exportSlideToSvgBlob:()=>chunkQWQOQXPP_cjs.e,getViewerCss:()=>wa,isRibbonTab:()=>Fp,loadPresentation:()=>dom.loadPresentation,makeButton:()=>ne,makeColorControl:()=>ke,makeDropdown:()=>Ld,makeNumberField:()=>ye,mountElementContextMenu:()=>dn,mountPresentationContextMenu:()=>cn,readTableCellTarget:()=>po,renderSlideThumbnail:()=>Qr,renderToCanvas:()=>yt,resolveSourceToBuffer:()=>On,resolveTableTarget:()=>ln,revokeBlobUrls:()=>dom.revokeBlobUrls,runContextMenuCommand:()=>pn,runGifExport:()=>chunkKEIQHBW3_cjs.a,runPrint:()=>chunkQWQOQXPP_cjs.g,runVideoExport:()=>chunk7CETYXMR_cjs.a});function Po(e){return {colorScheme:e.colorScheme,fontScheme:e.fontScheme,formatScheme:e.formatScheme,name:e.themeName}}function qt(e){return pptx.historyTheme(Po(e),e.slideMasters)}function La(e,t,o,n){let r=e.get(),i=pptx.restoreCrossedTheme(Po(r),o,n,t,pptx.loadedThemeName(r.themeOptions,r.slideMasters));i&&e.set({colorScheme:i.colorScheme,fontScheme:i.fontScheme,formatScheme:i.formatScheme,themeName:i.name});}function er(e){let{store:t,editor:o}=e,n=()=>t.get(),r={getSlides:()=>n().slides,getActiveSlideIndex:()=>n().currentSlide,getCanvasSize:()=>n().canvasSize,getTheme:()=>n().colorScheme||n().fontScheme?Po(n()):void 0,getHandler:()=>e.getHandler(),getDeckLoad:()=>n().deckLoad,getSections:()=>n().sections,getCustomShows:()=>n().customShows,setCustomShows:i=>o.updateCustomShows(i),getPresentationProperties:()=>n().presentationProperties,getCustomProperties:()=>n().customProperties,getCoreProperties:()=>n().coreProperties,getAppProperties:()=>n().appProperties,getViewProperties:()=>n().viewProperties,getTableStyleMap:()=>n().tableStyleMap,getTableStylesDefaultId:()=>n().tableStylesDefaultId,getTagCollections:()=>n().tagCollections,goToSlide:i=>e.goToSlide(i),selectElements(i,s){e.goToSlide(i),o.selectElements(s);},updateSlides(i){let s=i(n().slides);e.ensureEditable(),o.commitSlides(s,n().currentSlide);},applyTheme(i){e.ensureEditable(),e.applyThemeUpdates(i);},setCanvasSize:i=>o.getEditActions().updateCanvasSize(i),setSections:i=>o.updateSections(i),setPresentationProperties:i=>o.updatePresentationProperties(i),setDocumentProperties:(i,s,a)=>o.updateDocumentProperties(i,s,a),setViewProperties:i=>t.set({viewProperties:i}),setTableStyleMap:i=>o.getEditActions().updateTableStyleMap(i),setTableStylesDefaultId:i=>t.set({tableStylesDefaultId:i}),setTagCollections:i=>o.getEditActions().updateTagCollections(i),onCorePropertiesChanged:i=>e.onCorePropertiesChanged?.(i),...e.getFocusedTargets?{getFocusedTargets:()=>e.getFocusedTargets?.()??[]}:{},...e.notify?{notify:(i,s)=>e.notify?.(i,s)}:{}};return host.createPptxAiBridge(r)}function tr(e){let{store:t}=e,o=new Set,n=()=>{for(let l of o)l();},r=host.createPptxAiPanelController({getSelection:()=>{let l=t.get();return {activeSlideIndex:l.currentSlide,selectedElementIds:l.selectedElementIds,selectedElementId:l.selectedElementId}},onOpen:()=>e.requestOpen()}),i=()=>r.getSnapshot(),s=r.subscribe(n),a=t.subscribe((l,p)=>{(l.currentSlide!==p.currentSlide||l.selectedElementId!==p.selectedElementId||l.selectedElementIds!==p.selectedElementIds)&&n();});return {subscribe(l){return o.add(l),()=>o.delete(l)},getLiveTargets:()=>r.getLiveTargets(),getEffectiveTargets:()=>r.getEffectiveTargets(),isPinned:()=>host.isAiFocusPinned(i()),hasPicks:()=>i().pickTargets.length>0,pinFocus:()=>r.pinFocus(),clearPinnedFocus:()=>r.clearPinnedFocus(),isPicking:()=>i().pickMode,startPicking:()=>r.startPicking(),stopPicking:()=>r.stopPicking(),addPick:(l,p)=>r.addPick(l,p),clearPicks:()=>r.clearPicks(),getHighlights:()=>i().canvasHighlights,isAnimating:()=>i().canvasAnimating,flashToolTarget:l=>r.flashToolTarget(l),getPrefill:()=>i().prefill,askAboutSelection:()=>r.askAboutSelection(),fixElement:(l,p)=>r.fixElement(l,p),dispose(){r.dispose(),s(),a(),o.clear();}}}function ne(e,t){let o=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button",`pptxv-btn${t.className?` ${t.className}`:""}`);if(o.type="button",o.title=t.label,o.setAttribute("aria-label",t.label),t.icon?o.appendChild(chunkLRW2J5GY_cjs.a(e,t.icon)):t.text!==void 0&&(o.classList.add("pptxv-btn-text"),o.textContent=t.text),t.textLabel!==void 0){o.classList.add("pptxv-btn-pill");let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-btn-label");n.textContent=t.textLabel,o.appendChild(n);}return o.addEventListener("click",t.onClick),{btn:o,setActive(n){o.classList.toggle("is-active",n),o.setAttribute("aria-pressed",String(n));},setDisabled(n){o.disabled=n;}}}function $g(e,t){return typeof e=="string"&&/^#[0-9a-fA-F]{6}$/u.test(e)?e.toLowerCase():t}function ke(e,t,o="#000000"){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-color");n.title=t.label,n.setAttribute("aria-label",t.label);let r=e.createElement("input");return r.type="color",r.className="pptxv-color-input",r.value=o,r.setAttribute("aria-label",t.label),r.addEventListener("input",()=>t.onInput(r.value)),t.onCommit&&r.addEventListener("change",()=>t.onCommit?.(r.value)),t.onBlur&&r.addEventListener("blur",()=>t.onBlur?.(r.value)),n.appendChild(r),{el:n,setValue(i){r.value=$g(i,o);},setDisabled(i){r.disabled=i,n.classList.toggle("is-disabled",i);}}}function ye(e,t){let o=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-field"),n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-field-label");n.textContent=t.label,o.appendChild(n);let r=e.createElement("input");r.type="number",r.className="pptxv-field-input",r.setAttribute("aria-label",t.label),t.min!==void 0&&(r.min=String(t.min)),t.max!==void 0&&(r.max=String(t.max)),r.step=String(t.step??1),o.appendChild(r);let i=Number.NaN,s=()=>{let a=Number.parseFloat(r.value);!Number.isFinite(a)||a===i||(i=a,t.onCommit(a));};return r.addEventListener("change",s),r.addEventListener("keydown",a=>{a.stopPropagation(),a.key==="Enter"&&s();}),{el:o,input:r,setValue(a){let l=Math.round(a*100)/100;i=l,e.activeElement!==r&&(r.value=String(l));},setDisabled(a){r.disabled=a;}}}function Oa(e,t,o){let n=host.changeGhostStyle(e,t,o);return {position:n.position,left:`${n.left}px`,top:`${n.top}px`,width:`${n.width}px`,height:`${n.height}px`,opacity:String(n.opacity),transform:n.transform,transition:n.transition,"box-shadow":n.boxShadow,border:n.border,"border-radius":n.borderRadius,"pointer-events":n.pointerEvents,"z-index":String(n.zIndex)}}function Xg(e,t,o){let n=t.changes.filter(i=>i.slideIndex===o);if(n.length===0)return null;let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ai-change-layer");r.setAttribute("data-export-ignore","true");for(let i of n){let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ai-change-ghost",Oa(i,"start",t.config));s.setAttribute("data-ai-change",i.kind),s.setAttribute("data-export-ignore","true"),r.appendChild(s);}return r}function Zg(e,t,o){let n=t.changes.filter(i=>i.slideIndex===o),r=e.children;for(let i=0;i<r.length&&i<n.length;i+=1){let s=r[i],a=Oa(n[i],"end",t.config);for(let[l,p]of Object.entries(a))s.style.setProperty(l,String(p));}}function Ha(e){let{doc:t,store:o,animator:n}=e,r=null,i=null,s=n.current(),a=0,l=0,p=()=>{a&&(cancelAnimationFrame(a),a=0),l&&(cancelAnimationFrame(l),l=0);},d=x=>{s&&((!i||!i.isConnected)&&(i=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"style","pptxv-ai-change-css"),(x??t.head).appendChild(i)),i.textContent=host.aiChangeAnimationCss(s.config));},u=()=>{if(p(),r?.remove(),r=null,!s)return;let x=e.getStageRoot();if(!x)return;d(x.parentElement);let f=o.get().currentSlide,h=Xg(t,s,f);if(!h)return;x.appendChild(h),r=h;let v=s;a=requestAnimationFrame(()=>{l=requestAnimationFrame(()=>{r&&Zg(r,v,f);});});},m=o.subscribe(u),g=n.subscribe(x=>{s=x,x&&e.goToSlide(x.slideIndex),u();});return u(),{destroy(){p(),m(),g(),r?.remove(),r=null,i?.remove(),i=null;}}}function Ne(e){pptx.registerPptxWebControls();let t=e.doc.createElement("pptx-ui-context-menu");return t.state=e.state,t.addEventListener("menu-request",o=>e.onRequest(o.detail.id)),t.addEventListener("menu-close",()=>e.onClose()),e.parent.appendChild(t),{element:t,close:()=>t.remove()}}function Fa(e){let{doc:t,t:o,store:n,controller:r,viewport:i}=e,s=null,a=()=>{s?.close(),s=null;},l=d=>{let u=n.get().currentSlide,m=n.get().slides[u]?.elements.find(g=>g.id===d)??null;return n.set({selectedElementId:d,selectedElementIds:[d]}),m},p=d=>{let u=n.get();if(u.editable&&!u.presenting)return;let m=pptx.resolveTopLevelElementId(d.target,e.getStageRoot());if(!m)return;d.preventDefault(),a();let g=l(m),x=n.get().currentSlide,f={ask:()=>r.askAboutSelection(),fix:()=>r.fixElement(g,x)};s=Ne({doc:t,parent:t.body,state:{x:d.clientX,y:d.clientY,label:o("pptx.contextMenu.ariaLabel"),markers:["data-pptx-ai-context-menu"],items:[{id:"ask",label:o("pptx.ai.askAboutElement")},{id:"fix",label:o("pptx.ai.fixElement")}]},onRequest:h=>{a(),f[h]?.();},onClose:a});};return i.addEventListener("contextmenu",p),{destroy(){i.removeEventListener("contextmenu",p),a();}}}function Va(e){let{doc:t,store:o,controller:n}=e,r=null,i=()=>{r?.remove(),r=null;let l=e.getStageRoot();if(!l)return;n.isAnimating()?l.setAttribute("data-pptx-ai-active","true"):l.removeAttribute("data-pptx-ai-active");let p=o.get(),d=n.getHighlights().filter(x=>x.slideIndex===p.currentSlide);if(d.length===0)return;let u=p.slides[p.currentSlide]?.elements??[],m=new Map(u.map(x=>[x.id,x])),g=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"div","pptxv-ai-hl-layer");for(let x of d){let f=m.get(x.elementId);if(!f)continue;let h=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"div",`pptxv-ai-hl pptxv-ai-hl-${x.variant}`,{left:`${f.x-3}px`,top:`${f.y-3}px`,width:`${f.width+6}px`,height:`${f.height+6}px`});g.appendChild(h);}l.appendChild(g),r=g;},s=o.subscribe(i),a=n.subscribe(i);return i(),{destroy(){s(),a(),r?.remove(),r=null,e.getStageRoot()?.removeAttribute("data-pptx-ai-active");}}}function Ba(e){let{viewport:t,store:o,controller:n}=e,r=i=>{if(!n.isPicking()||i.button!==0)return;let s=pptx.resolveTopLevelElementId(i.target,e.getStageRoot());s&&(i.preventDefault(),i.stopImmediatePropagation(),n.addPick(o.get().currentSlide,s));};return t.addEventListener("pointerdown",r,true),{destroy(){t.removeEventListener("pointerdown",r,true);}}}function Jg(e){return e.stageWrap.querySelector(".pptxv-stage")}function or(e){let{doc:t,chrome:o,t:n,controller:r}=e,i=()=>Jg(o),s=[],a=(v,S)=>{let y=ne(t,{label:n("pptx.toolbar.toggleAiAssistant"),icon:"sparkles",className:S,onClick:()=>{h(!x);}});y.btn.setAttribute("aria-expanded","false"),v.localName==="pptx-ui-title-bar"&&(y.btn.slot="account"),v.appendChild(y.btn),s.push(y);};a(o.titleBar?.el??o.root,o.titleBar?"pptxv-titlebar-btn pptxv-ai-toggle":"pptxv-ai-toggle-floating"),o.mobileToolbar&&a(o.mobileToolbar.aiHost,"pptxv-mobile-toolbar-btn pptxv-ai-toggle");let l=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"aside","pptxv-ai-panel");l.setAttribute("data-pptx-ai-panel",""),l.setAttribute("aria-label",n("pptx.ai.title")),l.hidden=true,(o.viewport.parentElement??o.root).appendChild(l);let p=Va({doc:t,store:e.store,controller:r,getStageRoot:i}),d=Ba({viewport:o.viewport,store:e.store,controller:r,getStageRoot:i}),u=Fa({doc:t,t:n,store:e.store,controller:r,viewport:o.viewport,getStageRoot:i}),m=null,g=null,x=false,f=false,h=async v=>{x=v,l.hidden=!x;for(let S of s)S.setActive(x),S.btn.setAttribute("aria-expanded",String(x));if(!(!x||m||f)){f=true,l.classList.add("is-loading");try{let{createAiPanel:S}=await(e.loadPanel?e.loadPanel():import('./ai-panel-SXVNV3LN.cjs'));m=await S({host:l,doc:t,t:n,bridge:e.bridge,config:e.config,controller:r,goToSlide:e.goToSlide,onClose:()=>{h(!1);},subscribeDeckLoad:y=>e.store.subscribe((b,C)=>{b.deckLoad!==C.deckLoad&&y();})}),m.changeAnimator&&(g=Ha({doc:t,store:e.store,animator:m.changeAnimator,getStageRoot:i,goToSlide:e.goToSlide}));}finally{f=false,l.classList.remove("is-loading");}}};return {open(){h(true);},destroy(){g?.destroy(),g=null,m?.destroy(),m=null,u.destroy(),d.destroy(),p.destroy(),r.dispose();for(let v of s)v.btn.remove();l.remove();}}}function Ao(e){return new Proxy({},{get:za(e)})}function za(e){let t=new Map;return (o,n)=>{if(typeof n!="string")return;let r=t.get(n);return r||(r=ef(e,n),t.set(n,r)),r}}function ef(e,t){let o=()=>e();return new Proxy((()=>{}),{apply:(n,r,i)=>o()[t].apply(o(),i),get:za(()=>o()[t])})}var rf={providers:[],locale:void 0,open:()=>{}};function Na(e){let t={nav:{prev:()=>e.prev(),next:()=>e.next(),zoomIn:()=>e.zoomIn(),zoomOut:()=>e.zoomOut(),zoomToFit:()=>e.zoomToFit(),viewZoom:e.viewZoom,togglePresentation:()=>e.togglePresentation(),normalView:()=>e.returnToNormalView(),toggleNotes:()=>e.toggleNotes(),openAccessibility:()=>e.openAccessibility(),openSettings:n=>e.openSettings(n),getCustomization:e.getCustomization,openHeaderFooter:()=>e.openHeaderFooter(),openCompare:()=>e.openCompare(),openSelectionPane:()=>e.openSelectionPane(),openSlideSorter:()=>e.openSlideSorter(),openReadingView:()=>e.openReadingView(),openOutlineView:()=>e.openOutlineView(),openComments:n=>e.openComments(n),reviewComments:{slides:()=>e.getSlides?.()??[],currentSlide:()=>e.getCurrentSlide?.()??0,goToSlide:n=>e.goToSlide(n),ensureCommentsOpen:()=>{document.querySelector("[data-comment-id]")||e.openComments();},applyComments:n=>e.getEditActions().comments.applyChanges(n)},openHyperlink:()=>e.openHyperlink(),toggleTemplateEditing:()=>e.toggleTemplateEditing(),toggleMasterView:()=>e.toggleMasterNavigation(),toggleInspector:()=>e.toggleInspector(),...e.formatPane?{requestFormatPane:n=>e.formatPane?.requestFormatPane(n,{focus:true})}:{},getRibbonDisplay:()=>e.getRibbonDisplay(),clearSelection:()=>e.clearSelection(),toggleViewOption:n=>e.getEditActions().toggleViewOption(n),addGuide:n=>e.getEditActions().addGuide(n),activateEyedropper:()=>e.getEditActions().activateEyedropper(),toggleSpellCheck:()=>e.getEditActions().toggleSpellCheck()},primary:{undo:()=>e.undo(),redo:()=>e.redo(),save:()=>e.save()},file:{openFile:()=>e.openFile(),openRecentFile:n=>e.openRecentFile(n),createPresentation:n=>e.createPresentation(n),getCloudFiles:()=>e.getCloudFiles?.()??rf,openSettings:()=>e.openSettings("general"),getCustomization:e.getCustomization,getRegionSet:e.getRegionSet,openShare:()=>e.openShare(),openDocumentProperties:()=>e.openDocumentProperties(),openFontEmbedding:()=>e.openFontEmbedding(),openDigitalSignatures:()=>e.openDigitalSignatures(),openPasswordProtection:()=>e.openPasswordProtection(),openVersionHistory:()=>e.openVersionHistory(),getRecentPresentationsCount:()=>e.getRecentPresentationsCount(),getStorage:()=>e.getStorage?.(),save:()=>e.save(),saveAsPptx:()=>{e.downloadAs("pptx");},saveAsPpsx:()=>{e.downloadAs("ppsx");},saveAsPptm:()=>{e.downloadAs("pptm");},saveAsPpt:()=>{e.downloadAs("ppt");},exportPng:()=>{e.exportSlidePng();},copySlideAsImage:()=>{e.copySlideAsImage();},exportPdf:()=>{e.exportPdf();},exportGif:()=>{e.exportGif();},exportVideo:()=>{e.exportVideo();},exportJson:()=>e.exportJson(),print:()=>{e.print();}},slideShow:{startFromBeginning:()=>e.startPresentationFromBeginning(),startFromCurrent:()=>e.startPresentationFromCurrent(),openPresenterView:()=>e.openPresenterView(),openBroadcast:()=>e.openBroadcast(),openSetUp:()=>e.openSetUpSlideShow(),toggleHideSlide:()=>e.toggleHideCurrentSlide(),startRehearsal:()=>e.startRehearsal(),openCustomShows:()=>e.openCustomShows(),toggleSubtitles:()=>e.toggleSubtitles(),openSubtitleSettings:()=>e.openSetUpSlideShow(),subtitleOptionsStore:e.subtitleOptionsStore,showOptions:()=>e.presentationProperties(),updateShowOptions:n=>e.getEditActions().updatePresentationSettings(n)},edit:Ao(()=>e.getEditActions()),insert:{insert:(n,r,i)=>e.getEditActions().insert(n,r,i),getGraphicTarget:e.getGraphicTarget,insertImage:()=>e.getEditActions().insertImage(),insertMedia:()=>e.getEditActions().insertMedia(),insertChart:(n,r)=>e.getEditActions().insertChart(n,r),insertSmartArt:(n,r)=>e.getEditActions().insertSmartArt(n,r),insertEquation:n=>e.getEditActions().insertEquation(n),insertActionButton:n=>e.getEditActions().insertActionButton(n),insertField:(n,r)=>e.getEditActions().insertField(n,r),addSlide:()=>e.getEditActions().addSlide(),insertSlideFromLayout:(n,r)=>e.getEditActions().insertSlideFromLayout(n,r),armFreeformTool:n=>e.armFreeformTool?.(n),visibleDrawingTools:()=>pptx.FREEFORM_TOOL_IDS.filter(n=>pptx.isDrawingToolVisible(e.getCustomization?.()??pptx.EMPTY_RESOLVED_CUSTOMIZATION,n))},findReplace:Ao(()=>e.getFindReplaceActions()),design:{applyPresentationTheme:n=>e.applyPresentationTheme(n),applyThemeEdit:n=>e.getEditActions().applyThemeEdit(n)},transitions:{readDraft:()=>e.readTransitionDraft(),applyDraft:(n,r)=>e.getEditActions().applyTransitionDraft(n,r),readTransition:()=>e.readTransition(),applyChange:n=>e.getEditActions().applyTransitionChange(n)},draw:{setTool:n=>e.setDrawTool(n),setColor:(n,r)=>e.setDrawColor(n,r),setWidth:n=>e.setDrawWidth(n)}},o={...e.formatPane?{formatPane:e.formatPane}:{},selectElement:n=>e.selectElement(n),openDocumentProperties:()=>e.openDocumentProperties(),getChartFollowDataPoint:()=>e.getChartFollowDataPoint(),updatePresentationSettings:n=>e.getEditActions().updatePresentationSettings(n),applyThemeByPath:(n,r)=>e.getEditActions().applyThemeByPath(n,r),applyThemeEdit:n=>e.getEditActions().applyThemeEdit(n),updateTagCollections:n=>e.getEditActions().updateTagCollections(n),updateActiveSlide:n=>e.getEditActions().updateActiveSlide(n),getTableStyleMap:()=>e.getTableStyleMap(),getThemeColorMap:()=>e.getThemeColorMap(),updateTableStyleMap:n=>e.getEditActions().updateTableStyleMap(n),deleteTableStyle:n=>e.getEditActions().deleteTableStyle(n),setTemplateBackground:(n,r)=>e.getEditActions().setTemplateBackground(n,r),getTemplateBackgroundColor:n=>e.getEditActions().getTemplateBackgroundColor(n),updateCanvasSize:n=>e.getEditActions().updateCanvasSize(n),updateSlideSize:n=>e.getEditActions().updateSlideSize(n),applySlideSizeRescale:(n,r)=>e.getEditActions().applySlideSizeRescale(n,r),commentsPanel:()=>e.getEditActions().comments.panel,addComment:(n,r)=>{e.getEditActions().comments.addComment(n,void 0,r);},addCommentReply:(n,r,i)=>{e.getEditActions().comments.addCommentReply(n,r,i);},editComment:(n,r)=>e.getEditActions().comments.editComment(n,r),deleteComment:n=>e.getEditActions().comments.deleteComment(n),toggleCommentResolved:n=>e.getEditActions().comments.toggleCommentResolved(n),setAnimationEffect:(n,r)=>e.getEditActions().setAnimationEffect(n,r),applyMotionPath:n=>e.getEditActions().applyMotionPath(n),setAnimationTiming:(n,r)=>e.getEditActions().setAnimationTiming(n,r),setAnimationSound:(n,r)=>e.getEditActions().setAnimationSound(n,r),setAnimationStockSound:(n,r)=>e.getEditActions().setAnimationStockSound(n,r),reorderAnimation:(n,r)=>e.getEditActions().reorderAnimation(n,r),moveAnimation:(n,r)=>e.getEditActions().moveAnimation(n,r),setGeometry:n=>e.getEditActions().setGeometry(n),toggleElementLock:()=>e.getEditActions().toggleElementLock(),setShapeFill:(n,r,i)=>e.getEditActions().setShapeFill(n,r,i),setShapeStroke:(n,r,i)=>e.getEditActions().setShapeStroke(n,r,i),setShapeStrokeWidth:n=>e.getEditActions().setShapeStrokeWidth(n),setShapeStyle:n=>e.getEditActions().setShapeStyle(n),liveColor:(n,r,i)=>e.getEditActions().liveColor(n,r,i),previewShapeStyle:(n,r)=>e.getEditActions().previewShapeStyle(n,r),shapeStyleOf:n=>e.getEditActions().shapeStyleOf(n),setShapeType:n=>e.getEditActions().setShapeType(n),pushRecentColor:n=>e.getEditActions().pushRecentColor(n),setTextVerticalAlign:n=>e.getEditActions().setTextVerticalAlign(n),setTextWrap:n=>e.getEditActions().setTextWrap(n),setAutoFitMode:n=>e.getEditActions().setAutoFitMode(n),setTextStyle:(n,r)=>e.getEditActions().setTextStyle(n,r),setStrokeOpacity:n=>e.getEditActions().setStrokeOpacity(n),patchSelectedElement:n=>e.getEditActions().patchSelectedElement(n),setImageEffects:n=>e.getEditActions().setImageEffects(n),replaceImage:()=>{e.getEditActions().replaceSelectedImage();},resetImage:()=>e.getEditActions().resetSelectedImage(),resetCrop:()=>e.getEditActions().resetSelectedCrop(),setElementAction:(n,r)=>e.getEditActions().setElementAction(n,r),setOleContent:n=>e.getEditActions().setOleContent(n),getDialogRegions:()=>e.getRegionSet?.(),setChartData:n=>e.getEditActions().setChartData(n),setMediaProperties:n=>e.getEditActions().setMediaProperties(n),setTableOptions:(n,r)=>e.getEditActions().setTableOptions(n,r),setTableData:(n,r)=>e.getEditActions().setTableData(n,r),setTableCellStyle:(n,r,i)=>e.getEditActions().setTableCellStyle(n,r,i),setTableCellStyles:(n,r)=>e.getEditActions().setTableCellStyles(n,r),mutateTableStructure:(n,r)=>e.getEditActions().mutateTableStructure(n,r),setTableColumnWidth:(n,r)=>e.getEditActions().setTableColumnWidth(n,r),setTableRowHeight:(n,r)=>e.getEditActions().setTableRowHeight(n,r),mergeTableCells:n=>e.getEditActions().mergeTableCells(n),splitTableCell:n=>e.getEditActions().splitTableCell(n),replaceSmartArtData:n=>e.getEditActions().replaceSmartArtData(n),setSmartArtLayout:n=>e.getEditActions().setSmartArtLayout(n),setSmartArtColorScheme:n=>e.getEditActions().setSmartArtColorScheme(n)};return {ribbonHandlers:t,inspectorHandlers:o,onSelectSlide:n=>e.goToSlide(n),onToggleNotes:()=>e.toggleNotes(),onCommitNotes:(n,r)=>e.commitNotes(n,r)}}function Ua(e){return {showTitleBar:pptx.isPanelVisible(e,"titleBar"),showStatusBar:pptx.isPanelVisible(e,"statusBar"),showNotes:pptx.isPanelVisible(e,"notes")}}function qa(e,t){let o=e.visible&&pptx.isPanelVisible(t,"quickAccessToolbar"),n=pptx.isDialogAvailable(t,"print")?e.commandIds:e.commandIds.filter(r=>r!=="print");return {...e,visible:o,commandIds:n}}function Wa(e){let t=pptx.createCustomizationController(e.customization);t.setAllowExternalContent(e.allowExternalContent),t.setGoogleFonts(e.googleFonts);let o=null,n=e,r=e.showToolbar,i=null,s=()=>{let l=t.getResolved();return o!==l&&(o=l,n={...e,...r===void 0?{}:{showToolbar:r},hiddenActions:pptx.resolveEffectiveHiddenActions(l,e.hiddenActions),showThumbnails:pptx.resolveViewerRootOptions(e).showThumbnails&&pptx.isPanelVisible(l,"slidesPane"),showInspector:(e.showInspector??true)&&pptx.isPanelVisible(l,"inspector")}),n},a=l=>{let p=t.getResolved();l.setConstraints({locked:p.lockedSettings,defaults:p.defaultSettings});};return {controller:t,getResolved:()=>t.getResolved(),getChromeOptions:s,setShowToolbar(l){return (r??pptx.resolveViewerRootOptions(e).showToolbar)===l?false:(r=l,o=null,true)},isAiEnabled:()=>e.ai!==void 0&&pptx.isFeatureEnabled(t.getResolved(),"ai"),isDialogAvailable:l=>pptx.isDialogAvailable(t.getResolved(),l),bind(l,p){i?.(),a(l),i=t.subscribe(()=>{a(l),p();});},destroy(){i?.(),i=null;}}}function $a(e){return {goToSlide:t=>e.goToSlide(t),move:t=>t>0?e.next():e.prev(),endShow:()=>e.exitPresentation(),confirmUrl:t=>e.confirmExternalHyperlink?.(t)??true,lastViewed:()=>{let t=e.getPreviousPresentedSlide();t!==null&&e.goToSlide(t);},customShow:(t,o)=>e.customShowRunner.customShow(t,o),openFile:t=>{pptx.safeOpenUrl(t);},openPresentation:t=>{pptx.safeOpenUrl(t);},playMedia:t=>{pptx.toggleStageElementMedia(e.getStageRoot(),t);},oleVerb:(t,o)=>{let n=pptx.resolveOleVerbTarget(e.getCurrentSlide(),o,t);n&&pptx.openOrDownloadPayload(n.url,n.fileName??"download",n.action==="download");},runProgram:t=>{e.addRunProgramNotice(pptx.buildRunProgramNotice(t));}}}function nr(e){return e.presenting&&e.animationBuildsComplete&&!pptx.isClickAdvanceAllowed(e.currentSlide)}function Ya(e){return ff(e.target,e.currentSlide),pptx.handlePresentationStageClick(e.target,e.currentSlide,{slideCount:e.slideCount},e.runner)!=="advance"?false:!nr(e)}function ff(e,t){let o=pptx.findHighlightClickTarget(e,t);if(!o?.descriptor.click)return;let{element:n}=o,{style:r,clearStyle:i,durationMs:s}=o.descriptor.click;pptx.applyHighlightClickStyle(n,r),!(typeof setTimeout>"u")&&setTimeout(()=>{pptx.applyHighlightClickStyle(n,i);},s);}function vf(e){if(!(!e.presenting||e.endOfShow))return pptx.resolveAutoAdvanceDelayMs(e.slides[e.currentSlide],{useTimings:e.presentationProperties.advanceMode!=="manual"})}function Xa(e){let t=e.setTimer??((d,u)=>setTimeout(d,u)),o=e.clearTimer??(d=>clearTimeout(d)),n,r=()=>{n!==void 0&&(o(n),n=void 0);},i=(d=false)=>{r();let u=e.getState(),m=vf(u);if(m===void 0)return;let g=m+(d?pptx.resolveTransitionDurationMs(u.slides[u.currentSlide]?.transition):0);n=t(()=>{n=void 0;let x=e.getState().currentSlide;e.next(),e.getState().currentSlide===x&&i();},g);},s=()=>{let d=e.getState();return [d.presenting,d.endOfShow,d.currentSlide,d.presentationProperties.advanceMode??"",d.slides[d.currentSlide]?.transition?.advanceAfterMs??""].join("|")},a="",l=()=>{let d=s();d!==a&&(a=d,i(true));},p=e.subscribe(l);return l(),{cancel:r,rearm:()=>i(),detach:()=>{r(),p();}}}function Qa(e){let t,o=false,n=()=>{let i=e.getPresenting();if(i!==o){if(o=i,i){t=pptx.attachPresentationVisibilityPause({root:e.root,onHidden:e.cancelAutoAdvance,onVisible:e.rearmAutoAdvance});return}t?.(),t=void 0,pptx.stopAllPersistentAudio();}},r=e.subscribe(n);return n(),()=>{r(),t?.(),t=void 0,o&&(o=false,pptx.stopAllPersistentAudio());}}function Ja(e,t){let o=null,n=e.subscribe((r,i)=>{if(r.endOfShow&&!i.endOfShow&&o){let s=o;o=null,e.set({activeCustomShowId:s.showId,endOfShow:false}),t(s.index);return}i.presenting&&!r.presenting&&(o=null);});return {customShow(r,i){let s=e.get(),a=s.customShows.find(u=>u.id===r);if(!a)return;i&&(o={index:s.currentSlide,showId:s.activeCustomShowId});let l=pptx.resolveAuthoredSlideRange(s.presentationProperties,s.slides.length),p=pptx.resolveShowSlideIndexes(s.slides,a,l);e.set({activeCustomShowId:r});let d=pptx.firstShowSlideIndex(p);d!==void 0&&t(d);},dispose:n}}function Pt(e,t,o){for(let r of o)e.style.removeProperty(r);let n=pptx.themeToCssVars(t);for(let[r,i]of Object.entries(n))e.style.setProperty(r,i);return Object.keys(n)}var Tf={bold:false,italic:false,underline:false,strikethrough:false};function es(e,t){let o=t.edit(),n=t.ribbon();({"format.bold":()=>o.patchSelectedTextStyle({bold:true}),"format.italic":()=>o.patchSelectedTextStyle({italic:true}),"format.underline":()=>o.patchSelectedTextStyle({underline:true}),"format.alignLeft":()=>o.patchSelectedTextStyle({align:"left"}),"format.alignCenter":()=>o.patchSelectedTextStyle({align:"center"}),"format.alignRight":()=>o.patchSelectedTextStyle({align:"right"}),"format.clear":()=>o.patchSelectedTextStyle(Tf),"insert.textBox":()=>o.insert("text"),"insert.shape":()=>o.insert("shape"),"insert.image":()=>{o.insertImage();},"insert.media":()=>{o.insertMedia();},"insert.table":()=>o.insert("table"),"insert.chart":()=>o.insertChart(),"insert.smartArt":()=>n?.openSmartArtDialog(),"insert.equation":()=>n?.toggleEquationPanel(),"insert.link":()=>t.openHyperlink(),"view.toggleGrid":()=>o.toggleViewOption("showGrid"),"view.toggleRulers":()=>o.toggleViewOption("showRulers"),"view.slideSorter":()=>t.openSlideSorter(),"view.zoomToFit":()=>t.zoomToFit(),"slideShow.fromBeginning":()=>t.startPresentationFromBeginning(),"slideShow.presenterView":()=>t.togglePresenterView?.(),"design.browseThemes":()=>n?.toggleThemeGallery(),"design.slideSize":()=>n?.openSlideSize(),"arrange.bringToFront":()=>o.bringToFront(),"arrange.sendToBack":()=>o.sendToBack(),"arrange.duplicate":()=>o.duplicateSelected(),"review.spelling":()=>o.toggleSpellCheck(),"review.accessibility":()=>t.openAccessibility()})[e]?.();}function ko(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-accessibility-panel");n.hidden=true,n.setAttribute("role","dialog"),n.setAttribute("aria-modal","false"),n.setAttribute("aria-label",t("pptx.accessibility.title"));let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-accessibility-header"),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h2","pptxv-accessibility-title");i.textContent=t("pptx.accessibility.title");let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-accessibility-close");s.type="button",s.textContent=t("pptx.accessibility.close"),s.setAttribute("aria-label",t("pptx.accessibility.closePanel")),r.append(i,s),n.appendChild(r);let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-accessibility-summary");n.appendChild(a);let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-accessibility-list");l.setAttribute("role","list"),l.setAttribute("aria-label",t("pptx.accessibility.issuesList")),n.appendChild(l);let p=()=>{n.hidden=true;};s.addEventListener("click",p);let d=u=>{let m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section",`pptxv-accessibility-group is-${u.severity}`),g=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h3","pptxv-accessibility-group-title");g.textContent=`${u.label} (${u.issues.length})`,m.appendChild(g);for(let[x,f]of u.issues.entries()){let h=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-accessibility-issue");h.type="button",h.setAttribute("role","listitem"),h.dataset.issueKey=pptx.issueTrackKey(f,x);let v=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"strong","pptxv-accessibility-issue-type");v.textContent=pptx.issueTypeLabel(f.type,b=>t(b));let S=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-accessibility-issue-message");S.textContent=f.message;let y=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-accessibility-issue-slide");y.textContent=t("pptx.notes.slideN",{n:f.slideIndex+1}),h.append(v,S,y),h.addEventListener("click",()=>o(f.slideIndex)),m.appendChild(h);}l.appendChild(m);};return {el:n,open(u){if(l.replaceChildren(),a.textContent=t("pptx.accessibility.issueCount",{count:u.length}),u.length===0){let m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-accessibility-empty");m.textContent=t("pptx.accessibility.noIssuesFound"),l.appendChild(m);}else for(let m of pptx.groupIssuesBySeverity(u,g=>t(g)))d(m);n.hidden=false,s.focus();},close:p}}function ts(e,t,o,n){pptx.registerPptxWebControls();let r=e.createElement("pptx-ui-compat-toasts"),i=[],s=0,a=0,l=()=>{r.state={toasts:i,rightInset:s,bottomInset:a,translate:t};};return r.addEventListener("compat-toasts-request",p=>{let d=p.detail;d.id==="dismissAll"?n():o(d.toastId);}),l(),{el:r,setBottomInset(p){a=p,l();},update(p,d=0){i=p,s=d,l();}}}function Wt(e,t,o,n){let r=e.createComment("external-content-bar"),i=null;return {anchor:r,update(s){if(!s){i?.remove(),i=null;return}i||(pptx.registerPptxWebControls(),i=e.createElement("pptx-ui-external-content-bar"),i.addEventListener("external-content-request",a=>pptx.dispatchExternalContentBarIntent(a,{enable:o,close:n})),i.state={translate:t},r.after(i));}}}function re(e){return e.createElement("pptx-ui-select")}function le(e){return e.createElement("pptx-ui-checkbox")}function Kt(e,t){let o=e.createElement("pptx-ui-radio");return o.name=t,o}function We(e,t){let o=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-field pptxv-field-select"),n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-field-label");n.textContent=t.label,o.appendChild(n);let r=re(e);r.className="pptxv-field-select-input",r.setAttribute("aria-label",t.label);let i=s=>{let a=[...r.querySelectorAll("option")];a.length===s.length&&a.every((l,p)=>{let d=s[p];return d&&l.value===d.value&&l.textContent===d.label})||r.replaceChildren(...s.map(({value:l,label:p})=>{let d=e.createElement("option");return d.value=l,d.textContent=p,d}));};return i(t.options),r.addEventListener("change",()=>t.onChange(r.value)),o.appendChild(r),{el:o,setOptions:i,setValue(s){r.value=s;},setDisabled(s){r.disabled=s;}}}function Oe(e,t){let o=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-field pptxv-field-checkbox"),n=le(e);n.setAttribute("aria-label",t.label),n.addEventListener("change",()=>t.onChange(n.checked));let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-field-label");return r.textContent=t.label,o.append(n,r),{el:o,setValue(i){n.checked=i;},setDisabled(i){n.disabled=i;}}}function os(e,t){let o=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-field pptxv-field-range"),n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-field-label");n.textContent=t.label,o.appendChild(n);let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-field-range-row"),i=e.createElement("input");i.type="range",i.min=String(t.min),i.max=String(t.max),i.step=String(t.step??1),i.setAttribute("aria-label",t.label);let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-field-range-readout"),a=t.formatValue??(p=>String(p)),l=()=>{s.textContent=a(Number.parseFloat(i.value));};return i.addEventListener("input",()=>{l(),t.onInput?.(Number.parseFloat(i.value));}),i.addEventListener("change",()=>t.onCommit(Number.parseFloat(i.value))),r.append(i,s),o.appendChild(r),{el:o,setValue(p){e.activeElement!==i&&(i.value=String(p),l());},setDisabled(p){i.disabled=p;}}}function ns(e,t){let o=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-field pptxv-field-text"),n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-field-label");n.textContent=t.label;let r;if(t.multiline){let i=e.createElement("textarea");i.rows=2,r=i;}else {let i=e.createElement("input");i.type="text",r=i;}return r.className="pptxv-field-input",r.setAttribute("aria-label",t.label),t.placeholder&&(r.placeholder=t.placeholder),r.addEventListener("keydown",i=>i.stopPropagation()),r.addEventListener("input",()=>t.onInput(r.value)),o.append(n,r),{el:o,setValue(i){e.activeElement!==r&&(r.value=i);},setDisabled(i){r.disabled=i;}}}var is=e=>`${e.on}|${e.label??e.labelKey??""}|${e.fields.map(t=>t.options?`${t.id}:${t.options.map(o=>`${o.value}=${o.label??""}`).join(";")}`:t.id).join(",")}`;function as(e,t){if(!t)return;(e.querySelector("input, textarea, select, pptx-ui-select, pptx-ui-checkbox")??e).setAttribute("data-testid",t);}function oe(e,t,o){let n=x=>typeof o.sections=="function"?o.sections(x):o.sections,r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-fields"),i=new Map,s,a="",l=x=>{x!==void 0&&o.onPatch(x);},p=(x,f,h)=>l(pptx.inspectorFieldPatch(n(s),x,f,s,h)),d=pptx.createInspectorColorFields({sections:()=>n(s),target:()=>s,targetKey:()=>a,lookup:x=>o.lookup?.(x),preview:(x,f)=>o.onPreview?.(x,f),commit:x=>o.onPatch(x),remember:x=>o.onColorCommit?.(x)}),u=(x,f)=>{let h=t(f.labelKey),v;if(f.control==="gallery")v=m(x,f,h);else if(f.control==="checkbox"){let S=Oe(e,{label:h,onChange:y=>p(x,f.id,y)});v={...S,setValue:y=>S.setValue(y===true)};}else if(f.control==="select"){let S=We(e,{label:h,options:(f.options??[]).map(y=>({value:y.value,label:pptx.inspectorOptionLabel(y,t)})),onChange:y=>p(x,f.id,y)});v={...S,setValue:y=>S.setValue(String(y))};}else if(f.control==="color"){let S=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-row"),y=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-inspector-row-label");y.textContent=h;let b=d(x,f.id),C=ke(e,{label:h,onInput:E=>b.input(E),onCommit:E=>b.change(E),onBlur:E=>b.blur(E)},String(f.value));S.append(y,C.el),v={el:S,setValue:E=>C.setValue(String(E)),setDisabled:C.setDisabled};}else if(f.control==="text"||f.control==="textarea"){let S=ns(e,{label:h,multiline:f.control==="textarea",...f.placeholderKey?{placeholder:t(f.placeholderKey)}:{},onInput:y=>p(x,f.id,y)});v={...S,setValue:y=>S.setValue(String(y))};}else if(f.control==="range"){let S=os(e,{label:h,min:f.min??0,max:f.max??100,...f.step!==void 0?{step:f.step}:{},formatValue:y=>`${Math.round(y)}${f.unit??""}`,onCommit:y=>p(x,f.id,y)});v={...S,setValue:y=>S.setValue(Number(y))};}else {let S=ye(e,{label:h,...f.min!==void 0?{min:f.min}:{},...f.max!==void 0?{max:f.max}:{},...f.step!==void 0?{step:f.step}:{},onCommit:y=>p(x,f.id,y)});v={...S,setValue:y=>S.setValue(Number(y))};}return v.el.classList.toggle("pptxv-inspector-fields-wide",f.wide),f.control!=="gallery"&&as(v.el,f.testId),v},m=(x,f,h)=>{let v=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-gallery");v.setAttribute("role","group"),v.setAttribute("aria-label",h);let S=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-inspector-row-label");S.textContent=h;let y=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-gallery-grid");f.testId&&y.setAttribute("data-testid",f.testId);let b=(f.options??[]).map(E=>{let w=pptx.inspectorOptionLabel(E,t),T=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-inspector-gallery-item");T.type="button",T.title=w,T.setAttribute("aria-label",w),T.dataset.value=E.value;let A=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-inspector-gallery-preview");E.previewFilter&&(A.style.filter=E.previewFilter);let P=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-inspector-gallery-caption");return P.textContent=w,T.append(A,P),T.addEventListener("click",()=>p(x,f.id,E.value)),y.appendChild(T),{button:T,preview:A,value:E.value}});v.append(S,y);let C=E=>{for(let{preview:w}of b)w.style.backgroundImage=E?`url("${E.replace(/"/g,"%22")}")`:"";};return C(f.previewImage),{el:v,setValue:E=>{for(let{button:w,value:T}of b){let A=T===String(E);w.classList.toggle("is-active",A),w.setAttribute("aria-pressed",String(A));}},setDisabled:E=>{for(let{button:w}of b)w.disabled=E;},setPreview:C}},g=x=>{let f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div",o.sectionClassName??"pptxv-inspector-fields-section");f.dataset.section=x.id;let h={el:f,signature:is(x),fields:new Map};if(x.toggleable){let v=Oe(e,{label:x.label??t(x.labelKey??""),onChange:S=>l(pptx.inspectorTogglePatch(n(s),x.id,s,S))});v.el.classList.add("pptxv-inspector-fields-toggle"),as(v.el,x.toggleTestId),f.appendChild(v.el),h.toggle=v;}else if(x.label||x.labelKey){let v=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-fields-title");v.textContent=x.label??t(x.labelKey??""),f.appendChild(v);}for(let v of x.fields){let S=u(x.id,v);h.fields.set(v.id,S),f.appendChild(S.el);}return h};return {el:r,update(x,f=false,h=""){s=x,a=h,pptx.resolveInspectorSections(n(x),x).forEach((S,y)=>{let b=i.get(S.id);if(!b||b.signature!==is(S)){let C=g(S);b?b.el.replaceWith(C.el):r.insertBefore(C.el,r.children[y]??null),i.set(S.id,C),b=C;}b.toggle?.setValue(S.on),b.toggle?.setDisabled(f);for(let C of S.fields){let E=b.fields.get(C.id);E?.setValue(C.value),E?.setDisabled(f),E?.setPreview?.(C.previewImage);}});}}}function ss(e,t,o,n){let r=o(t("pptx.accessibility.heading"));r.setAttribute("data-pptx-inspector-section","alt-text");let i=oe(e,t,{sections:pptx.ELEMENT_ALT_TEXT_SECTIONS,onPatch:s=>n.patchSelectedElement(s)});return r.appendChild(i.el),{el:r,update(s){let a=s.selectedElement;r.hidden=!s.hasSelection||!s.showAccessibilitySection||!a,a&&i.update(a,!s.showAccessibilitySection,a.id);}}}function ls(e,t,o,n){let r=o(t("pptx.action.title")),i=1,s=[],a,l=true,p={},d=["click","hover"].map(m=>{let g=e.createElement("fieldset");g.className="pptxv-action-fieldset",g.dataset.pptxActionTrigger=m;let x=e.createElement("legend");x.textContent=t(m==="click"?"pptx.action.onClick":"pptx.action.onHover");let f=oe(e,t,{sections:pptx.ACTION_SETTINGS_SECTIONS,onPatch:h=>{p[m]=h.pendingType,h.commit&&n.setElementAction(m,h.commit),u();}});return g.append(x,f.el),r.appendChild(g),{trigger:m,fields:f}});function u(){if(a)for(let{trigger:m,fields:g}of d)g.update(pptx.actionSettingsTargetOf(a,m,p[m],i,s),l,a.id);}return {el:r,setSlideCount(m){i=Math.max(1,m);},setCustomShows(m){s=m;},update(m){r.hidden=!m.hasSelection||!m.selectedElement,m.selectedElement?.id!==a?.id&&(delete p.click,delete p.hover),a=m.selectedElement,l=!m.hasSelection,u();}}}function ir(e){if(e instanceof Element)return e.closest("[data-element-id]")?.dataset.elementId}function ds(e,t){let o=null;e.addEventListener("click",n=>{let r=t.getController(),i=ir(n.target);if(!i||!r?.hasInteractiveSequence(i))return;let s=r.advanceInteractive(i);s&&(n.stopPropagation(),t.play(r,s));}),e.addEventListener("mouseover",n=>{let r=pptx.findHighlightClickTarget(n.target,t.getSlide()),i=r?.descriptor.hover?r.element:null;i!==o&&(o&&pptx.applyHighlightClickStyle(o,pptx.HIGHLIGHT_CLEAR_STYLE),o=i,i&&r?.descriptor.hover&&pptx.applyHighlightClickStyle(i,r.descriptor.hover.enterStyle));let s=t.getController(),a=ir(n.target);if(!a||!s?.hasHoverSequence(a))return;s.resetHover(a);let l=s.advanceHover(a);l&&t.play(s,l);}),e.addEventListener("mouseout",n=>{let r=n.relatedTarget;(!(r instanceof Node)||!e.contains(r))&&o&&(pptx.applyHighlightClickStyle(o,pptx.HIGHLIGHT_CLEAR_STYLE),o=null);let i=t.getController(),s=ir(n.target);s&&i?.hasHoverSequence(s)&&i.resetHover(s);});}var cs=new WeakMap,Io=class e{constructor(t,o,n){this.inner=t;this.slide=o;this.options=n;}inner;slide;options;played=0;static fromSlide(t,o){return new e(pptx.PresentationAnimationController.fromSlide(t,o),t,o)}static collectBuildStepIds(t){return pptx.PresentationAnimationController.collectBuildStepIds(t)}get keyframesCss(){return this.inner.keyframesCss}get interactiveTriggerShapeIds(){return this.inner.interactiveTriggerShapeIds}get hoverTriggerShapeIds(){return this.inner.hoverTriggerShapeIds}get elementIds(){return this.inner.elementIds}get playedSteps(){return this.played}get stepCount(){let t=cs.get(this.slide);if(t!==void 0)return t;let o=pptx.PresentationAnimationController.fromSlide(this.slide,this.options),n=0,r=performance.now()+1e6;for(;o.hasMoreSteps()&&n<1e3&&o.advance(r);)n+=1,r+=1e6;return cs.set(this.slide,n),n}hasMoreSteps(){return this.inner.hasMoreSteps()}advance(t){let o=this.inner.peekNext(),n=this.inner.advance(t);return n&&o&&this.inner.peekNext()!==o&&(this.played+=1),n}peekNext(){return this.inner.peekNext()}shouldAutoAdvance(){return this.inner.shouldAutoAdvance()}getAutoAdvanceDelay(){return this.inner.getAutoAdvanceDelay()}reset(){this.inner.reset(),this.played=0;}completeAll(){this.inner.completeAll(),this.played=this.stepCount;}retreat(){if(this.played<=0)return  false;let t=this.played-1;this.inner.reset();let o=performance.now()+1e6;for(let n=0;n<t&&this.inner.advance(o);n+=1)o+=1e6;return this.played=t,true}hasInteractiveSequence(t){return this.inner.hasInteractiveSequence(t)}advanceInteractive(t,o){return this.inner.advanceInteractive(t,o)}hasHoverSequence(t){return this.inner.hasHoverSequence(t)}advanceHover(t,o){return this.inner.advanceHover(t,o)}resetHover(t,o){this.inner.resetHover(t,o);}computeStates(t){return this.inner.computeStates(t)}computeStatesFor(t,o){return this.inner.computeStatesFor(t,o)}};function lr(){let e=new Map,t=[],o={current:null},n=null,r=new Map,i=null,s=null,a=-1,l=false,p=null,d=new Map,u=()=>false,m=()=>({mediaUrls:d,linkedContent:u()}),g=null,x=false,f,h,v,S,y,b,C=()=>n?.interactiveTriggerShapeIds??new Set,E=()=>n?.hoverTriggerShapeIds??new Set,w=R=>{e.clear();for(let[I,B]of R)e.set(I,B);A();},T=()=>{let R=new Set;for(let[I,B]of e){(B.build||B.animatesFill||B.animatesStroke)&&R.add(I);let _=I.indexOf("::");_>0&&R.add(I.slice(0,_));}return Array.from(R)},A=()=>{if(!i)return;let R=T();R.length>0&&g?.(R),chunkVV56WC6E_cjs.c(i,e,C(),E());},P={setStates:R=>{w(R(new Map(e)));},timers:t,buildHandle:o,playSound:R=>pptx.playDeckSound(R,m()),stopSound:pptx.stopDeckSound,frameRoot:()=>i},M=()=>{p&&(p(),p=null);},k=pptx.createActiveAnimationGroup(),D=R=>new Proxy(R,{get(I,B){if(B==="advance")return U=>{let W=I.advance(U);return W&&W.steps.length>0&&pptx.markAnimationGroupActive(k,W,U??performance.now()),W};let _=Reflect.get(I,B,I);return typeof _=="function"?_.bind(I):_}}),H=()=>{pptx.clearPlaybackTimers(P,k);},F=R=>{if(!i)return  false;let I=new Set(R.steps.filter(_=>!_.command).map(_=>_.elementId));if(I.size===0)return  false;let B=i.querySelectorAll('[data-element-id], [data-anim-id], [data-pptx-animation-layer="background"]');for(let _ of B){let U=_.dataset.animId??_.dataset.elementId;if(_.dataset.pptxAnimationLayer==="background"){let W=_.closest("[data-element-id]")?.dataset.elementId;U=W?`${W}::pptx-bg`:void 0;}if(!(!U||!I.has(U)||typeof _.getAnimations!="function")){for(let W of _.getAnimations())if(W.playState==="running"||W.playState==="pending")return  true}}return  false},L=()=>{k.group&&pptx.finishDomAnimationsForGroup(k.group,i??document);},N=()=>{let R=performance.now(),I=k.group,B=I?F(I):false,_=!!I?.steps.some(de=>de.cssAnimation),U=!!(I&&Number.isFinite(k.endAtMs)&&R<k.endAtMs),W=!!(I&&(B||!_&&U)),Z=n?.stepCount??null,Q=n?.playedSteps??0,K=!n||!n.hasMoreSteps();return {stepIndex:Q,stepCount:Z,phase:!n||Z===0?"idle":x?"seeded":W?"running":K?"complete":"ready",animationRunning:W,isComplete:K,isSeededCompleted:x}},V=()=>{M(),H(),n=null,r.clear(),P.mediaTimeNodeElementIds=new Map,P.mediaBookmarkTimesMs=new Map,e.clear(),i=null,s=null;},O=(R,I,B=false)=>{if(r.clear(),n=D(Io.fromSlide(R,{slideHeightPx:h?.height,slideWidthPx:h?.width,themeColorMap:v,pixelateMosaic:S})),P.mediaTimeNodeElementIds=pptx.resolveMediaTimeNodeElementIds(R.nativeAnimations??[]),P.mediaBookmarkTimesMs=pptx.resolveMediaBookmarkTimesMs(R.elements),chunkVV56WC6E_cjs.b(I,n.keyframesCss),w(n.computeStates()),x=false,B){x=n.hasMoreSteps(),n.completeAll(),w(n.computeStates());return}if(n.hasMoreSteps()){let _=n.peekNext();if(_?.autoAdvance){let U=n,W=window.setTimeout(()=>{let Z=U.advance();Z&&(pptx.playGroup(U,Z,P),pptx.scheduleAutoAdvanceChain(U,P));},_.autoAdvanceDelayMs??0);t.push(W);}}};return {elementStates:e,advance(){return pptx.advanceMainSequence(n,P,k)},retreat(){return !n||!n.retreat()?false:(L(),H(),w(n.computeStates()),x=false,true)},completeCurrentStep(){return !n||!pptx.shouldSeekAnimationGroup(k.group,k.endAtMs,performance.now())?false:pptx.advanceMainSequence(n,P,k)},getInteractiveTriggerGroup(R,I,B){if(!n?.hasInteractiveSequence(R)||I<=0)return null;let _=r.get(R)??0;return _<I||B?_%I:null},activateInteractiveTrigger(R,I,B,_){if(!n||!n.hasInteractiveSequence(R)||B<=0)return "unsupported";if(this.getInteractiveTriggerGroup(R,B,_)!==I)return "held";let U=n.advanceInteractive(R);if(!U||U.steps.length===0)return "held";pptx.playGroup(n,U,P);let W=I+1;return r.set(R,_&&W>=B?0:W),"played"},getState:N,isComplete(){return !n||!n.hasMoreSteps()},isSeededCompleted(){return x},replayCurrentSlide(R){f&&(H(),O(f,R));},navigateToZoomTarget(R,I,B){return y=pptx.beginZoomExcursion(R,I,B),b=pptx.buildZoomTransitionOverride(R.transitionDurationMs),R.targetSlideIndex},peekZoomExcursion(){return y},consumeZoomReturnOnAdvance(R){let I=y,B=pptx.resolveForwardSlideWithZoomReturn(R,void 0,I);if(B.returnedToZoom&&B.nextSlideIndex!==void 0)return y=B.excursion,b=pptx.buildZoomTransitionOverride(I?.transitionDurationMs),B.nextSlideIndex},syncStage(R){M();let I=R.showWithAnimation!==false;if(!R.presenting||!R.slide||!I){H(),n=null,e.clear(),chunkVV56WC6E_cjs.b(R.doc,""),i=R.presenting?R.stage:null,s=R.presenting?R.stage:null,a=R.slideIndex,l&&!R.presenting&&(pptx.stopDeckSound(),y=void 0,b=void 0),l=R.presenting;return}chunkVV56WC6E_cjs.a(R.doc),d=R.mediaDataUrls??new Map,u=R.getLinkedContentAllowed??(()=>false),g=R.reRenderElements??null,i=R.stage,h=R.canvasSize,v=R.themeColorMap,S=R.pixelateMosaicAnimation;let B=!l,_=R.slideIndex!==a,U=f;f=R.slide,B||_||!n?(H(),O(R.slide,R.doc,R.seedCompleted===true)):A();let W=b;b=void 0;let Z=R.slideIndex<a,Q=W??(Z?U?.transition:R.slide.transition);if(!B&&_&&s&&pptx.applySlideTransitionSound(Q,m()),!B&&_&&s&&Q&&Q.type&&Q.type!=="none"){let K=R.stage.cloneNode(true);p=chunkVV56WC6E_cjs.d({doc:R.doc,stageWrap:R.stageWrap,outgoing:s,incoming:K,transition:Q,outgoingSlide:U,incomingSlide:R.slide,...R.canvasSize?{slideSize:R.canvasSize}:{},onDone:()=>{p=null;}});}ds(R.stage,{getController:()=>n,play:(K,j)=>{pptx.playGroup(K,j,P);},getSlide:()=>R.slide}),s=R.stage,a=R.slideIndex,l=true;},reset(){V(),a=-1,l=false;}}}function gs(e,t,o,n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-after-animation-row"),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label"),s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");s.textContent=t("pptx.animation.afterAnimation");let a=re(e);a.setAttribute("aria-label",t("pptx.animation.afterAnimation"));for(let u of pptx.AFTER_ANIMATION_VALUES){let m=e.createElement("option");m.value=u,m.textContent=t(`pptx.animation.afterAnimation.${u}`),a.appendChild(m);}a.addEventListener("change",()=>o(a.value)),i.append(s,a);let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-after-animation-color"),p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");p.textContent=t("pptx.animation.afterAnimation.color");let d=e.createElement("input");return d.type="color",d.setAttribute("aria-label",t("pptx.animation.afterAnimation.color")),d.addEventListener("change",()=>n(d.value)),l.append(p,d),l.hidden=true,r.append(i,l),{el:r,update(u){a.value=u.action,a.disabled=!u.editable;let m=u.action==="dimToColor";l.hidden=!m||u.showColor===false,d.value=u.color??"#808080",d.disabled=!u.editable;}}}var fs=Object.keys(pptx.ANIMATION_DIRECTION_LABEL_KEYS),bs=[{value:"ease",labelKey:"pptx.animation.timingCurve.ease"},{value:"ease-in",labelKey:"pptx.animation.timingCurve.easeIn"},{value:"ease-out",labelKey:"pptx.animation.timingCurve.easeOut"},{value:"linear",labelKey:"pptx.animation.timingCurve.linear"}],hs=["none","untilNextClick","untilEndOfSlide"];function Ro(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-anim-field"),r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");return r.textContent=t,n.appendChild(r),o.appendChild(n),n}function Qe(e,t,o,n,r){let i=Ro(e,t,r),s=re(e);s.setAttribute("aria-label",t);for(let a of o){let l=e.createElement("option");l.value=a.value,l.textContent=a.label,s.appendChild(l);}return s.addEventListener("change",()=>n(s.value)),i.appendChild(s),s}function Mo(e,t,o,n,r){let i=Ro(e,t,r),s=e.createElement("input");return s.type="number",s.min=String(o.min),s.max=String(o.max),s.step=String(o.step),s.addEventListener("change",()=>n(s.valueAsNumber)),i.appendChild(s),s}function vs(e,t,o,n){let r=Qe(e,t("pptx.animation.trigger.bookmarkLabel"),[],n,o);r.setAttribute("data-pptx-animation-bookmark-picker","");let i=r.parentElement;return {select:r,update(s,a){i.hidden=a?.trigger!=="onMediaBookmark";let l=pptx.listMediaBookmarkOptions(s),p=e.createElement("option");p.value="",p.textContent=t(l.length===0?"pptx.animation.trigger.noBookmarks":"pptx.animation.trigger.selectBookmark"),r.replaceChildren(p,...l.map(d=>{let u=e.createElement("option");return u.value=d.value,u.textContent=d.label,u})),r.value=pptx.selectedBookmarkOptionValue(a),r.disabled||=l.length===0;}}}function Do(e){return (0, chunkQWQOQXPP_cjs.a.hasTextProperties)(e)&&e.text?e.text.slice(0,24):e.type}function Ss(e,t){let o=t.find(n=>n.id===e.elementId);return o?Do(o):e.elementId.slice(0,8)}function ib(e){return e.entrance?"entrance":e.emphasis?"emphasis":e.exit?"exit":"none"}function ys(e,t,o,n,r,i){let s=pptx.buildAnimationTimelineBars(n);o.replaceChildren(...n.map((a,l)=>{let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-anim-bar-seg");p.classList.add(`is-${ib(a)}`),p.classList.toggle("is-selected",a.elementId===i),p.style.left=`${s[l].leftPercent}%`,p.style.width=`${s[l].widthPercent}%`;let d=pptx.animationEffectLabel(a,t);return p.title=`${Ss(a,r)} - ${d} (${a.durationMs??500}ms)`,p}));}function Cs(e,t,o){e.addEventListener("dragover",n=>n.preventDefault()),e.addEventListener("drop",n=>{n.preventDefault();let r=n.dataTransfer?.getData("text/plain");r&&o(r,t);});}function ws(e,t,o,n,r,i,s){let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-animation-timeline-row");a.classList.add("is-native"),a.title=t("pptx.animation.nativeEffectHint"),Cs(a,n,s);let l=e.createElement("pptx-ui-animation-effect-rows");l.setAttribute("group-order",String(r));let p=o.map(d=>{let u=i.find(m=>m.id===d);return u?Do(u):d.slice(0,8)}).join(", ");return l.textContent=`${n+1}. ${t("pptx.animation.nativeEffect")}: ${p}`,a.append(l),a}function Es(e,t,o,n,r,i,s,a,l){let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-animation-timeline-row");p.draggable=a,p.addEventListener("dragstart",m=>m.dataTransfer?.setData("text/plain",o.elementId)),Cs(p,n,l.moveAnimation),p.classList.toggle("is-selected",o.elementId===s);let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-animation-timeline-name");d.textContent=`${n+1}. ${Ss(o,i)}`;let u=(m,g,x)=>{let f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-btn");return f.type="button",f.textContent=g,f.setAttribute("aria-label",t(m==="up"?"pptx.animation.moveUp":"pptx.animation.moveDown")),f.disabled=x,f.addEventListener("click",()=>l.reorderAnimation(o.elementId,m)),f};return p.append(d,u("up","\u2191",!a||n===0),u("down","\u2193",!a||n===r-1)),p}var pr="none",dr="current",Ts="other";function Ps(e,t,o,n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-effect-sound-row"),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");i.textContent=t("pptx.animation.sound");let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-effect-sound-controls"),a=re(e);a.setAttribute("aria-label",t("pptx.animation.sound"));let l=e.createElement("option");l.value=pr,l.textContent=t("pptx.animation.sound.none");let p=e.createElement("option");p.value=dr;let d=e.createElement("option");d.value=Ts,d.textContent=t("pptx.animation.sound.other"),a.append(l);for(let x of pptx.EFFECT_SOUND_CATALOGUE){let f=e.createElement("option");f.value=x.id,f.textContent=t(x.i18nKey),a.append(f);}a.append(d);let u=e.createElement("button");u.type="button",u.className="pptxv-effect-sound-preview",u.setAttribute("aria-label",t("pptx.animation.sound.preview")),u.textContent="\u25B6",u.disabled=true;let m=e.createElement("input");m.type="file",m.accept="audio/*",m.setAttribute("aria-label",t("pptx.animation.sound.chooseFile")),m.className="pptxv-effect-sound-file-input",m.tabIndex=-1;let g;return a.addEventListener("change",()=>{let x=a.value;if(x===Ts){m.click();return}if(x===pr){o(void 0);return}x!==dr&&n(x);}),m.addEventListener("change",()=>{let x=m.files?.[0];if(m.value="",!x)return;let f=new FileReader;f.onload=()=>{typeof f.result=="string"&&o({dataUrl:f.result,fileName:x.name});},f.readAsDataURL(x);}),u.addEventListener("click",()=>{if(!g)return;let x=pptx.getEffectSoundAsset(g);x&&pptx.playDeckSound(x.dataUrl,pptx.BUILT_IN_SOUNDS);}),s.append(a,u),r.append(i,s,m),{el:r,update(x){g=x.catalogueId,x.hasSound&&!x.catalogueId?(p.textContent=x.fileName??t("pptx.animation.sound.custom"),p.isConnected||a.insertBefore(p,l.nextSibling)):p.isConnected&&p.remove(),a.value=x.catalogueId??(x.hasSound?dr:pr),a.disabled=!x.editable,u.disabled=!x.catalogueId;}}}function As(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-motion-path-row"),r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");r.textContent=t("pptx.animation.motionPath.label");let i=re(e);i.setAttribute("aria-label",t("pptx.animation.motionPath.label"));let s=e.createElement("option");s.value="none",s.textContent=t("pptx.animation.motionPath.none"),i.appendChild(s);let a=e.createElement("option");a.value="custom",a.textContent=t("pptx.animation.motionPath.custom");for(let p of pptx.MOTION_PATH_FAMILIES){let d=e.createElement("optgroup");d.label=t(pptx.motionPathFamilyLabelKey(p));for(let u of pptx.motionPathPresetsByFamily(p)){let m=e.createElement("option");m.value=u.id,m.textContent=t(pptx.motionPathPresetLabelKey(u.id)),d.appendChild(m);}i.appendChild(d);}i.addEventListener("change",()=>o(i.value));let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-motion-path-hint");return l.textContent=t("pptx.animation.motionPath.editHint"),l.hidden=true,n.append(r,i,l),{el:n,update(p){let d=pptx.motionPathPresetIdForPath(p.motionPath),u=!!p.motionPath&&!d;u?a.parentElement!==i&&i.insertBefore(a,s.nextSibling):a.remove(),i.value=u?"custom":d??"none",i.disabled=!p.editable,l.hidden=!p.motionPath;}}}function ks(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-animation");n.setAttribute("data-pptx-animation-panel","");let r={selectedElementId:void 0,animations:[]},i=()=>r.animations.find(R=>R.elementId===r.selectedElementId),s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-anim-header"),a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-inspector-section-title");a.textContent=t("pptx.animation.title");let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-anim-preview-btn");l.type="button",l.textContent=t("pptx.animation.preview"),l.addEventListener("click",()=>pptx.playAnimationRibbonPreview(e,i())),s.append(a,l),n.appendChild(s);let p=(R,I,B)=>Qe(e,t(I),[{value:"none",label:t("pptx.animation.none")},...B.map(_=>({value:_,label:t(`pptx.animation.preset.${_}`)}))],_=>o.setAnimationEffect(R,_),n),d=p("entrance","pptx.animation.entrance",pptx.ENTRANCE_PRESET_VALUES),u=p("emphasis","pptx.animation.emphasis",pptx.EMPHASIS_PRESET_VALUES),m=p("exit","pptx.animation.exit",pptx.EXIT_PRESET_VALUES),g=As(e,t,R=>o.applyMotionPath(R));n.appendChild(g.el);let x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-anim-options");n.appendChild(x);let f=R=>{r.selectedElementId&&o.setAnimationTiming(r.selectedElementId,R);},h=Ro(e,t("pptx.animation.direction"),x);h.classList.add("pptxv-anim-direction");let v=fs.map(R=>{let I=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-anim-direction-btn");return I.type="button",I.textContent=t(`pptx.animation.direction.${R}`),I.addEventListener("click",()=>f({direction:R})),h.appendChild(I),{value:R,btn:I}}),S=Qe(e,t("pptx.animation.sequence"),pptx.SEQUENCE_VALUES.map(R=>({value:R,label:t(`pptx.animation.sequence.${R}`)})),R=>f({sequence:R}),x),y=Ps(e,t,R=>{r.selectedElementId&&o.setAnimationSound(r.selectedElementId,R);},R=>{r.selectedElementId&&o.setAnimationStockSound(r.selectedElementId,R);});x.appendChild(y.el);let b=gs(e,t,R=>f({afterAnimation:R}),R=>{f({afterAnimationColor:R}),o.pushRecentColor(R);});n.appendChild(b.el);let C=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-inspector-section-title");C.textContent=t("pptx.animation.timing"),x.appendChild(C);let E=Qe(e,t("pptx.animation.trigger"),pptx.TRIGGER_VALUES.map(R=>({value:R,label:t(`pptx.animation.trigger.${R}`)})),R=>f({trigger:R,triggerShapeId:""}),x),w=Qe(e,t("pptx.animation.trigger.shapeLabel"),[],R=>f({triggerShapeId:R}),x),T=w.parentElement,A=vs(e,t,x,R=>f({triggerBookmark:R})),P=Mo(e,t("pptx.animation.duration"),{min:100,max:1e4,step:50},R=>f({durationMs:R}),x),M=Mo(e,t("pptx.animation.delay"),{min:0,max:1e4,step:50},R=>f({delayMs:R}),x),k=Qe(e,t("pptx.animation.timingCurve"),bs.map(R=>({value:R.value,label:t(R.labelKey)})),R=>f({timingCurve:R}),x),D=Mo(e,t("pptx.animation.repeatCount"),{min:1,max:100,step:1},R=>f({repeatCount:R}),x),H=Qe(e,t("pptx.animation.repeatUntil"),hs.map(R=>({value:R,label:t(`pptx.animation.repeatUntil.${R}`)})),R=>f({repeatMode:R}),x),F=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-anim-timeline"),L=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-inspector-section-title");L.textContent=t("pptx.animation.timelineBar");let N=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-anim-bar"),V=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-inspector-section-title");V.textContent=t("pptx.animation.timeline");let O=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-animation-timeline-list");return F.append(L,N,V,O),n.appendChild(F),n.appendChild(e.createElement("pptx-ui-animation-effect-rows")),{el:n,update(R){if(r=R,n.hidden=!R.selectedElementId,n.hidden)return;let I=i(),B=!!(I?.entrance||I?.emphasis||I?.exit||I?.motionPath);d.value=I?.entrance??"none",u.value=I?.emphasis??"none",m.value=I?.exit??"none",g.update({motionPath:I?.motionPath,editable:R.editable}),l.hidden=!B,x.hidden=!B,b.el.hidden=!B&&!I?.nativeAfterAnimation;let _=I?pptx.directionValuesFor([I],I.elementId):[],U=pptx.effectiveDirection(I,_);h.hidden=_.length===0;for(let{value:K,btn:j}of v)j.hidden=!_.includes(K),j.classList.toggle("is-active",U===K),j.disabled=!R.editable;S.value=I?.sequence??"asOne",y.update({...pptx.getEffectSoundState(R.animations,R.selectedElementId??""),editable:R.editable}),b.update({action:pptx.getAfterAnimationState(I).action,color:pptx.getAfterAnimationState(I).color,showColor:pptx.getAfterAnimationState(I).showColor,editable:R.editable}),E.value=I?.trigger??"onClick",T.hidden=E.value!=="onShapeClick",w.replaceChildren(...[{id:"",label:t("pptx.animation.trigger.selectShape")},...R.elements.filter(K=>K.id!==R.selectedElementId).map(K=>({id:K.id,label:Do(K)}))].map(K=>{let j=e.createElement("option");return j.value=K.id,j.textContent=K.label,j})),w.value=I?.triggerShapeId??"",P.value=String(I?.durationMs??450),M.value=String(I?.delayMs??0),k.value=pptx.effectiveTimingCurve(I?.timingCurve),D.value=String(I?.repeatCount??1),H.value=I?.repeatMode??"none";for(let K of [d,u,m,S,E,w,k,H])K.disabled=!R.editable;P.disabled=M.disabled=D.disabled=!R.editable,A.select.disabled=!R.editable,A.update(R.elements,I);let W=[...R.animations].sort((K,j)=>(K.order??0)-(j.order??0)),Z=pptx.buildAnimationTimelineRows(W,R.animationTimelineAnchors??[]),Q=new Map(W.map(K=>[K.elementId,K]));F.hidden=Z.length===0,ys(e,t,N,W,R.elements,R.selectedElementId),O.replaceChildren(...Z.flatMap((K,j)=>{if(K.kind==="native")return [ws(e,t,K.targetIds,j,K.order,R.elements,o.moveAnimation)];let de=Q.get(K.elementId);return de?[Es(e,t,de,j,Z.length,R.elements,R.selectedElementId,R.editable,o)]:[]}));}}}function jt(e,t,o){let n=e.createElement("label");return n.className="pptxv-exhaustive-field",n.textContent=t,o.setAttribute("aria-label",t),o.classList.add("pptxv-exhaustive-field-control"),n.appendChild(o),{label:n,control:o}}function Je(e,t){return jt(e,t,e.createElement("input"))}function he(e,t){let o=Je(e,t);return o.control.type="number",o}function je(e,t,o){let n=Je(e,t);return n.control.type="color",o&&n.control.addEventListener("change",()=>o(n.control.value)),n}function ge(e,t){return jt(e,t,le(e))}function At(e,t,o){let n=re(e);return tt(e,n,o.map(r=>[r,r])),jt(e,t,n)}function _e(e,t,o,n){let r=re(e);return tt(e,r,o.map(i=>[i.value,n(i.labelKey)])),jt(e,t,r)}function et(e,t,o,n,r){let i=re(e);return tt(e,i,o.map(s=>[s,pptx.schemaLabel(n,s,r)])),jt(e,t,i)}function tt(e,t,o){let n=t.value;t.replaceChildren(...o.map(([r,i])=>{let s=e.createElement("option");return s.value=r,s.textContent=i,s})),t.value=n;}function Ce(e){return e.value===""?void 0:e.valueAsNumber}function we(e,t){e.value=t===void 0?"":String(t);}function mr(e){return e.split(",").map(Number).filter(Number.isFinite)}function kt(e,t){let{label:o,control:n}=he(e,t("pptx.chart.dataPointIndex"));return n.min="1",n.value="1",{label:o,control:n,selected:()=>Math.max(0,(n.valueAsNumber||1)-1),subscribe:r=>n.addEventListener("change",r),setSelected:r=>{n.value=String(Math.max(0,r)+1);}}}function Rs(e,t,o,n=kt(e,t),r){let i=e.createElement("div");i.className="pptxv-chart-advanced";let s=At(e,t("pptx.chart.axis"),[]),a=he(e,t("pptx.chart.axisMinimum")),l=he(e,t("pptx.chart.axisMaximum")),p=he(e,t("pptx.chart.majorUnit")),d=_e(e,t("pptx.chart.displayUnits"),pptx.DISPLAY_UNITS_OPTIONS,t),u=ge(e,t("pptx.chart.logScale")),m=ge(e,t("pptx.chart.reverseOrder")),g=ge(e,t("pptx.chart.majorGridlines")),x=At(e,t("pptx.chart.series"),[]),f=_e(e,t("pptx.chart.trendlines"),pptx.TRENDLINE_TYPE_OPTIONS,t),h=ge(e,t("pptx.chart.trendlineEquation")),v=ge(e,t("pptx.chart.trendlineRSquared")),S=_e(e,t("pptx.chart.errorBars"),pptx.ERROR_BAR_VALTYPE_OPTIONS,t),y=he(e,t("pptx.chart.errorBarAmount")),b=et(e,t("pptx.chart.marker"),["none","auto","circle","diamond","square","star","triangle","x","plus"],pptx.CHART_MARKER_SYMBOL_LABEL_KEYS,t),C=he(e,t("pptx.chart.markerSize")),E=je(e,t("pptx.chart.seriesColor"),r),w=e.createElement("button");w.type="button",w.className="pptxv-chart-clear-series-color",w.textContent=t("pptx.chart.clearSeriesColor");let T=je(e,t("pptx.chart.dataPointColor"),r),A=he(e,t("pptx.chart.pointExplosion"));i.append(s.label,a.label,l.label,p.label,d.label,u.label,m.label,g.label,x.label,f.label,h.label,v.label,S.label,y.label,b.label,C.label,E.label,w,n.label,T.label,A.label);let P,M=true,k=()=>Math.max(0,s.control.selectedIndex),D=()=>Math.max(0,x.control.selectedIndex),H=()=>{if(!P)return;let N=[...P.axes??[]],V=N[k()]??{axisType:"valAx"};N[k()]={...V,min:Ce(a.control),max:Ce(l.control),majorUnit:Ce(p.control),displayUnits:d.control.value||void 0,logScale:u.control.checked,orientation:m.control.checked?"maxMin":"minMax",majorGridlines:g.control.checked},o({...P,axes:N});},F=()=>{if(!P?.series[D()])return;let N=[...P.series],V=N[D()],O=f.control.value,R=S.control.value,I=n.selected(),B=V.dataPoints?.find(({idx:U})=>U===I),_=pptx.upsertDataPoint(V.dataPoints,{...B??{idx:I},spPr:{...B?.spPr,fillColor:T.control.value},explosion:Ce(A.control)});N[D()]={...V,trendlines:O?[{trendlineType:O,displayEq:h.control.checked,displayRSq:v.control.checked}]:[],errBars:R?[{direction:"y",barType:"both",valType:R,val:Ce(y.control)}]:[],marker:{symbol:b.control.value,size:Ce(C.control)},dataPoints:_},o({...P,series:N});};for(let N of [a.control,l.control,p.control,d.control,u.control,m.control,g.control])N.addEventListener("change",H);for(let N of [f.control,h.control,v.control,S.control,y.control,b.control,C.control,T.control,A.control])N.addEventListener("change",F);E.control.addEventListener("change",()=>{let N=P?.series[D()];if(P&&N){let V=[...P.series];V[D()]={...N,color:E.control.value},o({...P,series:V});}}),w.addEventListener("click",()=>{let N=P?.series[D()];if(P&&N&&pptx.seriesColorClearState(N,M).visible){let V=[...P.series];V[D()]={...N,color:void 0},o({...P,series:V});}}),s.control.addEventListener("change",()=>P&&L(P)),x.control.addEventListener("change",()=>P&&L(P)),n.subscribe(()=>P&&L(P));let L=N=>{P=N,tt(e,s.control,(N.axes??[]).map((_,U)=>[String(U),_.titleText??pptx.schemaLabel(pptx.CHART_AXIS_TYPE_LABEL_KEYS,_.axisType,t)])),tt(e,x.control,N.series.map((_,U)=>[String(U),_.name]));let V=N.axes?.[k()];we(a.control,V?.min),we(l.control,V?.max),we(p.control,V?.majorUnit),d.control.value=V?.displayUnits??"",u.control.checked=V?.logScale??false,m.control.checked=V?.orientation==="maxMin",g.control.checked=V?.majorGridlines??false;let O=N.series[D()];f.control.value=O?.trendlines?.[0]?.trendlineType??"",h.control.checked=O?.trendlines?.[0]?.displayEq??false,v.control.checked=O?.trendlines?.[0]?.displayRSq??false,S.control.value=O?.errBars?.[0]?.valType??"",we(y.control,O?.errBars?.[0]?.val),b.control.value=O?.marker?.symbol??"none",we(C.control,O?.marker?.size),E.control.value=O?.color??"#4472c4";let R=t("pptx.chart.seriesColor",{name:O?.name??String(D()+1)}),I=E.label.firstChild;I?.nodeType===Node.TEXT_NODE&&(I.textContent=R),E.control.setAttribute("aria-label",R),w.hidden=!pptx.seriesColorClearState(O,M).visible;let B=O?.dataPoints?.find(({idx:_})=>_===n.selected());T.control.value=B?.spPr?.fillColor??O?.color??"#4472c4",we(A.control,B?.explosion);};return {el:i,update:L,setEditable(N){M=N,P&&L(P);}}}function Ms(e,t,o,n=()=>true){pptx.registerPptxWebControls();let r=e.createElement("pptx-ui-chart-data-sheet");r.classList.add("pptxv-chart-sheet"),r.addEventListener("pptx-chart-data-change",p=>o(p.detail.chartData));let i=true,s,a=null,l=()=>{r.state={chartData:s,canEdit:i,followDataPoint:n(),highlight:a,translate:t};};return {el:r,update(p,d=null){s=p,a=d,l();},setEditable(p){i=p,l();}}}var Nb=pptx.MARKER_SYMBOL_OPTIONS.filter(e=>e.value!=="");function Ds(e,t,o){let n=At(e,t("pptx.chart.series"),[]),r=et(e,t("pptx.chart.seriesType"),["bar","line","area","scatter","bubble","radar"],pptx.CHART_TYPE_LABEL_KEYS,t),i=ge(e,t("pptx.chart.secondaryAxis")),s=et(e,t("pptx.chart.dataLabelPosition"),["bestFit","b","ctr","inBase","inEnd","l","outEnd","r","t"],pptx.CHART_DATA_LABEL_POSITION_LABEL_KEYS,t),a=ge(e,t("pptx.chart.showValue")),l=ge(e,t("pptx.chart.showCategory")),p=ge(e,t("pptx.chart.showSeriesName")),d=ge(e,t("pptx.chart.showPercentage")),u=ge(e,t("pptx.chart.showLeaderLines")),m=he(e,t("pptx.chart.trendlineOrder")),g=he(e,t("pptx.chart.trendlinePeriod")),x=he(e,t("pptx.chart.forecastForward")),f=he(e,t("pptx.chart.forecastBackward")),h=he(e,t("pptx.chart.trendlineIntercept")),v=je(e,t("pptx.chart.trendlineColor"),o),S=et(e,t("pptx.chart.errorBarDirection"),["x","y"],pptx.CHART_ERROR_BAR_DIRECTION_LABEL_KEYS,t),y=_e(e,t("pptx.chart.errorBarType"),pptx.ERROR_BAR_TYPE_OPTIONS,t),b=je(e,t("pptx.chart.errorBarColor"),o),C=ge(e,t("pptx.chart.noEndCap")),E=Je(e,t("pptx.chart.customPlus")),w=Je(e,t("pptx.chart.customMinus")),T=je(e,t("pptx.chart.markerFill"),o),A=je(e,t("pptx.chart.markerOutline"),o),P=_e(e,t("pptx.chart.dataPointMarker"),Nb,t),M=he(e,t("pptx.chart.markerSize")),k=ge(e,t("pptx.chart.invertIfNegative")),D=At(e,t("pptx.chart.axis"),[]),H=Je(e,t("pptx.chart.axisTitle")),F=he(e,t("pptx.chart.minorUnit")),L=ge(e,t("pptx.chart.minorGridlines")),N=Je(e,t("pptx.chart.numberFormat")),V=_e(e,t("pptx.chart.tickLabelPosition"),pptx.TICK_LABEL_POSITION_OPTIONS,t),O=je(e,t("pptx.chart.axisColor"),o),R=je(e,t("pptx.chart.axisFontColor"),o),I=he(e,t("pptx.chart.axisFontSize"));return {series:n,axis:D,comboType:r,secondaryAxis:i,labelPosition:s,showValue:a,showCategory:l,showSeries:p,showPercent:d,leaderLines:u,trendOrder:m,trendPeriod:g,trendForward:x,trendBackward:f,trendIntercept:h,trendColor:v,errorDirection:S,errorBarType:y,errorColor:b,noEndCap:C,customPlus:E,customMinus:w,markerFill:T,markerLine:A,pointMarker:P,pointMarkerSize:M,pointInvert:k,axisTitle:H,minorUnit:F,minorGridlines:L,numberFormat:N,tickPosition:V,axisColor:O,axisFontColor:R,axisFontSize:I,seriesFields:[r,i,s,a,l,p,d,u,m,g,x,f,h,v,S,y,b,C,E,w,T,A,P,M,k],axisFields:[H,F,L,N,V,O,R,I]}}function Ls(e,t,o,n,r){let i=e.createElement("div");i.className="pptxv-chart-exhaustive";let{series:s,axis:a,comboType:l,secondaryAxis:p,labelPosition:d,showValue:u,showCategory:m,showSeries:g,showPercent:x,leaderLines:f,trendOrder:h,trendPeriod:v,trendForward:S,trendBackward:y,trendIntercept:b,trendColor:C,errorDirection:E,errorBarType:w,errorColor:T,noEndCap:A,customPlus:P,customMinus:M,markerFill:k,markerLine:D,pointMarker:H,pointMarkerSize:F,pointInvert:L,axisTitle:N,minorUnit:V,minorGridlines:O,numberFormat:R,tickPosition:I,axisColor:B,axisFontColor:_,axisFontSize:U,seriesFields:W,axisFields:Z}=Ds(e,t,r),Q=n===void 0,K=n??kt(e,t);i.append(s.label,...Q?[K.label]:[],...W.map(({label:ee})=>ee),a.label,...Z.map(({label:ee})=>ee));let j,de=()=>Math.max(0,s.control.selectedIndex),Se=()=>Math.max(0,a.control.selectedIndex),G=()=>{let ee=j?.series[de()];if(!j||!ee)return;let ce=[...j.series],pe=ee.trendlines?.[0],se=ee.errBars?.[0],Pe=K.selected(),Ze=ee.dataPoints?.find(({idx:Ae})=>Ae===Pe);ce[de()]={...ee,seriesChartType:l.control.value,axisId:pptx.resolveSecondaryAxisId(j,p.control.checked),trendlines:pe?[{...pe,order:Ce(h.control),period:Ce(v.control),forward:Ce(S.control),backward:Ce(y.control),intercept:Ce(b.control),color:C.control.value}]:[],errBars:se?[{...se,direction:E.control.value,barType:w.control.value,color:T.control.value,noEndCap:A.control.checked,customPlus:mr(P.control.value),customMinus:mr(M.control.value)}]:[],marker:{...ee.marker??{symbol:"auto"},spPr:{fillColor:k.control.value,strokeColor:D.control.value}},dataPoints:pptx.upsertDataPoint(ee.dataPoints,{...Ze??{idx:Pe},invertIfNegative:L.control.checked,marker:{...Ze?.marker,symbol:H.control.value,size:Ce(F.control)}})},o({...j,series:ce,style:{...j.style,hasDataLabels:true,dataLabels:{...j.style?.dataLabels,position:d.control.value,showValue:u.control.checked,showCategory:m.control.checked,showSeriesName:g.control.checked,showPercent:x.control.checked,showLeaderLines:f.control.checked}}});},X=ee=>{let ce=j?.axes?.[Se()];if(!j||!ce)return;let pe=new Map([[N.control,{titleText:N.control.value}],[V.control,{minorUnit:Ce(V.control)}],[O.control,{minorGridlines:O.control.checked}],[R.control,{numFmt:{...ce.numFmt,formatCode:R.control.value}}],[I.control,{tickLblPos:I.control.value}],[B.control,{spPr:{...ce.spPr,strokeColor:B.control.value}}],[_.control,{fontColor:_.control.value}],[U.control,{fontSize:Ce(U.control)}]]),se=ee.currentTarget&&pe.get(ee.currentTarget);if(!se)return;let Pe=[...j.axes??[]];Pe[Se()]={...ce,...se},o({...j,axes:Pe});};for(let ee of W)ee.control.addEventListener("change",G);for(let ee of Z)ee.control.addEventListener("change",X);s.control.addEventListener("change",()=>j&&me(j)),a.control.addEventListener("change",()=>j&&me(j)),K.subscribe(()=>j&&me(j));let me=ee=>{j=ee,tt(e,s.control,ee.series.map((Ve,_t)=>[String(_t),Ve.name])),tt(e,a.control,(ee.axes??[]).map((Ve,_t)=>[String(_t),Ve.titleText??pptx.schemaLabel(pptx.CHART_AXIS_TYPE_LABEL_KEYS,Ve.axisType,t)]));let ce=ee.series[de()],pe=ce?.trendlines?.[0],se=ce?.errBars?.[0];l.control.value=ce?.seriesChartType??ee.chartType,p.control.checked=pptx.isSeriesUsingSecondaryAxis(ee,de());let Pe=ee.style?.dataLabels;d.control.value=Pe?.position??"bestFit",u.control.checked=Pe?.showValue??false,m.control.checked=Pe?.showCategory??false,g.control.checked=Pe?.showSeriesName??false,x.control.checked=Pe?.showPercent??false,f.control.checked=Pe?.showLeaderLines??false,we(h.control,pe?.order),we(v.control,pe?.period),we(S.control,pe?.forward),we(y.control,pe?.backward),we(b.control,pe?.intercept),C.control.value=pe?.color??"#4472c4",E.control.value=se?.direction??"y",w.control.value=se?.barType??"both",T.control.value=se?.color??"#000000",A.control.checked=se?.noEndCap??false,P.control.value=se?.customPlus?.join(", ")??"",M.control.value=se?.customMinus?.join(", ")??"",k.control.value=ce?.marker?.spPr?.fillColor??"#4472c4",D.control.value=ce?.marker?.spPr?.strokeColor??"#000000";let Ze=ce?.dataPoints?.find(({idx:Ve})=>Ve===K.selected());H.control.value=Ze?.marker?.symbol??"none",we(F.control,Ze?.marker?.size),L.control.checked=Ze?.invertIfNegative??false;let Ae=ee.axes?.[Se()];N.control.value=Ae?.titleText??"",we(V.control,Ae?.minorUnit),O.control.checked=Ae?.minorGridlines??false,R.control.value=Ae?.numFmt?.formatCode??"",I.control.value=Ae?.tickLblPos??"nextTo",B.control.value=Ae?.spPr?.strokeColor??"#000000",_.control.value=Ae?.fontColor??"#000000",we(U.control,Ae?.fontSize);};return {el:i,update:me}}function Os(e,t,o){let n=e.createElement("div");n.className="pptxv-chart-filters",n.hidden=true;let r=e.createElement("h5");r.textContent=t("pptx.chart.chartFilters");let i=e.createElement("div");i.className="pptxv-chart-filters-visible";let s=e.createElement("div");s.className="pptxv-chart-filters-hidden";let a=e.createElement("div");a.className="pptxv-chart-filters-ranges",n.append(r,i,s,a);let l,p=true;function d(b){let C=l&&pptx.hideChartSeries(l,b);C&&o(C);}function u(b){let C=l&&pptx.restoreFilteredSeries(l,b);C&&o(C);}function m(b,C,E){l&&o({...l,series:l.series.map((w,T)=>T===b?pptx.setDataLabelsRangeCache(w,C,E):w)});}function g(b,C,E){let w=e.createElement("div");w.className=E?"pptxv-chart-filters-row is-filtered":"pptxv-chart-filters-row";let T=e.createElement("span");return T.className="pptxv-chart-filters-name",T.title=b,T.textContent=b,w.append(T,C),w}function x(b,C,E){let w=e.createElement("button");return w.type="button",w.dataset.testid=b,w.setAttribute("aria-label",C),w.title=C,w.textContent=C,w.disabled=!p,w.addEventListener("click",E),w}function f(b){i.replaceChildren(),!(b.series.length<=1)&&b.series.forEach((C,E)=>{let w=t("pptx.chart.hideSeries",{name:C.name}),T=x(`chart-series-hide-${E}`,w,()=>d(E));i.append(g(C.name,T,false));});}function h(b){s.replaceChildren(),(b.filteredSeries??[]).forEach((C,E)=>{let w=C.name??b.filteredSeriesTitle??t("pptx.chart.seriesShort"),T=t("pptx.chart.showSeries",{name:w}),A=x(`chart-series-show-${E}`,T,()=>u(E));s.append(g(w,A,true));});}function v(b){a.replaceChildren(),b.series.forEach((C,E)=>{let w=C.dataLabelOptions?.dataLabelsRange;if(!w)return;let T=e.createElement("div");T.className="pptxv-chart-filters-range";let A=e.createElement("div");A.className="pptxv-chart-filters-range-title",A.title=C.name,A.textContent=t("pptx.chart.valueFromCells",{name:C.name}),T.append(A),w.cache.forEach((P,M)=>{let k=e.createElement("label");k.className="pptxv-chart-filters-range-field";let D=e.createElement("span"),H=b.categories[M]??String(M);D.textContent=H;let F=e.createElement("input");F.type="text",F.value=P,F.disabled=!p,F.dataset.testid=`chart-dlbl-range-${E}-${M}`,F.setAttribute("aria-label",H),F.addEventListener("change",()=>m(E,M,F.value)),k.append(D,F),T.append(k);}),a.append(T);});}function S(b){l=b;let C=b.filteredSeries?.length??0,E=b.series.filter(w=>w.dataLabelOptions?.dataLabelsRange).length;if(n.hidden=C===0&&E===0&&b.series.length<=1,n.hidden){i.replaceChildren(),s.replaceChildren(),a.replaceChildren();return}f(b),h(b),v(b);}function y(){for(let b of n.querySelectorAll("button, input"))b.disabled=!p;}return {el:n,update:S,setEditable(b){p=b,y();}}}function Hs(e,t,o){let n=e.createElement("div");n.className="pptxv-chart-subtype";let r=_e(e,t("pptx.chart.bar3DShapeLabel"),pptx.BAR3D_SHAPE_OPTIONS,t);r.control.dataset.testid="pptx-chart-bar3d-shape";let i=_e(e,t("pptx.chart.radarStyleLabel"),pptx.RADAR_STYLE_OPTIONS,t);i.control.dataset.testid="pptx-chart-radar-style";let s=_e(e,t("pptx.chart.surfaceWireframeLabel"),pptx.SURFACE_WIREFRAME_OPTIONS,t);s.control.dataset.testid="pptx-chart-surface-wireframe",n.append(r.label,i.label,s.label);let a;return r.control.addEventListener("change",()=>{a&&o({...a,...pptx.bar3DShapePatch(a,r.control.value)});}),i.control.addEventListener("change",()=>{a&&o({...a,...pptx.radarStylePatch(a,i.control.value)});}),s.control.addEventListener("change",()=>{a&&o({...a,...pptx.surfaceWireframePatch(a,s.control.value==="true")});}),{el:n,update:p=>{a=p,r.label.hidden=p.chartType!=="bar3D",i.label.hidden=p.chartType!=="radar",s.label.hidden=p.chartType!=="surface",r.control.value=p.barShape??"box",i.control.value=p.radarStyle??"standard",s.control.value=p.wireframe?"true":"false";}}}function ot(e,t,o){let n=e.createElement("input");return n.type="number",n.step="0.01",n.min="0",n.max="1",n.value=String(t),n.addEventListener("change",()=>o(Number(n.value))),n}function Fs(e,t,o,n,r){let i=e.createElement("input");return i.type="number",i.step=n,i.value=String(t),i.setAttribute("aria-label",o),i.addEventListener("change",()=>r(Number(i.value))),i}function ur(e,t,o){let n=e.createElement("input");return n.type="number",n.value=String(t),n.addEventListener("change",()=>o(Number(n.value))),n}function xr(e,t,o,n){let r=e.createElement("input");return r.type="text",r.value=t,r.setAttribute("aria-label",o),r.addEventListener("change",()=>n(r.value)),r}function gr(e,t,o,n){let r=le(e);return r.checked=t,r.setAttribute("aria-label",o),r.addEventListener("change",()=>n(r.checked)),r}function fr(e,t,o,n){let r=e.createElement("input");return r.type="color",r.value=t,r.setAttribute("aria-label",o),r.addEventListener("change",()=>n(r.value)),r}function Ie(e,t,...o){let n=e.createElement("span");return n.textContent=t,[n,...o]}function Vs(e,t,o,n,r,i,s,a){let l=e.createElement("div");l.className="pptxv-chart-usershape-anchor";let p=()=>Ie(e,t("pptx.chart.userShapeRotation"),Fs(e,o.rotation??0,t("pptx.chart.userShapeRotation"),"1",m=>s(o.path,m||void 0))),d=()=>[...Ie(e,t("pptx.arrange.flipHorizontally"),gr(e,o.flipH??false,t("pptx.arrange.flipHorizontally"),m=>a(o.path,{flipH:m}))),...Ie(e,t("pptx.arrange.flipVertically"),gr(e,o.flipV??false,t("pptx.arrange.flipVertically"),m=>a(o.path,{flipV:m})))];if(o.depth===0){let m=o.from;if(l.append(...Ie(e,t("pptx.chart.userShapeFrom"),ot(e,m.x,g=>r(o.path,{from:{...m,x:g}})),ot(e,m.y,g=>r(o.path,{from:{...m,y:g}})))),o.anchor==="rel"&&o.to){let g=o.to;l.append(...Ie(e,t("pptx.chart.userShapeTo"),ot(e,g.x,x=>r(o.path,{to:{...g,x}})),ot(e,g.y,x=>r(o.path,{to:{...g,y:x}}))));}if(o.anchor==="abs"&&o.ext){let g=o.ext;l.append(...Ie(e,t("pptx.chart.userShapeSize"),ur(e,g.cx,x=>r(o.path,{ext:{...g,cx:x}})),ur(e,g.cy,x=>r(o.path,{ext:{...g,cy:x}}))));}return l.append(...p(),...d()),l}let u=pptx.getChartUserShapeRowChartBox(n?.userShapes,o.path);return u&&l.append(...Ie(e,t("pptx.chart.userShapeFrom"),ot(e,u.from.x,m=>i(o.path,{from:{...u.from,x:m},to:u.to})),ot(e,u.from.y,m=>i(o.path,{from:{...u.from,y:m},to:u.to}))),...Ie(e,t("pptx.chart.userShapeTo"),ot(e,u.to.x,m=>i(o.path,{from:u.from,to:{...u.to,x:m}})),ot(e,u.to.y,m=>i(o.path,{from:u.from,to:{...u.to,y:m}}))),...p(),...d()),l}function Bs(e,t,o){let n=e.createElement("div");n.className="pptxv-chart-usershapes";let r=e.createElement("h5");r.textContent=t("pptx.chart.userShapes");let i=e.createElement("button");i.type="button",i.dataset.testid="chart-user-shape-add",i.textContent=t("pptx.chart.userShapeAddTextBox");let s=e.createElement("div");s.className="pptxv-chart-usershapes-header",s.append(r,i);let a=e.createElement("p");a.className="pptxv-chart-usershapes-empty",a.textContent=t("pptx.chart.userShapesEmpty");let l=e.createElement("div");l.className="pptxv-chart-usershapes-list",n.append(s,a,l);let p;i.addEventListener("click",()=>{p&&o({userShapes:pptx.withChartUserShapeAdded(p.userShapes,pptx.createDefaultChartUserShape())});});function d(y,b){p&&o({userShapes:pptx.withChartUserShapeRowUpdated(p.userShapes,y,b)});}function u(y,b){p&&o({userShapes:pptx.withChartUserShapeRowTextUpdated(p.userShapes,y,b)});}function m(y){p&&o({userShapes:pptx.withChartUserShapeRowRemoved(p.userShapes,y)});}function g(y,b){p&&o({userShapes:pptx.withChartUserShapeRowChartBoxUpdated(p.userShapes,y,b)});}function x(y,b){p&&o({userShapes:pptx.withChartUserShapeRowRotationUpdated(p.userShapes,y,b)});}function f(y,b){p&&o({userShapes:pptx.withChartUserShapeRowFlipUpdated(p.userShapes,y,b)});}function h(y){if(!p)return;let b=pptx.getChartUserShapeGroupTransform(p.userShapes,y);b&&o({userShapes:pptx.withChartUserShapeGroupChildAdded(p.userShapes,y,pptx.createDefaultChartUserShapeGroupChild(b))});}function v(y){let b=e.createElement("div");b.className="pptxv-chart-usershape-row",b.dataset.testid="chart-user-shape-row",b.dataset.chartUserShapePath=y.path.join(","),b.style.marginLeft=`${y.depth*12}px`;let C=e.createElement("span"),E=`pptx.chart.userShapeKind${y.kind.charAt(0).toUpperCase()}${y.kind.slice(1)}`;C.textContent=y.text?`${t(E)} - ${y.text}`:t(E);let w=e.createElement("button");w.type="button",w.dataset.testid="chart-user-shape-delete",w.setAttribute("aria-label",t("pptx.chart.userShapeDelete")),w.textContent="\u2715",w.addEventListener("click",()=>m(y.path));let T=e.createElement("div");if(T.className="pptxv-chart-usershape-top",T.append(C),y.isGroup){let A=e.createElement("button");A.type="button",A.dataset.testid="chart-user-shape-add-into-group",A.textContent=t("pptx.chart.userShapeAddIntoGroup"),A.addEventListener("click",()=>h(y.path)),T.append(A);}if(T.append(w),b.append(T),y.editableVisuals){let A=e.createElement("div");A.className="pptxv-chart-usershape-text",A.append(...Ie(e,t("pptx.chart.userShapeText"),xr(e,y.text??"",t("pptx.chart.userShapeText"),M=>u(y.path,M)))),b.append(A);let P=e.createElement("div");P.className="pptxv-chart-usershape-colors",P.append(...Ie(e,t("pptx.chart.userShapeFill"),fr(e,y.fill??"#ffffff",t("pptx.chart.userShapeFill"),M=>d(y.path,{fill:M}))),...Ie(e,t("pptx.chart.userShapeStroke"),fr(e,y.stroke??"#000000",t("pptx.chart.userShapeStroke"),M=>d(y.path,{stroke:M})))),b.append(P);}if(y.editableAltText){let A=e.createElement("div");A.className="pptxv-chart-usershape-alt-text",A.append(...Ie(e,t("pptx.chart.userShapeAltText"),xr(e,y.altText??"",t("pptx.chart.userShapeAltText"),P=>d(y.path,{altText:P})))),b.append(A);}return b.append(Vs(e,t,y,p,d,g,x,f)),b}function S(y){p=y,l.replaceChildren();let b=pptx.listChartUserShapeRows(y.userShapes);a.hidden=b.length>0;for(let C of b)l.append(v(C));}return {el:n,update:S}}var Ch=pptx.CHART_TYPE_OPTIONS.map(e=>e.value),wh=["clustered","stacked","percentStacked"];function zs(e,t,o,n){let r=o(t("pptx.chart.data")),i=Je(e,t("pptx.chart.title")),s=et(e,t("pptx.chart.type"),Ch,pptx.CHART_TYPE_LABEL_KEYS,t),a=et(e,t("pptx.chart.grouping"),wh,pptx.CHART_GROUPING_LABEL_KEYS,t),l=Ms(e,t,y=>n.setChartData(y),()=>n.getChartFollowDataPoint?.()??true),p=ge(e,t("pptx.chart.showLegend")),d=ge(e,t("pptx.chart.dataLabels")),u=kt(e,t),m=Rs(e,t,y=>n.setChartData(y),u,n.pushRecentColor),g=Ls(e,t,y=>n.setChartData(y),u,n.pushRecentColor),x=Hs(e,t,y=>n.setChartData(y)),f=Os(e,t,y=>n.setChartData(y)),h=Bs(e,t,y=>{v&&n.setChartData({...v,...y});});r.append(i.label,s.label,a.label,l.el,p.label,d.label,m.el,f.el,x.el,g.el,h.el);let v,S=()=>{if(!v)return;let y=s.control.value,b=y===v.chartType?v:pptx.patchChartData(v,{chartType:y});n.setChartData({...b,...pptx.collapseChartTitleRunsForEdit(b,i.control.value),grouping:a.control.value,style:{...b.style,hasTitle:i.control.value.trim().length>0,hasLegend:p.control.checked,...d.control.checked!==(b.style?.hasDataLabels??false)?pptx.chartDataLabelsTogglePatch(b.style,d.control.checked):{hasDataLabels:d.control.checked}}});};for(let y of [i.control,s.control,a.control,p.control,d.control])y.addEventListener("change",S);return {el:r,update(y){r.hidden=!y.isChart,v=y.chartData,v&&(i.control.value=v.title??"",s.control.value=pptx.resolveDisplayedChartType(v),a.control.value=v.grouping??"clustered",a.label.hidden=!pptx.GROUPING_SUPPORTED_TYPES.has(v.chartType),y.chartHighlightCell?.pointIndex!==void 0&&u.setSelected(y.chartHighlightCell.pointIndex),l.update(v,y.chartHighlightCell??null),p.control.checked=v.style?.hasLegend??false,d.control.checked=v.style?.hasDataLabels??false,m.update(v),f.update(v),x.update(v),g.update(v),h.update(v));},setEditable(y){l.setEditable(y),f.setEditable(y),m.setEditable(y);}}}function ve(e,t){let o=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-section");o.dataset.pptxChrome="inspector-card";let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h4","pptxv-inspector-section-title");n.textContent=t,n.dataset.pptxChrome="inspector-heading",o.appendChild(n);let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div");return o.appendChild(r),{el:o,body:r}}function lt(e,t){let o=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-row"),n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-inspector-row-label");n.textContent=t;let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-inspector-row-value");return o.append(n,r),{el:o,value:r}}function nt(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-inspector-deck-btn");return n.type="button",n.textContent=t,n.addEventListener("click",o),n}function Ns(e,t,o){let{el:n,body:r}=ve(e,t("pptx.slideInspector.presentation"));n.classList.add("pptx-editor-presentation-card"),r.dataset.pptxChrome="presentation-fields";let i,s=We(e,{label:t("pptx.presentationSettings.showType"),webComponent:true,options:[{value:"presented",label:t("pptx.presentationSettings.showTypePresented")},{value:"browsed",label:t("pptx.presentationSettings.showTypeBrowsed")},{value:"kiosk",label:t("pptx.presentationSettings.showTypeKiosk")}],onChange:g=>o.updatePresentationSettings({showType:g})}),a=Oe(e,{label:t("pptx.presentationSettings.loopContinuously"),webComponent:true,onChange:g=>o.updatePresentationSettings({loopContinuously:g})}),l=Oe(e,{label:t("pptx.presentationSettings.showNarration"),webComponent:true,onChange:g=>o.updatePresentationSettings({showWithNarration:g})}),p=Oe(e,{label:t("pptx.presentationSettings.showAnimation"),webComponent:true,onChange:g=>o.updatePresentationSettings({showWithAnimation:g})}),d=Oe(e,{label:t("pptx.presentationSettings.frameSlides"),webComponent:true,onChange:g=>o.updatePresentationSettings({printProperties:pptx.withFrameSlides(i,g)})}),u=e.createElement("input");u.type="number",u.min="1",u.max="16",u.className="pptxv-field-input",u.setAttribute("aria-label",t("pptx.presentationSettings.slidesPerPage")),u.addEventListener("change",()=>{let g=Number.parseInt(u.value,10);Number.isFinite(g)&&o.updatePresentationSettings({printProperties:pptx.withSlidesPerPage(i,g)});});let m=lt(e,t("pptx.presentationSettings.slidesPerPage"));return m.value.appendChild(u),r.append(s.el,a.el,l.el,p.el,d.el,m.el),{el:n,update(g){let x=g.presentationProperties;i=x.printProperties,s.setValue(x.showType??"presented"),a.setValue(!!x.loopContinuously),l.setValue(x.showWithNarration!==false),p.setValue(x.showWithAnimation!==false),d.setValue(pptx.printPropertiesFrameSlides(x.printProperties)),e.activeElement!==u&&(u.value=String(pptx.printPropertiesSlidesPerPage(x.printProperties)));for(let f of [s,a,l,p,d])f.setDisabled(!g.editable);u.disabled=!g.editable;}}}function _s(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-slide-size-rescale");n.hidden=true,n.setAttribute("role","group"),n.setAttribute("aria-label",t("pptx.slideSize.rescaleTitle"));let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-slide-size-rescale-title");r.textContent=t("pptx.slideSize.rescaleTitle");let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-slide-size-rescale-description");i.textContent=t("pptx.slideSize.rescaleDescription");let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-slide-size-rescale-buttons");function a(l,p,d,u){let m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-slide-size-rescale-btn");return m.type="button",m.dataset.testid=l,m.title=t(d),m.textContent=t(p),m.addEventListener("click",()=>o(u)),m}return s.append(a("pptx-slide-size-rescale-maximize","pptx.slideSize.rescaleMaximize","pptx.slideSize.rescaleMaximizeHint","maximize"),a("pptx-slide-size-rescale-ensure-fit","pptx.slideSize.rescaleEnsureFit","pptx.slideSize.rescaleEnsureFitHint","ensureFit")),n.append(r,i,s),{el:n,show(){n.hidden=false;},hide(){n.hidden=true;}}}var qs="__custom__";function Rh(e,t){return e.widthEmu!==t.widthEmu||e.heightEmu!==t.heightEmu}var Mh=[["landscape","pptx.slideSize.landscape"],["portrait","pptx.slideSize.portrait"]];function Ws(e,t,o){let{el:n,body:r}=ve(e,t("pptx.slideSize.title")),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-field pptxv-field-select"),s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-field-label");s.textContent=t("pptx.slideSize.presets");let a=re(e);a.className="pptxv-field-select-input",a.dataset.pptxSlideSizePreset="true",a.setAttribute("aria-label",t("pptx.slideSize.presets"));let l=e.createElement("option");l.value=qs,l.textContent=t("pptx.slideSize.customSize"),l.hidden=true,a.appendChild(l);for(let b of pptx.SLIDE_SIZE_PRESETS){let C=e.createElement("option");C.value=b.labelKey,C.textContent=t(`pptx.slideSize.preset.${b.labelKey}`),a.appendChild(C);}i.append(s,a),r.appendChild(i);let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-slide-size-orientation");p.setAttribute("role","group"),p.setAttribute("aria-label",t("pptx.slideSize.orientation"));let d=Mh.map(([b,C])=>{let E=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");return E.type="button",E.dataset.pptxSlideSizeOrientation=b,E.textContent=t(C),p.appendChild(E),{value:b,button:E}});r.appendChild(p);let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-grid");r.appendChild(u);let m={width:0,height:0},g=ye(e,{label:"W",min:1,onCommit:b=>o.updateCanvasSize({width:b,height:m.height})}),x=ye(e,{label:"H",min:1,onCommit:b=>o.updateCanvasSize({width:m.width,height:b})});u.append(g.el,x.el);let f,h=_s(e,t,b=>{f&&o.applySlideSizeRescale(f,b),f=void 0,h.hide();});r.appendChild(h.el);let v=pptx.resolveSlideSizeSelection({current:void 0,canvas:{width:1,height:1}}),S=false;function y(b){if(!S||!Rh(b,v.size)){o.updateSlideSize(b);return}f=b,h.show();}return a.addEventListener("change",()=>{let b=pptx.SLIDE_SIZE_PRESETS.find(C=>C.labelKey===a.value);b&&y(pptx.slideSizeFromPreset(b,v.orientation));}),d.forEach(({value:b,button:C})=>{C.addEventListener("click",()=>y(pptx.withSlideSizeOrientation(v.size,b)));}),{el:n,update(b){m=b.canvasSize,v=pptx.resolveSlideSizeSelection({current:b.slideSize,canvas:b.canvasSize}),S=b.hasDeckElements,l.hidden=v.preset!==void 0,a.value=v.preset?.labelKey??qs,a.disabled=!b.editable;for(let{value:C,button:E}of d){let w=v.orientation===C;E.classList.toggle("is-active",w),E.setAttribute("aria-pressed",String(w)),E.disabled=!b.editable;}g.setValue(b.canvasSize.width),x.setValue(b.canvasSize.height),g.setDisabled(!b.editable),x.setDisabled(!b.editable),f&&!b.editable&&(f=void 0,h.hide());}}}var br={bg1:"Background 1",tx1:"Text 1",bg2:"Background 2",tx2:"Text 2",accent1:"Accent 1",accent2:"Accent 2",accent3:"Accent 3",accent4:"Accent 4",accent5:"Accent 5",accent6:"Accent 6",hlink:"Hyperlink",folHlink:"Followed Hyperlink"};function Ks(e,t,o){let{el:n,body:r}=ve(e,t("pptx.documentProperties.themeHeading")),i=re(e);i.className="pptxv-field-select-input pptxv-inspector-theme-select",i.setAttribute("aria-label",t("pptx.documentProperties.themeHeading")),r.appendChild(i);let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-deck-btn-row"),a=nt(e,t("pptx.documentProperties.applyFirstMaster"),()=>o.applyThemeByPath(i.value,false)),l=nt(e,t("pptx.documentProperties.applyAllMasters"),()=>o.applyThemeByPath(i.value,true));s.append(a,l),r.appendChild(s);let p="";return {el:n,update(d){let u=d.themeOptions.map(g=>g.path).join(`
`);if(u!==p){p=u;let g=i.value;if(i.replaceChildren(),d.themeOptions.length===0){let x=e.createElement("option");x.value="",x.textContent=t("pptx.documentProperties.noThemesOption"),i.appendChild(x);}else {for(let x of d.themeOptions){let f=e.createElement("option");f.value=x.path,f.textContent=x.name||x.path.split("/").pop()||x.path,i.appendChild(f);}d.themeOptions.some(x=>x.path===g)&&(i.value=g);}}i.disabled=d.themeOptions.length===0;let m=!d.editable||!i.value;a.disabled=m,l.disabled=m;}}}function $s(e,t,o){let{el:n,body:r}=ve(e,t("pptx.themeOverride.heading")),i,s=m=>{let g=i?.activeSlide;if(!g)return;if(!i?.colorScheme){o.updateActiveSlide({clrMapOverride:m});return}let x=(0, chunkQWQOQXPP_cjs.a.applyThemeOverrideToSlide)(g,i.colorScheme,m);o.updateActiveSlide({clrMapOverride:x.clrMapOverride,backgroundColor:x.backgroundColor,elements:x.elements});},a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-field pptxv-field-checkbox"),l=le(e);l.setAttribute("aria-label",t("pptx.themeOverride.enableOverride")),l.addEventListener("change",()=>{l.checked?s({...chunkQWQOQXPP_cjs.a.DEFAULT_COLOR_MAP}):s(void 0);});let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-field-label");p.textContent=t("pptx.themeOverride.enableOverride"),a.append(l,p),r.appendChild(a);let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-override-rows");r.appendChild(d);let u=(m,g,x)=>{let f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-override-row"),h=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-inspector-row-label");h.textContent=br[m],h.title=br[m];let v=g[m]??chunkQWQOQXPP_cjs.a.DEFAULT_COLOR_MAP[m],S=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-inspector-override-swatch"),y=i?.colorScheme?.[v];typeof y=="string"&&y&&(S.style.backgroundColor=`#${y.replace(/^#/u,"")}`);let b=re(e);b.className="pptxv-field-select-input",b.setAttribute("aria-label",br[m]);for(let C of chunkQWQOQXPP_cjs.a.THEME_COLOR_SCHEME_KEYS){let E=e.createElement("option");E.value=C,E.textContent=pptx.schemaLabel(pptx.THEME_COLOR_SLOT_LABEL_KEYS,C,t),b.appendChild(E);}return b.value=v,b.disabled=!x,b.addEventListener("change",()=>{let C={...g,[m]:b.value};for(let E of chunkQWQOQXPP_cjs.a.COLOR_MAP_ALIAS_KEYS)C[E]||(C[E]=chunkQWQOQXPP_cjs.a.DEFAULT_COLOR_MAP[E]);s(C);}),f.append(h,S,b),f};return {el:n,update(m){i=m,n.hidden=!m.activeSlide;let g=m.activeSlide?.clrMapOverride;if(l.checked=g!==void 0,l.disabled=!m.editable,d.replaceChildren(),g)for(let x of chunkQWQOQXPP_cjs.a.COLOR_MAP_ALIAS_KEYS)d.appendChild(u(x,g,m.editable));}}}function js(e,t,o){let{el:n,body:r}=ve(e,t("pptx.slideBackground.templateBackgroundsHeading"));function i(s,a){let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-inspector-row"),p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-inspector-row-label");p.textContent=a,p.title=s.title;let d=e.createElement("input");d.type="color",d.value=pptx.normalizeHexColor(o.getTemplateBackgroundColor(s.path),"#ffffff"),d.addEventListener("change",()=>{o.setTemplateBackground(s.path,d.value),o.pushRecentColor(d.value);});let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-inspector-row-value");return u.textContent=s.label,l.append(p,d,u),l}return {el:n,update(s){let a=s.editTemplateMode&&s.activeSlide?pptx.resolveTemplateBackgroundRows(s.activeSlide,s.slideMasters,t("pptx.master.layout"),t("pptx.master.master")):{};n.hidden=!a.layout&&!a.master,r.replaceChildren(),a.layout&&r.appendChild(i(a.layout,t("pptx.master.layout"))),a.master&&r.appendChild(i(a.master,t("pptx.master.master")));}}}function Ys(e,t,o){let{el:n,body:r}=ve(e,t("pptx.viewer.background")),i=oe(e,t,{sections:pptx.SLIDE_BACKGROUND_SECTIONS,onPatch:a=>o.updateActiveSlide(a),onColorCommit:a=>o.pushRecentColor(a)}),s=nt(e,t("pptx.slideBackground.clearBackground"),()=>o.updateActiveSlide(pptx.slideBackgroundClearPatch()));return r.append(i.el,s),{el:n,update(a){n.hidden=!a.activeSlide,i.update(a.activeSlide,!a.editable,a.activeSlide?.id);let l=pptx.slideBackgroundClearState(a.activeSlide,a.editable);s.hidden=!l.visible,s.disabled=!l.enabled;}}}function Xs(e,t){chunkVV56WC6E_cjs.a(e);let o=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-transition-preview"),n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-transition-preview-label");n.textContent=t("pptx.transition.preview");let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-transition-preview-stage");r.type="button",r.title=t("pptx.transition.preview"),r.setAttribute("aria-label",t("pptx.transition.preview"));let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-transition-preview-layer is-incoming");i.textContent="B";let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-transition-preview-layer is-outgoing");s.textContent="A",r.append(i,s),o.append(n,r);let a,l,p=()=>{i.style.animation="",s.style.animation="";},d=()=>{if(!a)return;let u=a.durationMs??500,m=pptx.getSlideTransitionAnimations(a.type,u,a.direction,a.orient,a.spokes,a.pattern);s.style.zIndex=m.outgoingOnTop?"2":"0",p(),r.offsetWidth,i.style.animation=m.incoming!=="none"?m.incoming:"",s.style.animation=m.outgoing!=="none"?m.outgoing:`pptx-tr-fade-out ${u}ms ease-in-out forwards`,clearTimeout(l),l=setTimeout(p,u+100);};return r.addEventListener("click",d),{el:o,update(u){a=u;let m=!!u&&u?.type!=="none"&&u?.type!=="cut";o.hidden=!m,m||(clearTimeout(l),p());}}}function Zs(e,t,o){let{el:n,body:r}=ve(e,t("pptx.slideInspector.slideTransition")),i,s=false,a=M=>{let k={...i,...M};i=k,o.updateActiveSlide({transition:k});},l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-field pptxv-field-select"),p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-field-label");p.textContent=t("pptx.transition.type");let d=re(e);d.className="pptxv-field-select-input",d.setAttribute("aria-label",t("pptx.transition.type"));for(let M of pptx.SLIDE_TRANSITION_OPTIONS){let k=e.createElement("option");k.value=M.value,k.textContent=t(M.i18nKey),d.appendChild(k);}d.addEventListener("change",()=>a({type:d.value})),l.append(p,d);let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-field pptxv-field-select"),m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-field-label");m.textContent=t("pptx.transition.speed");let g=re(e);g.className="pptxv-field-select-input",g.setAttribute("aria-label",t("pptx.transition.speed"));for(let M of pptx.TRANSITION_SPEED_OPTIONS){let k=e.createElement("option");k.value=M.value,k.textContent=t(M.i18nKey),g.appendChild(k);}g.addEventListener("change",()=>a({speed:g.value})),u.append(m,g);let x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-field pptxv-field-select"),f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-field-label");f.textContent=t("pptx.transition.morphOption");let h=re(e);h.className="pptxv-field-select-input",h.setAttribute("aria-label",t("pptx.transition.morphOption"));for(let M of pptx.TRANSITION_MORPH_OPTIONS){let k=e.createElement("option");k.value=M.value,k.textContent=t(M.i18nKey),h.appendChild(k);}h.addEventListener("change",()=>a({morphOption:h.value})),x.append(f,h);let v=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-transition-directions"),S=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-transition-directions"),y=Oe(e,{label:t("pptx.transition.thruBlk"),onChange:M=>a({thruBlk:M})}),b=ye(e,{label:t("pptx.transition.duration"),min:0,max:1e4,step:10,onCommit:M=>a({durationMs:Math.max(0,Math.min(1e4,Math.round(M)))})}),C=ye(e,{label:t("pptx.transition.spokes"),min:1,max:8,onCommit:M=>a({spokes:Math.max(1,Math.min(8,Math.round(M)))})}),E=Oe(e,{label:t("pptx.transition.advanceOnClick"),onChange:M=>a({advanceOnClick:M})}),w=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-transition-sound"),T=Xs(e,t);r.append(l,v,S,y.el,C.el,b.el,u,x,E.el,w,T.el);let A=M=>{v.textContent="";let k=chunkQWQOQXPP_cjs.a.TRANSITION_VALID_DIRECTIONS[M];if(!k||k.length===0){v.hidden=true;return}v.hidden=false;let D=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-field-label"),H=pptx.TRANSITION_ORIENTATION_TYPES.has(M);D.textContent=t(H?"pptx.transition.orientation":"pptx.transition.direction"),v.appendChild(D);let F=(O,R)=>{let I=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-transition-dir");I.type="button",I.textContent=R;let B=t(`pptx.transition.dir.${O}`);return I.title=B,I.setAttribute("aria-label",B),I.classList.toggle("is-active",(i?.direction??i?.orient)===O),I.disabled=!s,I.addEventListener("click",()=>a(H?{orient:O}:{direction:O})),I};if(H){let O=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-transition-dir-row");for(let R of ["horz","vert"])O.appendChild(F(R,pptx.TRANSITION_DIR_ARROWS[R]??R));v.appendChild(O);return}let L=pptx.buildDirectionGrid(k);if(L.some(O=>O.some(Boolean))){let O=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-transition-dir-grid");for(let R of L)for(let I of R)I===null?O.appendChild((0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-transition-dir-gap")):O.appendChild(F(I,pptx.TRANSITION_DIR_ARROWS[I]??I));v.appendChild(O);return}let V=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-transition-dir-row");for(let O of k)V.appendChild(F(O,pptx.TRANSITION_DIR_ARROWS[O]??O));v.appendChild(V);},P=M=>{S.textContent="";let k=chunkQWQOQXPP_cjs.a.TRANSITION_PATTERN_OPTIONS[M];if(!k||k.length===0){S.hidden=true;return}S.hidden=false;let D=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-field-label");D.textContent=t("pptx.transition.pattern"),S.appendChild(D);let H=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-transition-dir-row");for(let F of k){let L=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-transition-pattern-btn");L.type="button",L.textContent=t(`pptx.transition.pattern.${F}`),L.classList.toggle("is-active",(i?.pattern??k[0])===F),L.disabled=!s,L.addEventListener("click",()=>a({pattern:F})),H.appendChild(L);}S.appendChild(H);};return {el:n,update(M){s=M.editable,i=M.activeSlide?.transition,n.hidden=!M.activeSlide;let k=i?.type??"none";d.value=k,d.disabled=!M.editable,A(k),P(k),y.el.hidden=!chunkQWQOQXPP_cjs.a.TRANSITION_THRUBLK_TYPES.has(k),y.setValue(i?.thruBlk===true),y.setDisabled(!M.editable),C.el.hidden=k!=="wheel",C.setValue(i?.spokes??4),C.setDisabled(!M.editable),b.setValue(Math.round(i?.durationMs??320)),b.setDisabled(!M.editable),g.value=i?.speed??"fast",g.disabled=!M.editable,x.hidden=k!=="morph",h.value=i?.morphOption??"byObject",h.disabled=!M.editable,E.setValue(i?.advanceOnClick!==false),E.setDisabled(!M.editable),w.hidden=!i?.soundFileName,w.textContent=i?.soundFileName?`${t("pptx.transition.sound")}: ${i.soundFileName}`:"",T.update(i);}}}function Js(e,t,o){let{el:n,body:r}=ve(e,t("pptx.tags.title")),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-tags-toggle");i.type="button";let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-tags-toggle-label"),a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-tags-count");i.append(s,a);let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tags-list"),p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-tags-empty");p.textContent=t("pptx.tags.noTags");let d=nt(e,t("pptx.tags.addTag"),()=>o.updateTagCollections(pptx.addTagToCollections(u)));r.append(i,l,p,d);let u=[],m=true,g=false,x=(v,S,y)=>{let b=e.createElement("input");return b.type="text",b.className="pptxv-tags-input",b.value=v,b.placeholder=S,b.setAttribute("aria-label",S),b.disabled=!g,b.addEventListener("change",()=>y(b.value)),b.addEventListener("keydown",C=>C.stopPropagation()),b},f=v=>{let S=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tags-row");if(S.append(x(v.name,t("pptx.tags.name"),y=>o.updateTagCollections(pptx.updateTagInCollections(u,v.colIdx,v.tagIdx,"name",y))),x(v.value,t("pptx.tags.value"),y=>o.updateTagCollections(pptx.updateTagInCollections(u,v.colIdx,v.tagIdx,"value",y)))),g){let y=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-tags-remove");y.type="button",y.textContent="\xD7",y.title=t("pptx.tags.deleteTag"),y.setAttribute("aria-label",t("pptx.tags.deleteTag")),y.addEventListener("click",()=>o.updateTagCollections(pptx.deleteTagFromCollections(u,v.colIdx,v.tagIdx))),S.appendChild(y);}return S},h=()=>{let v=pptx.flattenTagCollections(u);a.textContent=String(v.length),s.textContent=`${m?"\u25B8":"\u25BE"} ${t("pptx.tags.title")}`,i.setAttribute("aria-expanded",String(!m)),l.hidden=m||v.length===0,p.hidden=m||v.length>0,d.hidden=m||!g,d.disabled=!g,!m&&(l.textContent="",l.append(...v.map(f)));};return i.addEventListener("click",()=>{m=!m,h();}),{el:n,update(v){u=v.tagCollections,g=v.editable,h();}}}function jh(e,t){let{el:o,body:n}=ve(e,t("pptx.documentProperties.notesHandoutHeading")),r=lt(e,t("pptx.documentProperties.notesSize")),i=lt(e,t("pptx.master.notesMasterTitle")),s=lt(e,t("pptx.master.handoutMasterTitle"));n.append(r.el,i.el,s.el);let a=t("pptx.digitalSignatures.notAvailable"),l=p=>p===void 0?a:`${p} ${t("pptx.notesMaster.placeholders")}`;return {el:o,update(p){r.value.textContent=p.notesCanvasSize?`${p.notesCanvasSize.width} \xD7 ${p.notesCanvasSize.height}px`:a,i.value.textContent=l(p.notesPlaceholderCount),s.value.textContent=l(p.handoutPlaceholderCount);}}}function Yh(e,t,o){let{el:n,body:r}=ve(e,t("pptx.documentProperties.documentHeading")),i=lt(e,t("pptx.properties.titleLabel")),s=lt(e,t("pptx.properties.author")),a=nt(e,t("pptx.ribbon.documentProperties"),()=>o.openDocumentProperties());return r.append(i.el,s.el,a),{el:n,update(l){i.value.textContent=l.docTitle||"-",s.value.textContent=l.docAuthor||"-";}}}function el(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-deck");n.dataset.pptxChrome="deck-properties";let r=[Ns(e,t,o),Ks(e,t,o),$s(e,t,o),Ws(e,t,o),Zs(e,t,o),jh(e,t),Yh(e,t,o),Js(e,t,o),Ys(e,t,o),js(e,t,o)],i=["presentation","theme","themeOverride","slideSize","slideTransition","notesHandout","document","tags","slideBackground","templateBackground"];for(let[s,a]of r.entries())a.el.dataset.pptxInspectorCard=i[s];return n.append(...r.map(s=>s.el)),{el:n,update(s){for(let a of r)a.update(s);},setVisible(s){n.hidden=!s;}}}function Xh(e){return (0, chunkQWQOQXPP_cjs.a.hasTextProperties)(e)&&e.text?e.text.slice(0,24):e.type}function tl(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-elements"),r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h4","pptxv-inspector-section-title");r.textContent=t("pptx.inspector.layerOrder"),n.appendChild(r);let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-layer-list");n.appendChild(i);let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-inspector-empty");return s.textContent=t("pptx.selectionPane.empty"),n.appendChild(s),{el:n,update(a){i.replaceChildren(),s.hidden=a.elements.length>0,[...a.elements].reverse().forEach((l,p)=>{let d=a.elements.length-p-1,u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-inspector-layer-row");u.type="button",u.title=`${l.type}: ${l.id}`,u.classList.toggle("is-selected",a.selectedIds.includes(l.id));let m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-inspector-layer-num");m.textContent=String(d+1);let g=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-inspector-layer-label");g.textContent=Xh(l),u.append(m,g),u.addEventListener("click",()=>o(l.id)),i.appendChild(u);});}}}function It(e,t,o){pptx.registerPptxWebControls();let n=e.createElement("pptx-ui-color-grid");n.className="pptxv-recent-colors",n.dataset.testid="pptx-color-recent",n.addEventListener("office-color-pick",i=>o(i.detail.color));let r=i=>{let s=pptx.recentColorsGridView(i,t);n.palette=s.palette,n.standardColors=s.standardColors,n.recentColors=s.recentColors,n.recentHeading=s.recentHeading,n.recentLabel=s.recentLabel,n.label=s.label,n.hidden=i.length===0;};return r([]),{el:n,setColors(i){r(i??[]);},setDisabled(i){n.disabled=i;}}}function Ge(e,t,o){pptx.registerPptxWebControls();let n=e.createElement("pptx-ui-color-grid"),r=t("pptx.colorPicker.themeColors");n.className="pptxv-theme-swatch-grid",n.standardColors=[],n.themeHeading=r,n.label=r;let i,s,a=pptx.buildThemeColorSwatchGrid(void 0,t),l=()=>{let p=pptx.themeColorGridView(a,i,s);n.palette=p.palette,n.selectedTheme=p.selectedTheme,n.hidden=a.length===0;};return n.addEventListener("office-color-pick",p=>{let d=pptx.themeColorGridCommit(a,p.detail);d&&o(d);}),l(),{el:n,setThemeColorMap(p){a=pptx.buildThemeColorSwatchGrid(p,t),l();},setSelected(p,d){i=p,s=d,l();},setDisabled(p){n.disabled=p;}}}function nl(e,t,o){let n=e.createElement("div");n.className="pptxv-inspector-connector-arrows";let r=pptx.CONNECTOR_ARROW_CONTROLS.map(i=>{let s=iv(e,t,o,i);return n.appendChild(s.select.parentElement),s});return {el:n,update(i){n.hidden=!i.isConnector;for(let{control:s,select:a}of r){let l=i.shapeStyle?.[s.styleKey];a.value=typeof l=="string"&&l.length>0?l:s.fallback,a.disabled=!i.canShape||!i.arrowheadsChangeable;}}}}function iv(e,t,o,n){let r=re(e);for(let s of n.values){let a=e.createElement("option");a.value=s,a.textContent=pptx.schemaLabel(n.optionLabelKeys,s,t),r.appendChild(a);}r.addEventListener("change",()=>o.setShapeStyle(pptx.connectorArrowPatch(n,r.value)));let i=e.createElement("label");return i.textContent=t(n.labelKey),r.setAttribute("aria-label",t(n.labelKey)),i.appendChild(r),{control:n,select:r}}function rl(e,t,o,n={}){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-shape-effects"),i=We(e,{label:t("pptx.shape.type"),options:pptx.SHAPE_PRESET_DEFS.map(l=>({value:l.type,label:t(l.i18nKey)})),onChange:l=>o.setShapeType(l)});(n.shapeType??r).appendChild(i.el);let s=oe(e,t,{sections:pptx.SHAPE_EFFECT_SECTIONS,onPatch:l=>o.setShapeStyle(l),onPreview:(l,p)=>o.previewShapeStyle(l,p),lookup:l=>o.shapeStyleOf(l),onColorCommit:o.pushRecentColor});r.appendChild(s.el);let a=nl(e,t,o);return (n.arrows??r).appendChild(a.el),{el:r,update(l){s.update(l.shapeStyle,!l.canShape,l.elementId),i.setValue(l.shapeType??"rect"),i.el.hidden=!l.shapeType,i.setDisabled(!l.canShape),a.update(l);}}}function vr(e,t,o,n,...r){let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-color-group");i.setAttribute("role","group"),i.setAttribute("aria-label",o);let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-row"),a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-inspector-row-label");return a.textContent=o,s.append(a,n),i.append(s,...r),t.appendChild(i),i}function il(e,t,o,n){let r,i=A=>{let P=pptx.shapeFillPatch(r,A);P&&n.setShapeStyle(P);},s=oe(e,t,{sections:pptx.SHAPE_FILL_MODE_SECTIONS,onPatch:A=>n.setShapeStyle(A)});o.appendChild(s.el);let a=ke(e,{label:t("pptx.inspector.fill"),onInput:A=>n.liveColor("fill","input",A),onCommit:A=>n.liveColor("fill","change",A),onBlur:A=>n.liveColor("fill","blur",A)},"#4f86ff"),l=Ge(e,t,A=>n.setShapeFill(A.hex,A.ref)),p=It(e,t,n.setShapeFill),d=vr(e,o,t("pptx.inspector.fill"),a.el,l.el,p.el),u=oe(e,t,{sections:pptx.SHAPE_FILL_OPTIONS_SECTIONS,onPatch:A=>n.setShapeStyle(A)});o.appendChild(u.el);let m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-gradient"),g=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-gradient-stops"),x=ne(e,{label:t("pptx.gradient.addStop"),text:t("pptx.gradient.addStop"),onClick:()=>i({type:"addStop"})});m.append(g,x.btn),o.appendChild(m);let f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-pattern"),h=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-pattern-grid");h.setAttribute("role","group"),h.setAttribute("aria-label",t("pptx.table.patternPreset"));let v=(A,P)=>ke(e,{label:P,onInput:M=>i({type:A,hex:M}),onCommit:n.pushRecentColor}),S=v("patternForeground",t("pptx.fillAdvanced.foregroundColor")),y=v("patternBackground",t("pptx.fillAdvanced.backgroundColor"));f.append(h,S.el,y.el),o.appendChild(f);let b=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-pattern"),C=e.createElement("input");C.type="text",C.className="pptxv-field-input",C.dataset.testid="fill-image-url",C.placeholder="https://example.com/image.png",C.setAttribute("aria-label",t("pptx.fillAdvanced.imageUrl")),C.addEventListener("change",()=>i({type:"imageUrl",url:C.value}));let E=e.createElement("input");E.type="file",E.accept="image/*",E.setAttribute("aria-label",t("pptx.fillAdvanced.orChooseFile")),E.addEventListener("change",()=>{let A=E.files?.[0];if(!A)return;let P=new FileReader;P.onload=()=>i({type:"imageUrl",url:String(P.result)}),P.readAsDataURL(A);}),b.append(C,E),o.appendChild(b);let w=(A,P,M)=>{g.replaceChildren();for(let k of A){let D=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-row");D.dataset.testid="fill-gradient-stop";let H=ke(e,{label:t("pptx.gradient.stops"),onInput:O=>i({type:"stopColor",index:k.index,hex:O}),onCommit:n.pushRecentColor},k.color),F=ye(e,{label:t("pptx.gradient.position"),min:0,max:100,onCommit:O=>i({type:"stopPosition",index:k.index,position:O})});F.setValue(k.position);let L=ye(e,{label:t("pptx.strokeEffects.fillOpacity"),min:0,max:100,onCommit:O=>i({type:"stopOpacity",index:k.index,opacity:O})});L.setValue(k.opacity);let N=ne(e,{label:t("pptx.gradient.removeStop"),text:"\u2715",onClick:()=>i({type:"removeStop",index:k.index})});H.setDisabled(M),F.setDisabled(M),L.setDisabled(M),N.setDisabled(M||!k.removable),D.append(H.el,F.el,L.el,N.btn);let V=Ge(e,t,O=>i({type:"stopColor",index:k.index,hex:O.hex,ref:O.ref}));V.setThemeColorMap(P.themeColorMap),V.setSelected(k.colorRef,k.color),V.setDisabled(M),g.append(D,V.el);}},T=(A,P)=>{h.replaceChildren();for(let M of A.swatches){let k=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-inspector-pattern-swatch");k.type="button",k.dataset.testid="fill-pattern-swatch",k.title=t(M.labelKey),k.setAttribute("aria-label",t(M.labelKey)),k.setAttribute("aria-pressed",String(M.selected)),k.disabled=P,M.backgroundImage&&(k.style.backgroundImage=M.backgroundImage),k.addEventListener("click",()=>i({type:"patternPreset",preset:M.value})),h.appendChild(k);}S.setValue(A.foreground),y.setValue(A.background),S.setDisabled(P),y.setDisabled(P);};return {update(A){r=A.shapeStyle;let P=!A.canShape,M=pptx.resolveShapeFillView(r);s.update(r,P),u.update(r,P),d.hidden=!M.color,a.setValue(A.fillColor),a.setDisabled(P),l.setThemeColorMap(A.themeColorMap),l.setSelected(A.fillColorRef,A.fillColor),l.setDisabled(P),p.setColors(A.recentColors??[]),p.setDisabled(P),m.hidden=!M.stops,x.setDisabled(P),w(M.stops??[],A,P),f.hidden=!M.pattern,M.pattern?T(M.pattern,P):h.replaceChildren(),b.hidden=!M.image,C.value=M.image?.url??"",C.disabled=P,E.disabled=P;}}}function al(e,t,o,n,r){let i=o(t("pptx.shape.fillStroke")),s=r?.outline??i,a=r?.effects??i,l=[...new Set([i,s,a,...r?.shapeType?[r.shapeType]:[]])];i.setAttribute("data-pptx-inspector-section","fill-stroke");let p=il(e,t,i,n),d=ke(e,{label:t("pptx.inspector.line"),onInput:f=>n.liveColor("line","input",f),onCommit:f=>n.liveColor("line","change",f),onBlur:f=>n.liveColor("line","blur",f)},"#1e3a8a"),u=Ge(e,t,f=>n.setShapeStroke(f.hex,f.ref)),m=It(e,t,n.setShapeStroke);vr(e,s,t("pptx.inspector.line"),d.el,u.el,m.el);let g=oe(e,t,{sections:pptx.SHAPE_LINE_SECTIONS,onPatch:f=>n.setShapeStyle(f)});s.appendChild(g.el);let x=rl(e,t,n,r?{arrows:s,...r.shapeType?{shapeType:r.shapeType}:{}}:{});return a.appendChild(x.el),{el:i,update(f){for(let h of l)h.hidden=!f.hasSelection||!f.canShape;p.update(f),d.setValue(f.strokeColor),d.setDisabled(!f.canShape),g.update(f.shapeStyle,!f.canShape),u.setThemeColorMap(f.themeColorMap),u.setSelected(f.strokeColorRef,f.strokeColor),u.setDisabled(!f.canShape),m.setColors(f.recentColors??[]),m.setDisabled(!f.canShape),x.update(f);}}}function sl(e,t,o,n,r){let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-format-sections");i.setAttribute("role","group"),i.setAttribute("aria-label",t("pptx.formatPane.sections")),i.style.display="flex",i.style.flexDirection="column";let s="slide",a=[],l=[],p=false,d=new Map;for(let x of pptx.FORMAT_SECTION_IDS){let f=e.createElement("pptx-ui-format-section");f.setAttribute(pptx.FORMAT_SECTION_ATTRIBUTE,x),f.hidden=true,f.addEventListener("office-section-toggle",h=>{o.setOpen(s,x,h.detail.open);}),d.set(x,f),i.appendChild(f);}let u=x=>d.get(x),m=()=>{let x=o.getSnapshot();for(let h of a)u(h.id).open=pptx.formatSectionOpen(x,s,h);if(!x.request||!p)return;let f=o.takeRequest(s,l);f&&requestAnimationFrame(()=>pptx.revealFormatSection(i,f.section,f));},g=o.subscribe(()=>{if(p&&!i.isConnected){g();return}o.getSnapshot().request&&r(),m();});return {el:i,host:u,into:x=>f=>{let h=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-section"),v=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h4","pptxv-inspector-section-title");return v.textContent=f,h.appendChild(v),u(x).appendChild(h),h},layout(x){s=pptx.resolveFormatCategory(x),a=pptx.resolveFormatSections(x),i.setAttribute("data-pptx-format-sections",s);let f=new Set(a.map(v=>v.id));for(let[v,S]of d)f.has(v)||(S.hidden=true);l=[],a.forEach((v,S)=>{let y=u(v.id);i.children[S]!==y&&i.insertBefore(y,i.children[S]??null),y.label=t(v.labelKey),y.mixed=pptx.isFormatSectionMixed(x,v.id),y.mixedLabel=t("pptx.formatPane.mixed"),y.hidden=![...y.children].some(b=>!b.hidden),y.hidden||l.push(v);}),p=true,o.noteCategory(s)&&!o.getSnapshot().request&&(n.scrollTop=0),m();},destroy:g}}function ll(e,t,o){let n=o(t("pptx.elementType.group")),r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-muted-text");return n.appendChild(r),{el:n,update(i){n.hidden=!i.isGroup,i.isGroup&&(r.textContent=i.groupChildCount!==void 0?t("pptx.group.childCount",{count:i.groupChildCount}):t("pptx.group.groupedElement"));}}}function pl(e,t,o,n){let r=o(t("pptx.inspector.image")),i=e.createElement("button");i.type="button",i.textContent=t("pptx.image.replaceImage"),i.addEventListener("click",n.replaceImage);let s=e.createElement("button");s.type="button",s.textContent=t("pptx.image.resetImage"),s.addEventListener("click",n.resetImage),r.append(i,s);let a=e.createElement("button");a.type="button",a.textContent=t("pptx.image.resetCrop"),a.addEventListener("click",n.resetCrop);let l=v=>n.patchSelectedElement(v),p=oe(e,t,{sections:pptx.PICTURE_ADJUSTMENT_SECTIONS,onPatch:l}),d=oe(e,t,{sections:pptx.PICTURE_CROP_SECTIONS,onPatch:l,sectionClassName:"pptxv-inspector-grid"}),u=oe(e,t,{sections:pptx.ELEMENT_ALT_TEXT_SECTIONS,onPatch:l});r.appendChild(p.el);let m=oe(e,t,{sections:pptx.PICTURE_ARTISTIC_SECTIONS,onPatch:l}),g=oe(e,t,{sections:pptx.PICTURE_EFFECT_SECTIONS,onPatch:l,onColorCommit:v=>n.pushRecentColor(v)}),x,f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-duotone-presets"),h=pptx.DUOTONE_PRESETS.map(v=>{let S=e.createElement("button");return S.type="button",S.className="pptxv-duotone-preset",S.dataset.testid="picture-duotone-preset",S.title=t(v.labelKey),S.setAttribute("aria-label",t(v.labelKey)),S.style.background=`linear-gradient(135deg, ${v.shadow} 50%, ${v.highlight} 50%)`,S.addEventListener("click",()=>{x&&l(pptx.pictureDuotonePresetPatch(x,v));}),S});return f.append(...h),r.append(m.el,g.el,f),r.append(d.el,a,u.el),{el:r,update(v){r.hidden=!v.hasSelection||!v.isImage;let S=v.selectedElement;x=S;for(let y of h)y.disabled=!v.isImage;S&&(p.update(S,!v.isImage,S.id),d.update(S,!v.isImage||!v.croppable,S.id),u.update(S,!v.isImage,S.id),g.update(S,!v.isImage,S.id),m.update(S,!v.isImage,S.id)),i.disabled=!v.isImage,s.disabled=!v.isImage||!v.imageResettable,a.disabled=!v.isImage||!v.croppable;}}}function dl(e,t){let o=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-media-timeline"),n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-media-timeline-times"),r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-media-timeline-time"),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-media-timeline-time");n.append(r,i);let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-media-timeline-bar"),a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-media-timeline-region"),l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-media-timeline-playhead"),p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-media-timeline-handle is-start"),d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-media-timeline-handle is-end"),u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-media-timeline-marks");s.append(a,u,l,p,d),o.append(n,s);let m={duration:0,trimStartMs:0,trimEndMs:0,canEdit:false},g=f=>{let h=s.getBoundingClientRect();return pptx.mediaTimeFromPointer(f,h.left,h.width,m.duration||1)};s.addEventListener("click",f=>{f.target===p||f.target===d||t.onSeek(g(f.clientX));});let x=(f,h)=>{f.addEventListener("pointerdown",v=>{if(!m.canEdit)return;v.preventDefault(),v.stopPropagation(),f.setPointerCapture(v.pointerId);let S=b=>{let C=pptx.mediaTrimRangeForDrag(h,g(b.clientX),m.duration,m.trimStartMs,m.trimEndMs);t.onTrimChange(Math.round(C.trimStartMs),Math.round(C.trimEndMs));},y=()=>{f.removeEventListener("pointermove",S),f.removeEventListener("pointerup",y),f.removeEventListener("pointercancel",y);};f.addEventListener("pointermove",S),f.addEventListener("pointerup",y),f.addEventListener("pointercancel",y);});};return x(p,"start"),x(d,"end"),{el:o,update(f){m=f;let h=pptx.mediaTimelineGeometry(f.duration,f.trimStartMs,f.trimEndMs,f.currentTime),v=pptx.mediaTrimEndSeconds(f.duration,f.trimEndMs);r.textContent=pptx.formatMediaTime(f.trimStartMs/1e3),i.textContent=pptx.formatMediaTime(v),a.style.left=`${h.startPercent}%`,a.style.width=`${Math.max(0,h.endPercent-h.startPercent)}%`,l.style.left=`${h.playheadPercent}%`,p.style.left=`${h.startPercent}%`,d.style.left=`${h.endPercent}%`,p.hidden=!f.canEdit,d.hidden=!f.canEdit,u.textContent="";let S=f.duration>0?f.duration:1;for(let y of f.bookmarks){let b=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-media-timeline-mark");b.type="button",b.style.left=`${Math.max(0,Math.min(100,y.time/S*100))}%`,b.title=y.label??"",b.setAttribute("aria-label",y.label||pptx.formatMediaTime(y.time)),b.addEventListener("click",C=>{C.stopPropagation(),t.onSeek(y.time);}),u.appendChild(b);}}}}function xl(e,t,o,n){let r=o(t("pptx.media.title")),i,s=()=>{let y=Number.isFinite(a.duration)?a.duration:0,b=i?.metadata?.duration??0;return (y||b)*1e3},a=e.createElement("video");a.controls=true,a.preload="metadata",a.className="pptxv-media-preview",a.addEventListener("loadedmetadata",()=>{n.setMediaProperties({metadata:{duration:Number.isFinite(a.duration)?a.duration:void 0,videoWidth:a.videoWidth||void 0,videoHeight:a.videoHeight||void 0}}),S(),u();});let l=e.createElement("img");l.className="pptxv-media-poster",l.alt=t("pptx.media.posterFrame");let p=oe(e,t,{sections:pptx.MEDIA_PLAYBACK_SECTIONS,onPatch:y=>n.setMediaProperties(y)}),d=oe(e,t,{sections:pptx.MEDIA_TRIM_SECTIONS,onPatch:y=>n.setMediaProperties(y)}),u=()=>{i&&d.update({media:i,durationMs:s()},!h,i.id);},m=e.createElement("button");m.type="button",m.className="pptxv-media-reset-trim",m.textContent=t("pptx.media.resetTrim"),m.addEventListener("click",()=>n.setMediaProperties(pptx.mediaTrimResetPatch()));let g=ml(e,t("pptx.media.bookmarks"));g.control.placeholder=pptx.formatMediaBookmarkTime(0),g.control.addEventListener("change",()=>n.setMediaProperties({bookmarks:ul(g.control.value).flatMap((y,b)=>{let[C="",...E]=y.split("|"),w=E.join("|").trim(),T=i?.bookmarks?.[b],A=pptx.parseMediaBookmarkTime(C,T?.time);return A===void 0?[]:[{id:T?.id??`bookmark-${b+1}`,time:A,label:w}]})}));let x=ml(e,t("pptx.media.captions"));x.control.placeholder="en | English | captions | captions.vtt",x.control.addEventListener("change",()=>n.setMediaProperties({captionTracks:ul(x.control.value).map((y,b)=>{let[C="",E="",w="captions",T=""]=y.split("|").map(A=>A.trim());return {id:`caption-${b+1}`,language:C,label:E,kind:w,src:T||void 0}})}));let f=e.createElement("output");f.className="pptxv-media-metadata";let h=false,v=dl(e,{onTrimChange:(y,b)=>{n.setMediaProperties({trimStartMs:y,trimEndMs:b});},onSeek:y=>{Number.isFinite(a.duration)&&(a.currentTime=y);}}),S=()=>{v.update({duration:Number.isFinite(a.duration)?a.duration:0,trimStartMs:i?.trimStartMs??0,trimEndMs:i?.trimEndMs??0,currentTime:a.currentTime||0,bookmarks:i?.bookmarks??[],canEdit:h});};return a.addEventListener("timeupdate",S),r.append(a,l,v.el,p.el,d.el,m,g.label,x.label,f),{el:r,update(y){r.hidden=!y.isMedia;let b=y.media;i=b,h=y.isMedia,S();let C=y.mediaPreviewUrl??"";a.src!==C&&(a.src=C),a.hidden=!C,a.poster=y.mediaPosterUrl??"",l.src=y.mediaPosterUrl??"",l.hidden=!y.mediaPosterUrl,b&&p.update(b,!y.isMedia,b.id),u(),g.control.value=(b?.bookmarks??[]).map(({time:E,label:w})=>`${pptx.formatMediaBookmarkTime(E)} | ${w}`).join(`
`),x.control.value=(b?.captionTracks??[]).map(({language:E,label:w,kind:T,src:A})=>`${E} | ${w} | ${T} | ${A??""}`).join(`
`),f.textContent=b?.metadata?`${b.metadata.duration??0}s, ${b.metadata.videoWidth??0} x ${b.metadata.videoHeight??0}, ${b.metadata.codecInfo??b.mediaMimeType??""}`:b?.mediaMimeType??"",m.hidden=!y.isMedia||!pptx.mediaTrimResetState(b,true).visible,g.control.disabled=!y.isMedia,x.control.disabled=!y.isMedia;}}}function ml(e,t){let o=e.createElement("label");o.textContent=t;let n=e.createElement("textarea");return n.rows=3,o.appendChild(n),{label:o,control:n}}function ul(e){return e.split(/\r?\n/).map(t=>t.trim()).filter(Boolean)}function fe(e,t,o,n){pptx.registerPptxWebControls();let r=e.createElement("pptx-ui-dialog-footer");return r.state={actions:o},r.addEventListener("dialog-footer-request",i=>n(i.detail.id)),t.append(r),r}function Ee(e,t,o){return fe(e,t,o,n=>o.find(r=>r.id===n)?.run())}function pt(e,t){if(!e)return t;let o,n=()=>{o?.(),o=void 0,t();};return o=e.own(n),n}function Re(e,t,o,n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-parity-backdrop");r.type="button",r.setAttribute("aria-label",t("pptx.common.close"));let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-parity-dialog");i.setAttribute("role","dialog"),i.setAttribute("aria-modal","true");let s=`pptxv-dialog-${crypto.randomUUID()}`;i.setAttribute("aria-labelledby",s);let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"header","pptxv-parity-header"),l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h2");l.id=s,l.textContent=o;let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");p.type="button",p.textContent="\xD7",p.setAttribute("aria-label",t("pptx.common.close")),a.append(l,p);let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-parity-body"),u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"footer","pptxv-parity-footer");i.append(a,d,u),e.body.append(r,i);let m=null,g=()=>{},x=pt(n?.regions,()=>{m?.destroy(),m=null,r.remove(),i.remove(),g();});return r.addEventListener("click",x),p.addEventListener("click",x),g=pptx.activateModalFocus(i,{initialFocus:p,onEscape:x}),m=n?.region?n.regions.mount(n.region,i,{close:x}):null,m&&(d.hidden=true,u.hidden=true),{backdrop:r,dialog:i,heading:l,body:d,footer:u,replaced:m!==null,close:x}}function dt(e,t,o,n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-parity-check"),i=le(e);return i.checked=n,r.append(i,e.createTextNode(o)),t.appendChild(r),i}function Yt(e,t,o,n,r){let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-parity-check"),s=Kt(e,n);return s.checked=r,s.setAttribute("aria-label",o),i.append(s,e.createTextNode(o)),t.appendChild(i),s}function Lo(e,t,o,n,r,i){for(let s of n){let a=Yt(e,t,s.label,o,s.value===r);a.value=s.value,a.addEventListener("change",()=>{a.checked&&i(s.value);});}}function gl(e,t,o,n,r){let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-parity-swatch-row");for(let s of o){let a=e.createElement("button");a.type="button",a.className="pptxv-parity-swatch",a.classList.toggle("is-active",s.key===n);let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-parity-swatch-preview");l.style.background=s.previewColor;let p=e.createElement("span");p.textContent=s.label,a.append(l,p),a.addEventListener("click",()=>r(s.key)),i.appendChild(a);}t.appendChild(i);}function Oo(e,t){let o=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-ole-edit-empty");return o.textContent=t,o}function fl(e,t,o,n){if(!o||o.rows.length===0)return Oo(e,t("pptx.ole.editDialog.emptySheet"));let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ole-edit-table-wrap"),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"table","pptxv-ole-edit-table"),s=e.createElement("tbody");return o.rows.forEach((a,l)=>{let p=e.createElement("tr");a.cells.forEach((d,u)=>{let m=e.createElement("td"),g=e.createElement("input");g.type="text",g.value=d.value,g.setAttribute("aria-label",t("pptx.ole.editDialog.cellEditLabel")),g.addEventListener("keydown",x=>x.stopPropagation()),g.addEventListener("blur",()=>{g.value!==d.value&&n(l,u,g.value);}),m.appendChild(g),p.appendChild(m);}),s.appendChild(p);}),i.appendChild(s),r.appendChild(i),r}function bl(e,t,o,n){if(!o||o.length===0)return Oo(e,t("pptx.ole.editDialog.emptyDocument"));let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ole-edit-paragraphs");return o.forEach((i,s)=>{let a=e.createElement("textarea");a.rows=2,a.value=i,a.addEventListener("keydown",l=>l.stopPropagation()),a.addEventListener("blur",()=>{a.value!==i&&n(s,a.value);}),r.appendChild(a);}),r}function hl(e,t,o,n){if(!o||o.length===0)return Oo(e,t("pptx.ole.editDialog.deckEmpty"));let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ole-edit-deck");for(let i of o){let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ole-edit-deck-slide"),a=e.createElement("span");a.className="pptxv-ole-edit-deck-caption",a.textContent=t("pptx.ole.editDialog.deckSlideLabel",{number:i.index+1}),s.appendChild(a),i.elements.length===0&&s.appendChild(Oo(e,t("pptx.ole.editDialog.deckEmpty")));for(let l of i.elements){let p=e.createElement("input");p.type="text",p.value=l.text,p.addEventListener("keydown",d=>d.stopPropagation()),p.addEventListener("blur",()=>{p.value!==l.text&&n(i.index,l.elementId,p.value);}),s.appendChild(p);}r.appendChild(s);}return r}function vl(e,t,o,n){let r=pptx.buildOleEditDialogDescriptor(o),i=Re(e,t,t(r.titleKey),n.regions&&{regions:n.regions});i.dialog.classList.add("pptxv-ole-edit-dialog");let s=o,a=y=>{s=y,y.oleContentDirty&&n.onUpdateElement(pptx.buildOleContentUpdatePatch(y));},l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-ole-edit-loading");l.textContent=t("pptx.ole.editDialog.loading");let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-ole-edit-error");p.textContent=t("pptx.ole.editDialog.saveError"),p.hidden=true;let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ole-edit-content");i.body.append(l,p,d);let u=()=>i.dialog.isConnected,m=()=>{u()&&(p.hidden=false);},g=y=>{u()&&d.replaceChildren(fl(e,t,y,(b,C,E)=>{(async()=>{try{let w=await(0,chunkQWQOQXPP_cjs.a.applyOleSheetCellEdit)(s,{row:b,col:C,value:E});a(w);let T=await(0,chunkQWQOQXPP_cjs.a.getOleSheetGrid)(w);g(T);}catch{m();}})();}));},x=y=>{u()&&d.replaceChildren(bl(e,t,y,(b,C)=>{(async()=>{try{let E=await(0,chunkQWQOQXPP_cjs.a.applyOleDocumentParagraphEdit)(s,b,C);a(E);let w=await(0,chunkQWQOQXPP_cjs.a.getOleDocumentParagraphs)(E);x(w);}catch{m();}})();}));},f=y=>{u()&&d.replaceChildren(hl(e,t,y,(b,C,E)=>{(async()=>{try{let w=await(0,chunkQWQOQXPP_cjs.a.applyOleNestedDeckElementTextEdit)(s,b,C,E);a(w);let T=await(0,chunkQWQOQXPP_cjs.a.getOleNestedDeckDetail)(w);f(T);}catch{m();}})();}));},h=()=>{let y=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-ole-edit-empty");y.textContent=t("pptx.ole.editDialog.unsupported"),d.replaceChildren(y);};(async()=>{let y=r.contentTab?.kind;try{y==="sheet"?g(await(0,chunkQWQOQXPP_cjs.a.getOleSheetGrid)(o)):y==="document"?x(await(0,chunkQWQOQXPP_cjs.a.getOleDocumentParagraphs)(o)):y==="deck"?f(await(0,chunkQWQOQXPP_cjs.a.getOleNestedDeckDetail)(o)):h();}catch{m();}finally{l.hidden=true;}})();let S=e.createElement("input");S.type="file",S.hidden=true,S.addEventListener("change",()=>{let y=S.files?.[0];S.value="",y&&(async()=>{try{let b=new Uint8Array(await y.arrayBuffer()),C=await(0,chunkQWQOQXPP_cjs.a.replaceOleFile)(s,b,y.name);a(C),i.close();}catch{m();}})();}),i.footer.appendChild(S),Ee(e,i.footer,[{id:"replace",label:t("pptx.ole.editDialog.replaceFile"),align:"start",run:()=>S.click()},{id:"save",label:t("pptx.ole.editDialog.save"),variant:"primary",run:()=>i.close()}]);}function Sl(e,t,o,n){let r=o(t("pptx.ole.title"));r.classList.add("pptxv-ole-info");let i,s=e.createElement("button");s.type="button",s.textContent=t("pptx.ole.editContent"),s.addEventListener("click",()=>{i&&vl(e,t,i,{onUpdateElement:p=>n.setOleContent(p),regions:n.getDialogRegions?.()});}),r.appendChild(s);let a=oe(e,t,{sections:pptx.OLE_OBJECT_NAME_SECTIONS,onPatch:p=>n.patchSelectedElement(p)});r.appendChild(a.el);let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ole-rows");return r.appendChild(l),{el:r,update(p){r.hidden=!p.isOle,p.isOle&&(i=p.oleElement,s.hidden=p.isLocked||p.oleIsLinked,p.oleElement&&a.update(p.oleElement,false,p.oleElement.id),l.replaceChildren(...pptx.resolveOleSummaryRows(p.oleElement??{type:"shape"}).map(d=>{let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ole-row"),m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");m.textContent=t(d.labelKey);let g=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-ole-value");return g.textContent=d.valueKey?t(d.valueKey):d.value??"",g.title=d.value??"",d.id==="linkStatus"&&(g.classList.add("pptxv-ole-badge"),g.classList.toggle("is-linked",p.oleIsLinked)),u.append(m,g),u})));}}}function yl(e,t,o,n,r,i){let s=o(t("pptx.arrange.positionSize"));s.setAttribute("data-pptx-inspector-section","transform");let a=s.querySelector(".pptxv-inspector-section-title"),l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-lock-row");a?(s.insertBefore(l,a),l.appendChild(a)):s.insertBefore(l,s.firstChild);let p=ne(e,{label:t("pptx.inspector.lock"),icon:"lock-open",className:"pptxv-inspector-lock-btn",onClick:r});(i??l).appendChild(p.btn);let d=oe(e,t,{sections:pptx.ELEMENT_GEOMETRY_SECTIONS,onPatch:g=>n(g),sectionClassName:"pptxv-inspector-grid"});s.appendChild(d.el);let u=oe(e,t,{sections:g=>pptx.sizePositionSections(g).slice(1),onPatch:g=>n(g),sectionClassName:"pptxv-inspector-grid"});s.appendChild(u.el);let m=e.createElement("pptx-ui-zoom-cover");return m.addEventListener("zoom-cover-patch",g=>n(g.detail)),s.appendChild(m),{el:s,update(g){s.hidden=!g.hasSelection,i&&(i.hidden=!g.hasSelection),d.update({x:g.x,y:g.y,width:g.width,height:g.height,rotation:g.rotation},!g.hasSelection);let x=g.selectedElement;m.state={element:x,translate:t,disabled:!g.hasSelection},u.el.hidden=x?.type!=="zoom",x?.type==="zoom"&&!u.el.hidden&&u.update(x,!g.hasSelection),p.setActive(g.isLocked),p.setDisabled(!g.hasSelection);let f=t(g.isLocked?"pptx.inspector.unlock":"pptx.inspector.lock");p.btn.title=f,p.btn.setAttribute("aria-label",f),p.btn.replaceChildren(chunkLRW2J5GY_cjs.a(e,g.isLocked?"lock":"lock-open"));}}}function Cl(e,t,o,n){pptx.registerPptxWebControls();let r=o(t("pptx.shape.quickStyles")),i=e.createElement("pptx-ui-ribbon-gallery");return i.setAttribute("mode","panel"),i.setAttribute("compact",""),i.translateLabel=(s,a)=>t(s,a?{...a}:void 0),i.descriptor=pptx.buildQuickStylesGallery(),i.addEventListener("gallery-pick",s=>{let a=pptx.quickStyleShapeStyle(s.detail.itemId);a&&n.setShapeStyle(a);}),r.appendChild(i),{el:r,update(s){r.hidden=!s.canShape,i.disabled=!s.canShape;}}}function wl(e,t,o,n){let r=o(t("pptx.smartart.title")),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-smartart-label");i.textContent=t("pptx.smartart.switchLayout"),r.appendChild(i);let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-smartart-layout-grid"),a=new Map;for(let u of chunkQWQOQXPP_cjs.a.SWITCHABLE_LAYOUT_TYPES){let m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-smartart-layout-button");m.type="button",m.dataset.testid=`smartart-layout-${u}`,m.textContent=pptx.schemaLabel(pptx.SMARTART_LAYOUT_LABEL_KEYS,u,t),m.addEventListener("click",()=>n.setSmartArtLayout(u)),a.set(u,m),s.appendChild(m);}r.appendChild(s);let l=We(e,{label:t("pptx.smartart.colorScheme"),options:[],onChange:n.setSmartArtColorScheme}),p=l.el.querySelector("pptx-ui-select");p&&(p.dataset.testid="smartart-color-scheme"),r.appendChild(l.el),pptx.registerPptxWebControls();let d=e.createElement("pptx-ui-smartart-text-pane");return d.dataset.testid="smartart-text-pane",d.addEventListener("pptx-smartart-data-change",u=>{let{smartArtData:m,recentColor:g}=u.detail;n.replaceSmartArtData(m),g&&n.pushRecentColor(g);}),r.appendChild(d),{el:r,update(u){r.hidden=!u.isSmartArt;let m=u.smartArtData?.resolvedLayoutType;for(let[x,f]of a)f.disabled=!u.isSmartArt,f.classList.toggle("is-active",x===m),f.setAttribute("aria-pressed",String(x===m));let g=pptx.smartArtInspectorColors(u.smartArtData,t);l.setOptions(g.options),l.setValue(g.value),l.setDisabled(!u.isSmartArt),d.state={smartArtData:u.isSmartArt?u.smartArtData:void 0,canEdit:true,translate:t};}}}function El(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-inspector-section pptxv-table-grid");n.setAttribute("aria-label",t("pptx.tableDataEditor.ariaLabel"));let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-table-grid-header"),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h4","pptxv-inspector-section-title");i.textContent=t("pptx.inspector.tableData");let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-table-grid-toolbar");r.append(i,s);let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-table-grid-scroll"),l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-table-grid-body");l.setAttribute("role","grid"),a.appendChild(l),n.append(r,a);let p,d,u=true,m=P=>{!p||P===p||!P.tableData||o.setTableData(P.tableData,P.rawXml);},g=(P,M,k)=>{let D=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-table-grid-btn");return D.type="button",D.textContent=t(`pptx.tableDataEditor.${P}`),D.title=t(`pptx.tableDataEditor.${M}`),D.addEventListener("click",()=>{p&&m(k(p));}),D},x=g("addRowLabel","addRowTitle",pptx.appendTableElementRow),f=g("removeRowLabel","removeRowTitle",pptx.removeLastTableElementRow),h=g("addColumnLabel","addColumnTitle",pptx.appendTableElementColumn),v=g("removeColumnLabel","removeColumnTitle",pptx.removeLastTableElementColumn);s.append(x,f,h,v);let S=P=>{let M=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-table-grid-head");M.setAttribute("role",P.role),P.role==="rowheader"&&M.classList.add("pptxv-table-grid-gutter");let k=e.createElement("span");if(k.textContent=P.text,M.appendChild(k),u&&P.canRemove){let D=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-table-grid-remove");D.type="button",D.textContent="\xD7",D.title=P.removeLabel,D.setAttribute("aria-label",P.removeLabel),D.addEventListener("click",P.onRemove),M.appendChild(D);}return M},y=P=>{let M=e.createElement("input");return M.type="text",M.className="pptxv-table-grid-input",M.value=P.text,M.disabled=!u,M.dataset.pptxRow=String(P.rowIndex),M.dataset.pptxCol=String(P.colIndex),M.setAttribute("aria-label",t("pptx.tableDataEditor.cellAriaLabel",{row:P.rowIndex+1,column:P.colIndex+1})),M.addEventListener("change",()=>{p&&m(pptx.setTableElementCellText(p,P.rowIndex,P.colIndex,M.value));}),M.addEventListener("keydown",k=>k.stopPropagation()),M},b=(P,M)=>S({role:"columnheader",text:String(P+1),removeLabel:t("pptx.tableDataEditor.removeColumnN",{number:P+1}),canRemove:M,onRemove:()=>{p&&m(pptx.removeTableElementColumn(p,P));}}),C=(P,M)=>S({role:"rowheader",text:String(P+1),removeLabel:t("pptx.tableDataEditor.removeRowN",{number:P+1}),canRemove:M,onRemove:()=>{p&&m(pptx.removeTableElementRow(p,P));}}),E=P=>{let M=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-table-grid-row");M.setAttribute("role","row");let k=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-table-grid-head pptxv-table-grid-gutter");k.setAttribute("role","columnheader"),M.appendChild(k);for(let D of P.colIndices)M.appendChild(b(D,P.canRemoveColumn));return M},w=P=>{l.textContent="",l.appendChild(E(P));for(let M of P.rows){let k=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-table-grid-row");k.setAttribute("role","row"),k.appendChild(C(M.rowIndex,P.canRemoveRow));for(let D of M.cells){let H=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-table-grid-cell");H.setAttribute("role","gridcell"),H.appendChild(y(D)),k.appendChild(H);}l.appendChild(k);}},T=()=>{let P=e.activeElement;if(!P||P.tagName!=="INPUT"||!l.contains(P))return null;let{pptxRow:M,pptxCol:k}=P.dataset;return M!==void 0&&k!==void 0?[M,k]:null},A=()=>{s.hidden=!u;for(let P of l.querySelectorAll("input"))P.disabled=!u;for(let P of l.querySelectorAll(".pptxv-table-grid-remove"))P.hidden=!u;};return {el:n,update(P){p=P.tableElement;let M=p?pptx.buildTableDataGrid(p):void 0,k=P.hasSelection&&P.isTable&&M!==void 0&&M.rowCount>0&&M.colCount>0;if(n.hidden=!k,!k||!M||!p){d=void 0,l.textContent="";return}if(s.hidden=!u,x.disabled=!u,h.disabled=!u,f.disabled=!u||!M.canRemoveRow,v.disabled=!u||!M.canRemoveColumn,p.tableData===d)return;let D=T();d=p.tableData,w(M),D&&l.querySelector(`input[data-pptx-row="${D[0]}"][data-pptx-col="${D[1]}"]`)?.focus();},setEditable(P){u=P,A(),d=void 0;}}}function Tl(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tsef"),r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tsef-group"),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-tsef-hdg");i.textContent=t("pptx.tableStyleEditor.fillSection");let s=e.createElement("input");s.type="color",s.addEventListener("input",()=>o({kind:"fillColor",hex:s.value,ref:void 0}));let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-tsef-check"),l=le(e);l.addEventListener("change",()=>o({kind:"fillNone",noFill:l.checked})),a.append(l,e.createTextNode(t("pptx.tableStyleEditor.noFill")));let p=Ge(e,t,b=>o({kind:"fillColor",hex:b.hex,ref:b.ref}));r.append(i,s,a,p.el);let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tsef-group"),u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-tsef-hdg");u.textContent=t("pptx.tableStyleEditor.textSection");let m=yr(e,t("pptx.format.bold"),()=>o({kind:"textBold",value:!m.classList.contains("active")})),g=yr(e,t("pptx.format.italic"),()=>o({kind:"textItalic",value:!g.classList.contains("active")})),x=yr(e,t("pptx.format.underline"),()=>o({kind:"textUnderline",value:!x.classList.contains("active")})),f=e.createElement("input");f.type="color",f.addEventListener("input",()=>o({kind:"textColor",hex:f.value,ref:void 0}));let h=Ge(e,t,b=>o({kind:"textColor",hex:b.hex,ref:b.ref}));d.append(u,m,g,x,f,h.el);let v=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tsef-group"),S=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-tsef-hdg");S.textContent=t("pptx.tableStyleEditor.bordersSection");let y=new Map;for(let b of pptx.TABLE_STYLE_BORDER_SIDES){let C=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tsef-border-row"),E=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-tsef-side-lbl");E.textContent=t(pptx.TABLE_STYLE_BORDER_SIDE_LABEL_KEYS[b]);let w=e.createElement("input");w.type="color",w.addEventListener("input",()=>o({kind:"borderColor",side:b,hex:w.value,ref:void 0}));let T=e.createElement("input");T.type="number",T.min="0",T.max="20",T.addEventListener("change",()=>o({kind:"borderWidth",side:b,width:Number(T.value)}));let A=re(e);for(let k of pptx.TABLE_STYLE_DASH_PRESETS){let D=e.createElement("option");D.value=k,D.textContent=k,A.appendChild(D);}A.addEventListener("change",()=>o({kind:"borderDash",side:b,dash:A.value}));let P=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-tsef-check"),M=le(e);M.addEventListener("change",()=>o({kind:"borderNone",side:b,noFill:M.checked})),P.append(M,e.createTextNode(t("pptx.tableStyleEditor.noBorder"))),C.append(E,w,T,A,P),v.appendChild(C),y.set(b,{color:w,width:T,dash:A,noFill:M});}return n.append(r,d,v),{el:n,update(b,C,E){if(s.value=b.fill.color.hex,s.disabled=!E,l.checked=b.fill.noFill,l.disabled=!E,p.setThemeColorMap(C),p.setSelected(b.fill.color.ref,b.fill.color.hex),p.setDisabled(!E),d.hidden=!b.hasTextAndBorders,v.hidden=!b.hasTextAndBorders,!!b.hasTextAndBorders){m.classList.toggle("active",b.text.bold),g.classList.toggle("active",b.text.italic),x.classList.toggle("active",b.text.underline);for(let w of [m,g,x])w.disabled=!E;f.value=b.text.color.hex,f.disabled=!E,h.setThemeColorMap(C),h.setSelected(b.text.color.ref,b.text.color.hex),h.setDisabled(!E);for(let[w,T]of y){let A=b.borders[w];T.color.value=A.color.hex,T.color.disabled=!E,T.width.value=String(A.width),T.width.disabled=!E,T.dash.value=A.dash,T.dash.disabled=!E,T.noFill.checked=A.noFill,T.noFill.disabled=!E;}}}}}function yr(e,t,o){let n=e.createElement("button");return n.type="button",n.className="pptxv-tsef-toggle",n.textContent=t,n.addEventListener("click",o),n}function Pl(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tse"),r=e.createElement("button");r.type="button",r.className="pptxv-tse-btn",r.textContent=t("pptx.tableStyleEditor.editButton");let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tse-panel");i.dataset.testid="table-style-editor",i.hidden=true,n.append(r,i);let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tse-header"),a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-tse-heading");a.textContent=t("pptx.tableStyleEditor.title");let l=e.createElement("button");l.type="button",l.textContent=t("pptx.tableStyleEditor.close"),l.addEventListener("click",()=>b(false)),s.append(a,l);let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tse-empty");p.textContent=t("pptx.tableStyleEditor.noStyleSelected");let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tse-parts"),u=new Map,m="wholeTbl";pptx.TABLE_STYLE_EDITOR_PARTS.forEach(E=>{let w=e.createElement("button");w.type="button",w.textContent=t(E.labelKey),w.addEventListener("click",()=>{m=E.id,C();}),u.set(E.id,w),d.appendChild(w);});let g=Tl(e,t,E=>{let w=o.getTableStyleMap(),T=w?.[(0, chunkQWQOQXPP_cjs.a.normalizeTableStyleGuid)(v)];if(!w||!T)return;let{entry:A}=pptx.applyTableStyleFieldEdit(T,m,E);o.onStyleMapChange({...w,[A.styleId]:A});}),x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tse-actions"),f=e.createElement("button");f.type="button",f.textContent=t("pptx.tableStyleEditor.newFromCurrent"),f.addEventListener("click",async()=>{let E=o.getTableStyleMap(),w=E?.[(0, chunkQWQOQXPP_cjs.a.normalizeTableStyleGuid)(v)],T=await pptx.promptNameDialog(t("pptx.tableStyleEditor.newStyleNamePrompt"),w?`${w.styleName??""} Copy`.trim():"",{t,host:f});if(!T)return;let A={...E??{}},P=(0, chunkQWQOQXPP_cjs.a.createTableStyleEntry)(A,{styleName:T,basedOn:w});(0, chunkQWQOQXPP_cjs.a.addTableStyleToMap)(A,P),o.onStyleMapChange(A),v=P.styleId,o.onAssignStyle?.(P.styleId),C();});let h=e.createElement("button");h.type="button",h.textContent=t("pptx.tableStyleEditor.deleteStyle"),h.addEventListener("click",async()=>{let E=o.getTableStyleMap(),w=E?.[(0, chunkQWQOQXPP_cjs.a.normalizeTableStyleGuid)(v)];if(!E||!w||!await pptx.confirmDeleteDialog(t("pptx.tableStyleEditor.deleteConfirm"),{t,host:h}))return;let T={...E};(0, chunkQWQOQXPP_cjs.a.deleteTableStyleFromMap)(T,w.styleId),o.onStyleMapChange(T),o.onDeleteStyle(w.styleId),b(false);}),x.append(f,h),i.append(s,p,d,g.el,x);let v="",S=true,y=false;function b(E){y=E,i.hidden=!y,y&&C();}function C(){let E=o.getTableStyleMap(),w=v?E?.[v]:void 0;p.hidden=!!w,d.hidden=!w,g.el.hidden=!w,h.hidden=!w,f.textContent=t(w?"pptx.tableStyleEditor.newFromCurrent":"pptx.tableStyleEditor.newStyle");for(let[T,A]of u)A.classList.toggle("active",T===m),A.disabled=!S;if(f.disabled=!S,h.disabled=!S,w){let T=pptx.describeTableStyleEditor(w,m,o.getThemeColorMap());T&&g.update(T,o.getThemeColorMap(),S);}}return r.addEventListener("click",()=>b(!y)),{el:n,update(E,w){v=E?(0, chunkQWQOQXPP_cjs.a.normalizeTableStyleGuid)(E):"",S=w,r.disabled=!w,y&&C();}}}var gS=["ltDnDiag","dkDnDiag","ltUpDiag","dkUpDiag","smGrid","lgGrid","horz","vert","diagCross"];function kl(e,t,o){let n=e.createElement("div");n.className="pptxv-inspector-table-cell-fill";let r=null,i=w=>{r?.selectedTableCell&&o.setTableCellStyles(r.selectedTableCells.length>0?r.selectedTableCells:[r.selectedTableCell],w);},s=(w,T,A)=>{let P=e.createElement("label");P.textContent=w;let M=re(e);M.setAttribute("aria-label",w);for(let k of T){let D=e.createElement("option");D.value=k,D.textContent=A?pptx.schemaLabel(A,k,t):k,M.appendChild(D);}return P.appendChild(M),n.appendChild(P),M},a=w=>{let T=e.createElement("label");T.textContent=w;let A=e.createElement("input");return A.type="color",A.addEventListener("change",()=>o.pushRecentColor(A.value)),T.appendChild(A),n.appendChild(T),A},l=s(t("pptx.table.fillMode"),["solid","gradient","pattern","none"]),p=s(t("pptx.table.gradientType"),["linear","radial"]),d=e.createElement("input");d.type="number",d.min="0",d.max="360",d.title=t("pptx.table.gradientAngle"),n.appendChild(d);let u=a(t("pptx.table.gradientStart")),m=a(t("pptx.table.gradientEnd")),g=s(t("pptx.table.patternPreset"),gS,pptx.FILL_PATTERN_LABEL_KEYS),x=a(t("pptx.table.patternForeground")),f=a(t("pptx.table.patternBackground")),h=s(t("pptx.table.cellBorders"),["top","right","bottom","left"]),v=a(t("pptx.table.borderColor")),S=e.createElement("input");S.type="number",S.min="0",S.max="20",S.title=t("pptx.table.borderWidth"),n.appendChild(S);let y=()=>i({fillMode:"gradient",gradientFillType:p.value,gradientFillAngle:Number(d.value),gradientFillStops:[{color:u.value,position:0},{color:m.value,position:100}]});l.addEventListener("change",()=>i({fillMode:l.value}));for(let w of [p,d,u,m])w.addEventListener("change",y);let b=()=>i({fillMode:"pattern",patternFillPreset:g.value,patternFillForeground:x.value,patternFillBackground:f.value});for(let w of [g,x,f])w.addEventListener("change",b);let C=()=>{let w=`${h.value[0].toUpperCase()}${h.value.slice(1)}`;i({[`border${w}Color`]:v.value,[`border${w}Width`]:Number(S.value)});};for(let w of [h,v,S])w.addEventListener("change",C);let E=n.querySelectorAll("input,pptx-ui-select,pptx-ui-checkbox");return {el:n,update(w){r=w,n.hidden=!w.selectedTableCell;let T=w.tableCellStyle??{};l.value=T.fillMode??"solid",p.value=T.gradientFillType??"linear",d.value=String(pptx.inspectorNumber(T.gradientFillAngle,90)),u.value=T.gradientFillStops?.[0]?.color??"#ff0000",m.value=T.gradientFillStops?.at(-1)?.color??"#0000ff",g.value=T.patternFillPreset??"ltDnDiag",x.value=T.patternFillForeground??"#000000",f.value=T.patternFillBackground??"#ffffff";let A=`${h.value[0].toUpperCase()}${h.value.slice(1)}`;v.value=String(T[`border${A}Color`]??"#374151"),S.value=String(pptx.inspectorNumber(T[`border${A}Width`],1));for(let P of E)P.disabled=!w.isTable;}}}function Il(e,t){return /^#[0-9a-f]{6}$/i.test(e??"")?e:t}function Rl(e,t,o){let n=e.createElement("div");n.className="pptxv-inspector-table-cell";let r=e.createElement("strong");n.appendChild(r);let i=null,s=[],a=h=>{i&&o.setTableCellStyles(s.length>0?s:[i],h);},l=(h,v)=>{let S=e.createElement("label"),y=e.createElement("span");return y.textContent=h,v.setAttribute("aria-label",h),S.append(y,v),n.appendChild(S),S},p=(h,v,S,y)=>{let b=e.createElement("input");b.type="color",b.addEventListener("input",()=>a({[v]:b.value,[S]:void 0})),b.addEventListener("change",()=>o.pushRecentColor(b.value)),l(h,b);let C=Ge(e,t,E=>a(y(E)));return n.appendChild(C.el),{input:b,theme:C}},{input:d,theme:u}=p(t("pptx.table.color"),"color","colorRef",pptx.tableCellTextColorCommitPatch),{input:m,theme:g}=p(t("pptx.table.background"),"backgroundColor","backgroundColorRef",pptx.tableCellFillColorCommitPatch),x=oe(e,t,{sections:pptx.TABLE_CELL_SECTIONS,onPatch:h=>a(h),onColorCommit:h=>o.pushRecentColor(h)});n.appendChild(x.el);let f=[d,m];return {el:n,update(h){if(i=h.selectedTableCell,s=h.selectedTableCells,n.hidden=!i,!i)return;r.textContent=t("pptx.table.cell",{row:i.row+1,col:i.column+1});let v=h.tableCellStyle??{};d.value=Il(v.color,"#000000"),m.value=Il(v.backgroundColor,"#ffffff"),u.setThemeColorMap(h.themeColorMap),u.setSelected(v.colorRef,v.color),u.setDisabled(!h.isTable),g.setThemeColorMap(h.themeColorMap),g.setSelected(v.backgroundColorRef,v.backgroundColor),g.setDisabled(!h.isTable),x.update(v,!h.isTable,`${i.row}:${i.column}`);for(let S of f)S.disabled=!h.isTable;}}}function Ml(e,t,o){let n=e.createElement("div");n.className="pptxv-inspector-table-structure";let r=null,i=(u,m)=>{let g=e.createElement("button");return g.type="button",g.textContent=u,g.addEventListener("click",()=>r&&m(r)),n.appendChild(g),g},s=u=>u.selectedTableCell,a=u=>m=>{let g=s(m);g&&o.mutateTableStructure(g,u);},l=[i(t("pptx.table.insertAbove"),a("insertRowAbove")),i(t("pptx.table.insertBelow"),a("insertRowBelow")),i(t("pptx.table.deleteRow"),a("deleteRow")),i(t("pptx.table.insertLeft"),a("insertColumnLeft")),i(t("pptx.table.insertRight"),a("insertColumnRight")),i(t("pptx.table.deleteColumn"),a("deleteColumn")),i(t("pptx.table.mergeSelected"),u=>o.mergeTableCells(u.selectedTableCells)),i(t("pptx.table.split"),u=>{let m=s(u);m&&o.splitTableCell(m);})],p=e.createElement("input");p.type="number",p.min="5",p.max="95",p.title=t("pptx.table.columnWidths"),p.addEventListener("change",()=>{let u=r&&s(r);u&&o.setTableColumnWidth(u.column,Number(p.value));});let d=e.createElement("input");return d.type="number",d.min="1",d.title=t("pptx.table.rowHeights"),d.addEventListener("change",()=>{let u=r&&s(r);u&&o.setTableRowHeight(u.row,Number(d.value));}),n.append(p,d),{el:n,update(u){r=u;let m=s(u);n.hidden=!m,p.value=m?String(Math.round((u.tableColumnWidths[m.column]??0)*100)):"",d.value=m?String(pptx.inspectorNumber(u.tableRowHeights[m.row],32)):"";for(let g of l)g.disabled=!m;l[6].disabled=u.selectedTableCells.length<2,p.disabled=!m,d.disabled=!m;}}}function Dl(e,t,o,n,r){let i=o(t("pptx.inspector.table")),s=oe(e,t,{sections:pptx.TABLE_OPTIONS_SECTIONS,onPatch:S=>n.setTableOptions(S)});i.appendChild(s.el);let a,l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-table-presets-label");l.textContent=t("pptx.table.stylePresets");let p=S=>{a&&n.setTableOptions({rows:pptx.applyTableStylePreset(a,S)});},d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-table-presets-grid");d.append(...pptx.TABLE_STYLE_PRESETS.map(S=>{let y=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-table-preset-swatch");y.type="button",y.title=t(S.labelKey),y.setAttribute("aria-label",t(S.labelKey));let b=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");b.style.background=S.headerBg;let C=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");C.style.background=S.bandBg;let E=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");return E.style.borderTopColor=S.borderColor,y.append(b,C,E),y.addEventListener("click",()=>p(S)),y})),i.append(l,d);let u=e.createElement("input");u.placeholder=t("pptx.table.styleId"),u.addEventListener("change",()=>n.setTableOptions({tableStyleId:u.value}));let m=e.createElement("input");m.type="color",m.addEventListener("input",()=>n.setTableOptions({},{backgroundColor:m.value})),m.addEventListener("change",()=>n.pushRecentColor(m.value));let g=e.createElement("input");g.type="color",g.addEventListener("input",()=>n.setTableOptions({},{borderColor:g.value})),g.addEventListener("change",()=>n.pushRecentColor(g.value)),i.append(u,m,g);let x=r?Pl(e,t,r):void 0;x&&i.appendChild(x.el);let f=Rl(e,t,n),h=kl(e,t,n),v=Ml(e,t,n);return i.append(f.el,h.el,v.el),{el:i,update(S){i.hidden=!S.hasSelection||!S.isTable,a=S.tableElement?.tableData;for(let y of d.children)y.disabled=!S.isTable;s.update(a,!S.isTable,S.tableElement?.id),u.value=S.tableStyleId,m.value=S.tableCellBackground,g.value=S.tableCellBorder,f.update(S),h.update(S),v.update(S),u.disabled=!S.isTable,m.disabled=!S.isTable,g.disabled=!S.isTable,x?.update(S.isTable?S.tableStyleId:void 0,S.isTable);}}}var Ol=12700;function Cr(e){return e?Math.round(e/Ol):0}function Ho(e){return Math.round(e*Ol)}function wr(e,t,o){return Math.max(t,Math.min(o,e))}function Ll(e,t,o,n,r){let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-text3d-bevel"),s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-text3d-bevel-label");s.textContent=o;let a=We(e,{label:`${o} ${t("pptx.text3d.bevelType")}`,options:pptx.BEVEL_PRESETS.map(({value:d,labelKey:u})=>({value:d,label:t(u)})),onChange:d=>n({[r.type]:d})}),l=ye(e,{label:`${o} ${t("pptx.text3d.bevelWidth")}`,min:0,max:50,onCommit:d=>n({[r.width]:Ho(wr(d,0,50))})}),p=ye(e,{label:`${o} ${t("pptx.text3d.bevelHeight")}`,min:0,max:50,onCommit:d=>n({[r.height]:Ho(wr(d,0,50))})});return i.append(s,a.el,l.el,p.el),{el:i,update(d,u){a.setValue(d?.[r.type]??"none"),l.setValue(Cr(d?.[r.width])),p.setValue(Cr(d?.[r.height])),a.setDisabled(u),l.setDisabled(u),p.setDisabled(u);}}}function Hl(e,t,o,n){let r=o(t("pptx.text3d.title")),i,s=h=>{i={...i,...h},n.setTextStyle({text3d:i});},a=Oe(e,{label:t("pptx.text3d.extrusion"),onChange:h=>{h?s({extrusionHeight:Ho(6)}):(i=void 0,n.setTextStyle({text3d:void 0}));}}),l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-text3d-options"),p=ye(e,{label:t("pptx.text3d.extrusionDepth"),min:0,max:100,onCommit:h=>s({extrusionHeight:Ho(wr(h,0,100))})}),d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-field pptxv-text3d-color"),u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-field-label");u.textContent=t("pptx.text3d.extrusionColor");let m=e.createElement("input");m.type="color",m.setAttribute("aria-label",t("pptx.text3d.extrusionColor")),m.addEventListener("change",()=>{s({extrusionColor:m.value}),n.pushRecentColor(m.value);}),d.append(u,m);let g=Ll(e,t,t("pptx.text3d.bevelTop"),s,{type:"bevelTopType",width:"bevelTopWidth",height:"bevelTopHeight"}),x=Ll(e,t,t("pptx.text3d.bevelBottom"),s,{type:"bevelBottomType",width:"bevelBottomWidth",height:"bevelBottomHeight"}),f=We(e,{label:t("pptx.text3d.material"),options:pptx.MATERIAL_PRESETS.map(({value:h,labelKey:v})=>({value:h||"",label:t(v)})),onChange:h=>s({presetMaterial:h||void 0})});return l.append(p.el,d,g.el,x.el,f.el),r.append(a.el,l),{el:r,update(h){r.hidden=!h.canText,i=h.textStyle?.text3d;let v=!!(i?.extrusionHeight&&i.extrusionHeight>0);a.setValue(v),a.setDisabled(!h.canText),l.hidden=!v,p.setValue(Cr(i?.extrusionHeight)),p.setDisabled(!v),m.value=/^#[0-9a-fA-F]{6}$/u.test(i?.extrusionColor??"")?i?.extrusionColor:"#888888",m.disabled=!v,g.update(i,!v),x.update(i,!v),f.setValue(i?.presetMaterial??""),f.setDisabled(!v);}}}function Fl(e,t,o){pptx.registerPptxWebControls();let n=e.createElement("div");n.className="pptxv-inspector-text-effects";let r=null,i=w=>o.setTextStyle(w,r?.selectedTextRange),s=w=>o.setTextStyle(w),a=(w,T)=>{let A=e.createElement("label");A.textContent=w,T.setAttribute("aria-label",w),A.appendChild(T),n.appendChild(A);},l=(w,T,A=0,P=false)=>{let M=e.createElement("input");return M.type="number",M.min=String(A),M.addEventListener("change",()=>(P?s:i)({[T]:Number(M.value)})),a(w,M),M},p=(w,T)=>{let A=e.createElement("input");return A.type="color",A.addEventListener("input",()=>i({[T]:A.value})),A.addEventListener("change",()=>o.pushRecentColor(A.value)),a(w,A),A},d=(w,T)=>{let A=le(e);return A.addEventListener("change",()=>i({[T]:A.checked})),a(w,A),A},u=l(t("pptx.textFormatting.columns"),"columnCount",1,true);u.max="6";let m=l(t("pptx.textFormatting.columnSpacing"),"columnSpacing",0,true),g=p(t("pptx.textEffects.outline"),"textOutlineColor"),x=l(t("pptx.textEffects.outlineWidth"),"textOutlineWidth"),f=oe(e,t,{sections:pptx.TEXT_EFFECT_SECTIONS,onPatch:i,onColorCommit:w=>o.pushRecentColor(w)});n.appendChild(f.el);let h=d(t("pptx.textFormatting.strikethrough"),"strikethrough"),v=p(t("pptx.text.highlightColor"),"highlightColor"),S=e.createElement("fieldset"),y=e.createElement("legend");y.textContent=t("pptx.textEffects.transform");let b=e.createElement("pptx-ui-ribbon-gallery");b.setAttribute("mode","panel"),b.setAttribute("compact",""),b.translateLabel=(w,T)=>t(w,T?{...T}:void 0),b.addEventListener("gallery-pick",w=>{let T=pptx.textWarpStyle(w.detail.itemId);T&&s(T);}),S.append(y,b),n.appendChild(S);let C=l(t("pptx.textEffects.adjustment"),"textWarpAdj",0,true),E=Array.from(n.querySelectorAll("input,pptx-ui-checkbox"));return {el:n,update(w){r=w,n.hidden=!w.canText;let T=w.textStyle??{};u.value=String(T.columnCount??1),m.value=String(T.columnSpacing??0),g.value=T.textOutlineColor??"#000000",x.value=String(T.textOutlineWidth??0),f.update(w.textStyle,!w.canText),h.checked=!!T.strikethrough,v.value=T.highlightColor??"#ffff00",b.descriptor=pptx.buildTextWarpGallery(T.textWarpPreset,!w.canText),b.disabled=!w.canText,C.value=String(T.textWarpAdj??5e4);for(let A of E)A.disabled=!w.canText;}}}function Vl(e,t,o,n,r){let i=o(t("pptx.inspector.text")),s=r??i,a=e.createElement("div");a.className="pptxv-inspector-row";let l=e.createElement("span");l.className="pptxv-inspector-row-label",l.textContent=t("pptx.textPanel.color");let p=ke(e,{label:t("pptx.textPanel.color"),onInput:h=>n.liveColor("text","input",h),onCommit:h=>n.liveColor("text","change",h),onBlur:h=>n.liveColor("text","blur",h)},"#000000");a.append(l,p.el),i.appendChild(a);let d=Ge(e,t,h=>n.setTextStyle({color:h.hex,colorRef:h.ref}));i.appendChild(d.el);let u=It(e,t,h=>{n.setTextStyle({color:h,colorRef:void 0}),n.pushRecentColor(h);});i.appendChild(u.el);let m=oe(e,t,{sections:pptx.TEXT_BOX_SECTIONS,onPatch:h=>n.setTextStyle(h)});s.appendChild(m.el);let g=oe(e,t,{sections:pptx.CHARACTER_SPACING_SECTIONS,onPatch:h=>n.setTextStyle(h)}),x=oe(e,t,{sections:pptx.PARAGRAPH_SPACING_SECTIONS,onPatch:h=>n.setTextStyle(h)});i.append(g.el),s.append(x.el);let f=Fl(e,t,n);return i.appendChild(f.el),{el:i,update(h){i.hidden=!h.hasSelection||!h.canText,s.hidden=i.hidden,p.setValue(h.textStyle?.color),d.setThemeColorMap(h.themeColorMap),d.setSelected(h.textStyle?.colorRef,h.textStyle?.color),d.setDisabled(!h.canText),u.setColors(h.recentColors??[]),u.setDisabled(!h.canText),m.update(h.textStyle,!h.canText),g.update(h.textStyle,!h.canText),x.update(h.textStyle,!h.canText),f.update(h),p.setDisabled(!h.canText);}}}function Xt(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"aside","pptxv-inspector");n.setAttribute("data-pptx-inspector",""),n.dataset.pptxChrome="inspector",n.setAttribute("aria-label",t("pptx.inspector.properties"));let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-tabs");r.setAttribute("role","tablist"),r.dataset.pptxChrome="inspector-tabs";let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div");i.dataset.pptxChrome="inspector-header",i.appendChild(r),n.appendChild(i);let s=new Map,a=[{id:"elements",label:t("pptx.documentProperties.statistics.elements")},{id:"properties",label:t("pptx.inspector.properties")}];for(let O of a){let R=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-inspector-tab");R.type="button",R.setAttribute("role","tab"),R.appendChild(chunkLRW2J5GY_cjs.a(e,O.id==="elements"?"layers":"settings")),R.appendChild(e.createTextNode(O.label)),R.addEventListener("click",()=>g(O.id)),r.appendChild(R),s.set(O.id,R);}let l=tl(e,t,O=>o.selectElement(O));l.el.classList.add("pptxv-inspector-body"),n.appendChild(l.el);let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-body");p.dataset.pptxChrome="inspector-body",n.appendChild(p);let d=ks(e,t,o);n.appendChild(d.el);let u=e.createElement("pptx-ui-animation-effect-rows");u.setAttribute("all",""),n.appendChild(u);let m="properties",g=O=>{m=O;for(let[R,I]of s)I.classList.toggle("is-active",R===O),I.setAttribute("aria-selected",String(R===O));l.el.hidden=O!=="elements",p.hidden=O!=="properties";},x=o.formatPane??pptx.createFormatPaneController(),f=sl(e,t,x,p,()=>g("properties"));p.appendChild(f.el);let h=f.into,v=el(e,t,o);f.host("slide").appendChild(v.el);let S=yl(e,t,h("sizePosition"),o.setGeometry,o.toggleElementLock,h("arrange")(t("pptx.inspector.element"))),y=ll(e,t,h("arrange")),b=Sl(e,t,h("object"),o),C=al(e,t,h("fill"),o,{outline:h("outline")(t("pptx.inspector.line")),effects:h("effects")(t("pptx.inspector.effects")),shapeType:h("arrange")(t("pptx.shape.type"))}),E=Cl(e,t,h("fill"),o),w=Vl(e,t,h("font"),o,h("paragraph")(t("pptx.formatPane.paragraph"))),T=Hl(e,t,h("font"),o),A=pl(e,t,h("picture"),o),P=ss(e,t,h("altText"),o),M=El(e,t,o);f.host("table").appendChild(M.el);let k={getTableStyleMap:()=>o.getTableStyleMap(),getThemeColorMap:()=>o.getThemeColorMap(),onStyleMapChange:O=>o.updateTableStyleMap(O),onDeleteStyle:O=>o.deleteTableStyle(O),onAssignStyle:O=>o.setTableOptions(pptx.tableStyleAssignmentUpdate(O))},D=Dl(e,t,h("table"),o,k),H=wl(e,t,h("smartArt"),o),F=ls(e,t,h("action"),o),L=zs(e,t,h("chart"),o),N=xl(e,t,h("media"),o),V=[S,y,b,C,E,w,T,A,P,M,D,H,F,L,N];return g(m),{el:n,update(O){v.setVisible(!O.hasSelection);for(let R of V)R.update(O);},updateDeck(O){u.hidden=!!O.selectedElementId,F.setSlideCount(O.slideCount),F.setCustomShows(O.customShows),l.update(O),v.update(O),f.layout(pptx.formatSelectionElements(O.selectedElement,O.selectedIds,O.elements)),d.update({editable:O.editable,selectedElementId:O.selectedElementId,elements:O.elements,animations:O.activeSlide?.animations??[],animationTimelineAnchors:O.activeSlide?.animationTimelineAnchors??[]});},setEditable(O){n.hidden=!O,M.setEditable(O),L.setEditable(O);}}}var Bl=128,VS=[1,2,3,4,6,9],BS={body:"pptx.master.notesMasterBody",sldImg:"pptx.master.notesMasterSlideImage",hdr:"pptx.master.notesMasterHeader",ftr:"pptx.master.notesMasterFooter",dt:"pptx.master.notesMasterDate",sldNum:"pptx.master.notesMasterPageNumber"};function Er(e,t,o,n,r){let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-master-card"),s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-master-card-label");s.textContent=t("pptx.master.notesMasterBackground");let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"input","pptxv-master-background");a.type="color",a.value=/^#[\da-f]{6}$/i.test(n)?n:"#ffffff",a.setAttribute("aria-label",t("pptx.master.backgroundColorLabel")),a.addEventListener("input",()=>r(a.value)),i.append(s,a),o.appendChild(i);}function zl(e,t,o,n,r){let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-master-card"),s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-master-card-label");if(s.textContent=t("pptx.master.notesMasterPlaceholders"),i.appendChild(s),n.length===0){let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-master-empty");a.textContent=t("pptx.master.noPlaceholders"),i.appendChild(a);}for(let a of n){let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-master-placeholder"),p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span",`pptxv-master-dot is-${r}`);l.append(p,e.createTextNode(t(BS[a.type]??a.type))),i.appendChild(l);}o.appendChild(i);}function zS(e,t){return pptx.masterViewPseudoSlide({slideMasters:[e]},{tab:"slides",masterIndex:0,layoutIndex:t})??{id:e.path,rId:"",slideNumber:0,elements:[]}}function NS(e,t,o,n,r){if(n.length===0)return;let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-master-crud");for(let s of n){let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-master-crud-btn");a.type="button",a.dataset.testid=`pptx-master-crud-${s.id}`,a.textContent=t(s.labelKey),a.disabled=!s.enabled,s.disabledReasonKey&&(a.title=t(s.disabledReasonKey)),a.addEventListener("click",()=>r(s.id)),i.appendChild(a);}o.appendChild(i);}function _S(e,t,o,n){n.editable&&(Er(e,t,o,pptx.masterViewBackgroundColor({slideMasters:n.masters},{tab:"slides",masterIndex:n.active.masterIndex,layoutIndex:n.active.layoutIndex})??"#ffffff",n.onMasterBackgroundColorChange),NS(e,t,o,n.crudActions,n.onCrudAction));let r=Bl/Math.max(n.canvasSize.width,1);for(let[i,s]of n.masters.entries()){let a=[{layoutIndex:null,label:s.name||t("pptx.master.master")},...s.layouts?.map((l,p)=>({layoutIndex:p,label:l.name||t("pptx.master.layout")}))??[]];for(let l of a){let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button",`pptxv-master-thumb${l.layoutIndex===null?"":" is-layout"}`);p.type="button",p.setAttribute("aria-label",l.label);let d=n.active.masterIndex===i&&n.active.layoutIndex===l.layoutIndex;p.classList.toggle("is-active",d),d&&p.setAttribute("aria-current","page");let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-master-thumb-name");u.textContent=l.label;let m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-master-thumb-frame");m.style.width=`${Bl}px`,m.style.height=`${Math.round(n.canvasSize.height*r)}px`,m.appendChild(n.renderStage(zS(s,l.layoutIndex),r)),p.append(u,m),p.addEventListener("click",()=>n.onSelect(i,l.layoutIndex)),o.appendChild(p);}}}function Fo(e,t){let o=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"aside","pptxv-master-sidebar");return o.hidden=true,o.setAttribute("aria-label",t("pptx.view.masterViews")),{el:o,render(n){(0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(o),o.replaceChildren();let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"header","pptxv-master-header"),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-master-title");i.textContent=t(n.tab==="slides"?"pptx.masterView.slideMastersTitle":n.tab==="notes"?"pptx.masterView.notesMasterTitle":"pptx.masterView.handoutMasterTitle");let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-master-collapse");s.type="button",s.textContent="\u2039",s.title=t("pptx.mode.closeMasterViewTooltip"),s.setAttribute("aria-label",t("pptx.mode.closeMasterViewTooltip")),s.addEventListener("click",n.onCollapse),r.append(i,s);let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-master-tabs");a.setAttribute("role","tablist");for(let[p,d]of [["slides","pptx.sections.slides"],["notes","pptx.notes.title"],["handout","pptx.masterView.tabHandout"]]){let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-master-tab");u.type="button",u.role="tab",u.textContent=t(d),u.setAttribute("aria-selected",String(n.tab===p)),u.classList.toggle("is-active",n.tab===p),u.addEventListener("click",()=>n.onTabChange(p)),a.appendChild(u);}let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-master-body");if(l.setAttribute("role","tabpanel"),n.tab==="slides")_S(e,t,l,n);else if(n.tab==="notes")n.notesMasterPresent?(Er(e,t,l,n.notesBackground??"#ffffff",n.onMasterBackgroundColorChange),zl(e,t,l,n.notesPlaceholders??[],"notes")):(l.textContent=t("pptx.master.noNotesMaster"),l.classList.add("pptxv-master-empty"));else if(!n.handoutMasterPresent)l.textContent=t("pptx.master.noHandoutMaster"),l.classList.add("pptxv-master-empty");else {let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-master-card"),d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-master-card-label");d.textContent=t("pptx.master.handoutSlidesPerPage");let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-master-counts");for(let m of VS){let g=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-master-count");g.type="button",g.textContent=String(m),g.setAttribute("aria-pressed",String(n.handoutSlidesPerPage===m)),g.classList.toggle("is-active",n.handoutSlidesPerPage===m),g.addEventListener("click",()=>n.onHandoutSlidesPerPageChange(m)),u.appendChild(g);}p.append(d,u),l.appendChild(p),Er(e,t,l,n.handoutBackground??"#ffffff",n.onMasterBackgroundColorChange),zl(e,t,l,n.handoutPlaceholders??[],"handout");}o.append(r,a,l);},setVisible(n){o.hidden=!n;}}}var _l=148;function Vo(e,t,o,n,r,i,s){pptx.registerPptxWebControls();let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-mobile-actions"),l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-mobile-sheet-host");l.setAttribute("role","dialog"),l.setAttribute("aria-modal","true");let p=e.createElement("button");p.type="button",p.className="pptxv-mobile-sheet-backdrop",p.setAttribute("aria-label",t("pptx.settings.close"));let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-mobile-sheet"),u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"header","pptxv-mobile-sheet-header"),m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-mobile-sheet-handle"),g=e.createElement("strong");u.append(m,g);let x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-mobile-sheet-body");d.append(u,x),l.append(p,d),l.hidden=true,a.appendChild(l);let f=e.createElement("pptx-ui-mobile-insert");f.addEventListener("insert-request",V=>{s?.()?.dispatchEvent(new CustomEvent("insert-request",{detail:V.detail,bubbles:true,composed:true})),M();}),f.addEventListener("mobile-insert-complete",()=>M());let h=null,v=0,S=[],y=[],b=true,C=false,E=null,w=960,T=540,A=r?e.createComment("inspector-home"):null;r?.parentNode?.insertBefore(A,r);let P=()=>{r&&A?.parentNode&&A.parentNode.insertBefore(r,A.nextSibling);},M=()=>{h=null,(0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(x),l.hidden=true,d.style.transform="",P(),N();};p.addEventListener("click",M);let k=pptx.createSheetDismissGesture((V,O)=>{d.style.transform=V>0?`translateY(${V}px)`:"",d.style.transition=O?"none":"";},M),D=V=>({clientY:V.clientY,pointerId:V.pointerId,currentTarget:u});u.addEventListener("pointerdown",V=>k.pointerDown(D(V))),u.addEventListener("pointermove",V=>k.pointerMove(D(V))),u.addEventListener("pointerup",V=>k.pointerUp(D(V))),u.addEventListener("pointercancel",V=>k.cancel(D(V)));let H=V=>{if((0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(x),x.replaceChildren(),g.textContent=t(V==="inspector"?"pptx.field.format":`pptx.${V==="slides"?"sections.slides":V==="comments"?"toolbar.comments":V==="insert"?"mobileBar.insert":"mobileToolbar.menu"}`),l.setAttribute("aria-label",g.textContent),V==="slides"){let O=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-mobile-slide-list"),R=_l/Math.max(w,1);for(let I=0;I<S.length;I+=1){let B=e.createElement("button");B.type="button";let _=pptx.slideTitle(S[I],I);B.setAttribute("aria-label",_),B.classList.toggle("is-active",I===v),I===v&&B.setAttribute("aria-current","true");let U=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-mobile-slide-num");if(U.textContent=String(I+1),B.appendChild(U),E){let W=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-mobile-slide-frame",{width:`${_l}px`,height:`${Math.round(T*R)}px`});W.dataset.pptxChrome="slide-frame",W.appendChild(E(S[I],R)),B.appendChild(W);}else {let W=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-mobile-slide-title");W.textContent=_,B.appendChild(W);}B.addEventListener("click",()=>{n(I),M();}),O.appendChild(B);}x.appendChild(O);}else if(V==="insert"){let O=s?.();O&&(f.state=O.state),x.appendChild(f);}else if(V==="inspector"&&r)x.appendChild(r);else if(V==="comments"){y.length===0&&(x.textContent=t("pptx.comments.noneOnSlide"));for(let B of y){let _=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"article","pptxv-mobile-comment"),U=e.createElement("textarea");U.value=B.text,U.setAttribute("aria-label",t("pptx.comments.edit"));let W=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-mobile-comment-actions"),Z=e.createElement("button");Z.type="button",Z.textContent=t("pptx.comments.save"),Z.addEventListener("click",()=>o.edit.comments.editComment(B.id,U.value));let Q=e.createElement("button");Q.type="button",Q.textContent=B.resolved?t("pptx.comments.unresolve"):t("pptx.comments.resolve"),Q.addEventListener("click",()=>o.edit.comments.toggleCommentResolved(B.id));let K=e.createElement("button");K.type="button",K.textContent=t("pptx.comments.delete"),K.addEventListener("click",()=>o.edit.comments.deleteComment(B.id)),W.append(Z,Q,K),_.append(U,W),x.appendChild(_);}let O=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-mobile-comment-add"),R=e.createElement("textarea");R.placeholder=t("pptx.comments.addPlaceholder"),R.setAttribute("aria-label",t("pptx.comments.addPlaceholder"));let I=e.createElement("button");I.type="button",I.textContent=t("pptx.comments.addComment"),I.addEventListener("click",()=>{o.edit.comments.addComment(R.value)&&(R.value="");}),O.append(R,I),x.appendChild(O);}else {let O=[[t("pptx.ribbon.insert"),()=>L("insert"),null],[t("pptx.presenter.previousSlide"),o.nav.prev,"navigation"],[t("pptx.presenter.nextSlide"),o.nav.next,"navigation"],[t("pptx.statusBar.zoomOut"),o.nav.zoomOut,"zoom"],[t("pptx.statusBar.zoomIn"),o.nav.zoomIn,"zoom"],[t("pptx.notes.title"),o.nav.toggleNotes,"notes"],[t("pptx.statusBar.slideShow"),o.nav.togglePresentation,"fullscreen"]];for(let[R,I,B]of O){if(B&&pptx.isActionHidden(B,i))continue;let _=e.createElement("button");_.type="button",_.textContent=R,_.addEventListener("click",I),x.appendChild(_);}}},F=e.createElement("pptx-ui-mobile-bar"),L=V=>{if(h=pptx.toggleSheet(h,V),!h){M();return}h==="insert"&&f.reset(),H(h),l.hidden=false,N();};F.addEventListener("mobile-bar-request",V=>{let O=V.detail.id;O==="notes"?o.nav.toggleNotes():L(O);}),a.appendChild(F);let N=()=>{let V=["insert","inspector","comments"],O={slideCount:S.length,activeSheet:h&&h!=="menu"?h:C?"notes":null,commentCount:y.length,hidden:pptx.isActionHidden("notes",i)?["notes"]:[],disabled:[...b?[]:V,...r?[]:["inspector"],...s?.()?[]:["insert"]],translate:t};F.state=O;};return N(),{el:a,update(V,O,R){v=V,S=O,y=R,h&&H(h),N();},setThumbnailRenderer(V,O,R){E=V,w=O,T=R,h==="slides"&&H(h);},toggle:L,close:M,setEditable(V){b=V,!b&&h&&["insert","inspector","comments"].includes(h)&&M(),N();},setNotesExpanded(V){C=V,N();}}}function Bo(e,t,o,n){pptx.registerPptxWebControls();let r=e.createElement("pptx-ui-mobile-toolbar");r.className="pptxv-mobile-toolbar";let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-mobile-toolbar-ai");i.slot="ai";let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-mobile-toolbar-collaboration");s.slot="collaboration",r.append(i,s);let a=["share"];for(let[u,m]of [["undo","undo"],["redo","redo"],["present","fullscreen"]])pptx.isActionHidden(m,n)&&a.push(u);let l={editable:true,canUndo:false,canRedo:false},p=()=>{r.state={editable:l.editable,canUndo:l.canUndo,canRedo:l.canRedo,hidden:a,translate:t};},d={menu:o.openMenu,undo:o.undo,redo:o.redo,ai:void 0,save:o.save,present:o.present,share:void 0};return r.addEventListener("mobile-toolbar-request",u=>{d[u.detail.id]?.();}),p(),{el:r,collaborationHost:s,aiHost:i,setEditState(u){l=u,p();}}}function zo(e,t,o,n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-notes");r.dataset.pptxChrome="notes";let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-notes-header");i.dataset.pptxChrome="notes-header",i.type="button",i.setAttribute("aria-expanded","false"),i.setAttribute("aria-controls","slide-notes-content"),i.addEventListener("click",o),r.appendChild(i);let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-notes-title");s.textContent=t("pptx.notes.title"),i.appendChild(s);let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-notes-chevron");a.setAttribute("aria-hidden","true"),i.appendChild(a);let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-notes-body");l.id="slide-notes-content",r.appendChild(l),pptx.registerPptxWebControls();let p=e.createElement("pptx-ui-notes-toolbar");p.className="pptxv-notes-toolbar",l.appendChild(p);let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-notes-rich-editor");d.contentEditable="true",d.setAttribute("role","textbox"),d.setAttribute("aria-multiline","true"),d.setAttribute("aria-label",t("pptx.presenter.speakerNotes")),l.appendChild(d);let u=e.createElement("textarea");u.className="pptxv-notes-textarea",u.name="slide-notes",u.spellcheck=true,u.setAttribute("aria-label",t("pptx.presenter.speakerNotes")),l.appendChild(u);let m=false,g=null,x=false,f=pptx.defaultRichEnabled(),h=[],v,S,y=()=>{p.hidden=!x,p.state={rich:f,canFormat:f&&x&&v!==void 0,showPrint:v!==void 0,disabled:v===void 0,translate:t};},b=P=>{f=P,d.hidden=!f,u.hidden=f,y();},C=()=>{if(!x)return;let P=pptx.readEditorSegments(d);h=P.segments,n(P.text,P.segments);},E=P=>{h=pptx.readEditorSegments(d).segments,h=pptx.applyParagraphCommand(d,h,P).segments,d.innerHTML=pptx.segmentsToEditorHtml(h);},w=()=>{if(!v)return;let P=pptx.buildNotesPrintHtml([v],M=>t("pptx.notes.slideN",{n:M}),S);pptx.printHtmlDocument(P,{doc:e});};p.addEventListener("notes-request",P=>{let M=P.detail;if(M.kind==="print"){w();return}if(M.kind==="toggle-rich"){f?(C(),u.value=pptx.segmentsToPlainText(h)):(h=pptx.createPlainNotesSegments(u.value),d.innerHTML=pptx.segmentsToEditorHtml(h)),b(!f);return}!f||!x||(d.focus(),M.kind==="inline"?pptx.applyInlineCommand(M.command):M.kind==="paragraph"?E(M.command):pptx.insertHyperlinkAtSelection(M.url,M.text),C());});let T=()=>{x&&n(u.value);};u.addEventListener("change",T),u.addEventListener("blur",T),d.addEventListener("blur",C),u.addEventListener("keydown",P=>pptx.handleNotesFieldKey(P)),d.addEventListener("keydown",P=>pptx.handleNotesFieldKey(P,C));let A=()=>{r.dataset.collapsed=m?"false":"true",i.setAttribute("aria-expanded",String(m)),l.hidden=!m,a.textContent=m?"\u25BE":"\u25B8";};return A(),b(f),{el:r,update({slide:P,editable:M,notesStyle:k}){x=M,v=P,S=k,y();let D=P!==void 0;u.disabled=!D,u.readOnly=!x,d.contentEditable=String(x&&D),u.placeholder=t(D?"pptx.notes.addSpeakerNotes":"pptx.notes.noSlide");let H=P?.id??null;H!==g&&(g=H,h=pptx.resolveNotesSegments(P,k),u.value=pptx.segmentsToPlainText(h),d.innerHTML=pptx.segmentsToEditorHtml(h));},setExpanded(P){m=P,A();}}}function No(e,t,o,n){pptx.registerPptxWebControls();let r={current:0,total:0,tool:"none",blackout:"none",inkSlides:[],presenterViewActive:false},i=pptx.PEN_COLORS[0]??"#ff0000",s=pptx.HIGHLIGHTER_COLORS[0]??"#ffff00",a=null,l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-present-toolbar-wrap");for(let[y,b]of Object.entries(pptx.presentToolbarCssVars()))l.style.setProperty(y,b);let p=e.createElement("pptx-ui-present-toolbar");l.appendChild(p);function d(){let{inkSlides:y,...b}=r;p.state={...b,hasAnnotations:y.length>0,hasSlideAnnotations:y.includes(r.current),penColor:i,highlighterColor:s,presenterViewVisible:true,startTime:a,translate:t};}p.addEventListener("present-toolbar-request",y=>{let b=y.detail;switch(b.id){case "move":b.direction===1?n.next():n.previous();break;case "tool":n.setTool(b.tool);break;case "color":b.tool==="pen"?i=b.color:s=b.color,n.setColor(b.color),r.tool!==b.tool&&n.setTool(b.tool),d();break;case "blackboard":n.toggleBlackboard();break;case "clear":n.clearAnnotations();break;case "presenterView":n.togglePresenterView();break;case "end":n.end();}});let u=null,m=false,g=false,x=y=>{m=y,l.style.opacity=y?"1":"0",l.style.pointerEvents=y?"auto":"none";},f=()=>{u!==null&&(window.clearTimeout(u),u=null);},h=()=>{f(),u=window.setTimeout(()=>{g||x(false);},pptx.AUTO_HIDE_DELAY_MS);},v=y=>{let b=o.getBoundingClientRect();if(pptx.isInBottomTriggerZone(y.clientY,b.height,b.top)){x(true),h();return}x(true),h();};l.addEventListener("mouseenter",()=>{g=true,f(),x(true);}),l.addEventListener("mouseleave",()=>{g=false,h();});let S=()=>{e.removeEventListener("mousemove",v),f(),a=null,g=false,p.closePalettes(),d(),x(false);};return x(false),d(),{el:l,update(y){Object.assign(r,y),d();},setPresenting(y){if(!y){S();return}a=Date.now(),d(),e.addEventListener("mousemove",v),x(true),h();},toggleVisible(){if(m){f(),x(false);return}x(true),h();},dispose(){S(),l.remove();}}}function _o(e,t,o,n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-presentation-touch-controls");r.setAttribute("role","toolbar"),r.setAttribute("aria-label",t("pptx.toolbar.presentationToolbarAria"));let i=ne(e,{label:t("pptx.presenter.endPresentation"),text:"\xD7",className:"pptxv-presentation-touch-exit",onClick:o.exit}),s=!pptx.isActionHidden("navigation",n),a=s?ne(e,{label:t("pptx.presenter.previousSlide"),icon:"chevron-left",className:"pptxv-presentation-touch-prev",onClick:o.previous}):null,l=s?ne(e,{label:t("pptx.presenter.nextSlide"),icon:"chevron-right",className:"pptxv-presentation-touch-next",onClick:o.next}):null,p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-presentation-touch-counter");p.setAttribute("aria-live","polite");for(let d of [i.btn,a?.btn,l?.btn])d?.addEventListener("pointerdown",u=>u.stopPropagation()),d?.addEventListener("click",u=>u.stopPropagation());return r.append(i.btn,...a?[a.btn]:[],...l?[l.btn]:[],p),{el:r,update(d,u){let m=pptx.buildPresentationTouchControlState(d,u);a?.setDisabled(m.previousDisabled),l?.setDisabled(m.nextDisabled),p.textContent=m.counterLabel;}}}function Go(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-protected-view");n.hidden=true,n.setAttribute("role","alert"),n.appendChild(chunkLRW2J5GY_cjs.a(e,"lock"));let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-protected-view-text"),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"strong");i.textContent=t("pptx.security.protectedViewTitle"),r.append(i,": ",t("pptx.options.trust.protectedViewInfo"));let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-protected-view-enable");return s.type="button",s.textContent=t("pptx.security.enableEditing"),s.addEventListener("click",o),n.append(r,s),{el:n,setActive(a){n.hidden=!a;}}}function Wl(e,t,o,n,r,i){pptx.registerPptxWebControls();let s=e.createElement("pptx-ui-read-only-banner");return s.hidden=true,s.addEventListener("read-only-request",a=>pptx.dispatchReadOnlyBannerIntent(a,{editAnyway:o,dismiss:n,cancelPassword:i,submitPassword:r})),{el:s,update(a,l,p){s.hidden=!pptx.readOnlyBannerVisible(a,{bannerHidden:l}),!(s.hidden||!a)&&(s.state=pptx.readOnlyBannerState(a,{passwordPromptOpen:p.promptOpen,passwordError:p.error,checkingPassword:p.checking},t));}}}var Zt={isReplaced:()=>false,mount:()=>null,mountHostPage:(e,t)=>({el:t,destroy:()=>{}}),refresh:()=>{},park:()=>{},sweep:()=>{},own:()=>()=>{},destroy:()=>{}};function Qt(e){if(!e)return Zt;let t=new Set,o=new Set,n=new Set,r=null,i=d=>{d.host.render(d.renderer,e.buildContext(d.region,d.close));},s=()=>{for(let d of [...t])d.region.startsWith("backstage.host.")||(d.renderer=pptx.getRegionRenderer(e.getResolved(),d.region)??d.renderer),i(d);},a=()=>{t.size===0&&o.size===0&&(r?.(),r=null);},l=d=>{!t.delete(d)&&!o.delete(d)||(d.host.destroy(),d.el.remove(),a());},p=(d,u,m,g)=>{for(let h of o)if(h.region===d&&h.renderer===u)return o.delete(h),t.add(h),h.close=g?.close??(()=>{}),m.append(h.el),i(h),{el:h.el,destroy:()=>l(h)};let x=m.ownerDocument.createElement("div");x.className="pptxv-region",m.append(x);let f={region:d,renderer:u,host:new pptx.ViewerRegionHost(x),el:x,close:g?.close??(()=>{})};return t.add(f),r??=e.subscribe(s),i(f),{el:x,destroy:()=>l(f)}};return {support:e,isReplaced:d=>pptx.getRegionRenderer(e.getResolved(),d)!==void 0,mount(d,u,m){let g=pptx.getRegionRenderer(e.getResolved(),d);return g?p(d,g,u,m):null},mountHostPage:(d,u,m)=>p(`backstage.host.${d.id}`,d.render,u,m),refresh:s,park(){for(let d of t)d.el.remove(),o.add(d);t.clear();},sweep(){for(let d of [...o])l(d);a();},own(d){return n.add(d),()=>n.delete(d)},destroy(){for(let d of [...t,...o])l(d);for(let d of [...n])d();n.clear();}}}function Uo(e,t,o,n){let r=t.mount(o,e,n);return r&&e.classList.add("pptxv-region-replaced"),r}var Jt="(max-width: 767px), (max-width: 1023px) and (max-height: 520px)",Kl=`
.pptxv-mobile-toolbar, .pptxv-mobile-actions { display: none; }
@media ${Jt} {
	.pptxv-ribbon { display: none; }
	.pptxv-mobile-toolbar { display: block; flex: none; }
	.pptxv-mobile-toolbar-btn { display: inline-flex; align-items: center; justify-content: center; min-width: 44px; min-height: 44px; padding: 0; border: 0; border-radius: 6px; background: transparent; color: var(--pptx-foreground); touch-action: manipulation; }
	.pptxv-mobile-toolbar-btn:hover:not(:disabled) { background: var(--pptx-accent); }
	.pptxv-mobile-toolbar-btn:disabled { opacity: .4; }
	.pptxv-mobile-toolbar-btn svg { width: 20px; height: 20px; }
	.pptxv-mobile-toolbar-collaboration { display: flex; }
	.pptxv-mobile-toolbar-collaboration[hidden], .pptxv-mobile-toolbar-collaboration:empty { display: none; }
	.pptxv-mobile-toolbar-ai { display: flex; }
	.pptxv-mobile-toolbar-ai[hidden], .pptxv-mobile-toolbar-ai:empty { display: none; }
	.pptxv-mobile-toolbar-ai .pptxv-ai-toggle.is-active { color: var(--pptx-primary); background: transparent; }
	.pptxv-mobile-share { min-width: 44px; background: var(--pptx-primary); color: var(--pptx-primary-foreground); }
	.pptxv-mobile-actions { display: contents; }
	.pptxv-mobile-actions > pptx-ui-mobile-bar { position: relative; z-index: 70; flex: none; }
	.pptxv-mobile-sheet-host { position: absolute; z-index: 69; inset: 0 0 56px; display: flex; align-items: end; }
	.pptxv-mobile-sheet-host[hidden] { display: none; }
	.pptxv-mobile-sheet-backdrop { position: absolute; inset: 0; width: 100%; border: 0; background: rgb(0 0 0 / 40%); }
	.pptxv-mobile-sheet { position: relative; display: flex; flex-direction: column; width: 100%; max-height: min(70dvh, 620px); border: 1px solid var(--pptx-border); border-bottom: 0; border-radius: 16px 16px 0 0; background: var(--pptx-background); box-shadow: 0 -12px 36px rgb(0 0 0 / 35%); transition: transform 150ms ease-out; }
	.pptxv-mobile-sheet-header { display: grid; justify-items: center; gap: 5px; padding: 8px 16px 10px; border-bottom: 1px solid var(--pptx-border); cursor: grab; touch-action: none; }
	.pptxv-mobile-sheet-handle { width: 40px; height: 4px; border-radius: 2px; background: var(--pptx-muted-foreground); opacity: .45; }
	.pptxv-mobile-sheet-body { display: flex; flex-wrap: wrap; gap: 8px; overflow: auto; padding: 12px; overscroll-behavior: contain; }
	.pptxv-mobile-sheet-body > button { min-height: 44px; padding: 8px 12px; border: 1px solid var(--pptx-border); border-radius: 8px; background: var(--pptx-muted); color: inherit; }
	/* A vertical list of real thumbnails, the way React's mobile Slides sheet
	   shows them; the five-column grid of title pills it replaced could not show
	   the slides at all. */
	.pptxv-mobile-slide-list { display: flex; flex-direction: column; gap: 8px; width: 100%; max-height: 46dvh; overflow-y: auto; }
	.pptxv-mobile-comment { display: grid; gap: 6px; padding: 8px 0; border-bottom: 1px solid var(--pptx-border); }
	.pptxv-mobile-comment textarea, .pptxv-mobile-comment-add textarea { box-sizing: border-box; width: 100%; min-height: 58px; padding: 8px; border: 1px solid var(--pptx-border); border-radius: var(--pptx-radius); background: var(--pptx-background); color: var(--pptx-foreground); font: inherit; }
	.pptxv-mobile-comment-actions { display: flex; flex-wrap: wrap; gap: 6px; }
	.pptxv-mobile-comment-actions button, .pptxv-mobile-comment-add button { min-height: 44px !important; padding: 6px 10px; border: 1px solid var(--pptx-border); border-radius: var(--pptx-radius); background: var(--pptx-muted); color: var(--pptx-foreground); }
	.pptxv-mobile-comment-add { display: grid; gap: 6px; padding-top: 10px; }
	.pptxv-mobile-slide-list button { flex: none; display: flex; align-items: center; gap: 10px; min-height: 44px; padding: 6px; border: 1px solid var(--pptx-border); border-radius: 8px; background: var(--pptx-muted); color: inherit; text-align: left; }
	.pptxv-mobile-slide-list button.is-active { border-color: var(--pptx-primary); color: var(--pptx-primary); }
	.pptxv-mobile-slide-num { min-width: 18px; color: var(--pptx-muted-foreground); font-size: 11px; text-align: right; }
	.pptxv-mobile-slide-list button.is-active .pptxv-mobile-slide-num { color: var(--pptx-primary); }
	/* The thumbnail is a scaled stage: it must clip and never stretch. */
	.pptxv-mobile-slide-frame { position: relative; display: block; flex: none; overflow: hidden; border: 1px solid var(--pptx-border); border-radius: 4px; background: #fff; }
	.pptxv-mobile-slide-title { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
	/* Sheet children take the whole row: the body is a wrapping flex row, so a bare grid or
	   column would shrink to its content (the half-width comment box) instead of filling it. */
	.pptxv-mobile-sheet-body > :is(.pptxv-mobile-comment, .pptxv-mobile-comment-add, .pptxv-mobile-slide-list, pptx-ui-mobile-insert, .pptxv-inspector) { flex: 1 1 100%; min-width: 0; }
	.pptxv-mobile-comment-add > button, .pptxv-mobile-comment-actions > button { flex: 1 1 0; }
	.pptxv-mobile-comment-add > button { width: 100%; }
	/* The Format sheet is one column. The inspector is a block on desktop (tab strip over the
	   panes); a flex row here laid the strip and the properties side by side and clipped them. */
	.pptxv-mobile-sheet .pptxv-inspector { display: block; width: 100%; max-height: 55dvh; overflow-x: hidden; border: 0; background: transparent; }
	.pptxv-mobile-sheet .pptxv-inspector-tabs { position: sticky; top: 0; z-index: 2; display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 4px; margin: 0 0 8px; padding: 0 0 8px; background: var(--pptx-background); }
	.pptxv-mobile-sheet .pptxv-inspector-tab { display: inline-flex; align-items: center; justify-content: center; gap: 6px; min-width: 0; padding: 0 6px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 12px; }
	.pptxv-mobile-sheet .pptxv-inspector-body, .pptxv-mobile-sheet .pptxv-inspector-section { min-width: 0; max-width: 100%; }
	.pptxv.pptxv-presenting .pptxv-mobile-toolbar,
	.pptxv.pptxv-presenting .pptxv-mobile-actions > pptx-ui-mobile-bar,
	.pptxv.pptxv-presenting .pptxv-mobile-sheet-host { display: none; }
}
`;function jl(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-eqdlg-root");n.hidden=true;let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-eqdlg-backdrop");r.type="button",r.setAttribute("aria-label",t("pptx.equation.cancel"));let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-eqdlg");i.setAttribute("role","dialog"),i.setAttribute("aria-modal","true"),i.setAttribute("aria-label",t("pptx.equation.insertTitle"));let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"header","pptxv-eqdlg-header"),a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h2");a.textContent=t("pptx.equation.insertTitle");let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-eqdlg-close");l.type="button",l.textContent="\xD7",l.setAttribute("aria-label",t("pptx.settings.close")),s.append(a,l);let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-eqdlg-preview"),d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-eqdlg-field"),u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-eqdlg-label");u.textContent=t("pptx.equation.latexInput");let m=e.createElement("textarea");m.className="pptxv-eqdlg-input",m.rows=3,m.placeholder="\\frac{a}{b} + \\sqrt{c}",m.spellcheck=false;let g=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-eqdlg-hint");g.textContent=t("pptx.equation.latexHint"),d.append(u,m,g);let x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-eqdlg-field"),f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-eqdlg-label");f.textContent=t("pptx.equation.templates");let h=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-eqdlg-grid"),v=[],S=pptx.compileEquationTemplateMathMl();for(let[L,N]of pptx.EQUATION_TEMPLATES.entries()){let V=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-eqdlg-template");V.type="button",V.title=t(N.i18nKey);let O=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-eqdlg-template-math");O.innerHTML=S[L]??"";let R=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-eqdlg-template-label");R.textContent=t(N.i18nKey),V.append(O,R),V.addEventListener("click",()=>{m.value=N.latex,k(),m.focus();}),h.appendChild(V),v.push(V);}x.append(f,h);let y=()=>{let L=m.value.trim();if(!L)return null;try{let N=pptx.convertLatexToOmml(L);return Object.keys(N).length>0?N:null}catch{return null}},b=true,C,E=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"footer","pptxv-eqdlg-footer"),w=t("pptx.equation.insert"),T=true,A=()=>{let L=y();L&&(o(L,C),m.value="",k(),H(false));},P=fe(e,E,[{id:"cancel",label:t("pptx.equation.cancel")},{id:"insert",label:w,variant:"primary",disabled:T}],L=>L==="insert"?A():H(false)),M=()=>{T=!b||y()===null,P.state={actions:[{id:"cancel",label:t("pptx.equation.cancel")},{id:"insert",label:w,variant:"primary",disabled:T}]};};i.append(s,p,d,x,E),n.append(r,i);let k=()=>{let L=pptx.latexToMathMl(m.value);L?(p.classList.remove("is-empty"),p.innerHTML=L):(p.classList.add("is-empty"),p.textContent=t("pptx.equation.previewPlaceholder"));let N=m.value;for(let[V,O]of v.entries())O.classList.toggle("is-active",pptx.EQUATION_TEMPLATES[V]?.latex===N);M();};m.addEventListener("input",k),n.addEventListener("keydown",L=>{L.stopPropagation(),L.key==="Escape"?H(false):L.key==="Enter"&&(L.ctrlKey||L.metaKey)&&(L.preventDefault(),T||A());}),r.addEventListener("click",()=>H(false)),l.addEventListener("click",()=>H(false));let D=false,H=L=>{D=L,n.hidden=!D,D?m.focus():C=void 0;},F=()=>{let L=C!==void 0,N=t(L?"pptx.equation.editTitle":"pptx.equation.insertTitle"),V=t(L?"pptx.equation.update":"pptx.equation.insert");i.setAttribute("aria-label",N),a.textContent=N,w=V,M();};return k(),{el:n,toggle:()=>{D||(C=void 0,m.value="",F(),k()),H(!D);},setOpen:H,isOpen:()=>D,setEditable(L){b=L,m.disabled=!L,M();},openEdit(L,N){C=L,m.value=pptx.convertOmmlToLatex(N),F(),k(),H(true);}}}function qo(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-findreplace");n.hidden=true,n.setAttribute("role","dialog"),n.setAttribute("aria-label",t("pptx.findReplace.ariaLabel"));let r=e.createElement("input");r.type="text",r.className="pptxv-findreplace-input",r.placeholder=t("pptx.findReplace.findPlaceholder"),r.setAttribute("aria-label",t("pptx.findReplace.searchText"));let i=e.createElement("input");i.type="text",i.className="pptxv-findreplace-input",i.placeholder=t("pptx.findReplace.replacePlaceholder"),i.setAttribute("aria-label",t("pptx.findReplace.replacementText"));let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-findreplace-checkbox"),a=le(e);a.setAttribute("aria-label",t("pptx.findReplace.toggleMatchCase")),s.append(a,e.createTextNode(t("pptx.findReplace.matchCase")));let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-findreplace-checkbox"),p=le(e);p.setAttribute("aria-label",t("pptx.findReplace.includeNotes")),l.append(p,e.createTextNode(t("pptx.findReplace.includeNotes")));let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-findreplace-checkbox"),u=le(e);u.checked=true,u.setAttribute("aria-label",t("pptx.findReplace.includeChartTitles")),d.append(u,e.createTextNode(t("pptx.findReplace.includeChartTitles")));let m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-findreplace-checkbox"),g=le(e);g.setAttribute("aria-label",t("pptx.findReplace.includeChartData")),m.append(g,e.createTextNode(t("pptx.findReplace.includeChartData")));let x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-findreplace-status");x.setAttribute("aria-live","polite");let f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p");f.setAttribute("role","status");let h=true,v=false,S=0,y=()=>{let V=r.value,O=o.status?.()??{current:S>0?1:0,total:S},R=o.replacementAvailability?.(V,a.checked,p.checked,u.checked,g.checked);w.setDisabled(O.total===0),T.setDisabled(O.total===0),P.setDisabled(!h||!(R?.current??O.total>0)),M.setDisabled(!h||!(R?.all??O.total>0)),f.textContent=R?.hasReadOnly?t(g.checked?"pptx.findReplace.readOnlyChartText":"pptx.findReplace.readOnlyChartTitle"):"",v?O.total>0?x.textContent=t("pptx.findReplace.matchCount",{...O}):x.textContent=V?t("pptx.findReplace.noMatches"):"":x.textContent="";},b=()=>{S=o.search(r.value,a.checked,p.checked,u.checked,g.checked),y();},C=()=>o.status?y():b(),E=V=>{V>0?o.next?.():o.previous?.(),y();},w=ne(e,{label:t("pptx.findReplace.previousMatch"),icon:"chevron-up",onClick:()=>E(-1)}),T=ne(e,{label:t("pptx.findReplace.nextMatch"),icon:"chevron-down",onClick:()=>E(1)}),A=ne(e,{label:t("pptx.findReplace.searchText"),text:t("pptx.findReplace.title"),onClick:b}),P=ne(e,{label:t("pptx.findReplace.replaceCurrent"),text:t("pptx.findReplace.replace"),onClick:()=>{o.replaceCurrent(r.value,i.value,a.checked,p.checked,u.checked,g.checked),C();}}),M=ne(e,{label:t("pptx.findReplace.replaceAllMatches"),text:t("pptx.findReplace.replaceAll"),onClick:()=>{o.replaceAll(r.value,i.value,a.checked,p.checked,u.checked,g.checked),C();}}),k=ne(e,{label:t("pptx.findReplace.closeAriaLabel"),icon:"chevron-up",onClick:()=>L(false)});r.addEventListener("input",b),a.addEventListener("change",b),p.addEventListener("change",b),g.addEventListener("change",b),u.addEventListener("change",b),r.addEventListener("keydown",V=>{V.key==="Escape"?(V.stopPropagation(),L(false)):V.key==="Enter"&&(V.preventDefault(),V.stopPropagation(),E(V.shiftKey?-1:1));});let D=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-findreplace-row");D.append(r,w.btn,T.btn,i,s,l,d,m,A.btn,P.btn,M.btn,k.btn),n.append(D,x,f);let H=V=>{if(V===v){v&&r.focus();return}v=V;let O=n.contains(e.activeElement);if(n.hidden=!v,!v){O&&n.closest("[data-pptx-editor-chrome]")?.focus({preventScroll:true}),o.close?.(),y();return}r.focus(),r.value?b():y();},F=V=>o.bar?.getSnapshot?.()?.open??V,L=V=>{o.bar?.setOpen(V),H(F(V));};return {el:n,toggle:V=>{o.bar?(o.bar.toggle(V),H(F(!v))):L(!v);},setOpen:L,isOpen:()=>v,setEditable(V){h=V,i.disabled=!V,y();}}}function Yl(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-format-background-panel");n.hidden=true,n.setAttribute("role","dialog"),n.setAttribute("aria-label",t("pptx.ribbon.formatBackground"));let r=ke(e,{label:t("pptx.slideBackground.colourAriaLabel"),onInput:x=>o.setSlideBackgroundColor(x),onCommit:x=>o.pushRecentColor?.(x)},"#ffffff"),i=ne(e,{label:t("pptx.slideBackground.clearBackground"),text:t("pptx.slideBackground.clearBackground"),onClick:()=>o.clearSlideBackground()}),s=ne(e,{label:t("pptx.common.close"),icon:"chevron-up",onClick:()=>g(false)}),a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-format-background-row"),l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-format-background-label");l.textContent=t("pptx.slideBackground.colour"),a.append(l,r.el,i.btn,s.btn),n.appendChild(a);let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-format-background-hide-row"),d=le(e);d.addEventListener("change",()=>{o.setHideBackgroundGraphics(d.checked);}),p.append(d,e.createTextNode(t("pptx.slideBackground.hideBackgroundGraphics"))),n.appendChild(p);let u=false,m=null,g=x=>{if(x===u)return;u=x;let f=n.contains(e.activeElement);if(n.hidden=!u,u){let h=e.activeElement;m=h instanceof HTMLElement&&!n.contains(h)?h:null,(n.querySelector("input:not(:disabled)")??s.btn).focus();}else f&&m?.isConnected&&m.focus(),m=null;};return n.addEventListener("keydown",x=>{x.key==="Escape"&&!x.isComposing&&(x.preventDefault(),x.stopPropagation(),g(false));}),{el:n,toggle:()=>g(!u),setOpen:g,isOpen:()=>u,setEditable(x){r.setDisabled(!x),i.setDisabled(!x);}}}function ue(e,t,o,n){pptx.registerPptxWebControls();let r=e.createElement(`pptx-ui-ribbon-home-${o}`);return r.addEventListener("home-request",i=>n(i.detail)),r.state={controls:{},translate:t},{el:r,set(i){r.state={controls:i,translate:t};}}}function Xl(e,t,o){let n=ue(e,t,"chart-selection",i=>pptx.dispatchChartSelectionRequest(i,{select:s=>o.selectChartFormatTarget(s),formatSelection:()=>o.openChartFormatPane(),reset:()=>o.resetChartFormatSelection()})),r=i=>n.set(pptx.chartSelectionHomeControls({chartData:i.element?.type==="chart"?i.element.chartData:void 0,targetKey:i.chartFormatTarget,editable:i.editable,translate:t}));return r({editable:false,element:void 0}),{el:n.el,update:r}}function eo(e,t,o,n,r={}){let i=e.createElement("pptx-ui-ribbon-gallery");i.setAttribute("mode",o.mode),i.toggleAttribute("chevron-only",!!r.chevronOnly),r.chevronOnly||i.setAttribute("data-ribbon-control",o.control),i.translateLabel=(d,u)=>t(d,u?{...u}:void 0),i.addEventListener("gallery-pick",d=>{if(!i.disabled){let{itemId:u,action:m}=d.detail,g=n.pick(o.gallery,u,m);g?.kind==="command"&&r.onCommand?.(g.command),pptx.armEditorKeyboard(i.closest(".pptxv"));}}),i.addEventListener("gallery-preview",d=>{i.disabled||n.preview(o.gallery,d.detail.itemId);}),i.addEventListener("gallery-preview-end",()=>n.endPreview());let s=null,a=()=>!i.isConnected||i.closest("[hidden]")!==null||(e.defaultView?.matchMedia?.(Jt).matches??false),l=()=>{if(s&&!a()){let d=s;s=null,i.descriptor=pptx.buildRibbonGallery(o.gallery,d);}},p={el:i,get trigger(){return i.trigger},get popup(){return i.popup},isOpen:()=>i.open,close:()=>i.close(),refresh(d,u){i.disabled=!u,s=d,l();},reveal:l};return n.register(p),p}function Iy(e,t,o){let n=e.createElement("pptx-ui-ribbon-group");return n.setAttribute(pptx.RIBBON_GROUP_ATTR,t),n.setAttribute("label",o),{el:n,row:n}}function Ry(e,t,o,n,r={}){let i=Iy(e,o.group,pptx.galleryTextLabel(t,o.labelKey,o.label));for(let a of o.galleries)i.row.appendChild(eo(e,t,a,n).el);let s=o.strip?r[o.strip]:void 0;if(s&&i.row.appendChild(s),o.pictureStrip){let a=e.createElement("pptx-ui-picture-ribbon");a.family=o.pictureStrip,i.row.append(a);}if(o.contextualStrip){let a=e.createElement("pptx-ui-contextual-ribbon");a.group=o.group,i.row.append(a);}return i.el}function Zl(e,t,o,n={}){let r=new Map;for(let{id:i}of pptx.RIBBON_CONTEXTUAL_TABS){let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ribbon-tab-content pptxv-ribbon-contextual-content");s.dataset.pptxChrome="ribbon-content",s.dataset.ribbonContextualPane=i;for(let a of pptx.CONTEXTUAL_TAB_GROUPS[i])s.appendChild(Ry(e,t,a,o,n));r.set(i,s);}return r}function Ql(e,t,o){for(let[n,r]of t)o.includes(n)?r.parentElement!==e&&e.appendChild(r):r.remove();}var ep={element:null};function ct(e,t){let o=[],n=ep,r=false,i=[],s=()=>{for(let a of o)a.refresh(n,r);};return {context:()=>n,register(a){o.push(a),a.refresh(n,r);},sync(a,l){let p=a??ep,d=[p.element,p.theme?.colorScheme,p.theme?.fontScheme,p.theme?.name,p.theme?.formatScheme?.name,p.activeSlide?.backgroundStyleRef,p.activeSlide?.clrMapOverride,p.themeVariants,p.resolveStyleMatrix!==void 0,p.selectedTableCells?.map(u=>`${u.row}:${u.column}`).join(","),l];n=p,r=l,!(d.length===i.length&&d.every((u,m)=>u===i[m]))&&(i=d,s());},reveal(){for(let a of o)a.reveal?.();},pick(a,l,p){let d=pptx.applyRibbonGalleryItem(a,l,n,p);return d?.kind==="command"?(t?.end(),d.command!=="formatBackground"&&e(d),d):(d&&e(d),null)},preview(a,l){t?.preview(pptx.applyRibbonGalleryItem(a,l,n));},endPreview(){t?.end();},closeAll(){for(let a of o)a.close();}}}function Wo(e,t){pptx.dispatchCropRequest(t,{toggle:()=>e.toggleCropMode(),aspect:(o,n)=>e.cropToAspect(o,n),fill:()=>e.cropFill(),fit:()=>e.cropFit()});}function tp(e,t,o,n){let r=ue(e,t,"picture-size",({value:s})=>Wo(o,s));r.el.anchor("pictureFormat.size.crop")?.setAttribute("data-pptx-crop-controls","true");let i=s=>r.set(pptx.pictureSizeHomeControls({editable:s.editable,canCrop:!!s.canCrop,cropActive:!!s.cropActive,hideCrop:pptx.isActionHidden("crop",n)}));return i({editable:false}),{el:r.el,update:i}}function Ke(e,t){return e.setAttribute(pptx.RIBBON_GROUP_ATTR,t),e}function Hy(e,...t){let o=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ribbon-contents");return o.append(...t),o}function op(e,t,...o){return Ke(Hy(e,...o),t)}var qy=3;function rp(e,t,o,n,r=false){let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-rgroup");i.dataset.pptxChrome="home-group",Ke(i,"home.arrange");let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-rgroup-row");s.dataset.pptxChrome="arrange-controls";let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-rgroup-label");a.dataset.pptxChrome="ribbon-group-label",a.textContent=t("pptx.arrange.groupLabel"),i.append(s,a);let l={align:ue(e,t,"arrange-align",({part:d})=>{let u=pptx.arrangeAlignAction(d);u?.kind==="align"?o.alignElements(u.edge):u?.kind==="distribute"&&o.distributeElements(u.axis);}),painter:!r&&ue(e,t,"arrange-painter",()=>o.toggleFormatPainter()),flip:ue(e,t,"arrange-flip",({id:d})=>d==="home.arrange.flipHorizontal"?o.flipHorizontal():o.flipVertical()),shape:ue(e,t,"arrange-shape",({id:d,value:u})=>{d==="home.arrange.group"?o.groupSelected():d==="home.arrange.ungroup"?o.ungroupSelected():d==="home.arrange.mergeShapes"?o.mergeShapes(u):d==="home.arrange.outlineWidth"?o.setStrokeWidth(Number(u)):Wo(o,u);}),order:ue(e,t,"arrange-order",({id:d})=>({"home.arrange.sendBackward":o.sendBackward,"home.arrange.bringForward":o.bringForward,"home.arrange.sendToBack":o.sendToBack,"home.arrange.bringToFront":o.bringToFront})[d]?.()),edit:!r&&ue(e,t,"arrange-edit",({id:d})=>d==="home.arrange.duplicate"?o.duplicate():o.delete())};l.shape.el.anchor("home.arrange.crop")?.setAttribute("data-pptx-crop-controls","true"),s.append(l.align.el,l.flip.el,l.shape.el,l.order.el),l.painter&&s.insertBefore(l.painter.el,l.flip.el),l.edit&&s.append(l.edit.el);let p=d=>{let{editable:u,hasSelection:m,formatPainterActive:g,selectedElement:x}=d,f=pptx.arrangeHomeControls({editable:u,hasSelection:m,canDistribute:d.selectedCount>=qy});for(let v of ["align","flip","order"])l[v].set(f);l.edit&&l.edit.set(f),l.painter&&l.painter.set(pptx.arrangePainterHomeControls({editable:u,active:g,canFormatPaint:m,show:true}));let h=x??null;l.shape.set(pptx.arrangeShapeHomeControls({editable:u,canGroup:pptx.canGroupSelection(u,d.selectedCount,d.selectionGroupable),canUngroup:pptx.canUngroupSelection(u,h),canMerge:!!d.canMergeShapes,canCrop:!!d.canCrop||!!d.cropActive,cropActive:!!d.cropActive,canStrokeWidth:pptx.canSetStrokeWidth(u,h),strokeWidth:pptx.strokeWidthOf(h),hideMerge:pptx.isActionHidden("mergeShapes",n),hideCrop:pptx.isActionHidden("crop",n)}));};return p({editable:false,hasSelection:false,formatPainterActive:false,selectedCount:0,selectionGroupable:true,selectedElement:void 0}),{el:i,update:p}}function ip(e,t,o,n){return rp(e,t,{bringForward:o.bringForward,sendBackward:o.sendBackward,bringToFront:o.bringToFront,sendToBack:o.sendToBack,alignElements:o.alignElements,distributeElements:o.distributeElements,flipHorizontal:o.flipHorizontal,flipVertical:o.flipVertical,groupSelected:o.groupSelected,ungroupSelected:o.ungroupSelected,setStrokeWidth:o.setShapeStrokeWidth,toggleFormatPainter:o.toggleFormatPainter,duplicate:o.duplicateSelected,delete:o.deleteSelected,mergeShapes:o.mergeShapes,toggleCropMode:o.toggleCropMode,cropToAspect:o.cropToAspect,cropFill:o.cropFill,cropFit:o.cropFit},n,true)}function ap(e,t,o){let n=pptx.createInlineListSeed(t);if(!n||!("textSegments"in t))return;let r=pptx.inlineListBodyText(t.textSegments);if(pptx.readEditableText(e)!==r)return  false;let i=pptx.readListActivationSelection(e,r),s=e.ownerDocument.createElement("div");return s.dataset.pptxTextFlow="",pptx.initializeInlineListDom(s,n)?(e.replaceChildren(s),o(s,n),i&&pptx.restoreInlineListBodySelection(n,s,i),true):false}function Ko(e,t,o){let n=(0, chunkQWQOQXPP_cjs.a.hasTextProperties)(e)?e:void 0,r=n?.textSegments,i=n?.textStyle,s=o?.elementId===e.id?pptx.reconcileInlineListSnapshot(o,t):void 0;return {text:t,textSegments:s?.textSegments??pptx.remapTextToSegments(t,r,i)}}function Ar(e,t){if((0, chunkQWQOQXPP_cjs.a.hasTextProperties)(e))return pptx.resolveInlineEditAutoFitHeight(e.textStyle,e.height,t)}function kr(e,t){return (0, chunkQWQOQXPP_cjs.a.hasTextProperties)(e)?pptx.resolveInlineEditNormAutofitShrink(e.textStyle,e.height,t):"unchanged"}function to(e){return !e||!(0, chunkQWQOQXPP_cjs.a.hasTextProperties)(e)||!pptx.canInteractWithElement(e,"textEdit")?false:!e.textSegments?.some(t=>t.equationXml)}function Rt(){if(typeof document>"u")return;let e=document.querySelector("[data-inline-editor]");return e?pptx.readEditableText(e):void 0}function $o(e){let{doc:t,overlayRoot:o,box:n,scale:r,element:i}=e,s=(0, chunkQWQOQXPP_cjs.a.hasTextProperties)(i)?i:void 0,a=s?.text??"",l=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"div","pptxv-inline-editor pptxv-inline-text-editor",{...(0, chunkXCLRGHGD_cjs.a.getTextBlockStyle)(i),left:`${n.x*r}px`,top:`${n.y*r}px`,width:`${n.width}px`,height:`${n.height}px`,transform:`scale(${r})`,transformOrigin:"top left"});l.contentEditable="true",l.spellcheck=e.spellCheck??false,l.dataset.inlineEditor="",l.setAttribute("role","textbox"),l.setAttribute("aria-multiline","true");let p=l,d=!!e.collaboration?.patcher.isActive(),u=d?void 0:pptx.createInlineListSeed(i),m,g;u?(p=t.createElement("div"),p.dataset.pptxTextFlow="",pptx.initializeInlineListDom(p,u),l.append(p)):d||(p=pptx.seedPlainInlineText(l,s?.textSegments,a,s?.textStyle));let x=pptx.readEditableText(l),f=false,h=()=>{let b=m?.read();return b?.kind==="supported"?b.snapshot:void 0},v=b=>{if(f)return;let C=m?.read();if(b!==null&&d&&C?.kind==="unsupported"&&(C.reason==="composition-active"||C.reason==="input-active"))return;let E=C?.kind==="supported"?C.snapshot:void 0;d&&!E&&(b=null),b!==null&&E&&(b=E.text),f=true,l.contains(t.activeElement)&&pptx.restoreEditorKeyboardFocus(l),b!==null&&(E?pptx.buildInlineTextCommitPatch(i,b,E):b!==x)&&(E?e.onCommit(b,E):e.onCommit(b)),m?.dispose(),l.remove(),e.onClose();};l.addEventListener("input",b=>{if(m){m.refresh();return}b.inputType==="insertParagraph"&&pptx.markInsertedParagraph(t,l),e.onInput?.(pptx.readEditableText(l));}),l.addEventListener("blur",()=>{pptx.isChoosingInlineSymbol(l)||v(pptx.readEditableText(l));}),l.addEventListener("keydown",b=>{if(e.onLiveFormatKey?.(b)){b.preventDefault(),b.stopPropagation();return}b.stopPropagation();let C=pptx.mapInlineEditorChord(b);(b.key==="Escape"||C)&&(b.preventDefault(),C==="tab"||C==="shift-tab"?pptx.handleInlineEditorTab(l,C==="shift-tab"):C!=="suppress"&&v(pptx.readEditableText(l)));}),l.addEventListener("pointerdown",b=>b.stopPropagation());let S=()=>{let b=m?.readSelection();e.onSelectionChange?.(b?b.kind==="supported"?b.selection:null:pptx.getInlineEditorSelection(s?.textSegments));};l.addEventListener("keyup",S),l.addEventListener("pointerup",S);let y=(b,C)=>{l.style.textDecoration="none",l.style.textDecorationLine="none",p=b,m=pptx.attachInlineListController(b,C,{isCurrent:()=>!f&&l.isConnected,onRead:E=>e.onInput?.(E.kind==="supported"?E.snapshot.text:E.text,E.kind==="supported"?E.snapshot:void 0)});};return o.appendChild(l),d?(g=pptx.attachCollaborationInlineEditor(l,i,{...e.collaboration,onCancel:()=>v(null)}),m=g,g||v(null)):u&&y(p,u),f||l.focus(),f||pptx.placeCaretAt(p,pptx.takePendingCaretPoint()),{el:l,checkModel:g?.checkModel,readAccepted:g?.readAccepted,activateList:b=>!f&&(!!m||ap(l,b,y)),readSnapshot:h,readList:()=>m?.read(),formatSnapshot:b=>m?.format(b).kind==="supported",commit:()=>v(pptx.readEditableText(l)),cancel:()=>v(null)}}var sp=24,EC=1,TC=400;function He(e){return e!==void 0&&(0, chunkQWQOQXPP_cjs.a.hasTextProperties)(e)}function jo(e){return e!==void 0&&(0, chunkQWQOQXPP_cjs.a.hasShapeProperties)(e)}function rt(e){if(e?.type==="table")return PC(e);let t=He(e)?e.textStyle:void 0,o=He(e)?e.textSegments?.find(i=>i.text)?.style:void 0,n=t?.fontSize??o?.fontSize,r=He(e)?pptx.elementBulletKind(e):"none";return {bold:!!(t?.bold??o?.bold),italic:!!(t?.italic??o?.italic),underline:!!(t?.underline??o?.underline),strikethrough:!!(t?.strikethrough??o?.strikethrough),hasTextShadow:!!(t?.textShadowColor??o?.textShadowColor),fontSize:n===void 0?sp:pptx.textFontSizePxToPt(n),fontFamily:t?.fontFamily??o?.fontFamily,placeholderType:e?.placeholderType,color:t?.color??o?.color,colorRef:t?.colorRef??o?.colorRef,highlightColor:t?.highlightColor??o?.highlightColor,characterSpacing:t?.characterSpacing??o?.characterSpacing??0,listType:r==="mixed"?"none":r,align:t?.align??o?.align,paragraphMarginLeft:t?.paragraphMarginLeft??o?.paragraphMarginLeft??0,lineSpacing:t?.lineSpacing??o?.lineSpacing}}function PC(e){let t=pptx.tableCellsTextFormat(e);return {bold:t.bold,italic:t.italic,underline:t.underline,strikethrough:t.strikethrough,hasTextShadow:!!t.textShadowColor,fontSize:t.fontSize??sp,fontFamily:t.fontFamily,placeholderType:void 0,color:t.color,colorRef:void 0,highlightColor:t.highlightColor,characterSpacing:t.characterSpacing??0,listType:"none",align:void 0,paragraphMarginLeft:0,lineSpacing:void 0}}function Ye(e,t){return He(e)?textRunsStylePatch.textRunsStylePatch(e,t):{}}function Ir(e,t){let o=rt(e);return Ye(e,{[t]:!o[t]})}function oo(e,t){let o=Math.min(TC,Math.max(EC,t));return Ye(e,{fontSize:pptx.textFontSizePtToPx(o)})}function Rr(e,t){return oo(e,rt(e).fontSize+t)}function lp(e,t){return oo(e,pptx.stepFontSizePt(rt(e).fontSize,t))}function Mr(e,t,o){return Ye(e,{color:t,colorRef:o})}function Dr(e,t){return Ye(e,{highlightColor:t})}function Ue(e,t){return jo(e)?{shapeStyle:{...e.shapeStyle,...t}}:{}}function Lr(e,t){return Ye(e,{fontFamily:t})}function Or(e,t){return Ye(e,{characterSpacing:t})}var AC={textShadowColor:"#000000",textShadowBlur:2,textShadowOffsetX:1,textShadowOffsetY:1,textShadowOpacity:.5};function Hr(e){let t=rt(e).hasTextShadow;return Ye(e,t?{textShadowColor:void 0,textShadowBlur:void 0,textShadowOffsetX:void 0,textShadowOffsetY:void 0,textShadowOpacity:void 0}:AC)}function Fr(e,t){if(!He(e)||!e.textSegments)return {};let o=Rt(),n=o!==void 0?pptx.remapTextToSegments(o,e.textSegments,e.textStyle):e.textSegments,r=pptx.applyCaseTransformToSegments(n,null,t);return {textSegments:r,text:r.map(i=>i.text).join("")}}function Vr(e){return Ye(e,{bold:false,italic:false,underline:false,strikethrough:false,highlightColor:void 0,textShadowColor:void 0,textShadowBlur:void 0,textShadowOffsetX:void 0,textShadowOffsetY:void 0,textShadowOpacity:void 0,characterSpacing:void 0})}function pp(e,t,o){pptx.registerPptxWebControls();let n=e.createElement("pptx-ui-ribbon-home-clipboard"),r={"home.clipboard.paste":o.paste,"home.clipboard.cut":o.cut,"home.clipboard.copy":o.copy,"home.clipboard.formatPainter":o.toggleFormatPainter};n.addEventListener("home-request",s=>{let a=s.detail.id;a in r&&r[a]();});let i=({hasSelection:s,hasClipboard:a,editable:l,formatPainterActive:p})=>{n.state={controls:pptx.clipboardHomeControls({editable:l,hasSelection:s,hasClipboard:a,formatPainterActive:p,canFormatPaint:s,showFormatPainter:true}),translate:t};};return i({hasSelection:false,hasClipboard:false,editable:false,formatPainterActive:false}),{el:n,update:i}}var dp={"home.drawing.quickStyles":"shapeStyles","home.drawing.shapeEffects":"shapeEffects"};function cp(e,t,o,n=ct(()=>{})){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-rgroup");r.dataset.pptxChrome="home-group",Ke(r,"home.drawing");let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-rgroup-row");i.dataset.pptxChrome="drawing-controls";let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-rgroup-label");s.dataset.pptxChrome="ribbon-group-label",s.textContent=t("pptx.ribbon.groupDrawing"),r.append(i,s);let a={forward:o.bringForward,backward:o.sendBackward,front:o.bringToFront,back:o.sendToBack},l=ue(e,t,"drawing",({id:u,value:m,ref:g})=>{m!==void 0&&(dp[u]?n.pick(dp[u],String(m)):u==="home.drawing.shapes"?o.insertShape(m):u==="home.drawing.arrange"?(!o.arrange||!pptx.runDrawingArrange(String(m),o.arrange))&&a[String(m)]?.():u==="home.drawing.shapeFill"?o.setShapeFill(String(m),g):u==="home.drawing.shapeOutline"&&o.setShapeStroke(String(m),g));});i.append(l.el);let p={editable:false,hasSelection:false},d=()=>{let u=(m,g)=>({value:m??"#ffffff",ref:g,themeColors:p.themeColorMap,recent:p.recentColors});l.set(pptx.withHomeGalleries(pptx.drawingHomeControls({editable:p.editable,arrange:o.arrange?{actions:o.arrange,canEdit:p.editable,selectedCount:p.selectedCount??Number(p.hasSelection),selectedElement:p.selectedElement,canGroup:p.canGroup??false}:void 0,hasSelection:p.hasSelection,fill:u(p.fillColor,p.fillColorRef),outline:u(p.strokeColor??"#000000",p.strokeColorRef)}),pptx.homeGalleryControls("drawing",n.context(),p.editable),p.editable));};return n.register({refresh:d,close:()=>{}}),{el:r,update(u){p=u,d();}}}function up(e,t,o){pptx.registerPptxWebControls();let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-rgroup");n.dataset.pptxChrome="home-group",Ke(n,"home.editing");let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-rgroup-row");r.dataset.pptxChrome="editing-controls";let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-rgroup-label");i.dataset.pptxChrome="ribbon-group-label",i.textContent=t("pptx.shortcuts.group.editing"),n.append(r,i);let s=ue(e,t,"editing",({id:a})=>a==="home.editing.select"?o.selectAll():o.toggleFindReplace());return r.append(s.el),s.set(pptx.editingHomeControls({selectAll:false})),{el:n,update({editable:a}){s.set(pptx.editingHomeControls({selectAll:a}));}}}var xp=2,zC={bold:false,italic:false,underline:false,strikethrough:false,hasTextShadow:false,fontSize:18,fontFamily:void 0,placeholderType:void 0,color:void 0,colorRef:void 0,highlightColor:void 0,characterSpacing:0};function gp(e,t,o){pptx.registerPptxWebControls();let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div");n.dataset.pptxChrome="font-groups";let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-rgroup");r.dataset.pptxChrome="home-group",Ke(r,"home.font");let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-rgroup-row");i.dataset.pptxChrome="font-controls";let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-rgroup-label");s.dataset.pptxChrome="ribbon-group-label",s.textContent=t("pptx.ribbon.font"),r.append(i,s);let a=ue(e,t,"font-picker",({id:u,value:m})=>u==="home.font.fontFamily"?o.setFontFamily(String(m)):o.setFontSize(Number(m))),l={"home.font.bold":()=>o.toggleBold(),"home.font.italic":()=>o.toggleItalic(),"home.font.underline":()=>o.toggleUnderline(),"home.font.strikethrough":()=>o.toggleStrikethrough(),"home.font.shadow":()=>o.toggleTextShadow(),"home.font.increaseFontSize":()=>o.changeFontSize(xp),"home.font.decreaseFontSize":()=>o.changeFontSize(-xp),"home.font.clearFormatting":()=>o.clearFormatting(),"home.font.characterSpacing":u=>o.setCharacterSpacing(Number(u)),"home.font.changeCase":u=>o.changeCase(u),"home.font.fontColor":(u,m)=>o.setTextColor(String(u),m),"home.font.highlightColor":u=>o.setHighlightColor(String(u))},p=ue(e,t,"font",({id:u,value:m,ref:g})=>l[u]?.(m,g));i.append(a.el,p.el),n.append(r);let d=({canFormat:u,editable:m,text:g,themeFonts:x,embeddedFontFamilies:f,customFontFamilies:h,recentColors:v,themeColorMap:S})=>{let y=m&&u;a.set(pptx.fontPickerHomeControls({enabled:y,fontFamily:g.fontFamily??pptx.resolveDefaultFontFamily(g.placeholderType,x),fontSize:g.fontSize,themeFonts:x,embeddedFonts:f,customFonts:h},t)),p.set(pptx.fontHomeControls({enabled:y,bold:!!g.bold,italic:!!g.italic,underline:!!g.underline,strikethrough:!!g.strikethrough,shadow:!!g.hasTextShadow,characterSpacing:g.characterSpacing,fontColor:{value:g.color??"#000000",ref:g.colorRef,themeColors:S,recent:v},highlight:{value:g.highlightColor??"#ffff00",recent:v}}));};return d({canFormat:false,editable:false,text:zC}),{el:n,update:d}}var fp={"home.paragraph.bullets":"bullets","home.paragraph.numbering":"numbering"};function bp(e,t,o,n=ct(()=>{})){pptx.registerPptxWebControls();let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-rgroup");r.dataset.pptxChrome="home-group",Ke(r,"home.paragraph");let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-rgroup-row");i.dataset.pptxChrome="paragraph-controls";let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-rgroup-label");s.dataset.pptxChrome="ribbon-group-label",s.textContent=t("pptx.ribbon.paragraph"),r.append(i,s);let a=ue(e,t,"paragraph",({id:d,value:u})=>{if(u!==void 0){d==="home.paragraph.lineSpacing"?o.setLineSpacing(Number(u)):d==="home.paragraph.textDirection"?o.setTextDirection(u):d==="home.paragraph.columns"?o.setColumnCount(Number(u)):fp[d]&&n.pick(fp[d],String(u));return}d==="home.paragraph.bullets"?o.toggleBulletList():d==="home.paragraph.numbering"&&o.toggleNumberedList();let m=pptx.paragraphHomeAction(d);m?.kind==="indent"?(m.delta>0?o.increaseIndent:o.decreaseIndent)():m?.kind==="align"&&o.setTextAlign(m.align);});i.append(a.el);let l={enabled:false,editable:false,text:void 0},p=()=>{let{text:d}=l,u=pptx.paragraphHomeControls({enabled:l.enabled,align:pptx.paragraphHomeAlign(d?.align),list:d?.listType==="bullet"||d?.listType==="numbered"?d.listType:"none",lineSpacing:d?.lineSpacing});a.set(pptx.withHomeGalleries(u,pptx.homeGalleryControls("paragraph",n.context(),l.editable),l.editable));};return n.register({refresh:p,close:()=>{}}),{el:r,update({canFormat:d,editable:u,text:m}){l={enabled:u&&d,editable:u,text:m},p();}}}var Br=1280,zr=720,vp=144,Sp=vp/Br,$C=Math.round(zr*Sp),hp;function yp(e,t,o,n){hp??=(0, chunkXCLRGHGD_cjs.a.createLazyChartRegistry)();let r=pptx.buildSlideTemplateContent(o,{slideWidth:Br,slideHeight:zr,...n?{scheme:n}:{},idFor:a=>`tpl-preview-${o}-${a}`}),i={id:`tpl-preview-${o}`,rId:"",slideNumber:1,elements:r.elements,...r.backgroundColor?{backgroundColor:r.backgroundColor}:{}},s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tpl-preview",{width:`${vp}px`,height:`${$C}px`,overflow:"hidden",pointerEvents:"none",backgroundColor:i.backgroundColor??"#FFFFFF"});return s.setAttribute("aria-hidden","true"),s.appendChild((0, chunkXCLRGHGD_cjs.a.renderSlideStage)({document:e,slide:i,canvasSize:{width:Br,height:zr},mediaDataUrls:new Map,registry:hp,t,scale:Sp,exposeElementIds:false})),s}function Yo(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tpl-dialog-layer");n.hidden=true;let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-tpl-dialog-backdrop");r.type="button",r.setAttribute("aria-label",t("pptx.slideTemplates.close"));let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tpl-dialog");i.setAttribute("role","dialog"),i.setAttribute("aria-modal","true"),i.setAttribute("aria-label",t("pptx.slideTemplates.galleryTitle")),i.tabIndex=-1;let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tpl-dialog-header"),a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tpl-dialog-heading"),l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h2");l.textContent=t("pptx.slideTemplates.galleryTitle");let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p");p.textContent=t("pptx.slideTemplates.galleryDescription"),a.append(l,p);let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-tpl-dialog-close");d.type="button",d.setAttribute("aria-label",t("pptx.slideTemplates.close")),d.textContent="\xD7",s.append(a,d);let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tpl-dialog-body"),m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tpl-options");m.setAttribute("role","listbox"),m.setAttribute("aria-label",t("pptx.slideTemplates.gallery")),u.appendChild(m);let g=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tpl-dialog-footer"),x=w=>[{id:"cancel",label:t("pptx.slideTemplates.cancel")},{id:"insert",label:t("pptx.slideTemplates.insert"),variant:"primary",disabled:!w}],f=fe(e,g,x(false),w=>{w==="insert"?y(h):C();});i.append(s,u,g),n.append(r,i);let h,v=null;function S(w){h=w,f.state={actions:x(true)};for(let T of m.querySelectorAll('[role="option"]')){let A=T.dataset.templateId===w;T.setAttribute("aria-selected",String(A)),T.classList.toggle("is-selected",A);}}function y(w){w&&(o.onInsert(w),C());}function b(){let w=o.getScheme?.();(0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(m),m.replaceChildren();for(let T of pptx.SLIDE_TEMPLATES){let A=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-tpl-option");A.type="button",A.dataset.templateId=T.id,A.setAttribute("role","option"),A.setAttribute("aria-selected",String(h===T.id)),A.setAttribute("aria-label",t(T.nameKey)),A.title=t(T.descriptionKey),A.classList.toggle("is-selected",h===T.id),A.appendChild(yp(e,t,T.id,w));let P=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-tpl-option-label");P.textContent=t(T.nameKey),A.append(P),A.addEventListener("click",()=>S(T.id)),A.addEventListener("dblclick",()=>y(T.id)),m.appendChild(A);}}function C(){n.hidden||((0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(m),m.replaceChildren(),n.hidden=true,v?.focus(),v=null);}function E(w){if(w.key==="Escape"){w.preventDefault(),C();return}if(w.key!=="Tab")return;let T=pptx.modalFocusableElements(i);if(T.length===0)return;let A=T[0],P=T[T.length-1],M=pptx.modalActiveElement(e);w.shiftKey&&M===A?(w.preventDefault(),P.focus()):!w.shiftKey&&M===P&&(w.preventDefault(),A.focus());}return r.addEventListener("click",C),d.addEventListener("click",C),n.addEventListener("keydown",E),{el:n,open(w){let T=e.defaultView?.HTMLElement;v=T&&e.activeElement instanceof T?e.activeElement:null,b(),n.parentElement!==w&&w.appendChild(n),n.hidden=false,i.focus();},close:C}}function wp(e,t,o){let n=Yo(e,t,{onInsert:a=>o.insertSlideFromTemplate(a),getScheme:()=>o.getTemplateScheme?.()}),r={editable:false,hasLayouts:false,hasSlides:false,showTemplates:o.isSlideTemplatesAvailable?.()??true,newSlideNeedsLayout:false,resetNeedsSlide:true},i=[],s=ue(e,t,"slides",({id:a,value:l})=>{switch(a){case "home.slides.newSlide":{let p=i.find(d=>d.path===l);p?o.insertSlideFromLayout(p.path,p.name):o.addSlide();break}case "home.slides.slideTemplates":(o.isSlideTemplatesAvailable?.()??true)&&n.open(s.el.closest(".pptxv")??e.body);break;case "home.slides.layout":o.applyLayout(String(l));break;case "home.slides.reset":o.resetSlide();break;case "home.slides.section":o.addSection();}});return s.el.layoutArtwork=(a,l,p)=>{let d=o.renderLayoutPreview?.(a,l);return d&&p.append(d),()=>{d&&(0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(d),d?.remove();}},s.set(pptx.slidesHomeControls(r)),{el:s.el,update({editable:a,slideCount:l,layouts:p,layoutPreviews:d,currentLayoutPath:u}){i=p,r={...r,editable:a,hasLayouts:p.length>0,hasSlides:l>0,layouts:{layouts:p.map(({path:m,name:g})=>({path:m,name:g})),current:u,previews:d??new Map}},a||n.close(),s.set(pptx.slidesHomeControls(r));}}}var ZC=100;function Ep(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ribbon-tab-content"),{edit:r}=o,i,s=o.galleryHub??ct(x=>r.applyRibbonGalleryResult(x),{preview:x=>r.previewRibbonGalleryResult(x),end:()=>r.endRibbonGalleryPreview()}),a=pp(e,t,{copy:r.copy,cut:r.cut,paste:r.paste,toggleFormatPainter:r.toggleFormatPainter}),l=wp(e,t,{addSlide:r.addSlide,insertSlideFromLayout:r.insertSlideFromLayout,insertSlideFromTemplate:r.insertSlideFromTemplate,isSlideTemplatesAvailable:o.isSlideTemplatesAvailable,applyLayout:r.applyLayout,resetSlide:r.resetSlide,addSection:()=>r.sections.addSection(t("pptx.sections.defaultName")),getTemplateScheme:()=>r.getTemplateScheme(),renderLayoutPreview:(x,f)=>(0, chunkXCLRGHGD_cjs.a.renderSlideStage)({document:e,slide:{id:`layout-preview-${x.path}`,rId:"",slideNumber:0,elements:x.elements.slice(0,ZC),...f.slideBackground},canvasSize:{width:f.surfaceWidth,height:f.surfaceHeight},mediaDataUrls:new Map,registry:(0, chunkXCLRGHGD_cjs.a.createLazyChartRegistry)(),t,exposeElementIds:false})}),p=gp(e,t,{toggleBold:r.toggleBold,toggleItalic:r.toggleItalic,toggleUnderline:r.toggleUnderline,toggleStrikethrough:r.toggleStrikethrough,toggleTextShadow:r.toggleTextShadow,setFontFamily:r.setFontFamily,setFontSize:r.setFontSize,changeFontSize:r.changeFontSize,setTextColor:r.setTextColor,setHighlightColor:r.setHighlightColor,setCharacterSpacing:r.setCharacterSpacing,changeCase:r.changeCase,clearFormatting:r.clearFormatting}),d=bp(e,t,{toggleBulletList:r.toggleBulletList,toggleNumberedList:r.toggleNumberedList,increaseIndent:r.increaseIndent,decreaseIndent:r.decreaseIndent,setTextAlign:r.setTextAlign,setLineSpacing:r.setLineSpacing,setTextDirection:r.setTextDirection,setColumnCount:r.setColumnCount},s),u=up(e,t,{toggleFindReplace:o.onToggleFindReplace,selectAll:r.selectAll}),m=cp(e,t,{arrange:{align:r.alignElements,distribute:r.distributeElements,flip:x=>x==="horizontal"?r.flipHorizontal():r.flipVertical(),rotation:()=>({element:i,patch:(x,f)=>r.applyRibbonGalleryResult({kind:"element",elementId:x,patch:f})}),group:r.groupSelected,ungroup:r.ungroupSelected,position:o.openPositionPane,selectionPane:o.openSelectionPane},insertShape:x=>r.insert("shape",x),bringForward:r.bringForward,sendBackward:r.sendBackward,bringToFront:r.bringToFront,sendToBack:r.sendToBack,setShapeFill:r.setShapeFill,setShapeStroke:r.setShapeStroke},s),g=e.createElement("pptx-ui-ribbon-home-add-ins");return n.append(a.el,l.el,p.el,d.el,m.el,u.el,g),{el:n,update({editable:x,selectedElement:f,hasClipboard:h,slideCount:v,selectedCount:S,selectionGroupable:y,formatPainterActive:b,layouts:C,layoutPreviews:E,currentLayoutPath:w,themeFonts:T,embeddedFontFamilies:A,customFontFamilies:P,recentColors:M,themeColorMap:k}){i=f;let D=He(f),H=rt(f),F=f!==void 0,L=f&&(0, chunkQWQOQXPP_cjs.a.hasShapeProperties)(f)?f.shapeStyle:void 0;a.update({hasSelection:F,hasClipboard:h,editable:x,formatPainterActive:b}),l.update({editable:x,slideCount:v,layouts:C,layoutPreviews:E,currentLayoutPath:w}),p.update({canFormat:D||f?.type==="table",editable:x,text:H,themeFonts:T,embeddedFontFamilies:A,customFontFamilies:P,recentColors:M,themeColorMap:k}),d.update({canFormat:D,editable:x,text:H}),u.update({editable:x}),g.state={controls:{},translate:t},m.update({editable:x,hasSelection:F,selectedCount:S,selectedElement:f,canGroup:S>1&&y,recentColors:M,themeColorMap:k,fillColor:L?.fillColor,fillColorRef:L?.fillColorRef,strokeColor:L?.strokeColor,strokeColorRef:L?.strokeColorRef});}}}var Tp=new WeakMap,Pp=new WeakMap;function Mt(e,t,o){let n=Pp.get(t)??[];n.push(o),Pp.set(t,n);let r=Tp.get(e);if(!r){let i=new Set;r=i,Tp.set(e,i),e.addEventListener("pointerdown",s=>{for(let a of i){let l=a.deref();l?l(s):i.delete(a);}});}r.add(new WeakRef(o));}var tw='<svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m4 6 4 4 4-4"/></svg>';function kp(e,t,o){let{controller:n,ribbon:r,tabBar:i}=o,s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-ribbon-display-btn");s.type="button",s.innerHTML=tw,s.title=t(pptx.RIBBON_DISPLAY_OPTIONS_LABEL_KEY),s.setAttribute("aria-label",t(pptx.RIBBON_DISPLAY_OPTIONS_LABEL_KEY)),s.setAttribute("aria-haspopup","menu");let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ribbon-display-anchor"),l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-primary-menu pptxv-ribbon-display-menu");l.setAttribute("role","menu"),l.setAttribute("aria-label",t(pptx.RIBBON_DISPLAY_OPTIONS_LABEL_KEY)),a.appendChild(l);let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-ribbon-reveal");p.type="button",p.textContent="\xB7\xB7\xB7",p.title=t(pptx.RIBBON_DISPLAY_REVEAL_LABEL_KEY),p.setAttribute("aria-label",t(pptx.RIBBON_DISPLAY_REVEAL_LABEL_KEY));let d=()=>{let{effectiveMode:C,peek:E,layout:w,menu:T,menuOpen:A,quickAccessItem:P}=n.getSnapshot();r.dataset.ribbonDisplay=C,r.toggleAttribute("data-ribbon-peek",E);let M=r.closest(".pptxv");M&&(M.dataset.ribbonDisplay=C),C==="fullScreen"&&r.parentNode?p.nextSibling!==r&&r.before(p):p.remove(),w.commands==="overlay"&&C==="tabs"&&r.style.setProperty("--pptxv-ribbon-overlay-top",`${r.offsetTop+r.offsetHeight}px`),l.hidden=!A,s.setAttribute("aria-expanded",String(A)),s.classList.toggle("is-active",A),l.replaceChildren();for(let k of T){let D=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-primary-menu-item");D.type="button",D.setAttribute("role","menuitemradio"),D.setAttribute("aria-checked",String(k.checked)),D.dataset.ribbonDisplay=k.mode,D.textContent=t(k.labelKey),D.addEventListener("click",()=>n.choose(k.mode)),l.appendChild(D);}if(P){let k=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ribbon-display-sep");k.setAttribute("role","separator"),l.appendChild(k);let D=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-primary-menu-item");D.type="button",D.setAttribute("role","menuitem"),D.dataset.ribbonDisplayAction="toggle-quick-access",D.textContent=t(P.labelKey),D.addEventListener("click",()=>n.toggleQuickAccess()),l.appendChild(D);}o.onLayout();},u=n.subscribe(d);s.addEventListener("click",()=>n.toggleMenu()),p.addEventListener("click",()=>n.reveal()),i.addEventListener("collapse-toggle",()=>n.toggleCollapsed());let m=false;Mt(e,r,C=>{if(m)return;let E=C.composedPath();!E.includes(r)&&!E.includes(p)?n.dismiss():!E.includes(l)&&!E.includes(s)&&n.setMenuOpen(false);});let g=new WeakSet,x=C=>(typeof C.composedPath=="function"?C.composedPath():[]).includes(r)?true:C.target instanceof Node&&r.contains(C.target),f=C=>{m||n.getSnapshot().peek&&x(C)&&pptx.isRibbonCommandClick(C)&&g.add(C);},h=C=>{m||g.has(C)&&(g.delete(C),n.commandExecuted());},v=C=>{m||n.getSnapshot().peek&&x(C)&&pptx.isRibbonCommandChange(C)&&n.commandExecuted();};e.addEventListener("click",f,true),e.addEventListener("click",h),e.addEventListener("change",v);let S=C=>{let E=r.closest(".pptxv"),w=C.target;E&&(w===e.body||w!==null&&E.contains(w))&&n.handleKeydown(C);};e.addEventListener("keydown",S);let y=e.defaultView?.matchMedia?.(pptx.RIBBON_AUTO_COLLAPSE_MEDIA),b=()=>n.setShortViewport(y?.matches??false);return y?.addEventListener("change",b),b(),{button:s,menuAnchor:a,sync:d,destroy(){m=true,u(),e.removeEventListener("click",f,true),e.removeEventListener("click",h),e.removeEventListener("change",v),e.removeEventListener("keydown",S),y?.removeEventListener("change",b),p.remove();}}}function Ip(e,t,o){return {editable:e,selectedElement:t,hasClipboard:o.hasClipboard,formatPainterActive:o.formatPainterActive??false,slideCount:o.slideCount,selectedCount:o.selectedCount??0,selectionGroupable:o.selectionGroupable??true,layouts:o.layouts??[],layoutPreviews:o.layoutPreviews,currentLayoutPath:o.currentLayoutPath,themeFonts:o.themeFonts,embeddedFontFamilies:o.embeddedFontFamilies,customFontFamilies:o.customFontFamilies,recentColors:o.recentColors??[],themeColorMap:o.themeColorMap,canMergeShapes:o.canMergeShapes,canCrop:o.canCrop,cropActive:o.cropActive}}function _r(e,t,o,n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-primary-menu");r.setAttribute("role","menu"),r.setAttribute("aria-label",t),r.hidden=true;let i=false,s,a=l=>{i=l,r.hidden=!l,s?.(),s=l?pptx.listenForPopupMenuDismiss(e,{onDismiss:()=>a(false),trigger:r.parentElement?.querySelector('[aria-haspopup="menu"]')}):void 0,n?.(l);};for(let l of o){l.separatorBefore&&r.appendChild((0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-primary-menu-sep"));let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-primary-menu-item");p.type="button",p.setAttribute("role","menuitem"),p.textContent=l.label,p.addEventListener("click",()=>{a(false),l.run();}),r.appendChild(p);}return Mt(e,r,l=>{i&&!r.parentElement?.contains(l.target)&&a(false);}),{el:r,toggle:()=>a(!i),close:()=>a(false),isOpen:()=>i}}function Dp(e,t,o){let{slideShow:n}=t,r=[{label:e("pptx.toolbar.present"),run:()=>n.startFromCurrent()},{label:e("pptx.slideShow.presenterView"),run:()=>n.openPresenterView()},{label:e("pptx.slideShow.rehearseTimings"),run:()=>n.startRehearsal()},{label:e("pptx.slideShow.setUp"),run:()=>n.openSetUp(),separatorBefore:true}];return pptx.isActionHidden("broadcast",o)||r.push({label:e("pptx.present.presentOnline"),run:()=>n.openBroadcast()}),r.push({label:e("pptx.slideShow.subtitles"),run:()=>n.toggleSubtitles()}),r}function Lp(e,t,o){let{file:n,nav:r}=t,i=n.getCustomization?.()??pptx.EMPTY_RESOLVED_CUSTOMIZATION,s=[];pptx.isActionHidden("export",o)||s.push({label:e("pptx.ribbon.exportPng"),run:()=>n.exportPng()},{label:e("pptx.ribbon.exportPdf"),run:()=>n.exportPdf()},{label:e("pptx.ribbon.exportVideo"),run:()=>n.exportVideo()},{label:e("pptx.ribbon.exportGif"),run:()=>n.exportGif()},{label:e("pptx.file.saveAsPptxTooltip"),run:()=>n.saveAsPptx?n.saveAsPptx():n.save()},{label:e("pptx.file.saveAsPpsxTooltip"),run:()=>n.saveAsPpsx()},{label:e("pptx.file.saveAsPptmTooltip"),run:()=>n.saveAsPptm()},{label:e("pptx.file.saveAsPptTooltip"),run:()=>n.saveAsPpt()});let a=pptx.isDialogAvailable(i,"print");return a&&s.push({label:e("pptx.print.printButton"),run:()=>n.print(),separatorBefore:true}),s.push({label:e("pptx.file.copyImageTooltip"),run:()=>n.copySlideAsImage(),separatorBefore:!a},{label:e("pptx.ribbon.accessibilityCheck"),run:()=>r.openAccessibility(),separatorBefore:true}),pptx.isDialogAvailable(i,"options")&&s.push({label:e("pptx.settings.keyboardShortcuts"),run:()=>r.openSettings("shortcuts")}),s.push({label:e("pptx.ribbon.versionHistory"),run:()=>n.openVersionHistory(),separatorBefore:true},{label:e("pptx.ribbon.documentProperties"),run:()=>n.openDocumentProperties(),separatorBefore:true},{label:e("pptx.security.protectPresentation"),run:()=>n.openPasswordProtection()},{label:e("pptx.ribbon.embedFonts"),run:()=>n.openFontEmbedding()},{label:e("pptx.viewer.digitalSignatures"),run:()=>n.openDigitalSignatures()}),s}function Hp(e,t,o,n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ribbon-primary");r.dataset.pptxChrome="ribbon-primary";let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-present-split"),s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-present-main");s.type="button",s.title=t("pptx.present.presentTooltip"),s.textContent=t("pptx.toolbar.present"),s.addEventListener("click",()=>o.slideShow.startFromCurrent());let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-present-caret");a.type="button",a.title=t("pptx.present.optionsTooltip"),a.setAttribute("aria-label",t("pptx.present.optionsTooltip")),a.setAttribute("aria-haspopup","menu"),a.appendChild(chunkLRW2J5GY_cjs.a(e,"chevron-down"));let l=_r(e,t("pptx.present.optionsTooltip"),Dp(t,o,n),S=>{a.classList.toggle("is-active",S),a.setAttribute("aria-expanded",String(S));});a.addEventListener("click",S=>{S.stopPropagation(),l.toggle();}),i.append(s,a,l.el),r.appendChild(i);let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-show-btn");p.type="button",p.title=t("pptx.customShows.createTooltip"),p.textContent=t("pptx.customShows.addShow"),p.addEventListener("click",()=>o.slideShow.openCustomShows()),r.appendChild(p),r.appendChild((0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-primary-sep"));let d=ne(e,{label:t("pptx.toolbar.toggleInspector"),icon:"panel-right",onClick:()=>o.nav.toggleInspector?.()});r.appendChild(d.btn);let u=ne(e,{label:t("pptx.toolbar.settingsShortcuts"),icon:"settings",onClick:()=>o.nav.openSettings()}),m=o.nav.getCustomization?.()??pptx.EMPTY_RESOLVED_CUSTOMIZATION;pptx.isDialogAvailable(m,"options")&&r.appendChild(u.btn);let g=pptx.resolveReadOnlyBadge({editable:true}),x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-read-only-badge");x.setAttribute(pptx.READ_ONLY_BADGE_ATTR,""),x.setAttribute("role",g.role),x.textContent=t(g.textKey),x.hidden=true,r.appendChild(x);let f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-primary-menu-host"),h=_r(e,t("pptx.ribbon.moreActions"),Lp(t,o,n)),v=ne(e,{label:t("pptx.ribbon.moreActions"),icon:"ellipsis",onClick:()=>h.toggle()});return v.btn.setAttribute("aria-haspopup","menu"),v.btn.addEventListener("pointerdown",S=>S.stopPropagation()),f.append(v.btn,h.el),r.appendChild(f),{el:r,setEditState({editable:S}){x.hidden=!pptx.resolveReadOnlyBadge({editable:S}).visible,r.hidden=false,S||(l.close(),h.close());},setAutosaveStatus(){},setInspectorOpen(S){d.setActive(S);}}}function Xo(e,t,o,n,r){pptx.registerPptxWebControls();let i=e.createElement("pptx-ui-ribbon-tabs");i.dataset.pptxChrome="ribbon-tabs",i.addEventListener("tab-select",m=>o(m.detail.tab));let s=null,a=[],l=[],p=new Set,d,u=()=>{i.state=pptx.buildRibbonTabRow({translate:t,active:s,hiddenActions:n,hiddenTabIds:p,addInTabs:a,contextualTabs:l,screenTip:d});};if(u(),r){let m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-tabrow-actions");if(m.slot="actions",!pptx.isActionHidden("record",n)){let f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-tabrow-record");f.type="button",f.title=t("pptx.titleBar.record"),f.setAttribute("aria-label",t("pptx.titleBar.record"));let h=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-tabrow-record-dot");h.setAttribute("aria-hidden","true");let v=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");v.textContent=t("pptx.titleBar.record"),f.append(h,v),f.addEventListener("click",()=>r.startRecording()),m.appendChild(f);}let g=e.createElement("pptx-ui-ribbon-actions");g.dataset.pptxChrome="tab-row-actions",Object.assign(g,pptx.buildTabRowActionsState({translate:t,showComments:!!r.openComments,commentsOpen:false,showShare:false,isCollaborating:false}));let x=r.openComments;x&&g.addEventListener("comments-toggle",()=>x()),m.appendChild(g),i.appendChild(m);}return {el:i,setActive(m){s=m,u();},setAddInTabs(m){a=[...m],u();},setContextualTabs(m){l=[...m],u();},setHiddenTabs(m){p=m,u();},applyScreenTips(m){d=m,u();}}}var no=[{id:"file",labelKey:"pptx.ribbon.tab.file"},{id:"home",labelKey:"pptx.ribbon.tab.home"},{id:"insert",labelKey:"pptx.ribbon.tab.insert"},{id:"draw",labelKey:"pptx.ribbon.tab.draw"},{id:"design",labelKey:"pptx.ribbon.tab.design"},{id:"transitions",labelKey:"pptx.ribbon.tab.transitions"},{id:"animations",labelKey:"pptx.ribbon.tab.animations"},{id:"slideShow",labelKey:"pptx.ribbon.tab.slideShow"},{id:"record",labelKey:"pptx.ribbon.tab.record"},{id:"review",labelKey:"pptx.ribbon.tab.review"},{id:"view",labelKey:"pptx.ribbon.tab.view"},{id:"help",labelKey:"pptx.ribbon.tab.help"}],ro="home";function Fp(e){return no.some(t=>t.id===e)}function Vp(e,t,o,n){pptx.registerPptxWebControls();let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ribbon-tab-content"),i=e.createElement("pptx-ui-ribbon-animations");r.appendChild(i);let s,a={editable:false,hasSelection:false,translate:t},l=()=>{i.state=a;};return i.addEventListener("animations-request",p=>{let d=p.detail;d.kind==="add"?d.group==="motionPath"?o.applyMotionPath(d.preset):o.addAnimation(d.group,d.preset):d.value==="preview"?pptx.playAnimationRibbonPreview(e,s):d.value==="remove"?o.removeAnimation():n();}),l(),{el:r,update({editable:p,hasSelection:d,selectedElementId:u,animationSlideId:m,animationSlide:g,animations:x,animationTimelineAnchors:f,paneOpen:h}){a={...a,editable:p,hasSelection:d,paneOpen:h,editing:{slide:g??{id:m,animations:x,animationTimelineAnchors:f},elementId:u,commit:(v,S)=>o.updateActiveSlide({animations:v,...S})}},l(),s=x.find(({elementId:v})=>v===u);}}}var uw=4;function Zo(e,t,o){let n=()=>{let{top:r,left:i,right:s}=pptx.computeAnchoredPopupPosition(t.getBoundingClientRect(),{alignRight:o?.alignRight});e.style.position="fixed",e.style.margin="0",e.style.top=`${r+uw}px`,e.style.left=i===null?"auto":`${i}px`,e.style.right=s===null?"auto":`${s}px`;};return n(),window.addEventListener("resize",n),document.addEventListener("scroll",n,true),{update:n,destroy(){window.removeEventListener("resize",n),document.removeEventListener("scroll",n,true);}}}function Qo(e,t){let o=e.createElement("pptx-ui-ribbon-command");o.setAttribute("data-ribbon-control",t.id),o.setAttribute("label",t.label),o.setAttribute("title",t.title??t.label),o.setAttribute("icon",t.icon),o.toggleAttribute("compact",t.compact??false),o.addEventListener("command-request",t.onCommand);let n=o.shadowRoot.querySelector("button");return {el:o,btn:n,setDisabled(r){o.toggleAttribute("disabled",r);},setActive(r){o.toggleAttribute("active",r);},setExpanded(r){o.setAttribute("expanded",String(r));}}}function Bp(e,t,o,n={}){pptx.registerPptxWebControls();let r=e.createElement("pptx-ui-theme-editor");n.inline!==false&&r.setAttribute("inline",""),r.labels=pptx.themeEditorLabels(t);let i=false,s=true;return r.addEventListener("theme-editor-apply",a=>{!r.disabled&&!i&&(i=true,r.disabled=true,Promise.resolve(o.applyThemeEdit(a.detail)).finally(()=>{i=false,r.disabled=!s;}));}),r.addEventListener("theme-editor-close",()=>n.onClose?.()),{el:r,update(a){s=a.editable,r.disabled=!s||i,r.theme={name:a.themeName,colorScheme:a.colorScheme,fontScheme:a.fontScheme};}}}function zp(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div"),r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section");r.dataset.deckThemeEditor="",r.setAttribute("aria-label",t("pptx.themeEditor.title")),r.hidden=true;let i=null,s={editable:false,colorScheme:void 0,fontScheme:void 0,themeName:void 0},a=()=>{let d=!r.hidden;r.hidden=true,i?.el.remove(),i=null,p.setExpanded(false),d&&p.btn.focus();},l=pptx.DESIGN_RIBBON_COMMANDS.find(d=>d.id==="design.themes.editTheme"),p=Qo(e,{id:l.id,label:t(l.labelKey),title:t(l.titleKey),icon:l.icon,onCommand:()=>{if(!r.hidden){a();return}i||(i=Bp(e,t,{applyThemeEdit:async u=>{await o.applyThemeEdit(u),a();}},{inline:false,onClose:a}),r.appendChild(i.el)),i.update(s),(n.closest("[data-pptx-editor-chrome]")?.querySelector('[data-pptx-chrome="body"]')??n).appendChild(r),r.hidden=false,p.setExpanded(true);}});return p.setExpanded(false),r.addEventListener("keydown",d=>{d.key==="Escape"&&(d.stopPropagation(),a());}),n.append(p.el,r),{el:n,button:p,panel:r,close:a,update(d){s=d,i?.update(s);}}}function yw(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-theme-gallery-host"),r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-theme-gallery");r.hidden=true,t.btn.title=o,t.btn.setAttribute("aria-haspopup","true"),t.setExpanded(false);let i=false,s=null,a=()=>[...r.querySelectorAll("button:not(:disabled)")],l=(p,d=false)=>{let u=i;if(i=p,r.hidden=!p,t.setExpanded(p),t.setActive(p),s?.destroy(),s=p?Zo(r,t.btn):null,p&&!u){let m=a();(m.find(g=>g.getAttribute("aria-checked")==="true")??m[0])?.focus({preventScroll:true});}else !p&&u&&d&&t.btn.focus();};return r.addEventListener("keydown",p=>{let d=a(),u=d.indexOf(e.activeElement),m=g=>{p.preventDefault(),d[(g+d.length)%d.length]?.focus();};p.key==="Escape"?(p.preventDefault(),p.stopPropagation(),l(false,true)):p.key==="Tab"?l(false):p.key==="ArrowDown"||p.key==="ArrowRight"?m(u+1):p.key==="ArrowUp"||p.key==="ArrowLeft"?m(u<0?-1:u-1):p.key==="Home"?m(0):p.key==="End"&&m(-1);}),t.el.addEventListener("command-request",p=>{p.stopPropagation(),l(!i);}),Mt(e,n,p=>{i&&!n.contains(p.target)&&l(false);}),n.append(t.el,r),{el:n,button:t,gallery:r,close:()=>l(false),toggle:()=>l(!i)}}function Cw(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-theme-swatch-preview");return n.style.background=o,t.btn.prepend(n),t.btn}function _p(e,t,o,n,r,i){let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ribbon-tab-content"),a=(S,y)=>{let b=pptx.DESIGN_RIBBON_COMMANDS.find(C=>C.id===S);return Qo(e,{id:b.id,label:t(b.labelKey),title:t(b.titleKey),icon:b.icon,onCommand:y})},l=S=>{let y=pptx.DESIGN_RIBBON_GROUPS.find(C=>C.id===S),b=e.createElement("pptx-ui-ribbon-group");return b.setAttribute("data-ribbon-group",y.id),b.setAttribute("label",t(y.labelKey)),b},p=yw(e,a("design.themes.browseThemes",()=>{}),t("pptx.ribbon.browseThemesTitle"));p.gallery.setAttribute("role","menu"),p.gallery.setAttribute("aria-label",t("pptx.themes.gallery.ariaLabel"));let d=pptx.GALLERY_THEME_PRESETS.map(S=>{let y=ne(e,{label:S.name,text:S.name,onClick:()=>{o.applyPresentationTheme(S.id),p.close();}});return y.btn.setAttribute("role","menuitemradio"),y.btn.setAttribute("aria-checked","false"),y.btn.dataset.themePreset=S.id,p.gallery.appendChild(Cw(e,y,`linear-gradient(135deg, ${S.colorScheme.accent1}, ${S.colorScheme.accent2})`)),y}),u=zp(e,t,o),m=a("design.customize.slideSize",r),g=a("design.customize.formatBackground",n),x=l("design.themes");if(i)for(let S of pptx.FIXED_TAB_GALLERIES)S.control.startsWith("design.themes.")&&x.appendChild(eo(e,t,S,i).el);if(x.append(p.el,u.el),s.append(x),i){let S=l("design.variants");for(let y of pptx.FIXED_TAB_GALLERIES)y.control.startsWith("design.variants.")&&S.appendChild(eo(e,t,y,i,{onCommand:()=>n()}).el);s.appendChild(S),i.register({refresh(y,b){let C=pptx.activeGalleryThemePreset(y.theme)?.id;for(let E of d)E.btn.setAttribute("aria-checked",String(E.btn.dataset.themePreset===C));u.update({editable:b,colorScheme:y.theme?.colorScheme,fontScheme:y.theme?.fontScheme,themeName:y.theme?.name});},close(){}});}let f=l("design.customize");f.append(m.el,g.el),s.append(f);let h=a("design.designer.designIdeas",()=>{});h.setDisabled(true);let v=l("design.designer");return v.append(h.el),s.append(v),{el:s,toggleThemes:()=>p.toggle(),setEditable(S){p.button.setDisabled(!S),u.button.setDisabled(!S),g.setDisabled(!S);for(let y of d)y.setDisabled(!S);S||(p.close(),u.close());}}}function Gp(e,t,o){pptx.registerPptxWebControls();let n=e.createElement("pptx-ui-ribbon-draw");n.hidden=true;let r={tool:"select",color:"#000000",width:3,editable:true,translate:t},i=()=>{n.state=r;};return n.addEventListener("draw-request",s=>{if(!r.editable)return;let a=s.detail;switch(a.kind){case "tool":o.setTool(a.value);break;case "width":o.setWidth(a.value);break;case "color":o.setColor(a.value,a.committed);break;case "preset":o.setColor(a.value.color,true),o.setWidth(a.value.width),o.setTool(pptx.toolForDrawPreset(a.value.kind));}}),i(),{el:n,setEditable(s){r={...r,editable:s},i();},update(s){r={...r,...s},i();}}}var Up="4.10.1-presentator.1";function qp(e,t,o,n,r,i=[]){let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-account");o.appendChild(s);let a={...pptx.DEFAULT_VIEWER_PROFILE,...pptx.readStoredViewerPrefs().profile};s.appendChild(Fw(e,t,a,p=>{a=p,pptx.saveViewerProfile(a);}));let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-account-section");if(s.appendChild(l),Vw(e,t,l,r),s.appendChild(Bw(e,t)),n?.enabled&&s.appendChild(zw(e,t,n)),i.length>0){let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-account-section"),d=e.createElement("pptx-ui-connected-services");d.providers=i,d.labels=pptx.connectedServicesLabels(t),p.appendChild(d),s.appendChild(p);}}function Fw(e,t,o,n){let r=o,i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-account-section"),s=e.createElement("h2");s.textContent=t("pptx.account.profile.title"),i.appendChild(s);let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-account-profile-row"),l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-account-avatar"),p=()=>{l.textContent=pptx.resolveProfileInitial(r),l.style.background=r.avatarColor;};p();let d=e.createElement("label");d.className="pptxv-account-name-field";let u=e.createElement("span");u.textContent=t("pptx.account.profile.nameLabel");let m=e.createElement("input");m.type="text",m.placeholder=t("pptx.account.profile.namePlaceholder"),m.value=r.displayName,m.addEventListener("input",()=>{r={...r,displayName:m.value},p(),n(r);}),d.append(u,m),a.append(l,d),i.appendChild(a);let g=e.createElement("p");g.className="pptxv-account-swatch-label",g.textContent=t("pptx.account.profile.avatarColorLabel"),i.appendChild(g);let x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-parity-swatch-row"),f=(h,v)=>{r={...r,avatarColor:v},p();for(let S of x.querySelectorAll("button"))S.classList.toggle("is-active",S===h);n(r);};for(let h of pptx.AVATAR_COLOR_SWATCHES){let v=e.createElement("button");v.type="button",v.className="pptxv-account-color-swatch",v.classList.toggle("is-active",h===r.avatarColor),v.style.background=h,v.setAttribute("aria-label",h),v.addEventListener("click",()=>f(v,h)),x.appendChild(v);}return i.appendChild(x),i}function Vw(e,t,o,n){let r=e.createElement("h2");r.textContent=t("pptx.account.storage.title"),o.appendChild(r);let i=e.createElement("p");o.appendChild(i);let s=e.createElement("p");s.className="pptxv-account-privacy",s.textContent=t("pptx.account.storage.privacyBlurb"),o.appendChild(s);let a=e.createElement("button");a.type="button",a.className="pptxv-bs-primary",a.textContent=t("pptx.account.storage.clear"),o.appendChild(a);let l=e.createElement("p");l.className="pptxv-account-notice",l.hidden=true,o.appendChild(l);async function p(){let d=await pptx.getLocalStorageUsageSummary(n);i.textContent=d.presentationCount>0?t("pptx.account.storage.usage",{count:d.presentationCount,size:pptx.formatBackstageSize(d.totalBytes)}):t("pptx.account.storage.usageEmpty");}p(),a.addEventListener("click",()=>{(async()=>await pptx.confirmDeleteDialog(t("pptx.account.storage.clearConfirm"),{t,host:a})&&(await pptx.clearAllLocalViewerData(n),l.hidden=false,l.textContent=t("pptx.account.storage.clearedNotice"),await p()))();});}function Bw(e,t){let o=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-account-section"),n=e.createElement("h2");n.textContent=t("pptx.account.about.title"),o.appendChild(n);let r=e.createElement("p");r.textContent="pptx-vanilla-viewer",o.appendChild(r);let i=e.createElement("p");return i.className="pptxv-account-privacy",i.textContent=t("pptx.account.about.version",{version:Up}),o.appendChild(i),o}function zw(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-account-section"),r=e.createElement("h2");r.textContent=t("pptx.account.signIn.title"),n.appendChild(r);let i=e.createElement("p");if(i.textContent=t("pptx.account.signIn.description"),n.appendChild(i),o.signedInUser){let a=e.createElement("p");return a.textContent=t("pptx.account.signIn.signedInAs",{name:o.signedInUser.name}),n.appendChild(a),n}let s=e.createElement("button");return s.type="button",s.className="pptxv-bs-primary",s.textContent=t("pptx.account.signIn.button"),s.addEventListener("click",()=>o.onSignIn()),n.appendChild(s),n}var Jw={back:lucide.ArrowLeft,home:lucide.Home,new:lucide.FilePlus2,open:lucide.FolderOpen,info:lucide.Info,save:lucide.Save,saveAs:lucide.Download,print:lucide.Printer,share:lucide.Share2,export:lucide.Upload,close:lucide.X,account:lucide.UserRound,options:lucide.Settings},Wp="http://www.w3.org/2000/svg";function Kp(e,t){return io(e,Jw[t],17)}function io(e,t,o){let n=e.createElementNS(Wp,"svg");for(let[r,i]of Object.entries({viewBox:"0 0 24 24",width:o,height:o,fill:"none",stroke:"currentColor","stroke-width":1.7,"stroke-linecap":"round","stroke-linejoin":"round","aria-hidden":"true"}))n.setAttribute(r,String(i));for(let[r,i]of t){let s=e.createElementNS(Wp,r);for(let[a,l]of Object.entries(i))l!==void 0&&s.setAttribute(a,String(l));n.appendChild(s);}return n}function it(e,t,o,n){let r=e.createElement("button");return r.type="button",r.textContent=t,n&&(r.className=n),r.addEventListener("click",o),r}function Gr(e,t,o,n){let r=it(e,"",o,n);return r.appendChild(Kp(e,t)),r}function $p(e,t,o,n){let r=t?Gr(e,t,n):it(e,"",n),i=e.createElement("span");return i.textContent=o,r.appendChild(i),r}var vE={protect:lucide.LockKeyhole,inspect:lucide.Info,embedFonts:lucide.Type,signatures:lucide.BadgeCheck,versionHistory:lucide.Clock3,saveAsPptx:lucide.FileText,saveAsPpsx:lucide.Presentation,saveAsPptm:lucide.FileCode2,saveAsPpt:lucide.Database,pdf:lucide.FileText,png:lucide.Image,video:lucide.Video,gif:lucide.Images,json:lucide.FileJson,copyImage:lucide.Copy,print:lucide.Printer,share:lucide.UserPlus};function Yp(e,t,o,n,r,i,s,a=pptx.EMPTY_RESOLVED_CUSTOMIZATION){let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-bs-actions");if(t==="export"&&pptx.isActionHidden("export",s))return l;let p={protect:o.openPasswordProtection,inspect:o.openDocumentProperties,embedFonts:o.openFontEmbedding,signatures:o.openDigitalSignatures,versionHistory:o.openVersionHistory,saveAsPptx:o.saveAsPptx??o.save,saveAsPpsx:o.saveAsPpsx,saveAsPptm:o.saveAsPptm,saveAsPpt:o.saveAsPpt,pdf:o.exportPdf,png:o.exportPng,video:o.exportVideo,gif:o.exportGif,json:o.exportJson,copyImage:o.copySlideAsImage,print:o.print,share:o.openShare};for(let d of pptx.customizeBackstageCards(pptx.backstageCardsFor(t),a)){if(d.id==="saveAsPptm"&&!n)continue;let u=p[d.id],m=it(e,"",()=>r(()=>u?.())),g=e.createElement("b");g.appendChild(io(e,vE[d.id],22));let x=e.createElement("span"),f=e.createElement("strong");f.textContent=i(d.titleKey);let h=e.createElement("small");h.textContent=i(d.bodyKey),x.append(f,h),m.append(g,x),l.appendChild(m);}return l}function Xp(e,t,o){let n=e.createElement("pptx-ui-open-places");return n.className="pptxv-bs-places",n.providers=o.cloud.providers,n.accept=pptx.CLOUD_OPEN_ACCEPT,n.labels=pptx.openPlacesLabels(t),n.locale=o.cloud.locale,n.selected=o.selectedId??"device",n.addEventListener("office-open-place-change",r=>o.onSelect(r.detail.place)),n.addEventListener("office-cloud-file-open",r=>o.onOpen(r.detail.file)),n}function Ur(e,t){let o=e.createElement("span");return o.textContent=t,o}function Qp(e,t,o,n,r,i){let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-backstage");s.setAttribute("role","dialog"),s.setAttribute("aria-modal","true"),s.setAttribute("aria-label",t("pptx.backstage.title"));let a=e.createElement("aside"),l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-bs-back-row"),p=Gr(e,"back",n,"pptxv-bs-back");p.setAttribute("aria-label",t("pptx.backstage.back")),l.append(p);let d=e.createElement("nav");a.append(l,d);let u=e.createElement("main"),m=e.createElement("footer");function g(I){let B=I||t("pptx.backstage.untitled");m.textContent=`${B} \xB7 ${t("pptx.backstage.savedToBrowser")}`;}s.append(a,u);let x=o.getCustomization?.()??pptx.EMPTY_RESOLVED_CUSTOMIZATION,f=pptx.backstageNavEntries(pptx.BACKSTAGE_NAV,x),h=o.getRegionSet?.()??Zt,v=f.some(I=>I.id==="home")?"home":f[0]?.id??"home",S=false,y=()=>{},b=null,C=false,E="",w,T=[];(async()=>{T=await pptx.listBackstageRecentFiles(t,o.getRecentPresentationsCount(),o.getStorage?.());let I=u.querySelector(".pptxv-bs-recent");I&&F(I);})();function A(I){I?.(),I&&n();}function P(I){if(I==="close")return n();if(I==="save")return A(o.save);if(I==="options")return A(o.openSettings);v=I,R();}function M(){b?.destroy(),b=null;}function k(){d.replaceChildren();for(let I of f){I.group==="footer"&&!d.querySelector("i")&&d.appendChild(e.createElement("i"));let B=I.host||!I.labelKey?I.label:t(I.labelKey),_=$p(e,I.host?void 0:I.id,B,()=>P(I.id));_.setAttribute("data-pptx-backstage-nav-item",""),_.classList.toggle("active",v===I.id),v===I.id&&_.setAttribute("aria-current","page"),d.appendChild(_);}}function D(){let I=e.createElement("h2");I.textContent=t("pptx.backstage.newHeading");let B=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-bs-templates");for(let _ of pptx.BACKSTAGE_TEMPLATES){let U=it(e,"",()=>A(()=>o.createPresentation(_.id))),W=e.createElement("b");W.style.background=_.preview;let Z=e.createElement("strong");Z.textContent=t(_.nameKey);let Q=e.createElement("small");Q.textContent=t(_.descriptionKey),U.append(W,Z,Q),B.appendChild(U);}u.append(I,B);}function H(I){let B=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-bs-recent"),_=e.createElement("pptx-ui-search");_.className="pptxv-bs-search",_.setAttribute("data-pptx-search-surface",""),_.setAttribute("data-pptx-search-input",""),_.placeholder=t("pptx.backstage.searchPlaceholder"),_.setAttribute("aria-label",_.placeholder),_.value=E,_.addEventListener("input",()=>{E=_.value,F(B);}),I.appendChild(_),v==="open"&&I.appendChild(it(e,t("pptx.backstage.browseDevice"),()=>A(o.openFile),"pptxv-bs-primary"));let U=e.createElement("h2");U.textContent=t("pptx.backstage.recentHeading"),F(B),I.append(U,B);}function F(I){let B=e.createElement("header");B.replaceChildren(Ur(e,t("pptx.backstage.columnName")),Ur(e,t("pptx.backstage.columnModified")),Ur(e,t("pptx.backstage.columnSize"))),I.replaceChildren(B);let _=E.trim().toLowerCase(),U=_?T.filter(W=>`${W.name} ${W.location}`.toLowerCase().includes(_)):T;for(let W of U){let Z=it(e,"",()=>A(()=>o.openRecentFile(W.key))),Q=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","name"),K=e.createElement("b");K.textContent="P";let j=e.createElement("span"),de=e.createElement("strong");de.textContent=W.name;let Se=e.createElement("small");Se.textContent=W.location,j.append(de,Se),Q.append(K,j);let G=e.createElement("span");G.textContent=pptx.formatBackstageDate(W.timestamp,Date.now(),t);let X=e.createElement("span");X.textContent=pptx.formatBackstageSize(W.size),Z.append(Q,G,X),I.appendChild(Z);}if(!U.length){let W=e.createElement("p");W.textContent=t("pptx.backstage.noRecent"),I.appendChild(W);}}function L(){u.appendChild(Yp(e,v,o,C,A,t,r,x));}function N(){let I=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-bs-card"),B=e.createElement("b");B.appendChild(io(e,lucide.Settings,24));let _=e.createElement("h2");_.textContent=t("pptx.backstage.optionsTitle");let U=e.createElement("p");U.textContent=t("pptx.backstage.optionsBody"),I.append(B,_,U),I.appendChild(it(e,t("pptx.backstage.openOptions"),()=>A(o.openSettings),"pptxv-bs-primary")),u.appendChild(I);}function V(){return f.find(I=>I.id===v)?.host}function O(){return V()!==void 0||h.isReplaced(`backstage.${v}`)}function R(){M(),k(),u.replaceChildren();let I=V(),B=e.createElement("h1");if(B.textContent=I?I.label:t(v==="home"?"pptx.backstage.greeting":pptx.BACKSTAGE_NAV.find(U=>U.id===v)?.labelKey??"pptx.backstage.nav.home"),u.appendChild(B),I?true:h.isReplaced(`backstage.${v}`)){S&&(b=I?h.mountHostPage(I,u,{close:n}):h.mount(`backstage.${v}`,u,{close:n}));return}if((v==="home"||v==="new")&&D(),v==="home"||v==="open"){let U=o.getCloudFiles?.()??{providers:[],locale:void 0,open:()=>{}},W=Xp(e,t,{cloud:v==="open"?U:{...U,providers:[]},selectedId:w,onSelect:Z=>{w=Z;},onOpen:Z=>A(()=>o.getCloudFiles?.().open(Z))});u.appendChild(W),H(W);}["info","saveAs","print","share","export"].includes(v)&&L(),v==="options"&&N(),v==="account"&&qp(e,t,u,i,o.getStorage?.(),o.getCloudFiles?.().providers),u.appendChild(m);}return g(void 0),R(),{el:s,setFileName:g,setHasMacros(I){C=I,v==="saveAs"&&R();},setVisible(I){I!==S&&(S=I,y(),y=I?pptx.activateBackstage(s,n):()=>{},I?O()&&R():M());}}}function Jp(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ribbon-tab-content"),r=e.createElement("pptx-ui-ribbon-section"),i=pptx.isDialogAvailable(o.getCustomization?.()??pptx.EMPTY_RESOLVED_CUSTOMIZATION,"options");return r.groups=pptx.buildHelpRibbon(t,{options:i,shortcuts:i}),r.addEventListener("command-request",s=>{switch(s.detail.id){case "help.help.options":o.openSettings("general");break;case "help.help.keyboardShortcuts":o.openSettings("shortcuts");break;case "help.help.accessibility":o.openAccessibility();break}}),n.append(r),n}function td(e,t,o,n,r,i,s,a){pptx.registerPptxWebControls();let l=e.createElement("div");l.className="pptxv-ribbon-tab-content";let p=e.createElement("pptx-ui-ribbon-insert");l.append(p);let d=()=>l.closest(".pptxv")??e.body,u=e.createElement("pptx-ui-insert-smartart-dialog");u.translateLabel=t,u.addEventListener("insert-smartart",v=>{let{layout:S,items:y}=v.detail;o.insertSmartArt(S,y);});let m=e.createElement("pptx-ui-insert-chart-dialog");m.translateLabel=t,m.addEventListener("insert-chart",v=>{let{kind:S,title:y,grouping:b}=v.detail;o.insertChart(S,{title:y,grouping:b});});let g=(v,S)=>{let y=d();v.parentElement!==y&&y.appendChild(v),S&&v.addEventListener("dialog-close",S,{once:true}),v.open=true;},x=a?Yo(e,t,{onInsert:v=>a.insert(v),getScheme:()=>a.scheme?.()}):void 0,f={editable:true,hasSelection:false,shapeType:"rect",chartKind:pptx.DEFAULT_INSERT_CHART_KIND,activeFreeformTool:null,freeformTools:o.armFreeformTool?o.visibleDrawingTools?.()??[]:[],newSlideAvailable:!!o.addSlide,commentAvailable:!!s,slideTemplatesAvailable:a?a.available?.()??true:false,chartDialogAvailable:true,getGraphicTarget:o.getGraphicTarget,layouts:[],translate:t},h=()=>{p.state=f;};return p.addEventListener("insert-request",v=>{let S=v.detail;switch(S.kind){case "command":switch(S.value){case "textBox":o.insert("text");break;case "table":o.insert("table");break;case "image":o.insertImage();break;case "media":o.insertMedia();break;case "smartArt":g(u,()=>p.focusControl("insert.illustrations.smartArt"));break;case "equation":n();break;case "link":i();break;case "headerFooter":r();break;case "comment":s?.();}break;case "table":o.insert("table",void 0,{rows:S.rows,columns:S.columns});break;case "newSlide":{let y=pptx.resolveInsertSlideLayout(f.layouts??[],S.value,f.currentLayoutPath);y&&o.insertSlideFromLayout?o.insertSlideFromLayout(y.path,y.name):o.addSlide?.();break}case "slideTemplates":x?.open(l.closest(".pptxv")??e.body);break;case "shapeType":f={...f,shapeType:S.value},h();break;case "shape":o.insert("shape",S.value);break;case "chartType":f={...f,chartKind:S.value},h();break;case "chart":o.insertChart(S.value);break;case "chartDialog":m.kind=f.chartKind??pptx.DEFAULT_INSERT_CHART_KIND,g(m,()=>p.focusControl("insert.illustrations.chart"));break;case "freeform":o.armFreeformTool?.(S.value);break;case "actionButton":o.insertActionButton(S.value);break;case "field":o.insertField(S.value);}}),h(),{el:l,openSmartArt:()=>g(u),setEditable(v){f={...f,editable:v},v||(u.open=false,m.open=false,x?.close()),h();},setHasSelection(v){f={...f,hasSelection:v},h();},setFreeformTool(v){f={...f,activeFreeformTool:v},h();},setLayouts(v,S){f.currentLayoutPath===S&&(f.layouts??[]).length===v.length&&v.every((b,C)=>b.path===f.layouts?.[C]?.path)||(f={...f,layouts:v.map(({path:b,name:C})=>({path:b,name:C})),...S?{currentLayoutPath:S}:{}},S||delete f.currentLayoutPath,h());}}}function nd(e,t,o,n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ribbon-tab-content"),i=e.createElement("pptx-ui-ribbon-section");i.groups=pptx.buildRecordRibbon(t);let s=false,a=()=>s?n?.():void 0;return i.addEventListener("command-request",l=>{let p=l.detail.id;p==="record.record.fromBeginning"||p==="record.record.fromCurrent"?o.startRehearsal():pptx.runRecordRibbonAction(i,p,a,t);}),r.append(i),Object.assign(r,{sync(l){s=l,i.groups=pptx.buildRecordRibbon(t,a());}})}function rd(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ribbon-tab-content"),r=e.createElement("pptx-ui-ribbon-section");n.append(r);let i=false,s=false,a=false,l=null,p=()=>{let u=o.reviewComments,m=u?.slides()??[],g=pptx.commentCounts(m,u?.currentSlide()??0);r.groups=pptx.buildReviewRibbon(t,{commentCount:g.slide,commentsOpen:a,totalCommentCount:g.total,canNavigateComments:u!==void 0,hasActiveComment:pptx.findCommentLocation(m,l)!==null,editable:i,spellCheck:s,canAccessibility:true,canLanguage:true,canCompare:true,canComments:true,languageHidden:!pptx.isDialogAvailable(o.getCustomization?.()??pptx.EMPTY_RESOLVED_CUSTOMIZATION,"options")});},d=pptx.trackActiveComment(e,u=>{u!==l&&(l=u,p());});return r.addEventListener("command-request",u=>{let m=u.detail.id;if(pptx.isReviewCommentCommand(m)){let g=m==="review.comments.previous"||m==="review.comments.next",x=o.reviewComments;if(x&&(g||i)){let f=pptx.runReviewCommentCommand(m,x,l);f!==void 0&&(l=f,p());}return}switch(m){case "review.proofing.spelling":o.toggleSpellCheck();break;case "review.accessibility.check":o.openAccessibility();break;case "review.language.language":o.openSettings("general");break;case "review.compare.compare":i&&o.openCompare();break;case "review.comments.newComment":o.openComments();break;case "review.comments.showComments":o.openComments(true);break}}),p(),{el:n,setEditable(u){i=u,p();},setSpellCheck(u){s=u,p();},setCommentsOpen(u){a=u,p();},destroy:d}}function id(e,t,o){let n=pptx.createViewerOptionsStore({persist:false}),r=()=>(typeof o=="function"?o():o)??n,i=e.createElement("pptx-ui-subtitle-settings");i.setAttribute("data-ribbon-control","slideShow.captions.subtitleSettings");let s=()=>{let a=r();i.settings=pptx.subtitleSettingsFromOptions(a.getOptions()),i.labels=pptx.subtitleSettingsLabels(t),i.languageDisabled=a.isLocked("accessibility","subtitleLanguage");};return i.addEventListener("command-request",s,true),i.addEventListener("subtitle-settings-change",a=>{pptx.updateSubtitleSettings(r(),a.detail),s();}),s(),i}function ad(e,t,o,n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ribbon-tab-content"),i={"slideShow.startSlideShow.fromBeginning":o.startFromBeginning,"slideShow.startSlideShow.fromCurrent":o.startFromCurrent,"slideShow.present.presenterView":o.openPresenterView,"slideShow.startSlideShow.customShow":o.openCustomShows,"slideShow.present.broadcast":o.openBroadcast,"slideShow.setUp.setUpSlideShow":o.openSetUp,"slideShow.setUp.hideSlide":o.toggleHideSlide,"slideShow.setUp.rehearseTimings":o.startRehearsal,"slideShow.setUp.record":o.startRehearsal},s=new Map;for(let m of pptx.SLIDE_SHOW_COMMAND_GROUPS){let g=e.createElement("pptx-ui-ribbon-group");g.setAttribute("label",t(m.labelKey)),g.setAttribute("data-ribbon-group",m.id);for(let x of m.commands){if(x.id==="slideShow.present.broadcast"&&pptx.isActionHidden("broadcast",n))continue;let f=e.createElement("pptx-ui-ribbon-command");f.setAttribute("data-ribbon-control",x.id),f.setAttribute("label",t(x.labelKey)),f.setAttribute("icon",x.icon),f.title=t(x.tooltipKey??x.labelKey),f.toggleAttribute("disabled",!!x.unsupported),x.id==="slideShow.setUp.hideSlide"&&f.setAttribute("pressed","false"),f.addEventListener("command-request",h=>i[h.detail.id]?.()),s.set(x.id,f),g.append(f);}r.append(g);}let a=e.createElement("pptx-ui-ribbon-group");a.setAttribute("label",t("pptx.slideShow.options"));let l=e.createElement("pptx-ui-slide-show-options");l.labels=Object.fromEntries(pptx.SLIDE_SHOW_OPTIONS.map(m=>[m.id,t(m.labelKey)]));let p=()=>{l.presentationProperties=o.showOptions();};l.addEventListener("show-options-change",m=>{o.updateShowOptions(m.detail),p();}),p();let d=e.createElement("pptx-ui-ribbon-toggle");d.setAttribute("data-ribbon-control","slideShow.captions.subtitles"),d.setAttribute("label",t("pptx.slideShow.subtitles")),d.title=t("pptx.slideShow.subtitlesTooltip"),d.addEventListener("toggle-request",()=>o.toggleSubtitles());let u=id(e,t,o.subtitleOptionsStore);return l.append(op(e,"slideShow.captions",d,u)),a.append(l),r.append(a),{el:r,syncOptions:p,setSubtitlesVisible:m=>d.toggleAttribute("checked",m),setHideSlideActive:m=>{let g=s.get("slideShow.setUp.hideSlide");g.toggleAttribute("active",m),g.setAttribute("pressed",String(m));}}}function sd(e,t,o,n){pptx.registerPptxWebControls();let r=e.createElement("pptx-ui-ribbon-transitions"),i=true,s=()=>{r.state={draft:o.readDraft(),transition:o.readTransition(),editable:i,translate:t};};return r.addEventListener("transitions-request",a=>{let l=a.detail,p=pptx.ribbonTransitionsIntentUpdates(l,o.readDraft());if(p){o.applyChange(p);return}switch(l.kind){case "preview":pptx.playSlideTransitionPreview(o.readTransition()??pptx.applyRibbonTransitionDraft(void 0,o.readDraft()),e);break;case "applyToAll":o.applyDraft(o.readDraft(),true);break;case "inspector":n();break;case "soundPreview":{let d=pptx.ribbonTransitionStockSoundUrl(o.readTransition());d&&pptx.playDeckSound(d,pptx.BUILT_IN_SOUNDS);break}default:pptx.ribbonTransitionsSoundChange(l).then(d=>{d&&o.applyChange(d);});}}),s(),{el:r,setEditable(a){i=a,s();},sync:s}}function ld(e,t,o,n){pptx.registerPptxWebControls();let r=e.createElement("pptx-ui-ribbon-view"),i={editable:true,showRulers:false,showGrid:false,showGuides:false,snapToGrid:false,snapToShape:false,templateEditing:false,zoomAvailable:!pptx.isActionHidden("zoom",n),zoom:o.viewZoom,translate:t},s=()=>{r.state=i;};return r.addEventListener("view-request",a=>{let l=a.detail;if(l.kind==="guide")o.addGuide(l.axis);else if(l.kind==="option")l.value==="templateEditing"?o.toggleTemplateEditing?.():o.toggleViewOption(l.value);else switch(l.value){case "normal":o.normalView();break;case "slideSorter":o.openSlideSorter();break;case "outline":o.openOutlineView();break;case "readingView":o.openReadingView();break;case "slideMaster":o.toggleMasterView?.();break;case "selectionPane":o.openSelectionPane();break;case "eyedropper":o.activateEyedropper();break;case "zoomToFit":o.zoomToFit();}}),s(),{el:r,setEditable(a){i={...i,editable:a},s();},setViewOptions({showGrid:a,showRulers:l,showGuides:p,snapToGrid:d,snapToShape:u}){i={...i,showGrid:a,showRulers:l,showGuides:p,snapToGrid:d,snapToShape:u},s();},setTemplateEditing(a){i={...i,templateEditing:a},s();}}}function ao(e,t,o,n,r){let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ribbon");i.dataset.pptxChrome="ribbon",i.setAttribute("role","toolbar"),i.setAttribute("aria-label",t("pptx.toolbar.presentationToolbarAria"));let s=false,a=Hp(e,t,o,n);i.append(a.el);let l=Xo(e,t,q=>{X(q),p.tabChosen(q);},n,{startRecording:()=>o.slideShow.startRehearsal(),openComments:()=>o.nav.openComments(true)});l.el.hidden=true,i.appendChild(l.el);let p=o.nav.getRibbonDisplay?.()??pptx.createRibbonDisplayController(),d=kp(e,t,{controller:p,ribbon:i,tabBar:l.el,onLayout:()=>{s&&me();}});(l.el.querySelector(".pptxv-tabrow-actions")??l.el).appendChild(d.button),i.appendChild(d.menuAnchor);let u=()=>o.nav.getCustomization?.()??pptx.EMPTY_RESOLVED_CUSTOMIZATION,m=qo(e,t,o.findReplace);i.appendChild(m.el);let g=q=>{pptx.isPanelVisible(u(),"findReplace")&&m.toggle(q);},x=jl(e,t,(q,te)=>te?o.edit.updateEquation(te,q):o.insert.insertEquation(q));i.appendChild(x.el);let f=()=>{let q=i.closest(".pptxv");q&&x.el.parentElement!==q&&q.appendChild(x.el);},h=()=>pptx.isDialogAvailable(u(),"equation"),v=Yl(e,t,o.edit);i.appendChild(v.el);let S=ct(q=>{if(q.kind==="command"&&q.command==="smartArtTextPane"){o.nav.toggleInspector?.();return}o.edit.applyRibbonGalleryResult(q);},{preview:q=>o.edit.previewRibbonGalleryResult(q),end:()=>o.edit.endRibbonGalleryPreview()}),y=q=>pptx.isActionHidden(q,n),b=y("file")?null:Qp(e,t,o.file,()=>X("home"),n,r),C=y("home")?null:Ep(e,t,{edit:o.edit,onToggleFindReplace:g,openSelectionPane:()=>o.nav.openSelectionPane(),openPositionPane:()=>o.nav.requestFormatPane?.("sizePosition"),isSlideTemplatesAvailable:()=>pptx.isDialogAvailable(u(),"slideTemplates"),galleryHub:S}),E=y("insert")?null:td(e,t,o.insert,()=>{h()&&(f(),x.toggle());},()=>o.nav.openHeaderFooter(),()=>o.nav.openHyperlink(),()=>o.nav.openComments(),{insert:q=>o.edit.insertSlideFromTemplate(q),scheme:()=>o.edit.getTemplateScheme(),available:()=>pptx.isDialogAvailable(u(),"slideTemplates")}),w=y("draw")?null:Gp(e,t,o.draw),T=false,A=()=>o.nav.toggleInspector?.(),P=()=>{o.nav.clearSelection?.(),T||A();},M=y("design")?null:_p(e,t,o.design,()=>v.toggle(),P,S),k=y("transitions")?null:sd(e,t,o.transitions,A),D=y("animations")?null:Vp(e,t,o.edit,A),H=y("slideShow")?null:ad(e,t,o.slideShow,n),F=y("record")?null:nd(e,t,o.slideShow,o.insert.getGraphicTarget),L=y("review")?null:rd(e,t,o.nav),N=y("view")?null:ld(e,t,o.nav,n),V=y("help")?null:Jp(e,t,o.nav),O={file:b?.el,home:C?.el,insert:E?.el,draw:w?.el,design:M?.el,transitions:k?.el,animations:D?.el,slideShow:H?.el,record:F??void 0,review:L?.el,view:N?.el,help:V??void 0},R=[],I=pptx.homeLaunchers(()=>t("pptx.inspector.properties"),q=>{o.nav.requestFormatPane?o.nav.requestFormatPane(pptx.HOME_LAUNCHER_SECTIONS[q]):T||A();}),B=pptx.filterVisibleTabs(no,n);for(let q of B){let te=O[q.id];te&&(te.hidden=true,te.dataset.pptxChrome="ribbon-content",i.appendChild(te),R.push(pptx.attachRibbonOverflow(te,{launchers:I})));}let _=tp(e,t,o.edit,n),U=Xl(e,t,o.edit),W=Zl(e,t,S,{"picture-size":_.el,"chart-selection":U.el}),Q=W.get("pictureFormat")?.querySelectorAll("pptx-ui-picture-ribbon")??[],K=new Map;for(let[q,te]of W){let Be=pptx.CONTEXTUAL_TAB_GROUPS[q].find(De=>De.arrange||De.pictureStrip==="picture-arrange"),be=Be&&te.querySelector(`[data-ribbon-group="${Be.group}"]`);be&&K.set(q,be);}let j=ip(e,t,o.edit,n),de=j.el.querySelector('[data-pptx-chrome="arrange-controls"]');for(let[q,te]of W)te.hidden=true,R.push(pptx.attachRibbonOverflow(te,{launchers:I})),O[q]=te;let Se=B.find(q=>q.id===ro)?.id??B[0]?.id??ro,G=Se;function X(q){if(!O[q])return;q!==G&&S.closeAll(),G=q;let te=K.get(q);de&&de.parentElement!==te&&(te?te.prepend(de):de.remove()),l.setActive(q),b?.setVisible(q==="file");let{effectiveMode:Be,layout:be}=p.getSnapshot(),De=be.commands;for(let Le of Object.keys(O)){let Et=O[Le];if(Et){let ka=Le!=="file";Et.hidden=Le!==q||ka&&De==="hidden",Et.toggleAttribute("data-ribbon-overlay",Le===q&&ka&&De==="overlay"&&Be==="tabs");}}w&&(w.el.hidden=q!=="draw"||De==="hidden"),S.reveal();}X(G),s=true;function me(){X(G);}let ee=()=>S.reveal(),ce=e.defaultView?.matchMedia?.(Jt);ce?.addEventListener("change",ee);let pe,se={hasClipboard:false,slideCount:0,selectedCount:0},Pe=()=>{let q=pptx.visibleContextualTabs(pe??null,o.nav.getCustomization?.());l.setContextualTabs(q),Ql(i,W,q);let te=pptx.resolveActiveRibbonTab(G,q,Se);te!==G&&X(te);},Ze=()=>{S.sync(se.galleryContext,bt),Pe(),S.reveal();let q=Ip(bt,pe,se);C?.update(q),j.update({...q,hasSelection:pe!==void 0,canMergeShapes:!!q.canMergeShapes,canCrop:!!q.canCrop,cropActive:!!q.cropActive}),E?.setLayouts(se.layouts??[],se.currentLayoutPath),_.update({...se,editable:bt});for(let te of [...Q,...i.querySelectorAll("pptx-ui-contextual-ribbon")])te.state={...se.picture,element:pe,editable:bt,translate:t,patch:(Be,be)=>o.edit.applyRibbonGalleryResult({kind:"element",elementId:Be,patch:be}),altText:o.nav.requestFormatPane?()=>o.nav.requestFormatPane?.("picture"):void 0,selectionPane:o.nav.openSelectionPane};U.update({editable:bt,element:pe,chartFormatTarget:se.chartFormatTarget});},Ae=()=>{D?.update({editable:bt,hasSelection:pe!==void 0,selectedElementId:se.selectedElementId,animationSlideId:se.animationSlideId,animationSlide:se.animationSlide,animations:se.animations??[],animationTimelineAnchors:se.animationTimelineAnchors??[],paneOpen:T});},Ve=new Map,_t=q=>{let te=pptx.visibleRibbonAddIns(q);for(let[be,De]of Ve)te.some(Le=>Le.id===be)||(De.pane.remove(),Ve.delete(be),delete O[be]);for(let be of te){let De=Ve.get(be.id);if(!De){let Le=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ribbon-tab-content");Le.dataset.pptxChrome="ribbon-content",Le.hidden=true;let Et=e.createElement("pptx-ui-ribbon-add-in");Le.appendChild(Et),i.appendChild(Le),De={pane:Le,body:Et},Ve.set(be.id,De),O[be.id]=Le;}De.body.tab=be;}l.setAddInTabs(te);let Be=pptx.resolveActiveRibbonAddIn(G,te,be=>!Ve.has(be)&&O[be]!==void 0,Se);(Be!==G||!O[G])&&X(O[Be]?Be:Se);},bt=false,Gt=new Set;return {el:i,destroy(){ce?.removeEventListener("change",ee),d.destroy();for(let q of R.splice(0))q();L?.destroy();},update(){},setSpellCheck(q){L?.setSpellCheck(q);},setEditState(q){a.setEditState(q),l.el.hidden=false;},setNotesExpanded(){},setAutosaveStatus:(q,te)=>a.setAutosaveStatus(q,te),setCommentsOpen(q){L?.setCommentsOpen(q),l.el.querySelector("pptx-ui-ribbon-actions")?.toggleAttribute("comments-pressed",q);},setEditable(q){bt=q,L?.setEditable(q),N?.setEditable(q),E?.setEditable(q),w?.setEditable(q),m.setEditable(q),x.setEditable(q),v.setEditable(q),M?.setEditable(q),k?.setEditable(q),k?.sync(),H?.syncOptions(),F?.sync(q),Ze(),Ae();},setDrawState:q=>{w?.update(q),E?.setFreeformTool(q.freeformTool??null);},setTemplateEditing:q=>N?.setTemplateEditing(q),setViewOptions:q=>N?.setViewOptions(q),setFileName:q=>b?.setFileName(q),setHasMacros:q=>b?.setHasMacros(q),setSubtitlesVisible:q=>H?.setSubtitlesVisible(q),setHideSlideActive:q=>H?.setHideSlideActive(q),setInspectorOpen:q=>{T=q,a.setInspectorOpen(q),Ae();},toggleFindReplace:g,openEquationEditor:(q,te)=>{h()&&(f(),x.openEdit(q,te));},toggleEquationPanel:()=>{h()&&(f(),x.toggle());},openSmartArtDialog:()=>E?.openSmartArt(),openSlideSize:P,toggleThemeGallery:()=>{M&&(X("design"),M.toggleThemes());},showDefaultTab:()=>X(Se),setHiddenOptionTabs:q=>{if(Gt=new Set(q.filter(te=>te!=="file")),l.setHiddenTabs(Gt),Gt.has(G)){let te=Gt.has("home")?B.find(Be=>!Gt.has(Be.id))?.id:"home";te&&X(te);}},setRibbonAddIns:_t,syncRibbonDisplay:()=>d.sync(),applyScreenTips:q=>l.applyScreenTips(q),updateSelection(q,te){pe=q,se=te,E?.setHasSelection(q!==void 0),Ze(),Ae();}}}var dd=0;function CT(){return dd+=1,`pptxv-ribbon-${dd}`}function cd(e,t,o){let n=CT();t.setAttribute(pptx.RIBBON_SCOPE_ATTR,n);let r=e.createElement("style");r.dataset.pptxRibbonCustomization="";let i=s=>{r.textContent=pptx.ribbonCustomizationCss(s??pptx.EMPTY_RESOLVED_CUSTOMIZATION,n);};return i(o),t.appendChild(r),{el:r,token:n,update:i}}function md(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-run-program-notices");n.dataset.testid="pptx-run-program-notices",n.hidden=true,n.setAttribute("style",pptx.compatToastStackStyleAttr()),n.setAttribute("role","region"),n.setAttribute("aria-label",t("pptx.hyperlink.actionRunProgram"));let r=pptx.canUseClipboard(typeof navigator>"u"?void 0:navigator);function i(s){let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-run-program-notice");a.dataset.testid="pptx-run-program-notice",a.dataset.target=s.target,a.setAttribute("role","status");let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-run-program-notice-message");if(l.textContent=t(s.messageKey,{target:s.target}),a.appendChild(l),r){let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-run-program-notice-copy");d.type="button",d.dataset.testid="pptx-run-program-notice-copy",d.textContent=t(s.copyLabelKey),d.addEventListener("click",()=>{navigator.clipboard.writeText(s.target);}),a.appendChild(d);}let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-run-program-notice-dismiss");return p.type="button",p.dataset.testid="pptx-run-program-notice-dismiss",p.setAttribute("aria-label",t("pptx.compatibility.dismiss")),p.appendChild(chunkLRW2J5GY_cjs.a(e,"close")),p.addEventListener("click",()=>o(s.id)),a.appendChild(p),a}return {el:n,update(s){n.hidden=s.length===0,n.replaceChildren(...s.map(i));}}}function Jo(e,t){let o=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-shortcuts-panel");o.hidden=true,o.dataset.pptxShortcutsPanel="true",o.setAttribute("role","dialog"),o.setAttribute("aria-modal","false"),o.setAttribute("aria-label",t("pptx.shortcuts.title"));let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-shortcuts-header"),r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h2","pptxv-shortcuts-title");r.textContent=t("pptx.shortcuts.title");let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-shortcuts-close");i.type="button",i.textContent=t("pptx.shortcuts.close"),i.setAttribute("aria-label",t("pptx.common.close")),n.append(r,i);let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-shortcuts-list");for(let l of pptx.VIEWER_SHORTCUT_REFERENCE){let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-shortcuts-row"),d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-shortcuts-action");d.textContent=t(l.actionKey);let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"kbd","pptxv-shortcuts-keys");u.textContent=l.shortcut,p.append(d,u),s.appendChild(p);}o.append(n,s);let a=()=>{o.hidden=true;};return i.addEventListener("click",a),{el:o,toggle(){o.hidden=!o.hidden;},close:a,isOpen:()=>!o.hidden}}function ud(e,t){let o=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-signature-badge-row");return o.hidden=true,{el:o,update(n){if(o.hidden=!n.present,!n.present){o.replaceChildren();return}let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-signature-badge");r.type="button",r.dataset.pptxSignatureState=n.state,r.dataset.tone=n.tone,r.title=n.description,r.setAttribute("aria-label",n.description);let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");i.textContent=n.label,r.append(chunkLRW2J5GY_cjs.a(e,n.icon),i),r.addEventListener("click",t),o.replaceChildren(r);}}}function xd(e,t,o,n,r){pptx.registerPptxWebControls();let i=e.createElement("pptx-ui-status-bar");i.className="pptxv-statusbar";let s=false,a,l,p=null,d={current:0,total:0,zoomPercent:100},u=false,m=false,g=()=>{i.state=pptx.statusBarState({slideCount:d.total,activeSlideIndex:d.current,dirty:s,autosave:a,saveProgress:l,fontProgress:p,zoomPercent:d.zoomPercent,notesExpanded:u,viewMode:m?"slideShow":"normal",hiddenActions:n,translate:t});};return i.addEventListener("status-request",x=>pptx.dispatchStatusBarIntent(x,{notes:o.toggleNotes,normal:o.normalView,sorter:o.openSlideSorter,slideShow:o.togglePresentation,zoomOut:o.zoomOut,zoomFit:o.zoomToFit,zoomIn:o.zoomIn})),g(),{el:i,update(x){d={current:x.current,total:x.total,zoomPercent:x.zoomPercent},g();},setNotesExpanded(x){u=x,g();},setAutosave(x){a=x,g();},setSaveProgress(x){l=pptx.saveProgressStatus(x,f=>t(f)),g();},setDirty(x){s=x,g();},setFontProgress(x){p=x,g();},setPresenting(x){m=x,g();}}}function en(e,t){let o=new Set(e.map(r=>r.id)),n=t.filter(r=>!o.has(r.id)).map(r=>({id:r.id,name:r.name,userId:"",providerId:""}));return [...e,...n]}function tn(e){let{doc:t,t:o,field:n}=e,r=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"div","pptxv-comment-mention-suggestions");r.dataset.testid="pptx-comment-mention-suggestions",r.hidden=true,r.setAttribute("role","listbox"),r.setAttribute("aria-label",o("pptx.comments.mentionSuggestions")),r.title=o("pptx.comments.mentionPlaceholder");let i=[],s=0,a=()=>{r.hidden=true,r.replaceChildren(),i=[];},l=x=>{let f=n.selectionStart??n.value.length,h=pptx.insertCommentMention(n.value,e.getMentions(),f,x);n.value=h.text,n.setSelectionRange(h.caret,h.caret),e.onChange({text:h.text,mentions:h.mentions}),a(),n.focus();},p=()=>{r.replaceChildren(),i.forEach((x,f)=>{let h=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"button","pptxv-comment-mention-option");h.type="button",h.dataset.testid="pptx-comment-mention-option",h.setAttribute("role","option"),h.setAttribute("aria-selected",String(f===s)),h.classList.toggle("is-active",f===s),h.textContent=x.name,h.addEventListener("mousedown",v=>{v.preventDefault(),l(x);}),r.appendChild(h);}),r.hidden=i.length===0;},d=()=>{let x=n.selectionStart??n.value.length,f=pptx.commentMentionQuery(n.value,x);if(!f){a();return}i=pptx.matchCommentMentionAuthors([...e.getAuthors()],f.query),s=0,p();},u=()=>d(),m=x=>{if(!(r.hidden||i.length===0))if(x.key==="ArrowDown")x.preventDefault(),s=(s+1)%i.length,p();else if(x.key==="ArrowUp")x.preventDefault(),s=(s-1+i.length)%i.length,p();else if(x.key==="Enter"||x.key==="Tab"){let f=i[s];f&&(x.preventDefault(),l(f));}else x.key==="Escape"&&(x.preventDefault(),a());},g=()=>a();return n.addEventListener("input",u),n.addEventListener("keydown",m),n.addEventListener("blur",g),{el:r,destroy(){n.removeEventListener("input",u),n.removeEventListener("keydown",m),n.removeEventListener("blur",g);}}}function on(e){return e.masterViewTarget?{document:{slideMasters:e.slideMasters,notesMaster:e.notesMaster,handoutMaster:e.handoutMaster},target:{tab:e.masterViewTab,masterIndex:e.masterViewTarget.masterIndex,layoutIndex:e.masterViewTarget.layoutIndex}}:null}function $(e){let t=on(e);if(t)return pptx.masterViewElements(t.document,t.target);let o=e.slides[e.currentSlide];return o?e.editTemplateMode?e.templateElementsBySlideId[o.id]??[]:o.elements:[]}function fd(e,t){return on(e)||!e.editTemplateMode||pptx.isTemplateElementId(t)?$(e):e.slides[e.currentSlide]?.elements??[]}function bd(e,t,o){return on(e)||!e.editTemplateMode||pptx.isTemplateElementId(t)?J(e,o):{slides:e.slides.map((n,r)=>r===e.currentSlide?{...n,elements:o}:n)}}function J(e,t){let o=on(e);if(o){let r=pptx.replaceMasterViewElements(o.document,o.target,t);return r?.slideMasters?{slideMasters:r.slideMasters}:r?.notesMaster?{notesMaster:r.notesMaster}:r?.handoutMaster?{handoutMaster:r.handoutMaster}:{slideMasters:e.slideMasters}}let n=e.slides[e.currentSlide];return n?e.editTemplateMode?{templateElementsBySlideId:{...e.templateElementsBySlideId,[n.id]:t}}:{slides:e.slides.map((r,i)=>i===e.currentSlide?{...r,elements:t}:r)}:{slides:e.slides}}function Y(e,t){let o=$(e);return o.find(n=>n.id===t)??pptx.slideSpaceElement(o,t)??void 0}function vt(e,t){let o=$(e),n=new Set(t),r=o.filter(a=>n.has(a.id)),i=new Set(r.map(a=>a.id)),s=t.filter(a=>!i.has(a)).map(a=>pptx.slideSpaceElement(o,a)).filter(a=>a!==null);return [...r,...s]}function Fe(e,t,o){let n=$(e);if(n.some(i=>i.id===t))return n.map(i=>i.id===t?o(i):i);let r=pptx.slideSpaceElement(n,t);return r?pptx.updateElementInTree(n,t,o(r)):n}function so(e){return e.chartFormat&&e.chartFormat.elementId===e.selectedElementId?e.chartFormat.target:"chartArea"}function hd(e){let{store:t,applyToSelected:o}=e,n=r=>{let i=t.get().selectedElementId;i&&t.set({chartFormat:{elementId:i,target:r}});};return {selectChartFormatTarget:n,openChartFormatPane(r){r&&n(r),t.set({chartFormatPaneOpen:true});},closeChartFormatPane(){t.set({chartFormatPaneOpen:false});},applyChartFormatData(r){o(i=>i.type==="chart"?{chartData:r}:{});},resetChartFormatSelection(){let r=so(t.get());o(i=>i.type==="chart"&&i.chartData?{chartData:pptx.resetChartFormatTarget(i.chartData,r)}:{});}}}function lo(e){return pptx.seedRecentColors({mruColors:e.presentationProperties.mruColors})}function $e(e,t){let o=e.get(),n=lo(o),r=pptx.pushRecentColor(n,t);r!==n&&e.set({presentationProperties:{...o.presentationProperties,...pptx.mruColorsPatch(r)}});}function KT(e){return e&&(0, chunkQWQOQXPP_cjs.a.hasShapeProperties)(e)?{fillColor:e.shapeStyle?.fillColor,fillColorRef:e.shapeStyle?.fillColorRef,strokeColor:e.shapeStyle?.strokeColor,strokeColorRef:e.shapeStyle?.strokeColorRef,strokeWidth:e.shapeStyle?.strokeWidth??0,fillOpacity:e.shapeStyle?.fillOpacity??1,strokeOpacity:e.shapeStyle?.strokeOpacity??1}:{fillColor:void 0,fillColorRef:void 0,strokeColor:void 0,strokeColorRef:void 0,strokeWidth:0,fillOpacity:1,strokeOpacity:1}}function Kr(e,t=null,o=[],n=null,r=new Map,i=null,s=[],a=void 0){let l=KT(e),p=e?pptx.textAdvancedStateOf(e):void 0,d=e?.type==="table"&&t?e.tableData?.rows[t.row]?.cells[t.column]:void 0;return {hasSelection:e!==void 0,...e?{elementId:e.id}:{},isLocked:pptx.isElementLocked(e),croppable:pptx.canInteractWithElement(e,"crop"),imageResettable:e!==void 0&&(0, chunkQWQOQXPP_cjs.a.isImageLikeElement)(e)&&pptx.hasImageOverrides(e),arrowheadsChangeable:pptx.canInteractWithElement(e,"changeArrowheads"),canShape:jo(e),canText:He(e),isImage:e!==void 0&&(0, chunkQWQOQXPP_cjs.a.isImageLikeElement)(e),isChart:e?.type==="chart",isMedia:e?.type==="media",isTable:e?.type==="table",isSmartArt:e?.type==="smartArt",smartArtData:e?.type==="smartArt"?e.smartArtData:void 0,isGroup:e?.type==="group",groupChildCount:e?.type==="group"&&Array.isArray(e.children)?e.children.length:void 0,isOle:e?.type==="ole",oleObjectType:e?.type==="ole"?e.oleObjectType:void 0,oleFileName:e?.type==="ole"?e.fileName:void 0,oleIsLinked:e?.type==="ole"&&e.isLinked===true,oleName:e?.type==="ole"?e.oleName:void 0,oleElement:e?.type==="ole"?e:void 0,...e?{selectedElement:e}:{},x:e?.x??0,y:e?.y??0,width:e?.width??0,height:e?.height??0,rotation:e?.rotation??0,fillColor:l.fillColor,fillColorRef:l.fillColorRef,strokeColor:l.strokeColor,strokeColorRef:l.strokeColorRef,strokeWidth:l.strokeWidth,shapeStyle:e&&(0, chunkQWQOQXPP_cjs.a.hasShapeProperties)(e)?e.shapeStyle:void 0,shapeType:e?.type==="shape"?e.shapeType:void 0,isConnector:e?.type==="connector",fillOpacity:l.fillOpacity,strokeOpacity:l.strokeOpacity,vAlign:p?.vAlign??"top",textWrap:e?pptx.textWrapOf(e):"square",autoFitMode:e?pptx.autoFitModeOf(e):"none",textDirection:p?.textDirection??"horizontal",textStyle:e&&"textStyle"in e?e.textStyle:void 0,selectedTextRange:n,imageArtisticEffect:e&&(0, chunkQWQOQXPP_cjs.a.isImageLikeElement)(e)?e.imageEffects?.artisticEffect??"none":"none",showAccessibilitySection:e!==void 0&&pptx.shouldShowAccessibilitySection(e),chartHighlightCell:e?.type==="chart"&&i?.elementId===e.id?{seriesIndex:i.part.seriesIndex,pointIndex:i.part.pointIndex}:null,actionClick:e?.actionClick?(0, chunkQWQOQXPP_cjs.a.pptxActionToElementAction)(e.actionClick,"click"):void 0,actionHover:e?.actionHover?(0, chunkQWQOQXPP_cjs.a.pptxActionToElementAction)(e.actionHover,"hover"):void 0,chartData:e?.type==="chart"?e.chartData:void 0,media:e?.type==="media"?e:void 0,mediaPreviewUrl:e?.type==="media"?e.mediaData??(e.mediaPath?r.get(e.mediaPath):void 0):void 0,mediaPosterUrl:e?.type==="media"?e.posterFrameData??(e.posterFramePath?r.get(e.posterFramePath):void 0):void 0,tableStyleId:e?.type==="table"?e.tableData?.tableStyleId??"":"",tableCellBackground:e?.type==="table"?e.tableData?.rows[0]?.cells[0]?.style?.backgroundColor??"#ffffff":"#ffffff",tableCellBorder:e?.type==="table"?e.tableData?.rows[0]?.cells[0]?.style?.borderColor??"#000000":"#000000",selectedTableCell:d?t:null,selectedTableCells:d?o:[],tableCellStyle:d?.style,tableColumnWidths:e?.type==="table"?e.tableData?.columnWidths??[]:[],tableRowHeights:e?.type==="table"?e.tableData?.rows.map(u=>u.height??32)??[]:[],tableElement:e?.type==="table"?e:void 0,recentColors:s,themeColorMap:a}}function QT(e){return e.selectedElementIds.every(t=>pptx.canInteractWithElement(Y(e,t)??null,"group"))}function JT(e){return e.selectedElementIds.map(t=>Y(e,t)).filter(t=>t!==void 0)}function St(e){let t=[],o=new Set;for(let n of e.slideMasters)for(let r of n.layouts??[])!r.path||o.has(r.path)||(o.add(r.path),t.push({path:r.path,name:r.name||r.path.split("/").pop()||r.path}));return t}function eP(e,t,o,n){let r=pptx.galleryDeckView(n,{theme:{name:e.themeName,colorScheme:e.colorScheme,fontScheme:e.fontScheme,formatScheme:e.formatScheme},themeColorMap:e.colorScheme?(0, chunkQWQOQXPP_cjs.a.buildThemeColorMap)(e.colorScheme):void 0,activeSlide:e.slides[e.currentSlide]??null});return {element:t??null,themeColorMap:r.themeColorMap,theme:r.theme,resolveStyleMatrix:o?(i,s)=>o.resolveStyleMatrixReferences(i,s):void 0,activeSlide:r.activeSlide??null,...o?.getThemeVariants().length?{themeVariants:o.getThemeVariants()}:{},selectedTableCells:e.selectedTableCells.length>0?e.selectedTableCells:e.selectedTableCell?[e.selectedTableCell]:[]}}function Sd(e){return ()=>{let t=e.store.get(),o=e.getChrome(),{ribbon:n,inspector:r}=o,i=t.editable&&!t.presenting;if(o.thumbnails?.setAddSlideVisible(i),!n&&!r||(n?.setEditable(i),n?.setSpellCheck?.(t.spellCheckEnabled),r?.setEditable(i&&t.inspectorOpen),n?.setInspectorOpen(t.inspectorOpen),t.presenting))return;let s=i?e.selectedElement(t):void 0;n?.updateSelection(s,{hasClipboard:t.clipboardPayload!==null,slideCount:t.slides.length,selectedCount:t.selectedElementIds.length,selectionGroupable:QT(t),formatPainterActive:t.formatPainterSourceId!==null,selectedElementId:t.selectedElementId??void 0,animationSlideId:t.slides[t.currentSlide]?.id,animationSlide:t.slides[t.currentSlide],animations:t.slides[t.currentSlide]?.animations??[],animationTimelineAnchors:t.slides[t.currentSlide]?.animationTimelineAnchors??[],layouts:St(t),layoutPreviews:e.layoutPreviews?.(),currentLayoutPath:t.slides[t.currentSlide]?.layoutPath,themeFonts:{heading:t.fontScheme?.majorFont?.latin,body:t.fontScheme?.minorFont?.latin},embeddedFontFamilies:t.embeddedFonts.map(l=>l.name),customFontFamilies:pptx.mergeHostFontFamilies(t.hostFontFamilies,t.customFontFamilies),recentColors:lo(t),themeColorMap:t.colorScheme?(0, chunkQWQOQXPP_cjs.a.buildThemeColorMap)(t.colorScheme):void 0,canMergeShapes:i&&pptx.canMergeShapes(JT(t)),canCrop:t.selectedElementIds.length===1&&pptx.canCropElement(s),cropActive:t.cropSession!==null,galleryContext:eP(t,s,e.getHandler?.(),e.getHeldDeckStyle?.()),picture:{slides:t.slides,selectedIds:t.selectedElementIds,updateSlides:e.updatePictureSlides,loadImage:l=>e.getHandler?.()?.getImageData(l)??Promise.resolve(void 0)},chartFormatTarget:so(t)}),n?.setDrawState({tool:t.drawTool,color:t.drawColor,width:t.drawWidth,recentColors:lo(t),freeformTool:t.freeformTool}),r?.update(Kr(s,t.selectedTableCell,t.selectedTableCells,t.selectedTextRange,t.mediaDataUrls,t.chartPartSelection,lo(t),t.colorScheme?(0, chunkQWQOQXPP_cjs.a.buildThemeColorMap)(t.colorScheme):void 0));let a=t.slides[t.currentSlide];r?.updateDeck({slideCount:t.slides.length,currentSlide:t.currentSlide,canvasSize:t.canvasSize,slideSize:t.slideSize,hasDeckElements:t.slides.some(l=>l.elements.length>0),elements:a?.elements??[],selectedIds:t.selectedElementIds,selectedElementId:s?.id,...s?{selectedElement:s}:{},comments:a?.comments??[],commentMentionAuthors:en(t.modernCommentAuthors,t.commentAuthors),customShows:t.customShows,docTitle:t.coreProperties?.title,docAuthor:t.coreProperties?.creator,editable:i,presentationProperties:t.presentationProperties,themeOptions:t.themeOptions,activeSlide:a,editTemplateMode:t.editTemplateMode,slideMasters:t.slideMasters,colorScheme:t.colorScheme,fontScheme:t.fontScheme,themeName:t.themeName,tagCollections:t.tagCollections,notesCanvasSize:t.notesCanvasSize,notesPlaceholderCount:t.notesMaster?t.notesMaster.placeholders?.length??0:void 0,handoutPlaceholderCount:t.handoutMaster?t.handoutMaster.placeholders?.length??0:void 0});}}function yd(e){let{doc:t,store:o}=e,n=null,r=null,i=()=>e.host.closest(".pptxv")??t.body,s=()=>{n?.close(),n=null,r?.close(),r=null;},a=(p,d,u)=>{if(r?.close(),e.openLayout||!o){s(),e.openLayout?.(p,d,u);return}r=Ne({doc:t,parent:i(),state:{x:d,y:u,label:e.getTranslator()("pptx.master.layout"),items:St(o.get()).map(m=>({id:m.path,label:m.name}))},onRequest:m=>{s(),o.set({currentSlide:p}),e.getEditActions?.().applyLayout(m);},onClose:s});},l=(p,d)=>{switch(p){case "new-slide":s(),e.addSlideAfter(d.index);break;case "duplicate":s(),e.duplicateSlides(d.selectedIndexes);break;case "delete":s(),e.deleteSlides(d.selectedIndexes);break;case "layout":n?.close(),n=null,a(d.index,d.x,d.y);break;case "hide":s(),e.toggleHideSlides(d.selectedIndexes);break;case "add-section":{s();let u=e.getTranslator()("pptx.sections.defaultName");e.addSection?e.addSection(u,d.index):e.getEditActions?.().sections.addSection(u,d.index);break}default:s();}};return {open(p,d){s();let u=p.selectedIndexes.map(x=>d[x]).filter(x=>!!x),m=pptx.buildSlidePaneContextMenuEntries({selectedCount:u.length,hasHiddenInSelection:u.some(x=>x.hidden),hasVisibleInSelection:u.some(x=>!x.hidden),wouldDeleteAllSlides:u.length>=d.length}),g=e.getTranslator();n=Ne({doc:t,parent:i(),state:{x:p.x,y:p.y,label:g("pptx.slidesPane.contextMenu.newSlide"),markers:["data-pptx-context-menu","data-pptx-slide-pane-context-menu"],items:pptx.slidePaneViewItems(m,g,u.length)},onRequest:x=>l(x,p),onClose:s});},close:s,destroy:s}}function Cd(e,t,o,n){let{selection:r,menu:i,getSlides:s,getActive:a,onSelect:l}=n;r.isSelected(t.id)&&o!==a()&&e.classList.add("is-selected"),e.addEventListener("click",p=>{r.onClick(p,t.id,s().map(d=>d.id)),e.classList.toggle("is-selected",r.isSelected(t.id)&&o!==a()),l(o);}),i&&(e.dataset.pptxTouchPress="menu",e.addEventListener("contextmenu",p=>{p.preventDefault();let d=s(),u=r.openContextMenu(p.clientX,p.clientY,o,d.map(m=>m.id));u&&i.open(u,d);}));}function wd(){let e=pptx.createSlideRailController({canEdit:()=>true});return {isSelected:t=>e.getSnapshot().selectedIds.includes(t),onClick:(t,o,n)=>e.click(t,o,n),openContextMenu(t,o,n,r){if(!e.openMenu(t,o,n,r))return null;let i=e.getSnapshot().menu;return e.closeMenu(),{...i,selectedIndexes:[...i.selectedIndexes]}}}}function Ed(e){let{doc:t,t:o}=e,n=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"div","pptxv-context-menu",{left:`${e.x}px`,top:`${e.y}px`});n.dataset.pptxContextMenu="true",n.dataset.pptxSectionContextMenu="true",n.setAttribute("role","menu"),n.setAttribute("aria-label",o("pptx.sections.sectionButtonLabel"));let r=null,i=()=>{n.remove(),r&&(t.removeEventListener("pointerdown",r,true),t.removeEventListener("keydown",r,true),r=null);};for(let d of pptx.buildSectionContextMenuEntries({sectionIndex:e.sectionIndex,totalSections:e.totalSections})){if(d.separatorBefore){let m=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"div","pptxv-context-menu-separator");m.setAttribute("role","separator"),n.appendChild(m);}let u=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"button","pptxv-context-menu-item");u.type="button",u.setAttribute("role","menuitem"),u.textContent=o(d.labelKey),u.disabled=d.disabled===true,u.addEventListener("click",()=>{i(),e.onCommand(d.id);}),n.appendChild(u);}(e.host.closest(".pptxv")??t.body).appendChild(n);let s=t.defaultView,a=n.getBoundingClientRect(),{left:l,top:p}=pptx.clampFlyoutPosition({x:e.x,y:e.y,width:a.width,height:a.height,viewportWidth:s?.innerWidth??a.right,viewportHeight:s?.innerHeight??a.bottom,margin:4});return n.style.left=`${l}px`,n.style.top=`${p}px`,r=d=>{if(d instanceof KeyboardEvent&&d.key!=="Escape")return;let u=d.target;u instanceof Node&&n.contains(u)||i();},t.addEventListener("pointerdown",r,true),t.addEventListener("keydown",r,true),i}function lP(e,t,o,n,r){let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"input","pptxv-thumb-section-rename");i.type="text",i.value=n;let s=false,a=l=>{if(s)return;s=true;let p=i.value.trim();l&&p.length>0?r(p):t.textContent=o;};i.addEventListener("keydown",l=>{l.stopPropagation(),l.key==="Enter"?(l.preventDefault(),a(true)):l.key==="Escape"&&(l.preventDefault(),a(false));}),i.addEventListener("click",l=>l.stopPropagation()),i.addEventListener("blur",()=>a(true)),t.replaceChildren(i),i.focus(),i.select();}function Td(e){let{doc:t,t:o,actions:n}=e,r=pptx.groupSlidesBySection(e.sections,e.slides),i=r.filter(s=>s.section);return r.map(s=>{let a=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"section","pptxv-thumb-section"),l=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"header","pptxv-thumb-section-header");l.dataset.pptxChrome="section-header";let p=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"button","pptxv-thumb-section-toggle");p.type="button",p.setAttribute("aria-expanded",String(!s.section?.collapsed));let d=`${s.section?.collapsed?"\u25B8":"\u25BE"} ${s.section?.name??o("pptx.slides.ungroupedSlides")} (${s.slides.length})`;if(p.textContent=d,s.section){let u=s.section.id;if(a.dataset.sectionId=u,p.addEventListener("click",()=>n?.toggle(u)),n){let m=g=>{switch(g){case "rename":lP(t,p,d,s.section.name,x=>n.rename(u,x));break;case "delete":n.delete(u);break;case "move-up":n.move(u,"up");break;case "move-down":n.move(u,"down");break;case "add-after":n.addAfter(pptx.sectionAddAfterSlideIndex(s.slideIndexes[s.slideIndexes.length-1],e.slides.length));break;}};l.dataset.pptxTouchPress="menu dblclick",l.addEventListener("contextmenu",g=>{g.preventDefault(),Ed({doc:t,t:o,host:l,x:g.clientX,y:g.clientY,sectionIndex:i.findIndex(x=>x.section?.id===u),totalSections:i.length,onCommand:m});}),p.addEventListener("dblclick",()=>m("rename"));}}if(s.section?.color){let u=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"span","pptxv-thumb-section-color");u.dataset.pptxSectionColor=s.section.color,u.style.background=s.section.color,l.appendChild(u);}if(l.appendChild(p),a.appendChild(l),!s.section?.collapsed){let u=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"div","pptxv-thumb-section-slides");s.slides.forEach((m,g)=>u.appendChild(e.buildSlide(m,s.slideIndexes[g]))),a.appendChild(u);}return a})}function Pd(e,t,o,n,r,i,s){let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-thumb");a.type="button",a.dataset.slideIndex=String(n),a.dataset.pptxChrome="slide-row",a.setAttribute("aria-label",t("pptx.slidesPanel.goToSlide",{n:n+1}));let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-thumb-num");l.textContent=String(n+1),l.dataset.pptxChrome="slide-number";let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-thumb-frame",{display:"block",width:`${pptx.EDITOR_THUMBNAIL_WIDTH}px`,height:`${pptx.editorThumbnailHeight(r.width,r.height)}px`});p.dataset.pptxChrome="slide-frame",p.appendChild(i(o,s)),a.append(l,p);let d=pptx.hiddenSlideCue(o.hidden,"rail",n);if(d.marker&&d.labelId){a.setAttribute(pptx.HIDDEN_SLIDE_ATTRIBUTE,d.marker),a.setAttribute("aria-describedby",d.labelId);let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-thumb-hidden");u.id=d.labelId,u.appendChild(chunkLRW2J5GY_cjs.a(e,"eye-off"));let m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-sr-only");m.textContent=t(pptx.HIDDEN_SLIDE_LABEL_KEY),u.appendChild(m),p.appendChild(u);}return a}function Ad(e,t,o,n,r,i,s){let a=[],l=pptx.EDITOR_THUMBNAIL_WIDTH/Math.max(n.width,1),p=(d,u,m,g)=>{let x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button",`pptxv-thumb${g===null?"":" pptxv-master-layout"}`);x.type="button",x.setAttribute("aria-label",u),x.classList.toggle("is-active",s.masterIndex===m&&s.layoutIndex===g),s.masterIndex===m&&s.layoutIndex===g&&x.setAttribute("aria-current","page");let f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-thumb-num");f.textContent=u;let h=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-thumb-frame",{display:"block",width:`${pptx.EDITOR_THUMBNAIL_WIDTH}px`,height:`${Math.round(n.height*l)}px`});h.appendChild(r(d,l)),x.append(f,h),x.addEventListener("click",()=>i(m,g)),a.push(x);};return o.forEach((d,u)=>{p({id:d.path,rId:"",slideNumber:0,elements:d.elements??[],backgroundColor:d.backgroundColor,backgroundImage:d.backgroundImage},d.name||t("pptx.master.master"),u,null),d.layouts?.forEach((m,g)=>p({id:m.path,rId:"",slideNumber:0,elements:[...d.elements??[],...m.elements??[]],backgroundColor:m.backgroundColor??d.backgroundColor,backgroundImage:m.backgroundImage??d.backgroundImage},m.name||t("pptx.master.layout"),u,g));}),a}function kd(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-thumbs-footer");n.dataset.pptxChrome="slide-footer",n.hidden=true;let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-thumbs-add");return r.type="button",r.appendChild(chunkLRW2J5GY_cjs.a(e,"plus")),r.appendChild(e.createTextNode(t("pptx.sections.addSlide"))),r.addEventListener("click",()=>o()),n.appendChild(r),n}var Md=pptx.EDITOR_THUMBNAIL_WIDTH,vP="true";function Dt(e,t,o,n,r){let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"aside","pptxv-thumbs");i.setAttribute("role","navigation"),i.dataset.pptxChrome="slides",i.style.width=`${pptx.EDITOR_SLIDE_RAIL_WIDTH}px`,i.setAttribute("aria-label",t("pptx.sections.slides"));let s=wd(),a=r?yd({doc:e,store:r.store,getTranslator:()=>t,getEditActions:r.getEditActions,addSlideAfter:r.addSlideAfter,duplicateSlides:r.duplicateSlides,deleteSlides:r.deleteSlides,toggleHideSlides:r.toggleHideSlides,openLayout:r.openLayout,addSection:r.addSection,host:i}):null;i.addEventListener("keydown",L=>{if(L.key!=="Enter"||!r)return;let N=L.target;N instanceof HTMLElement&&N.dataset.slideIndex!==void 0&&(L.preventDefault(),r.addSlideAfter(f));});let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-thumbs-list");l.dataset.pptxChrome="slide-list",i.appendChild(l);let p=null,d=false,u=false,m=()=>{p&&(p.hidden=!d||u);};n&&(p=kd(e,t,n),i.appendChild(p));let g=new Map,x=new Map,f=0,h=[],v={width:1,height:1},S=null,y=[],b=1,C=false,E=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-thumbs-space",{position:"relative"}),w=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-thumbs-window",{display:"flex",flexDirection:"column"});w.dataset.pptxChrome="slide-window",E.appendChild(w);let T=pptx.createVirtualWindow({totalItems:0,itemHeight:1},()=>F()),A=true,P=(L,N)=>{let V=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-thumb-pending");return T.defer(L.id,()=>{V.isConnected&&S&&V.replaceWith(S(L,N));}),V},M=(L,N,V)=>{let O=Pd(e,t,L,N,v,C&&A?P:S,V);return Cd(O,L,N,{selection:s,menu:a,getSlides:()=>h,getActive:()=>f,onSelect:o}),g.set(N,O),O},k=(L,N)=>{if(!C)return L;let V=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-thumb-item");return V.setAttribute("role","listitem"),V.setAttribute("aria-setsize",String(h.length)),V.setAttribute("aria-posinset",String(N+1)),V.appendChild(L),V},D=()=>{g.forEach((L,N)=>{let V=N===f;L.classList.toggle("is-active",V),V?L.setAttribute("aria-current",vP):L.removeAttribute("aria-current");});},H=()=>{(0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(l);for(let L of x.keys())T.cancelDeferred(L);x=new Map,g=new Map;},F=()=>{if(!S||y.length>0)return;let L=Md/Math.max(v.width,1),N=C?T.range:pptx.computeVirtualRange(h.length,b,0,h.length*b,0),V=new Map;for(let U=N.startIndex;U<=N.endIndex;U+=1){let W=h[U];W&&V.set(W.id,U);}let O=[];for(let[U,W]of x)(V.get(U)!==W.index||h[W.index]!==W.slide)&&(O.push(W.el),x.delete(U),T.cancelDeferred(U));let R=new Map;for(let U of O){(0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(U);for(let[W,Z]of (0, chunkXCLRGHGD_cjs.a.collectThreeViews)(U))R.has(W)||R.set(W,Z);}g=new Map;let I=[],B=()=>{for(let[U,W]of V){let Z=x.get(U);if(!Z){let Q=h[W],K=M(Q,W,L);Z={slide:Q,index:W,el:k(K,W),button:K},x.set(U,Z);}g.set(W,Z.button),I.push(Z.el);}};R.size>0?(0, chunkXCLRGHGD_cjs.a.withReusableThreeViews)(R,B):B();for(let U of O)U.remove();let _=w.firstChild;for(let U of I)U===_?_=_.nextSibling:w.insertBefore(U,_);w.style.top=C?`${N.offsetY}px`:"",E.style.height=C?`${N.totalHeight}px`:"auto",D();};return {el:i,render(L,N,V,O,R,I){let B=I?.forceRepaint??true,_=u;u=false,m(),h=L,v=N,S=V,y=O??[],b=pptx.editorThumbnailStep(N.width,N.height),C=!O?.length&&L.length>=pptx.SLIDE_VIRTUALIZATION_THRESHOLD,C?w.setAttribute("role","list"):w.removeAttribute("role"),i.classList.toggle("pptxv-thumbs-virtualized",C);let U=!B&&!_&&y.length===0&&l.firstChild===E&&l.childNodes.length===1,W=Md/Math.max(N.width,1);if(A=false,U)w.style.position=C?"absolute":"",w.style.insetInline=C?"0":"",C?E.dataset.virtualized="true":delete E.dataset.virtualized,T.attach(C?l:null),T.setShape({totalItems:L.length,itemHeight:b}),F();else {let Z=(0, chunkXCLRGHGD_cjs.a.collectThreeViews)(l);(0, chunkXCLRGHGD_cjs.a.withReusableThreeViews)(Z,()=>{if(H(),y.length>0){T.attach(null),l.replaceChildren(...Td({doc:e,t,sections:y,slides:L,actions:R,buildSlide:(Q,K)=>M(Q,K,W)})),D();return}w.replaceChildren(),w.style.position=C?"absolute":"",w.style.insetInline=C?"0":"",C?E.dataset.virtualized="true":delete E.dataset.virtualized,(l.firstChild!==E||l.childNodes.length!==1)&&l.replaceChildren(E),T.attach(C?l:null),T.setShape({totalItems:L.length,itemHeight:b}),F();});}A=true,this.setActive(f),!U&&pptx.railHasFocus(l)&&pptx.focusCurrentRow(l);},setActive(L){let N=L!==f;f=L;let V=N&&pptx.railHasFocus(l);C&&T.reveal(L),(N||!g.get(L)?.hasAttribute("aria-current"))&&D(),V&&pptx.focusCurrentRow(l);let O=g.get(L);!C&&O&&typeof O.scrollIntoView=="function"&&O.scrollIntoView({block:"nearest"});},setVisible(L){i.hidden=!L;},setAddSlideVisible(L){d=L,m();},destroy(){a?.destroy(),T.destroy(),H(),l.replaceChildren(),S=null;},renderMasters(L,N,V,O,R){u=true,m(),H(),l.replaceChildren(),T.attach(null),C=false,i.classList.remove("pptxv-thumbs-virtualized"),l.append(...Ad(e,t,L,N,V,O,R));}}}var wP={visible:true,showCommandLabels:false,commandIds:["save","undo","redo"]};function Dd(e,t,o){pptx.registerPptxWebControls();let n=e.createElement("pptx-ui-title-bar");n.className="pptxv-titlebar";let r=e.createElement("pptx-ui-title-bar");r.className="pptxv-qat-strip",r.placement="belowRibbon";let i=o.autosaveEnabled,s=o.fileName,a="idle",l=false,p=false,d=!!o.searchCollapsed,u={editable:true,canUndo:false,canRedo:false},m=()=>{let x=o.quickAccess?.getState()??wP,f=pptx.buildTitleBarState({editing:u.editable,fileName:s,isDirty:l,autosaveState:a,autosaveEnabled:i,autosaveToggleAvailable:o.autosaveToggleAvailable??true,canUndo:u.canUndo,canRedo:u.canRedo,undoLabel:u.undoLabel,redoLabel:u.redoLabel,hiddenActions:o.hiddenActions,searchCollapsed:d,quickAccess:{visible:x.visible,position:p?"below":"above",showCommandLabels:x.showCommandLabels,commandIds:x.commandIds},screenTip:o.quickAccess?h=>o.quickAccess?.screenTip(h):void 0,translate:t});n.state=f,r.state=f,o.onQuickAccessVisibilityChange?.(pptx.resolveTitleBarStrip(f,"belowRibbon").length===0);},g=x=>{x.addEventListener("toggle-autosave",()=>{i=o.onToggleAutosave(),m();}),x.addEventListener("save",()=>o.save()),x.addEventListener("undo",()=>o.undo()),x.addEventListener("redo",()=>o.redo()),x.addEventListener("quick-command",f=>o.quickAccess?.run(f.detail.id)),x.addEventListener("command-search",f=>{let{command:h}=f.detail;h===void 0?o.findInSlides():o.runCommand(h);});};return g(n),g(r),m(),{el:n,setEditState(x){u=x,m();},setAutosaveState(x){a=x,m();},setDirty(x){l=x,m();},setAutosaveEnabled(x){i=x,m();},setFileName(x){s=x,m();},refreshQuickAccess:m,getQuickAccessElement:()=>r,dockQuickAccessElement(){r.remove();},setQuickAccessDetached(x){p=x,m();},setSearchCollapsed(x){d=x,m();}}}function nn(e,t,o){let n=o.regions??Zt,r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv");r.setAttribute("data-pptx-theme-root",""),r.dataset.pptxEditorChrome="",r.tabIndex=0,r.setAttribute("role","region"),r.setAttribute("aria-label",t("pptx.titleBar.defaultFileName")),r.setAttribute("aria-busy","false"),r.classList.toggle("pptxv-editable",o.editable);let i=null,s=null,a=null,l=false;if(o.showToolbar&&o.showTitleBar!==false&&(i=Dd(e,t,{...o.titleBar,onQuickAccessVisibilityChange:R=>{l&&a&&(a.hidden=R),o.titleBar.onQuickAccessVisibilityChange?.(R);}}),r.appendChild(i.el)),o.showToolbar){s=ao(e,t,o.ribbonHandlers,o.hiddenActions,o.accountAuth),s.setFileName(o.titleBar.fileName),o.showFormatToolbar||s.setEditable(false),r.appendChild(s.el);let R=s;r.addEventListener("pptx-comments-visibility",I=>{R.setCommentsOpen(I instanceof CustomEvent&&I.detail===true);}),cd(e,r,o.ribbonHandlers.nav.getCustomization?.()),a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-qat-row"),a.hidden=true,r.appendChild(a);}let p=o.showToolbar?ud(e,()=>o.onOpenSignatures?.()):null;p&&r.appendChild(p.el);let d=o.showToolbar?Go(e,t,()=>o.onEnableEditing()):null;d&&r.appendChild(d.el);let u=o.showToolbar?Wl(e,t,()=>o.onEditAnywayFromReadOnly(),()=>o.onDismissReadOnlyBanner(),R=>o.onSubmitReadOnlyPassword(R),()=>o.onCancelReadOnlyPasswordPrompt()):null;u&&r.appendChild(u.el);let m=Wt(e,t,()=>o.onEnableExternalContent(),()=>o.onCloseExternalContentBar());r.appendChild(m.anchor);let g=null,x=o.showToolbar?Bo(e,t,{openMenu:()=>g?.toggle("menu"),undo:o.ribbonHandlers.primary.undo,redo:o.ribbonHandlers.primary.redo,save:o.ribbonHandlers.file.save,present:o.ribbonHandlers.slideShow.startFromCurrent},o.hiddenActions):null;x&&(x.setEditState({editable:o.editable,canUndo:false,canRedo:false}),r.appendChild(x.el));let f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-body");f.dataset.pptxChrome="body",r.appendChild(f);let h=ko(e,t,o.onSelectSlide);r.appendChild(h.el);let v=Jo(e,t);r.appendChild(v.el);let S=Fo(e,t);f.appendChild(S.el);let y=null;o.showThumbnails&&(y=Dt(e,t,o.onSelectSlide,()=>o.ribbonHandlers.edit.addSlide(),o.thumbnailMenu),f.appendChild(y.el),Uo(y.el,n,"slidesPane"));let b=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-viewport");b.setAttribute("data-pptx-touch-press","menu"),b.setAttribute("data-pptx-viewport",""),f.appendChild(b);let C=null;o.showInspector&&(C=Xt(e,t,o.inspectorHandlers),C.setEditable(o.editable),f.appendChild(C.el),Uo(C.el,n,"inspector",{close:o.closeInspector}));let E=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-stage-wrap");b.appendChild(E);let w=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-empty");w.textContent=t("pptx.statusBar.noSlides"),w.hidden=true,b.appendChild(w);let T=zo(e,t,o.onToggleNotes,o.onCommitNotes);r.appendChild(T.el),o.showNotes===false?T.el.style.display="none":Uo(T.el,n,"notes");let A=o.showToolbar&&o.showStatusBar!==false?xd(e,t,{toggleNotes:o.ribbonHandlers.nav.toggleNotes,normalView:o.ribbonHandlers.nav.normalView,openSlideSorter:o.ribbonHandlers.nav.openSlideSorter,togglePresentation:o.ribbonHandlers.nav.togglePresentation,zoomIn:o.ribbonHandlers.nav.zoomIn,zoomOut:o.ribbonHandlers.nav.zoomOut,zoomToFit:o.ribbonHandlers.nav.zoomToFit},o.hiddenActions):null;if(A){r.appendChild(A.el);let R=n.mount("statusBar",r);R&&(A.el.style.display="none",R.el.classList.add("pptxv-statusbar"),A.el.after(R.el));}g=o.showToolbar?Vo(e,t,o.ribbonHandlers,o.onSelectSlide,C?.el??null,o.hiddenActions,()=>s?.el.querySelector("pptx-ui-ribbon-insert")??null):null,g&&(g.setEditable(o.editable),r.appendChild(g.el));let P=_o(e,t,{previous:o.ribbonHandlers.nav.prev,next:o.ribbonHandlers.nav.next,exit:o.ribbonHandlers.nav.togglePresentation},o.hiddenActions);P.update(0,0),r.appendChild(P.el);let M=No(e,t,r,{previous:o.ribbonHandlers.nav.prev,next:o.ribbonHandlers.nav.next,end:o.ribbonHandlers.nav.togglePresentation,...o.presentationToolbarHandlers});r.appendChild(M.el);let k=o.showCompatibilityToasts===false?null:ts(e,t,R=>o.onDismissCompatToast(R),()=>o.onDismissAllCompatToasts()),D=()=>{};k&&(r.appendChild(k.el),D=pptx.observeElementHeight(T.el,R=>k.setBottomInset(R)));let H=md(e,t,R=>o.onDismissRunProgramNotice(R));r.appendChild(H.el);let F=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-overlay pptxv-loading"),L=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div");F.style.flexDirection="column",F.dataset.pptxLoadPreviewHost="",F.append(L),F.setAttribute("role","status"),F.setAttribute("aria-live","polite"),F.hidden=true,r.appendChild(F);let N=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-overlay pptxv-error");N.setAttribute("role","alert");let V=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-error-message");N.appendChild(V),N.hidden=true,r.appendChild(N);let O=pptx.observeEditorChromeState(r);return {root:r,ribbon:s,titleBar:i,inspector:C,accessibility:h,shortcuts:v,masterSidebar:S,thumbnails:y,viewport:b,stageWrap:E,notes:T,statusBar:A,mobileToolbar:x,mobileActionSheets:g,presentationTouchControls:P,presentationToolbar:M,regions:n,dispose(){D(),O();},setLoading(R,I){F.hidden=!R,L.textContent=I?t("pptx.viewer.loadingFonts",{loaded:I.loaded,total:I.total}):t("pptx.common.loading"),r.setAttribute("aria-busy",String(R)),A?.setFontProgress(I??null);},setError(R){N.hidden=R===null,V.textContent=R??"";},setEmpty(R){w.hidden=!R,E.hidden=R;},setPresenting(R){r.classList.toggle("pptxv-presenting",R),M.setPresenting(R);},setQuickAccessPosition(R){!i||!a||(R==="below"?(a.appendChild(i.getQuickAccessElement()),l=true,i.setQuickAccessDetached(true)):(l=false,i.dockQuickAccessElement(),a.hidden=true,i.setQuickAccessDetached(false)));},setProtectedView(R){d?.setActive(R);},setSignatures(R){p?.update(pptx.signatureStatusView(R,o.locale));},setReadOnlyRecommendation(R,I,B){u?.update(R,I,B);},setExternalContentBar(R){m.update(R);},setCompatToasts(R,I){k?.update(R,I);},setRunProgramNotices(R){H.update(R);}}}function Ld(e,t){let o=t.external,n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div",o?"":"pptxv-dropdown");o&&(n.style.display="contents");let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-dropdown-trigger");r.type="button",r.title=t.triggerLabel,r.setAttribute("aria-label",t.triggerLabel),r.setAttribute("aria-haspopup","listbox"),r.setAttribute("aria-expanded","false");let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-dropdown-text");i.textContent=t.triggerText,r.appendChild(i),r.appendChild(chunkLRW2J5GY_cjs.a(e,t.icon??"chevron-down")),o||n.appendChild(r);let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-dropdown-menu");s.setAttribute("role","listbox"),s.setAttribute("aria-label",t.triggerLabel),s.hidden=true,n.appendChild(s);let a=false,l,p=new Map,d=null,u=h=>{a=h,s.hidden=!h,r.setAttribute("aria-expanded",String(h)),r.classList.toggle("is-active",h),o?.onOpenChange?.(h),h?(d?.destroy(),d=Zo(s,o?.anchor()??r)):(d?.destroy(),d=null);},m=()=>{for(let[h,v]of p){let S=l!==void 0&&v===l;h.classList.toggle("is-selected",S),h.setAttribute("aria-selected",String(S));}},g=null,x=h=>JSON.stringify(h.map(v=>[v.label,String(v.value),v.groupLabel??"",v.hint??"",v.style?Object.entries(v.style):0])),f=h=>{s.replaceChildren(),p.clear();for(let v of h){if(v.groupLabel){let y=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-dropdown-group");y.setAttribute("role","presentation"),y.textContent=v.groupLabel,s.appendChild(y);}let S=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-dropdown-item");if(S.type="button",S.setAttribute("role","option"),S.setAttribute("aria-selected","false"),S.textContent=v.label,v.hint){let y=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-dropdown-item-hint");y.textContent=v.hint,S.appendChild(y);}v.style&&Object.assign(S.style,v.style),S.addEventListener("click",()=>{u(false),t.onSelect(v.value);}),s.appendChild(S),p.set(S,v.value);}m();};return f(t.items),r.addEventListener("click",h=>{h.stopPropagation(),u(!a);}),e.addEventListener("pointerdown",h=>{let v=o?o.anchor()??n:n;a&&!v.contains(h.target)&&u(false);}),{el:n,toggle:()=>u(!a),setDisabled(h){r.disabled=h,h&&u(false);},setTriggerText(h){i.textContent=h;},setSelected(h){l=h,m();},setItems(h){let v=x(h);v!==g&&(g=v,f(h),m());},close:()=>u(false)}}async function yt(e,t={}){let{default:o}=await import('html2canvas-pro'),n=t.onclone;return o(e,{...t,ignoreElements:pptx.html2canvasCaptureScope(e,t.ignoreElements),onclone:async(r,i)=>{await pptx.prepareHtml2CanvasClone(e,r,i),typeof n=="function"&&n(r,i);}})}var Od=new WeakMap;function rn(e){let t=Od.get(e);return t||(t=pptx.createFormatPaneController({showPane:()=>e.set({inspectorOpen:true})}),Od.set(e,t)),t}function jr(e,t){return pptx.findCanvasElementNode(e,t)}function Hd(e,t){jr(e,t)?.dispatchEvent(new MouseEvent("dblclick",{bubbles:true,cancelable:true}));}function Fd(e){return (t,o)=>yt(e,{scale:o.width/(t.width||1),x:t.x,y:t.y,width:t.width,height:t.height,useCORS:true,allowTaint:true,backgroundColor:null,logging:false})}function Vd(e,t,o){let n=jr(e,o);if(!n)return;let r=n.getBoundingClientRect(),i=r.width||n.offsetWidth,s=r.height||n.offsetHeight,a=Y(t.get(),o);pptx.saveElementAsPicture(n,i,s,e,pptx.elementPictureFilename(a?.name,"Picture"),{scale:2,html2canvasFallback:Fd(n)});}async function an(e,t,o){let n=jr(e,t);return n?pptx.buildRasterPictureElement(o,await Yr(e,n)):null}function Yr(e,t){let o=t.getBoundingClientRect(),n=o.width||t.offsetWidth,r=o.height||t.offsetHeight;return pptx.rasterizeElementToDataUrl(t,n,r,e,{scale:2,html2canvasFallback:Fd(t)})}function sn(e,t,o){rn(t).requestFormatPane(pptx.formatSectionForAnchor(o),{focus:true});}function po(e){let t=e instanceof Element?e.closest("td"):null;if(!t||t.dataset.rowIndex===void 0||t.dataset.cellIndex===void 0)return null;let o={row:Number(t.dataset.rowIndex),column:Number(t.dataset.cellIndex)};return Number.isFinite(o.row)&&Number.isFinite(o.column)?o:null}function ln(e,t,o){if(t?.type!=="table"||!t.tableData)return null;let n=po(o)??e.selectedTableCell;if(!n)return null;let r=t.tableData.rows[n.row]?.cells[n.column];return {cell:n,context:{hasMultiCellSelection:pptx.hasMultipleSelectedTableCells(e.selectedTableCells.map(({row:i,column:s})=>({row:i,col:s})),t.tableData),isMergedCell:(r?.gridSpan??1)>1||(r?.rowSpan??1)>1}}}function Bd(e,t,o){e.mergeTableCells([t,o==="right"?{row:t.row,column:t.column+1}:{row:t.row+1,column:t.column}]);}function pn(e,t,o){let n=t.getEditActions(),r=o?.cell??null,i=pptx.mergeOperationForCommand(e);if(i)return n.mergeShapes(i);switch(e){case "copy":return n.copy();case "cut":return n.cut();case "paste":return n.paste();case "duplicate":return n.duplicateSelected();case "delete":return n.deleteSelected();case "bring-forward":return n.bringForward();case "send-backward":return n.sendBackward();case "bring-front":return n.bringToFront();case "send-back":return n.sendToBack();case "group":return n.groupSelected();case "ungroup":return n.ungroupSelected();case "crop":return n.enterCropMode();case "comment":return t.openComments();case "hyperlink":return t.openHyperlink();case "ai-ask":return t.getAi()?.askAboutSelection();case "ai-fix":return BP(t);case "table-insert-row-above":return r?n.mutateTableStructure(r,"insertRowAbove"):void 0;case "table-insert-row-below":return r?n.mutateTableStructure(r,"insertRowBelow"):void 0;case "table-delete-row":return r?n.mutateTableStructure(r,"deleteRow"):void 0;case "table-insert-col-left":return r?n.mutateTableStructure(r,"insertColumnLeft"):void 0;case "table-insert-col-right":return r?n.mutateTableStructure(r,"insertColumnRight"):void 0;case "table-delete-col":return r?n.mutateTableStructure(r,"deleteColumn"):void 0;case "table-merge-selected":return n.mergeTableCells(t.store.get().selectedTableCells);case "table-merge-right":return r?Bd(n,r,"right"):void 0;case "table-merge-down":return r?Bd(n,r,"down"):void 0;case "table-split":return r?n.splitTableCell(r):void 0;case "edit-text":return Zr(t,s=>Hd(t.doc,s));case "edit-points":return Zr(t,s=>{t.startEditPoints?.(s);});case "save-as-picture":return Zr(t,s=>Vd(t.doc,t.store,s));case "edit-alt-text":return sn(t.doc,t.store,pptx.contextMenuInspectorAnchor("edit-alt-text"));case "size-and-position":return sn(t.doc,t.store,pptx.contextMenuInspectorAnchor("size-and-position"));case "format-shape":return sn(t.doc,t.store,pptx.contextMenuInspectorAnchor("format-shape"));case "format-chart-element":return n.openChartFormatPane()}}function Zr(e,t){let o=e.store.get().selectedElementId;o&&t(o);}function BP(e){let t=e.store.get(),o=t.slides[t.currentSlide]?.elements.find(({id:n})=>n===t.selectedElementId)??null;e.getAi()?.fixElement(o,t.currentSlide);}function dn(e){let{doc:t,store:o,viewport:n}=e,r=null,i=()=>{r?.close(),r=null;},s=(l,p,d,u)=>{let m=e.getTranslator();r=Ne({doc:t,parent:n.closest(".pptxv")??t.body,state:{x:d,y:u,label:m("pptx.contextMenu.ariaLabel"),markers:["data-pptx-context-menu"],items:pptx.contextMenuViewItems(l,m)},onRequest:g=>{let x=l.find(f=>f.id===g);if(i(),!!x){if("host"in x){x.onSelect();return}pn(x.id,e,p);}},onClose:i});},a=l=>{let p=o.get(),d=e.getCustomization?.()??pptx.EMPTY_RESOLVED_CUSTOMIZATION;if(!p.editable||p.presenting||!d.elementMenuEnabled)return;let u=pptx.resolveContextMenuElementId(pptx.resolveTopLevelElementId(l.target,e.getStageRoot()),l.target,p.selectedElementId);if(!u||!pptx.isElementIdInteractive(u,p.editTemplateMode))return;l.preventDefault(),i(),p.selectedElementIds.includes(u)||e.selectElement(u);let m=po(l.target);m&&!o.get().selectedTableCells.some(({row:b,column:C})=>b===m.row&&C===m.column)&&o.set({selectedTableCell:m,selectedTableCells:[m]});let g=Y(o.get(),u)??null,x=g?.type==="chart"?(0, chunkXCLRGHGD_cjs.a.pptxChartEngine)():void 0,f=g&&x?x.chartFormatTargetFromEvent(l,l.target instanceof Element?l.target.closest("[data-element-id]"):null,g):null;f&&o.set({chartFormat:{elementId:u,target:f}});let h=o.get(),v=Y(h,u)??null,S=ln(h,v,l.target),y=pptx.customizeContextMenuEntries(pptx.buildContextMenuEntries({elementType:v?.type??null,table:S?.context??null,hasMultiSelection:h.selectedElementIds.length>1,selectionGroupable:h.selectedElementIds.every(b=>pptx.canInteractWithElement(Y(h,b)??null,"group")),aiEnabled:e.getAi()!==null,hasClipboard:h.clipboardPayload!==null,editPoints:e.startEditPoints?pptx.resolveEditPointsAvailability(v):void 0,canMergeShapes:pptx.canMergeShapes(h.selectedElementIds.map(b=>Y(h,b))),canCrop:pptx.canCropElement(v),chartFormatTarget:f}),d,{slideIndex:h.currentSlide,elementIds:[...h.selectedElementIds]});y.length>0&&s(y,S,l.clientX,l.clientY);};return n.addEventListener("contextmenu",a),{destroy(){n.removeEventListener("contextmenu",a),i();}}}function cn(e){let{doc:t,store:o,root:n}=e,r=null,i=()=>{r?.close(),r=null;},s=p=>{switch(p){case "next":e.next();break;case "previous":e.prev();break;case "seeAllSlides":e.showAllSlides();break;case "presenterView":e.togglePresenterView();break;case "pointerArrow":e.setPointerTool("none");break;case "pointerPen":e.setPointerTool("pen");break;case "pointerHighlighter":e.setPointerTool("highlighter");break;case "pointerLaser":e.setPointerTool("laser");break;case "eraseInk":e.eraseAnnotations();break;case "blankBlack":e.toggleBlank("black");break;case "blankWhite":e.toggleBlank("white");break;case "endShow":e.exitPresentation();break}},a=(p,d)=>{let u=e.getTranslator(),m=pptx.getPresentationContextMenuSections({seeAllSlides:true,presenterView:true,pointerTools:true,eraseInk:true,blankBlack:true,blankWhite:true});r=Ne({doc:t,parent:n,state:{x:p,y:d,label:u("pptx.presentation.menuLabel"),markers:["data-pptx-presentation-menu"],zIndex:pptx.CONTEXT_MENU_PRESENTATION_LAYER,items:pptx.presentationViewItems(m,u)},onRequest:g=>{i(),s(g);},onClose:i});},l=p=>{o.get().presenting&&(p.preventDefault(),i(),e.shouldShow()&&a(p.clientX,p.clientY));};return n.addEventListener("contextmenu",l),{destroy(){n.removeEventListener("contextmenu",l),i();}}}function mn(e,t){let o=pptx.createPresentationKeyBuffer(),n=s=>{let a=t.isSlideShowStartEnabled?.()===false?null:pptx.mapSlideShowStartKey(s,{isPresenting:t.isPresenting?.()??false});if(a){s.preventDefault(),a==="fromBeginning"?t.startFromBeginning?.():t.startFromCurrent?.();return}if(!pptx.isEditorTextInputTarget(s.target)&&!pptx.isKeyOwnedByControl(s)){if(t.isPresenting?.()){iA(s,t,o);return}if(!(s.key===" "&&s.defaultPrevented)&&!(t.hasEditorSelection?.()===true&&/^Arrow(?:Up|Down|Left|Right)$/u.test(s.key))){switch(s.key){case "ArrowRight":case "ArrowDown":case "PageDown":case " ":t.next();break;case "ArrowLeft":case "ArrowUp":case "PageUp":t.prev();break;case "Home":t.first();break;case "End":t.last();break;case "Escape":t.escape();return;default:return}s.preventDefault();}}},r=pptx.createWheelStepBuffer(),i=s=>{if(!t.isPresenting?.()||!pptx.acceptsPresentationInput())return;let a=pptx.mapPresentationWheel(s,r);a.intent==="next-slide"?(s.preventDefault(),t.next()):a.intent==="previous-slide"&&(s.preventDefault(),t.prev());};return e.addEventListener("keydown",n),e.addEventListener("wheel",i,{passive:false}),()=>{e.removeEventListener("keydown",n),e.removeEventListener("wheel",i);}}function iA(e,t,o){if(!pptx.acceptsPresentationInput())return;let n=pptx.mapPresentationKey(e,o);if(n.action!=="none")switch(e.preventDefault(),n.action){case "next":t.next();return;case "previous":t.prev();return;case "first":t.first();return;case "last":t.last();return;case "goto":{let r=n.slideNumber-1,i=t.getSlideCount?.()??0;r>=0&&r<i&&t.goToSlide?.(r);return}case "end":t.escape();return;case "pointerTool":t.setPointerTool?.(n.tool==="arrow"?"none":n.tool);return;case "eraseAnnotations":t.eraseAnnotations?.();return;case "toggleInkMarkup":t.toggleInkMarkup?.();return;case "toggleBlackScreen":t.toggleBlank?.("black");return;case "toggleWhiteScreen":t.toggleBlank?.("white");return;case "toggleSubtitles":t.toggleSubtitles?.();break;case "toggleChrome":t.toggleChrome?.();break;case "showAllSlides":t.showAllSlides?.();break;}}function un(e,t){let o=pptx.createTouchGestureRecognizer({getScale:t.getScale,minScale:pptx.MIN_ZOOM_SCALE,maxScale:pptx.MAX_ZOOM_SCALE,callbacks:{onPinchZoom:t.onPinchZoom,onSwipe:a=>{t.isSwipeEnabled()&&(a===-1?t.onNext():t.onPrevious());}}}),n=a=>o.onTouchStart(a),r=a=>o.onTouchMove(a),i=a=>o.onTouchEnd(a),s=()=>o.onTouchCancel();return e.addEventListener("touchstart",n,{passive:false,capture:true}),e.addEventListener("touchmove",r,{passive:false,capture:true}),e.addEventListener("touchend",i,{passive:true,capture:true}),e.addEventListener("touchcancel",s,{passive:true,capture:true}),()=>{e.removeEventListener("touchstart",n,true),e.removeEventListener("touchmove",r,true),e.removeEventListener("touchend",i,true),e.removeEventListener("touchcancel",s,true),o.cancel();}}function xn(e,t){let o=e.ownerDocument,n=typeof e.requestFullscreen=="function",r=false,i=()=>n?o.fullscreenElement===e:r,s=()=>{t(i());};return n&&o.addEventListener("fullscreenchange",s),{async enter(){if(!i()){if(n)try{await e.requestFullscreen(),e.focus();return}catch{}r=true,t(true),e.focus();}},async exit(){if(n&&o.fullscreenElement===e){await o.exitFullscreen();return}r&&(r=false,t(false));},isActive:i,dispose(){n&&o.removeEventListener("fullscreenchange",s);}}}var uA=new Set(["activeSlideIndex","onSelectSlide","onAddSlide","onAddSlideAfter","onDuplicateSlides","onDeleteSlides","onHideSlides","onOpenLayoutGallery","onAddSection","onRenameSection","onDeleteSection","onMoveSectionUp","onMoveSectionDown","onToggleSection"]);function co(e,t){let o=e.ownerDocument,n={...t},r=false,i,s,a=()=>n.t??(i??=chunkQWQOQXPP_cjs.b()),l=()=>n.registry??(s??=(0, chunkXCLRGHGD_cjs.a.createLazyChartRegistry)()),p=pptx.buildSlidesPaneFieldContext({}),d=b=>n.onSelectSlide(b),u=pptx.createElementRenderFailures(),m=(b,C)=>{let E=pptx.visibleTemplateElements(b,n.templateElementsBySlideId?.[b.id]??[]);return (0, chunkXCLRGHGD_cjs.a.renderSlideStage)({document:o,slide:E.length?{...b,elements:[...E,...b.elements]}:b,linkedContent:n.linkedContent,canvasSize:n.canvasSize,mediaDataUrls:n.mediaDataUrls??new Map,colorScheme:n.colorScheme,fontScheme:n.fontScheme,formatScheme:n.formatScheme,tableStyleMap:n.tableStyleMap,fieldContext:pptx.deriveSlideFieldContext(p,b),registry:l(),t:a(),scale:C,slides:n.slides,currentSlideIndex:n.activeSlideIndex,exposeElementIds:false,onElementRenderError:n.onElementRenderError,elementRenderFailures:u})},g={addSlideAfter:b=>n.onAddSlideAfter?.(b),duplicateSlides:b=>n.onDuplicateSlides?.(b),deleteSlides:b=>n.onDeleteSlides?.(b),toggleHideSlides:b=>n.onHideSlides?.(b),openLayout:(b,C,E)=>pptx.openSlidesPaneLayoutGallery({slideIndex:b,x:C,y:E},d,n.onOpenLayoutGallery),addSection:(b,C)=>n.onAddSection?.(b,C)},x={toggle:b=>n.onToggleSection?.(b),rename:(b,C)=>n.onRenameSection?.(b,C),delete:b=>n.onDeleteSection?.(b),move:(b,C)=>C==="up"?n.onMoveSectionUp?.(b):n.onMoveSectionDown?.(b),addAfter:b=>n.onAddSection?.(a()("pptx.sections.defaultName"),b)},f=null,h=null,v=()=>{let b=n.canEdit===true,C=a();if(f&&h?.canEdit===b&&h.t===C)return f;let E=Dt(o,C,d,()=>n.onAddSlide?.(),b?g:void 0);return f?(f.destroy(),f.el.replaceWith(E.el)):e.appendChild(E.el),f=E,h={canEdit:b,t:C},E},S=()=>{let b=v();p=pptx.buildSlidesPaneFieldContext({headerFooter:n.headerFooter,customProperties:n.customProperties,firstSlideNumber:n.firstSlideNumber,locale:n.locale});let C=n.canEdit===true;b.setAddSlideVisible(C&&!!n.onAddSlide),b.setActive(n.activeSlideIndex),b.render([...n.slides],n.canvasSize,m,n.sections??[],C?x:void 0);};S();let y=f.el;return {get el(){return y=f?.el??y,y},update(b){if(r)return;let C=n;n={...n,...b};let E=Object.keys(b).filter(w=>C[w]!==n[w]);if(E.some(w=>!uA.has(w))){S();return}E.includes("onAddSlide")&&f?.setAddSlideVisible(n.canEdit===true&&!!n.onAddSlide),E.includes("activeSlideIndex")&&f?.setActive(n.activeSlideIndex);},destroy(){r||(r=true,f?.destroy(),f?.el.remove(),f=null);}}}function Qr(e){let{document:t,slide:o}=e,n={width:Math.max(1,e.canvasSize.width),height:Math.max(1,e.canvasSize.height)},r=pptx.slideThumbnailLayout(n.width,n.height,e.previewWidth??pptx.EDITOR_THUMBNAIL_WIDTH),i=pptx.buildSlidesPaneFieldContext({headerFooter:e.headerFooter,customProperties:e.customProperties,firstSlideNumber:e.firstSlideNumber,locale:e.locale}),s=e.t??chunkQWQOQXPP_cjs.b(),a=e.slides?.indexOf(o)??-1,l=(0, chunkXCLRGHGD_cjs.a.renderSlideStage)({document:t,slide:{...o,elements:pptx.buildPreviewElements(o,e.templateElements)},linkedContent:e.linkedContent,canvasSize:n,mediaDataUrls:e.mediaDataUrls??new Map,colorScheme:e.colorScheme,fontScheme:e.fontScheme,formatScheme:e.formatScheme,tableStyleMap:e.tableStyleMap,fieldContext:pptx.deriveSlideFieldContext(i,o),registry:e.registry??(0, chunkXCLRGHGD_cjs.a.createLazyChartRegistry)(),t:s,scale:r.scale,slides:e.slides,currentSlideIndex:a>=0?a:void 0,exposeElementIds:false,onElementRenderError:e.onElementRenderError});l.inert=true;let p=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"div","pptxv-slide-thumbnail",{position:"relative",width:"100%",height:`${r.height}px`,overflow:"hidden"});p.appendChild(l);let d=pptx.slideThumbnailTransitionBadge(o,s);if(d){let u=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"div",void 0,pptx.slideThumbnailTransitionBadgeStyle(r));u.dataset.pptxThumbnailTransition="",u.title=d.title,u.textContent=d.label,p.appendChild(u);}return p}var Me=pptx.RULER_THICKNESS,Jr=pptx.RULER_FONT_SIZE;function gn(e,t){let o=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-ruler-corner");o.setAttribute("aria-hidden","true");let n=(0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"svg",{class:"pptxv-ruler pptxv-ruler-h"});n.setAttribute("data-pptx-ruler","h"),n.setAttribute("role","presentation");let r=(0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"svg",{class:"pptxv-ruler pptxv-ruler-v"});r.setAttribute("data-pptx-ruler","v"),r.setAttribute("role","presentation");let i=false,s=1,a={width:0,height:0},l=null,p=(m,g)=>{i&&(g.stopPropagation(),g.preventDefault(),g.currentTarget?.setPointerCapture?.(g.pointerId),l=m);},d=(m,g)=>{let x=l;l=null;let f=g.currentTarget;if(x!==m||!i||!f)return;try{f.releasePointerCapture?.(g.pointerId);}catch{}let h=f.getBoundingClientRect(),v=m==="h"?g.clientY-h.top:g.clientX-h.left,S=pptx.rulerDragToGuidePosition(v,s,m==="h"?a.height:a.width);S!==null&&t(m,S);};n.addEventListener("pointerdown",m=>p("h",m)),n.addEventListener("pointerup",m=>d("h",m)),r.addEventListener("pointerdown",m=>p("v",m)),r.addEventListener("pointerup",m=>d("v",m));let u=(m,g,x,f)=>{let h=x*f.scale,v=g==="h";(0, chunkXCLRGHGD_cjs.a.setSvgAttrs)(m,{width:v?h:Me,height:v?Me:h}),m.replaceChildren(),m.appendChild((0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"rect",{class:"pptxv-ruler-bg",width:v?h:Me,height:v?Me:h}));let S=f.selection;if(S){let y=(v?S.x:S.y)*f.scale,b=Math.max((v?S.width:S.height)*f.scale,1);m.appendChild((0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"rect",{class:"pptxv-ruler-highlight",x:v?y:0,y:v?0:y,width:v?b:Me,height:v?Me:b}));}for(let y of pptx.generateTicks(x,f.scale,f.unit)){let b=Me-Me*(y.isMajor?.6:.3);if(m.appendChild((0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"line",{class:"pptxv-ruler-tick",x1:v?y.position:Me,y1:v?Me:y.position,x2:v?y.position:b,y2:v?b:y.position,"stroke-width":y.isMajor?1:.5})),!y.label)continue;let C=(0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"text",{class:"pptxv-ruler-label",x:v?y.position+2:2,y:v?Jr+1:y.position+Jr+2,"font-size":Jr});C.textContent=y.label,m.appendChild(C);}m.appendChild((0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"line",{class:"pptxv-ruler-edge",x1:v?0:Me-.5,y1:v?Me-.5:0,x2:v?h:Me-.5,y2:v?Me-.5:h}));};return {mount(m){o.parentNode!==m&&m.append(o,n,r);},update(m){i=m.draggable,s=m.scale,a=m.canvasSize,o.hidden=!m.visible,n.style.display=m.visible?"":"none",r.style.display=m.visible?"":"none",n.classList.toggle("is-draggable",m.draggable),r.classList.toggle("is-draggable",m.draggable),m.visible&&(u(n,"h",m.canvasSize.width,m),u(r,"v",m.canvasSize.height,m));},destroy(){o.remove(),n.remove(),r.remove();}}}function NA(e){let t={presentFromStart:()=>e.startPresentationFromBeginning(),print:()=>{e.print();},exportPdf:()=>{e.exportPdf();},newSlide:()=>e.getEditActions().addSlide(),spellCheck:()=>e.getEditActions().toggleSpellCheck(),zoomIn:()=>e.zoomIn(),zoomOut:()=>e.zoomOut()};return o=>t[o]?.()}function ei(e){let{doc:t,container:o,t:n,options:r,store:i,renderer:s}=e,a=()=>e.getCustomization?.()??pptx.EMPTY_RESOLVED_CUSTOMIZATION,l=pptx.resolveViewerRootOptions(r),p=e.regions??Qt(e.getRegionSupport?.()),d=nn(t,n,{regions:p,closeInspector:()=>i.set({inspectorOpen:false}),...Ua(a()),showToolbar:l.showToolbar,showThumbnails:l.showThumbnails,showCompatibilityToasts:l.showCompatibilityToasts,showFormatToolbar:r.showFormatToolbar??true,showInspector:r.showInspector??true,editable:(r.editable??false)&&!r.readOnly&&pptx.isEditingAllowed(a()),hiddenActions:r.hiddenActions,titleBar:{fileName:e.getFileName?e.getFileName():r.fileName,autosaveEnabled:e.isAutosaveSwitchOn?.()??r.autosave!==false,autosaveToggleAvailable:e.isAutosaveToggleAvailable?.()??r.autosave!==false,onToggleAutosave:()=>e.toggleAutosave(),save:()=>e.save(),undo:()=>e.undo(),redo:()=>e.redo(),runCommand:G=>es(G,{edit:()=>e.getEditActions(),ribbon:()=>d.ribbon,zoomToFit:()=>e.zoomToFit(),openSlideSorter:()=>e.openSlideSorter(),openAccessibility:()=>e.openAccessibility(),openHyperlink:()=>e.openHyperlink(),startPresentationFromBeginning:()=>e.startPresentationFromBeginning(),togglePresenterView:e.togglePresenterView?()=>e.togglePresenterView?.():void 0}),findInSlides:()=>d.ribbon?.toggleFindReplace(),hiddenActions:r.hiddenActions,quickAccess:{getState:()=>qa(e.getQuickAccessOptions(),a()),run:NA(e),screenTip:G=>e.quickAccessScreenTip(G)}},accountAuth:r.accountAuth,presentationToolbarHandlers:{setTool:G=>e.setPresentationPointerTool?.(G),setColor:G=>e.setPresentationPointerColor?.(G),toggleBlackboard:()=>e.togglePresentationBlackboard?.(),clearAnnotations:()=>e.erasePresentationAnnotations?.(),togglePresenterView:()=>e.togglePresenterView?.()},onEnableEditing:()=>e.enableEditingFromProtectedView(),onEditAnywayFromReadOnly:()=>e.editAnywayFromReadOnlyRecommendation(),onDismissReadOnlyBanner:()=>e.dismissReadOnlyBanner(),onSubmitReadOnlyPassword:G=>e.submitReadOnlyPassword(G),onCancelReadOnlyPasswordPrompt:()=>e.cancelReadOnlyPasswordPrompt(),onEnableExternalContent:()=>e.enableExternalContent(),onCloseExternalContentBar:()=>e.closeExternalContentBar(),onDismissCompatToast:G=>e.dismissCompatToast(G),onDismissAllCompatToasts:()=>e.dismissAllCompatToasts(),onDismissRunProgramNotice:G=>e.dismissRunProgramNotice(G),locale:e.locale,onOpenSignatures:()=>e.openDigitalSignatures(),thumbnailMenu:{store:i,getEditActions:()=>e.getEditActions(),addSlideAfter:G=>e.addSlide(G),duplicateSlides:G=>e.duplicateSlides(G),deleteSlides:G=>e.deleteSlides(G),toggleHideSlides:G=>e.toggleHideSlides(G)},...Na({...e,viewZoom:{getPercent:()=>s.zoomPercent(),setPercent:G=>e.setZoom(G/100*s.fitScale()),fit:()=>e.zoomToFit()},getRegionSet:()=>p,getGraphicTarget:()=>{let{slides:G,sections:X,currentSlide:me,canvasSize:ee,colorScheme:ce}=i.get();return {slides:G,sections:X,slideIndex:me,canvasSize:ee,themeColors:pptx.templateSchemeFromTheme(ce),insert:pe=>e.getEditActions().insertElement(pe),importSlides:e.importSlides,commitSlides:e.commitSlides,insertSummary:pe=>{e.getEditActions().sections.commitSummaryZoom(pe),e.goToSlide(pe.slideIndex);}}},formatPane:rn(i)})});p.sweep();let u=Pt(d.root,e.initialTheme??r.theme,[]);o.appendChild(d.root),d.statusBar?.setNotesExpanded(i.get().notesExpanded),d.statusBar?.setDirty(i.get().dirty),d.mobileActionSheets?.setNotesExpanded(i.get().notesExpanded),d.titleBar?.setDirty(i.get().dirty),d.setProtectedView(i.get().protectedView),d.setSignatures(i.get().signatures),d.setExternalContentBar(e.externalContentBarInChrome()),d.setReadOnlyRecommendation(i.get().readOnlyRecommendation,i.get().readOnlyBannerDismissed,{promptOpen:i.get().readOnlyPasswordPromptOpen,error:i.get().readOnlyPasswordError,checking:i.get().readOnlyCheckingPassword}),d.setCompatToasts(i.get().compatToasts,i.get().inspectorOpen?pptx.INSPECTOR_PANEL_DEFAULT_WIDTH:0),d.setRunProgramNotices(i.get().runProgramNotices);let m=mn(d.root,{next:e.next,prev:e.prev,first:e.goToFirstSlide,last:e.goToLastSlide,escape:e.exitPresentation,isPresenting:()=>i.get().presenting,hasEditorSelection:()=>{let G=i.get();return G.editable&&G.selectedElementId!==null},goToSlide:e.goToSlide,getSlideCount:()=>i.get().slides.length,setPointerTool:e.setPresentationPointerTool,eraseAnnotations:e.erasePresentationAnnotations,toggleInkMarkup:e.togglePresentationInkMarkup,toggleBlank:e.togglePresentationBlank,toggleSubtitles:e.toggleSubtitles,toggleChrome:()=>d.presentationToolbar.toggleVisible(),showAllSlides:e.showPresentationAllSlides,startFromBeginning:()=>e.startPresentationFromBeginning(),startFromCurrent:()=>e.startPresentationFromCurrent(),isSlideShowStartEnabled:()=>pptx.isFeatureEnabled(a(),"presentMode")}),g=()=>{let{zoom:G}=i.get(),X=s.fitScale();return G==="fit"?1:X>Number.EPSILON?G/X:G},x=pptx.attachViewportNavigation(d.viewport,{getZoom:g,setZoom:G=>e.setZoom(G*s.fitScale()),dragPans:()=>{let G=i.get();return !G.editable&&!G.presenting&&!G.masterViewTarget},isActive:()=>!i.get().presenting}),f=i.subscribe((G,X)=>{G.slides[G.currentSlide]?.id!==X.slides[X.currentSlide]?.id&&pptx.resetViewportScroll(d.viewport);}),h=()=>{x(),f();},v=un(d.root,{getScale:g,onPinchZoom:G=>{i.get().presenting||e.setZoom(G*s.fitScale());},isSwipeEnabled:()=>{let G=i.get();return G.presenting||!G.editable},onNext:()=>{let G=i.get();nr({presenting:G.presenting,animationBuildsComplete:s.presentationPlayback.isComplete(),currentSlide:G.slides[G.currentSlide]})||e.next();},onPrevious:()=>e.prev()}),S=t.createElement("button");S.type="button",S.setAttribute("data-pptx-end-of-show",""),S.className="pptxv-presentation-end",Object.assign(S.style,{position:"absolute",inset:"0",zIndex:"90",display:"flex",alignItems:"flex-start",border:"0",padding:"0",background:"#000",textAlign:"left",cursor:"default"});let y=t.createElement("span");Object.assign(y.style,{padding:"12px 16px",color:"rgba(255,255,255,0.7)",fontSize:"12px"}),y.textContent=n("pptx.presentation.endOfSlideShow"),S.appendChild(y),S.addEventListener("click",G=>{G.stopPropagation(),e.next();});let b=()=>{let G=i.get(),X=G.presenting&&G.endOfShow;X&&S.parentElement!==d.root?d.root.appendChild(S):!X&&S.parentElement&&S.remove();},C=i.subscribe(b);b();let E=null,w=i.subscribe((G,X)=>{G.presenting&&G.currentSlide!==X.currentSlide&&(E=X.currentSlide),X.presenting&&!G.presenting&&(E=null);}),T=Ja(i,G=>e.goToSlide(G)),A=$a({goToSlide:G=>e.goToSlide(G),next:()=>e.next(),prev:()=>e.prev(),exitPresentation:()=>e.exitPresentation(),confirmExternalHyperlink:e.confirmExternalHyperlink,getStageRoot:()=>d.stageWrap,getPreviousPresentedSlide:()=>E,getCurrentSlide:()=>{let G=i.get();return G.slides[G.currentSlide]},customShowRunner:T,addRunProgramNotice:G=>e.addRunProgramNotice(G)}),P=G=>{let X=i.get();!X.presenting||!(G.target instanceof Element)||!G.target.closest(".pptxv-stage")||!Ya({target:G.target,presenting:X.presenting,animationBuildsComplete:s.presentationPlayback.isComplete(),currentSlide:X.slides[X.currentSlide],slideCount:X.slides.length,runner:A})||e.next();};d.root.addEventListener("click",P);let M=G=>{if(!(G.target instanceof Element))return;let X=G.target.closest("a.pptxv-link"),me=X?.getAttribute("href");if(!X||!me)return;G.preventDefault();let ee=e.confirmExternalHyperlink?.(me)??true;ee===true?pptx.safeOpenUrl(me):ee!==false&&ee.then(ce=>{ce&&pptx.safeOpenUrl(me);});};d.root.addEventListener("click",M);let k=pptx.attachViewerHyperlinks(d.root,{translate:e.t,getState:()=>{let G=i.get();return {slide:G.slides[G.currentSlide],slideCount:G.slides.length,currentSlideIndex:G.currentSlide,editable:G.editable,presenting:G.presenting}},goToSlide:e.goToSlide,onHyperlinkClick:e.options.onHyperlinkClick,confirmExternalHyperlink:e.confirmExternalHyperlink}),D=i.subscribe(G=>{d.root.toggleAttribute("data-pptx-read-only",!G.editable),G.presenting?d.root.setAttribute("data-pptx-touch-press","menu"):d.root.removeAttribute("data-pptx-touch-press");}),H=pptx.createDrawCanvasPort(()=>{let G=i.get();return {slides:G.slides,index:G.currentSlide,mode:G.presenting?"present":G.masterViewTarget?"master":"edit",canEdit:G.editable,editingTemplate:G.editTemplateMode}},()=>{let G=e.commitSlides;if(G)return (X,me)=>{G(X),i.set({selectedElementId:me,selectedElementIds:me?[me]:[]});}}),F=pptx.attachDrawCanvas(d.root,H),L=H.getSlide(),N=i.subscribe(()=>{let G=H.getSlide();G!==L&&(L=G,queueMicrotask(()=>pptx.notifyDrawCanvas(d.root)));}),V=pptx.installTouchPress(d.root),O=Xa({getState:()=>i.get(),subscribe:G=>i.subscribe(G),next:()=>e.next()}),R=Qa({getPresenting:()=>i.get().presenting,subscribe:G=>i.subscribe(G),root:d.root,cancelAutoAdvance:O.cancel,rearmAutoAdvance:O.rearm}),I=cn({doc:t,store:i,root:d.root,getTranslator:()=>e.t,shouldShow:()=>e.shouldShowPresentationContextMenu?.()??true,next:()=>e.next(),prev:()=>e.prev(),exitPresentation:()=>e.exitPresentation(),showAllSlides:()=>e.showPresentationAllSlides?.(),togglePresenterView:()=>e.togglePresenterView?.(),setPointerTool:G=>e.setPresentationPointerTool?.(G),eraseAnnotations:()=>e.erasePresentationAnnotations?.(),toggleBlank:G=>e.togglePresentationBlank?.(G)}),B=()=>{N(),F(),k(),D(),V(),d.root.removeEventListener("click",P),d.root.removeEventListener("click",M),O.detach(),R(),C(),w(),T.dispose(),S.remove(),I.destroy();},_={current:void 0},U=xn(d.root,G=>{if(!G&&i.get().presenting&&e.classifyPresentationExit?.()==="restore-show"){_.current?.enter();return}i.set({presenting:G});});_.current=U;let W=pptx.measureViewportClientSize(d.viewport),Z=()=>{let G=pptx.measureViewportClientSize(d.viewport);G.width===W.width&&G.height===W.height||(W=G,s.invalidateViewportSize(),i.get().zoom==="fit"&&s.renderStage());},Q=null,K=null,j,de=t.defaultView;if(de&&typeof ResizeObserver<"u"){let G=()=>{j??=de.requestAnimationFrame(()=>{j=void 0,Z();});};Q=new ResizeObserver(G),Q.observe(d.viewport),K=new ResizeObserver(G),K.observe(d.viewport,{box:"border-box"});}return {chrome:d,presentation:U,detachKeyboard:m,detachTouchGestures:v,detachViewportNavigation:h,detachPresentationClick:B,resizeObserver:Q,stopObservingViewport:()=>{j!==void 0&&de?.cancelAnimationFrame(j),Q?.disconnect(),K?.disconnect();},appliedThemeVars:u}}function ti(e,t,o={}){t(),e.detachKeyboard(),e.detachPresentationClick(),e.detachTouchGestures(),e.detachViewportNavigation(),e.stopObservingViewport(),e.presentation.dispose(),e.chrome.ribbon?.destroy(),e.chrome.dispose(),o.keepRegions?e.chrome.regions.park():e.chrome.regions.destroy(),(0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(e.chrome.root),e.chrome.root.remove();}function oi(e){return {doc:e.doc,container:e.container,t:e.t,locale:e.getLocale(),options:e.getChromeOptions(),getCustomization:()=>e.getResolvedCustomization(),getRegionSupport:()=>e.getRegionSupport(),regions:e.getChromeRegions(),store:e.store,renderer:e.renderer,initialTheme:e.currentTheme,prev:()=>e.prev(),next:()=>e.next(),setZoom:t=>e.setZoom(t),zoomIn:()=>e.zoomIn(),zoomOut:()=>e.zoomOut(),zoomToFit:()=>e.zoomToFit(),togglePresentation:()=>{e.lifecycle.presentation.isActive()?e.exitPresentation():e.enterPresentation();},returnToNormalView:()=>{e.store.get().presenting&&e.exitPresentation(),e.container.querySelector("[data-pptx-slide-sorter]")?.remove();},undo:()=>e.undo(),redo:()=>e.redo(),toggleAutosave:()=>e.toggleAutosave(),isAutosaveSwitchOn:()=>e.isAutosaveSwitchOn(),isAutosaveToggleAvailable:()=>e.isAutosaveToggleAvailable(),startPresentationFromBeginning:()=>{e.goToSlide(e.firstShowSlideIndex()),e.enterPresentation();},startPresentationFromCurrent:()=>{e.enterPresentation();},openPresenterView:()=>e.openPresenterView(),openBroadcast:()=>e.openBroadcast(),openShare:()=>e.openShare(),openAccessibility:()=>e.openAccessibility(),openSettings:t=>e.openSettings(t),subtitleOptionsStore:e.subtitleOptionsStore?()=>e.subtitleOptionsStore():void 0,openHeaderFooter:()=>e.openHeaderFooter(),openCompare:()=>e.openCompare(),openSetUpSlideShow:()=>e.openSetUpSlideShow(),toggleHideCurrentSlide:()=>e.toggleHideCurrentSlide(),startRehearsal:()=>e.startRehearsal(),toggleSubtitles:()=>e.toggleSubtitles(),openSelectionPane:()=>e.openSelectionPane(),openSlideSorter:()=>e.openSlideSorter(),openReadingView:()=>e.openReadingView(),openOutlineView:()=>e.openOutlineView(),openComments:t=>e.openComments(t),openHyperlink:()=>e.openHyperlink(),openCustomShows:()=>e.openCustomShows(),openDocumentProperties:()=>e.openDocumentProperties(),openFontEmbedding:()=>e.openFontEmbedding(),openDigitalSignatures:()=>e.openDigitalSignatures(),openPasswordProtection:()=>e.openPasswordProtection(),openVersionHistory:()=>e.openVersionHistory(),getChartFollowDataPoint:()=>e.getChartFollowDataPoint(),getRecentPresentationsCount:()=>e.getRecentPresentationsCount(),getStorage:()=>e.getStorage?.(),getTableStyleMap:()=>e.getTableStyleMap(),getThemeColorMap:()=>e.getThemeColorMap(),getSlides:()=>e.store.get().slides,getCurrentSlide:()=>e.store.get().currentSlide,toggleTemplateEditing:()=>e.toggleTemplateEditing(),toggleMasterNavigation:()=>e.toggleMasterNavigation(),toggleInspector:()=>e.store.set({inspectorOpen:!e.store.get().inspectorOpen}),getRibbonDisplay:()=>e.ribbonDisplay,selectElement:t=>e.selectElements([t]),clearSelection:()=>e.selectElements([]),readTransitionDraft:()=>{let t=e.store.get();return pptx.readRibbonTransitionDraft(t.slides[t.currentSlide])},readTransition:()=>{let t=e.store.get();return t.slides[t.currentSlide]?.transition},presentationProperties:()=>e.store.get().presentationProperties,save:()=>{e.downloadPptx();},downloadAs:t=>e.downloadAs(t),toggleNotes:()=>e.toggleNotes(),goToSlide:t=>e.goToSlide(t),addSlide:t=>e.addSlide(t),duplicateSlides:t=>e.duplicateSlides(t),deleteSlides:t=>e.deleteSlides(t),toggleHideSlides:t=>e.toggleHideSlides(t),goToFirstSlide:()=>e.goToFirstSlide(),goToLastSlide:()=>e.goToLastSlide(),firstShowSlideIndex:()=>e.firstShowSlideIndex(),exitPresentation:()=>{e.exitPresentation();},setPresentationPointerTool:t=>{let o=e.getPresenterSnapshot().pointer??{x:.5,y:.5,color:"#ef4444",tool:"none"};e.updatePresenterSnapshot({pointer:{...o,tool:o.tool===t?"none":t}});},setPresentationPointerColor:t=>{let o=e.getPresenterSnapshot().pointer??{x:.5,y:.5,tool:"none"};e.updatePresenterSnapshot({pointer:{...o,color:t}});},togglePresenterView:()=>e.togglePresenterView(),showPresentationAllSlides:()=>e.showPresentationAllSlides(),shouldShowPresentationContextMenu:()=>e.shouldShowPresentationContextMenu(),classifyPresentationExit:()=>e.classifyPresentationExit(),erasePresentationAnnotations:()=>e.clearPresentationAnnotations(),togglePresentationInkMarkup:()=>e.updatePresenterSnapshot({inkMarkupVisible:e.getPresenterSnapshot().inkMarkupVisible===false}),togglePresentationBlank:t=>e.updatePresenterSnapshot({blackout:e.getPresenterSnapshot().blackout===t?"none":t}),togglePresentationBlackboard:()=>{let t=e.getPresenterSnapshot(),o=t.pointer??{x:.5,y:.5,color:"#ef4444",tool:"none"},n=pptx.toggleBlackboard(t.blackout,o.tool);e.updatePresenterSnapshot({blackout:n.blackout,pointer:{...o,tool:n.tool}});},commitNotes:(t,o)=>e.editor.commitNotes(t,o),exportSlidePng:()=>e.exportSlidePng(),copySlideAsImage:()=>e.copySlideAsImage(),exportPdf:()=>e.exportPdfFromUi(),exportGif:()=>e.exportGif(),exportVideo:()=>e.exportVideo(),exportJson:()=>e.exportJson(),print:()=>Promise.resolve((e.openPrintDialog(),true)),openFile:()=>e.openFile(),openRecentFile:t=>e.openRecentFile(t),createPresentation:t=>e.createPresentation(t),getCloudFiles:()=>e.getCloudFiles?.(),getFileName:()=>e.getFileName?e.getFileName():e.options.fileName,importSlides:e.importSlides,getEditActions:()=>e.editor.getEditActions(),get commitSlides(){let t=e.editor;return t?.commitSlides?.bind(t)},getFindReplaceActions:()=>e.editor.getFindReplaceActions(),applyPresentationTheme:t=>e.applyPresentationTheme(t),setDrawTool:t=>e.editor.setDrawTool(t),setDrawColor:(t,o)=>e.editor.setDrawColor(t,o),setDrawWidth:t=>e.editor.setDrawWidth(t),armFreeformTool:t=>e.editor.armFreeformTool(t),getQuickAccessOptions:()=>e.getQuickAccessOptions(),quickAccessScreenTip:t=>e.quickAccessScreenTip(t),enableEditingFromProtectedView:()=>e.enableEditingFromProtectedView(),editAnywayFromReadOnlyRecommendation:()=>e.editAnywayFromReadOnlyRecommendation(),dismissReadOnlyBanner:()=>e.dismissReadOnlyBanner(),submitReadOnlyPassword:t=>e.submitReadOnlyPassword(t),cancelReadOnlyPasswordPrompt:()=>e.cancelReadOnlyPasswordPrompt(),enableExternalContent:()=>e.enableExternalContent(),closeExternalContentBar:()=>e.closeExternalContentBar(),externalContentBarInChrome:()=>e.externalContentBarInChrome(),dismissCompatToast:t=>e.dismissCompatToast(t),dismissAllCompatToasts:()=>e.dismissAllCompatToasts(),addRunProgramNotice:t=>e.addRunProgramNotice(t),dismissRunProgramNotice:t=>e.dismissRunProgramNotice(t),confirmExternalHyperlink:t=>e.confirmExternalHyperlink(t)}}function QA(e){return {slides:e.slides,width:e.canvasSize.width,height:e.canvasSize.height,sections:e.sections,presentationProperties:e.presentationProperties,headerFooter:e.headerFooter,coreProperties:e.coreProperties,appProperties:e.appProperties,customProperties:e.customProperties,customShows:e.customShows,embeddedFonts:e.embeddedFonts,slideMasters:e.slideMasters,themeOptions:e.themeOptions,notesMaster:e.notesMaster,handoutMaster:e.handoutMaster,hasMacros:e.hasMacros,tableStyleMap:e.tableStyleMap,tableStylesDefaultId:e.tableStylesDefaultId,tags:e.tagCollections,theme:e.colorScheme||e.fontScheme||e.themeName?{name:e.themeName,colorScheme:e.colorScheme,fontScheme:e.fontScheme}:void 0}}function fn(e){let t=false,o=()=>e.getFileName?e.getFileName():e.fileName,n={store:e.store,rasterizeSlide:e.rasterizeSlide,rasterizeSlideToRaster:e.rasterizeSlideToRaster,get baseName(){return pptx.resolveExportBaseName(o())},getTranslator:e.getTranslator,getIncludeHiddenSlides:e.getIncludeHiddenSlides,getPrintHighQuality:e.getPrintHighQuality},r,i,s=()=>(i??=import('./export-print-ISO5CTLW.cjs').then(g=>r=g,g=>{throw i=void 0,g}),i);async function a(g,x){if(t)return g;t=true;try{return await x()}finally{t=false;}}async function l(g){if(e.rasterizeSlideToRaster)return e.rasterizeSlideToRaster(g);let x=await e.rasterizeSlide(g);return {kind:"canvas",canvas:x,strategy:"html2canvas",width:x.width,height:x.height}}async function p(g){let x=e.store.get(),f=g??x.currentSlide;if(!(f<0||f>=x.slides.length))return a(void 0,async()=>{let h=await l(f);pptx.downloadDataUrl(await pptx.rasterResultToPngDataUrl(h),`${n.baseName}-slide-${f+1}.png`);})}async function d(g){let x=e.store.get(),f=g??x.currentSlide;if(!(f<0||f>=x.slides.length||!pptx.canCopyImageToClipboard()))return a(void 0,async()=>{await pptx.copyPngToClipboard(l(f).then(h=>pptx.rasterResultToPngBlob(h)));})}async function u(g={}){let x=e.store.get();if(x.slides.length===0)return;let{onProgress:f,signal:h}=g,v=e.getPdfExportSettings?.()??{mode:"vector",includeHiddenSlides:false},S={mode:e.mountSlide?g.mode??v.mode:"pictures",includeHiddenSlides:g.includeHiddenSlides??v.includeHiddenSlides};if(S.mode==="vector"&&e.mountSlide){let y=e.mountSlide;return a(void 0,async()=>{await pptx.runPdfExport({settings:S,vector:{document:e.doc??document,slides:x.slides,canvasSize:x.canvasSize,...x.slideSize?{slideSize:x.slideSize}:{},...g.from!==void 0?{from:g.from}:{},...g.to!==void 0?{to:g.to}:{},...g.slideIndexes?{slideIndexes:g.slideIndexes}:{},mountSlide:y,rasterScale:2*(e.getImageResolutionScale?.()??1),title:n.baseName,...h?{signal:h}:{},...f?{onProgress:f}:{}},hostFonts:e.getHostFonts?.(),pictures:()=>Promise.resolve(),save:b=>pptx.downloadBlob(b,`${n.baseName}.pdf`),onApproximated:b=>{g.onReport?.(b),e.onPdfExportReport?.(b);},...e.notify?{notify:e.notify}:{},...e.dismissNotice?{dismissNotice:e.dismissNotice}:{}});})}return a(void 0,async()=>{let{jsPDF:y}=await import('jspdf'),{width:b,height:C}=x.canvasSize,E=b>=C?"landscape":"portrait",w=new y({orientation:E,unit:"px",format:[b,C],compress:!0}),T=x.slides.length;for(let A=0;A<T;A++){if(h?.aborted)throw pptx.exportAbortError();if(f?.(A,T),A>0&&w.addPage([b,C],E),e.rasterizeSlideToTiles){let P=await e.rasterizeSlideToTiles(A);for(let M of P.tiles){let k=pptx.placeTileOnPage(M,P.fullWidth,P.fullHeight,b,C);w.addImage(M.canvas.toDataURL("image/png"),"PNG",k.x,k.y,k.width,k.height);}}else {let P=await e.rasterizeSlide(A);w.addImage(P.toDataURL("image/png"),"PNG",0,0,b,C);}}w.save(`${n.baseName}.pdf`);})}function m(){pptx.exportDeckJson(QA(e.store.get()),o());}return {exportSlidePng:p,copySlideAsImage:d,exportPdf:u,exportJson:m,exportGif:g=>a(void 0,async()=>(await import('./export-gif-GGMBGLER.cjs')).runGifExport(n,g)),exportVideo:g=>a(void 0,async()=>(await import('./export-video-C646LAVF.cjs')).runVideoExport(n,g)),print:g=>a(false,()=>r?r.runPrint(n,g):s().then(x=>x.runPrint(n,g))),preparePrint:async()=>{await s();}}}function bn(e){let t=null,o="",n=false,r=(i,s,a)=>{t||(pptx.registerPptxWebControls(),t=e.doc.createElement("pptx-ui-export-progress"),t.addEventListener("export-cancel",()=>e.onCancel()));let l=e.getHost?.()??e.doc.body;i&&t.parentElement!==l&&l.appendChild(t),t.state={open:i,title:o,progress:s,status:a,translate:e.getTranslator()};};return {open(i,s){o=i,n=true,r(true,0,s);},update(i,s){n&&r(true,i,s);},close(){n&&(n=false,r(false,0,""));}}}function vn(e){let t=null,o=s=>e.getTranslator()(s),n=(s,a)=>{let l=new AbortController;return t=l,a&&(a.aborted?l.abort():a.addEventListener("abort",()=>l.abort(),{once:true})),e.modal.open(s,o("pptx.export.capturingSlides")),l},r=()=>{t=null,e.modal.close();},i=(s,a)=>{pptx.isExportAbortError(a)||console.error(`[pptx-vanilla-viewer] ${s} export failed:`,a);};return {async runPdf(s={}){let a=n(o("pptx.ribbon.exportPdf"),s.signal);try{await e.controller.exportPdf({...s,signal:a.signal,onProgress:(l,p)=>{s.onProgress?.(l,p),e.modal.update(pptx.slideProgressPercent(l,p),pptx.slideStatusLabel(o("pptx.export.rendering"),l,p));}}),e.modal.update(pptx.EXPORT_ASSEMBLING_PERCENT,o("pptx.export.buildingPdf")),e.modal.update(pptx.EXPORT_DONE_PERCENT,o("pptx.export.buildingPdf"));}catch(l){i("PDF",l);}finally{r();}},async runGif(s={}){let a=n(o("pptx.ribbon.exportGif"),s.signal);try{await e.controller.exportGif({...s,signal:a.signal,onProgress:(l,p)=>{s.onProgress?.(l,p),e.modal.update(pptx.slideProgressPercent(l,p),pptx.slideStatusLabel(o("pptx.export.encoding"),l,p));}}),e.modal.update(pptx.EXPORT_DONE_PERCENT,o("pptx.export.savingFile"));}catch(l){i("GIF",l);}finally{r();}},async runVideo(s={}){let a=n(o("pptx.ribbon.exportVideo"),s.signal);try{await e.controller.exportVideo({...s,signal:a.signal,onProgress:(l,p)=>{s.onProgress?.(l,p),e.modal.update(pptx.slideProgressPercent(l,p,45),pptx.slideStatusLabel(o("pptx.export.capturing"),l,p));},onRecordProgress:(l,p)=>{s.onRecordProgress?.(l,p),e.modal.update(pptx.recordProgressPercent(l,p),pptx.slideStatusLabel(o("pptx.export.recording"),l,p));}}),e.modal.update(pptx.EXPORT_DONE_PERCENT,o("pptx.export.savingFile"));}catch(l){i("Video",l);}finally{r();}},cancel(){t?.abort(),t=null,e.modal.close();}}}function Sn(e,t){return pptx.buildFieldSubstitutionContext({headerFooter:e.headerFooter,customProperties:e.customProperties,slide:t,firstSlideNumber:e.firstSlideNumber})}function lk(){return new Promise(e=>{requestAnimationFrame(()=>requestAnimationFrame(()=>e()));})}function yn(e){let t=(0, chunkXCLRGHGD_cjs.a.createEl)(e.doc,"div","pptxv-export-stage",{position:"fixed",left:"-99999px",top:"0",pointerEvents:"none",opacity:"0"});t.setAttribute("aria-hidden","true"),e.container.appendChild(t);let o=e.waitForFrame??lk;async function n(a,l){let p=e.store.get(),d=p.slides[a];if(!d)throw new Error(`Export failed: no slide at index ${a}`);(0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(t),t.replaceChildren();let u=pptx.visibleTemplateElements(d,p.templateElementsBySlideId[d.id]??[]),m=(0, chunkXCLRGHGD_cjs.a.renderSlideStage)({document:e.doc,linkedContent:e.getLinkedContentAllowed?.()??false,slide:u.length?{...d,elements:[...u,...d.elements]}:d,canvasSize:p.canvasSize,mediaDataUrls:p.mediaDataUrls,colorScheme:p.colorScheme,fontScheme:p.fontScheme,formatScheme:p.formatScheme,tableStyleMap:p.tableStyleMap,fieldContext:Sn(p,d),registry:e.registry,t:e.getTranslator(),scale:1,smartArt3D:e.getSmartArt3D(),surfaceChart3D:e.getSurfaceChart3D(),barChart3D:e.getBarChart3D(),lineChart3D:e.getLineChart3D(),areaChart3D:e.getAreaChart3D(),pieChart3D:e.getPieChart3D(),presenting:false,exposeElementIds:false});t.appendChild(m),await o();let g=2*e.getImageResolutionScale()*l;return {stage:m,naturalWidth:p.canvasSize.width,naturalHeight:p.canvasSize.height,scale:g,html2canvasFallback:(x,f)=>yt(m,{backgroundColor:"#ffffff",scale:f.width/(x.width||1),x:x.x,y:x.y,width:x.width,height:x.height,logging:false})}}async function r(a,l=1){let{stage:p,naturalWidth:d,naturalHeight:u,scale:m,html2canvasFallback:g}=await n(a,l);return pptx.rasterizeElement(p,d,u,e.doc,{scale:m,backgroundColor:"#ffffff",html2canvasFallback:g})}async function i(a,l=1){let{stage:p,naturalWidth:d,naturalHeight:u,scale:m,html2canvasFallback:g}=await n(a,l);return pptx.rasterizeElementTiles(p,d,u,e.doc,{scale:m,backgroundColor:"#ffffff",html2canvasFallback:g})}async function s(a,l=1){let{stage:p,naturalWidth:d,naturalHeight:u,scale:m,html2canvasFallback:g}=await n(a,l);return (await pptx.rasterizeElementTiledToCanvas(p,d,u,e.doc,{scale:m,backgroundColor:"#ffffff",html2canvasFallback:g})).canvas}return {rasterizeSlide:s,rasterizeSlideToRaster:r,rasterizeSlideToTiles:i,async mountSlide(a){let{stage:l,html2canvasFallback:p}=await n(a,1);return {stage:l,html2canvasFallback:p}},destroy(){(0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(t),t.remove();}}}var Lt=class{async exportSlidePng(t){return this.exporter.exportSlidePng(t)}async copySlideAsImage(t){return this.exporter.copySlideAsImage(t)}async exportPdf(t){return this.exporter.exportPdf(t)}async exportPdfFromUi(){return this.exporter.exportPdfFromUi()}async exportGif(t){return this.exporter.exportGif(t)}async exportVideo(t){return this.exporter.exportVideo(t)}async print(t){return this.exporter.print(t)}exportJson(){this.exporter.exportJson();}};function Cn(e){let t=yn(e),o=fn({store:e.store,rasterizeSlide:t.rasterizeSlide,rasterizeSlideToRaster:t.rasterizeSlideToRaster,rasterizeSlideToTiles:t.rasterizeSlideToTiles,mountSlide:i=>t.mountSlide(i),getPdfExportSettings:e.getPdfExportSettings,getImageResolutionScale:()=>e.getImageResolutionScale(),fileName:e.fileName,...e.getFileName?{getFileName:()=>e.getFileName?.()}:{},getTranslator:e.getTranslator,getIncludeHiddenSlides:e.getIncludeHiddenSlides,getPrintHighQuality:e.getPrintHighQuality,onPdfExportReport:i=>e.onPdfExportReport?.(i),...e.notify?{notify:i=>e.notify?.(i)}:{},...e.dismissNotice?{dismissNotice:i=>e.dismissNotice?.(i)}:{},getHostFonts:()=>e.getHostFonts?.()}),n=bn({doc:e.doc,getTranslator:e.getTranslator,...e.getModalHost?{getHost:e.getModalHost}:{},onCancel:()=>r.cancel()}),r=vn({modal:n,controller:o,getTranslator:e.getTranslator});return {exportSlidePng:i=>o.exportSlidePng(i),copySlideAsImage:i=>o.copySlideAsImage(i),exportPdf:i=>r.runPdf(i),exportPdfFromUi:async()=>{let i=e.store.get();if(i.slides.length===0)return;let s=await pptx.choosePdfExportSelection(e.getModalHost?.()??e.container,{settings:e.getPdfExportSettings?.()??{mode:"vector",includeHiddenSlides:false},slides:i.slides,currentSlide:i.currentSlide,translate:e.getTranslator()});s!==null&&await r.runPdf({...s.includeHiddenSlides!==void 0?{includeHiddenSlides:s.includeHiddenSlides}:{},...s.from!==void 0?{from:s.from}:{},...s.to!==void 0?{to:s.to}:{},...s.slideIndexes?{slideIndexes:s.slideIndexes}:{}});},exportJson:()=>o.exportJson(),exportGif:i=>r.runGif(i),exportVideo:i=>r.runVideo(i),print:i=>o.print(i),preparePrint:()=>{o.preparePrint().catch(()=>{});},destroy:()=>{r.cancel(),t.destroy();}}}var wn=class extends Lt{get customizationApi(){return this.customization.controller.api}getCustomization(){return this.customizationApi.getCustomization()}setCustomization(t){this.customizationApi.setCustomization(t);}updateCustomization(t){this.customizationApi.updateCustomization(t);}resetCustomization(){this.customizationApi.resetCustomization();}hideRibbonTab(t){this.customizationApi.hideRibbonTab(t);}showRibbonTab(t){this.customizationApi.showRibbonTab(t);}hideRibbonGroup(t){this.customizationApi.hideRibbonGroup(t);}showRibbonGroup(t){this.customizationApi.showRibbonGroup(t);}hideToolbarButton(t){this.customizationApi.hideToolbarButton(t);}showToolbarButton(t){this.customizationApi.showToolbarButton(t);}hideRibbonControl(t){this.customizationApi.hideRibbonControl(t);}showRibbonControl(t){this.customizationApi.showRibbonControl(t);}hideOptionsPage(t){this.customizationApi.hideOptionsPage(t);}showOptionsPage(t){this.customizationApi.showOptionsPage(t);}hideOptionsSection(t){this.customizationApi.hideOptionsSection(t);}showOptionsSection(t){this.customizationApi.showOptionsSection(t);}hideSetting(t){this.customizationApi.hideSetting(t);}showSetting(t){this.customizationApi.showSetting(t);}lockSetting(t,o,n){this.customizationApi.lockSetting(t,o,n);}unlockSetting(t){this.customizationApi.unlockSetting(t);}setSettingDefault(t,o){this.customizationApi.setSettingDefault(t,o);}hideBackstagePage(t){this.customizationApi.hideBackstagePage(t);}showBackstagePage(t){this.customizationApi.showBackstagePage(t);}hideBackstageCard(t){this.customizationApi.hideBackstageCard(t);}showBackstageCard(t){this.customizationApi.showBackstageCard(t);}hideContextMenuCommand(t){this.customizationApi.hideContextMenuCommand(t);}showContextMenuCommand(t){this.customizationApi.showContextMenuCommand(t);}hideCanvasContextMenuCommand(t){this.customizationApi.hideCanvasContextMenuCommand(t);}showCanvasContextMenuCommand(t){this.customizationApi.showCanvasContextMenuCommand(t);}disableShortcut(t){this.customizationApi.disableShortcut(t);}enableShortcut(t){this.customizationApi.enableShortcut(t);}remapShortcut(t,o){this.customizationApi.remapShortcut(t,o);}setPanelVisible(t,o){this.customizationApi.setPanelVisible(t,o);}setFeatureEnabled(t,o){this.customizationApi.setFeatureEnabled(t,o);}setDialogAvailable(t,o){this.customizationApi.setDialogAvailable(t,o);}setCapability(t,o){this.customizationApi.setCapability(t,o);}setRegion(t,o){this.customizationApi.setRegion(t,o);}addBackstagePage(t){this.customizationApi.addBackstagePage(t);}removeBackstagePage(t){this.customizationApi.removeBackstagePage(t);}};function ii(e,t){return o=>{let n=e.get(),r=n.selectedElementId,i=t.selectedElement(n);if(!n.editable||!r||!i)return;let s=t.readInlineList?.();if(s?.kind==="unsupported")return;let a=s?.kind==="supported"&&s.snapshot.elementId===r?s.snapshot:void 0,l=a?{...i,text:a.text,textSegments:a.textSegments}:i,p=o(l,a);if(Object.keys(p).length!==0){if(a&&(0, chunkQWQOQXPP_cjs.a.hasTextProperties)(l)&&("textStyle"in p||"textSegments"in p)){let d=Object.fromEntries(Object.entries(p.textStyle??{}).filter(([g,x])=>x!==l.textStyle?.[g])),u=("textSegments"in p?p.textSegments:a.textSegments)?.map(g=>pptx.updateTextSegmentStyle(g,d)),m=pptx.inlineListBodyText(u);if(m!==a.text)t.cancelInlineList?.();else if(!t.formatInlineList?.({elementId:r,text:m,textSegments:u}))return;p={...p,text:m,textSegments:u};}t.pushHistory(),e.set(J(n,$(n).map(d=>d.id===r?{...d,...p}:d))),t.commitChange();}}}function ai(e){let{store:t,ops:o}=e,n=(i,s)=>{let a=t.get(),l=a.slides[a.currentSlide];if(!a.editable||!l?.animations?.some(d=>d.elementId===i))return;let p=s(l.animations);o.pushHistory(),t.set({slides:pptx.updateSlide(a.slides,a.currentSlide,{animations:p})}),o.commitChange();},r=()=>t.get().slides[t.get().currentSlide]?.animationTimelineAnchors??[];return {addAnimation(i,s){let a=t.get(),l=a.selectedElementId,p=a.slides[a.currentSlide];if(!a.editable||!l||!p)return;let d=pptx.applyAnimationPreset(p.animations??[],l,i,s);o.pushHistory(),t.set({slides:pptx.updateSlide(a.slides,a.currentSlide,{animations:d})}),o.commitChange();},removeAnimation(){let i=t.get(),s=i.selectedElementId,a=i.slides[i.currentSlide];if(!i.editable||!s||!a?.animations?.length)return;let l=pptx.removeElementAnimation(a.animations,s);l.length!==a.animations.length&&(o.pushHistory(),t.set({slides:pptx.updateSlide(i.slides,i.currentSlide,{animations:l})}),o.commitChange());},setAnimationEffect(i,s){let a=t.get(),l=a.selectedElementId,p=a.slides[a.currentSlide];if(!a.editable||!l||!p)return;let u=(i==="entrance"?pptx.setAnimationEntrance:i==="exit"?pptx.setAnimationExit:pptx.setAnimationEmphasis)(p.animations??[],l,s);o.pushHistory(),t.set({slides:pptx.updateSlide(a.slides,a.currentSlide,{animations:u})}),o.commitChange();},applyMotionPath(i){if(i==="custom")return;let s=t.get(),a=s.selectedElementId,l=s.slides[s.currentSlide];if(!s.editable||!a||!l)return;let p=l.animations??[],d=i==="none"?pptx.clearMotionPath(p,a):pptx.applyMotionPathPreset(p,a,i);o.pushHistory(),t.set({slides:pptx.updateSlide(s.slides,s.currentSlide,{animations:d})}),o.commitChange();},setMotionPathData(i){let s=t.get(),a=s.selectedElementId,l=s.slides[s.currentSlide];if(!s.editable||!a||!l)return;let p=pptx.setMotionPath(l.animations??[],a,i);o.pushHistory(),t.set({slides:pptx.updateSlide(s.slides,s.currentSlide,{animations:p})}),o.commitChange();},setAnimationTiming(i,s){n(i,a=>{let l=[...a];return s.durationMs!==void 0&&(l=pptx.setDuration(l,i,s.durationMs)),s.delayMs!==void 0&&(l=pptx.setDelay(l,i,s.delayMs)),s.trigger!==void 0&&(l=pptx.setTrigger(l,i,s.trigger)),s.direction!==void 0&&(l=pptx.setDirection(l,i,s.direction)),s.sequence!==void 0&&(l=pptx.setSequence(l,i,s.sequence)),s.timingCurve!==void 0&&(l=pptx.setTimingCurve(l,i,s.timingCurve)),s.repeatCount!==void 0&&(l=pptx.setRepeatCount(l,i,s.repeatCount)),s.repeatMode!==void 0&&(l=pptx.setRepeatMode(l,i,s.repeatMode)),s.triggerShapeId!==void 0&&(l=pptx.setTriggerShapeId(l,i,s.triggerShapeId||void 0)),s.triggerBookmark!==void 0&&(l=pptx.setTriggerBookmark(l,i,s.triggerBookmark)),s.afterAnimation!==void 0&&(l=pptx.setAfterAnimation(l,i,s.afterAnimation)),s.afterAnimationColor!==void 0&&(l=pptx.setAfterAnimationColor(l,i,s.afterAnimationColor)),l});},setAnimationSound(i,s){n(i,a=>pptx.setEffectSound(a,i,s));},setAnimationStockSound(i,s){n(i,a=>pptx.setEffectStockSound(a,i,s));},reorderAnimation(i,s){n(i,a=>pptx.moveAnimationTimelineRowBy(a,r(),i,s==="up"?-1:1));},moveAnimation(i,s){n(i,a=>{let l=pptx.buildAnimationTimelineRows(a,r()),p=pptx.reorderAnimationTimelineRows(l,`editor:${i}`,s);return pptx.applyAnimationTimelineOrder(a,p)});}}}function qd(e,t){return t.size===0?[...e]:e.map(o=>{let n=t.get(o.id);return n?{...o,x:n.x??o.x,y:n.y??o.y}:o})}function si(e,t,o){let n=new Set(t),r=e.filter(i=>n.has(i.id));return qd(e,pptx.alignElements(r,o))}function li(e,t,o){let n=new Set(t),r=e.filter(i=>n.has(i.id));return qd(e,pptx.distributeElements(r,o))}function pi(e,t,o){switch(t){case "left":return {x:0};case "right":return {x:o.width-e.width};case "centerH":return {x:(o.width-e.width)/2};case "top":return {y:0};case "bottom":return {y:o.height-e.height};case "middle":return {y:(o.height-e.height)/2}}}function En(e,t){return t==="horizontal"?{flipHorizontal:!e.flipHorizontal}:{flipVertical:!e.flipVertical}}function di(e,t,o){return t.map(r=>e.find(i=>i.id===r)).every(r=>pptx.canInteractWithElement(r,"group"))?pptx.groupElements(e,t,o):{elements:[...e],groupId:null}}function ci(e,t,o,n=false){let r=e.find(i=>i.id===t);return pptx.canInteractWithElement(r,"group")?pptx.ungroupElements(e,t,o,{intoTemplate:n}):{elements:[...e],childIds:[]}}function mi(e){let{store:t,ops:o,applyToSelected:n}=e,r=i=>{let s=t.get(),a=s.selectedElementId;if(!s.editable||!a)return;let l=fd(s,a);i(l,a)!==l&&(o.pushHistory(),t.set(bd(s,a,i(l,a))),o.commitChange());};return {bringForward:()=>r(pptx.bringForward),sendBackward:()=>r(pptx.sendBackward),bringToFront:()=>r(pptx.bringToFront),sendToBack:()=>r(pptx.sendToBack),alignElements(i){let s=t.get();if(s.selectedElementIds.length<2){n(a=>pi(a,i,s.canvasSize));return}o.pushHistory(),t.set(J(s,si($(s),s.selectedElementIds,i))),o.commitChange();},distributeElements(i){let s=t.get();!s.editable||s.selectedElementIds.length<3||(o.pushHistory(),t.set(J(s,li($(s),s.selectedElementIds,i))),o.commitChange());},flipHorizontal:()=>n(i=>En(i,"horizontal")),flipVertical:()=>n(i=>En(i,"vertical")),groupSelected(){let i=t.get();if(!i.editable||i.selectedElementIds.length<2)return;let s=di($(i),i.selectedElementIds,i.editTemplateMode?pptx.makeCloneId(true,i.selectedElementIds[0]):pptx.generateElementId());s.groupId&&(o.pushHistory(),t.set({...J(i,s.elements),selectedElementId:s.groupId,selectedElementIds:[s.groupId]}),o.commitChange());},ungroupSelected(){let i=t.get(),s=i.selectedElementId,a=$(i),l=o.selectedElement(i);if(!i.editable||!s||!a||!l||l.type!=="group")return;let p=l.children.map(u=>i.editTemplateMode?pptx.makeCloneId(true,u.id||l.id):pptx.generateElementId()),d=ci(a,s,p,i.editTemplateMode);d.childIds.length!==0&&(o.pushHistory(),t.set({...J(i,d.elements),selectedElementId:d.childIds.at(-1)??null,selectedElementIds:d.childIds}),o.commitChange());}}}function xi(e){let{store:t,ops:o}=e;return {setSlideBackgroundColor(n){let r=t.get();if(r.editable){if(r.masterViewTarget){o.pushHistory(),r.masterViewTab==="notes"&&r.notesMaster?t.set({notesMaster:{...r.notesMaster,backgroundColor:n}}):r.masterViewTab==="handout"&&r.handoutMaster?t.set({handoutMaster:{...r.handoutMaster,backgroundColor:n}}):t.set({slideMasters:$d(r,{backgroundColor:n})}),o.commitChange();return}r.slides[r.currentSlide]&&(o.pushHistory(),t.set({slides:pptx.updateSlide(r.slides,r.currentSlide,{backgroundColor:n})}),o.commitChange());}},clearSlideBackground(){let n=t.get();if(n.editable){if(n.masterViewTarget){o.pushHistory(),n.masterViewTab==="notes"&&n.notesMaster?t.set({notesMaster:{...n.notesMaster,backgroundColor:void 0,backgroundImage:void 0}}):n.masterViewTab==="handout"&&n.handoutMaster?t.set({handoutMaster:{...n.handoutMaster,backgroundColor:void 0,backgroundImage:void 0}}):t.set({slideMasters:$d(n,{backgroundColor:void 0,backgroundImage:void 0})}),o.commitChange();return}n.slides[n.currentSlide]&&(o.pushHistory(),t.set({slides:pptx.updateSlide(n.slides,n.currentSlide,{backgroundColor:void 0,backgroundImage:void 0,backgroundGradient:void 0,backgroundPattern:void 0})}),o.commitChange());}},setHideBackgroundGraphics(n){let r=t.get();!r.editable||r.masterViewTarget||!r.slides[r.currentSlide]||(o.pushHistory(),t.set({slides:pptx.updateSlide(r.slides,r.currentSlide,{showMasterShapes:!n})}),o.commitChange());}}}function $d(e,t){let o=e.masterViewTarget;return o?e.slideMasters.map((n,r)=>r!==o.masterIndex?n:o.layoutIndex===null?{...n,...t}:{...n,layouts:n.layouts?.map((i,s)=>s===o.layoutIndex?{...i,...t}:i)}):e.slideMasters}function gi(e){let{store:t,ops:o}=e,n=r=>{let i=t.get(),s=vt(i,i.selectedElementIds);pptx.copyElementsToSystemClipboard({elements:s.length?s:[r],rasterize:a=>Yr(a.ownerDocument,a).catch(()=>null)});};return {copy(){let r=o.selectedElement(t.get());r&&(t.set({clipboardPayload:pptx.buildElementClipboardPayload(r,false)}),n(r));},cut(){let r=t.get(),i=o.selectedElement(r);!r.editable||!i||(t.set({clipboardPayload:pptx.buildElementClipboardPayload(i,false)}),n(i),o.deleteSelected());},paste(){let r=t.get(),i=r.clipboardPayload;if(!r.editable||!i||!r.slides[r.currentSlide])return;let s=pptx.cloneElementForPaste(i.element);o.pushHistory(),t.set({...J(r,[...$(r),s]),selectedElementId:s.id,selectedElementIds:[s.id],pasteOptionsToolbar:[{id:s.id,sourceClone:s}]}),o.commitChange();},pasteWithFormat(r){let i=t.get(),s=i.clipboardPayload;if(!i.editable||!s||!i.slides[i.currentSlide])return null;let a=pptx.cloneElementForPaste(s.element),l=r==="picture"?a:pptx.applyPasteSpecialFormat(a,r);return o.pushHistory(),t.set({...J(i,[...$(i),l]),selectedElementId:l.id,selectedElementIds:[l.id],pasteOptionsToolbar:[{id:l.id,sourceClone:a}]}),o.commitChange(),l.id},reformatPasted(r,i,s){s!=="picture"&&Zd(t,o,r,pptx.applyPasteSpecialFormat(i,s));},replaceElement(r,i){Zd(t,o,r,i);}}}function Zd(e,t,o,n){let r=e.get();t.pushHistory(),e.set(J(r,$(r).map(i=>i.id===o?n:i))),t.commitChange();}async function Qd(e,t,o,n,r){let i=e.get(),s=await pptx.applyThemeByPath(o,{themePath:n,applyToAllMasters:r,slides:i.slides,slideMasters:i.slideMasters,theme:{colorScheme:i.colorScheme,fontScheme:i.fontScheme,formatScheme:i.formatScheme,name:i.themeName},templateElementsBySlideId:i.templateElementsBySlideId});if(!s)return;t.pushHistory();let a=s.deckTheme?.theme;e.set({slides:s.slides,templateElementsBySlideId:s.templateElementsBySlideId,slideMasters:s.slideMasters,...a?{colorScheme:a.colorScheme,fontScheme:a.fontScheme,formatScheme:a.formatScheme,themeName:a.name}:{}}),t.commitChange();}function fi(e){let t=(r,i,s)=>{let{store:a,ops:l}=e,p=a.get();l.pushHistory();let d=p.colorScheme?{...p.colorScheme}:void 0,u=(0, chunkQWQOQXPP_cjs.a.applyThemeToData)({slides:p.slides,theme:{colorScheme:p.colorScheme,fontScheme:p.fontScheme},themeColorMap:d},r,i,s),m=Object.keys(p.templateElementsBySlideId).length?Object.fromEntries(Object.entries(p.templateElementsBySlideId).map(([g,x])=>[g,(0, chunkQWQOQXPP_cjs.a.reResolveElementFonts)((0, chunkQWQOQXPP_cjs.a.reResolveElementColors)(x,d??{},r),p.fontScheme,i??p.fontScheme??{})])):p.templateElementsBySlideId;a.set({slides:u.slides,templateElementsBySlideId:m,colorScheme:u.theme?.colorScheme??r,fontScheme:u.theme?.fontScheme??i,themeName:s}),l.commitChange();},{store:o,ops:n}=e;return {updatePresentationSettings(r){n.updatePresentationProperties({...o.get().presentationProperties,...r});},async applyThemeByPath(r,i){let s=e.getHandler();!s||!r||!o.get().editable||await Qd(o,n,s,r,i);},async applyThemeEdit({colorScheme:r,fontScheme:i,name:s}){if(!o.get().editable)return;let a=e.getHandler();a&&await pptx.queueThemeWrite(a,()=>a.applyTheme(r,i,s)),t(r,i,s);},applyThemeUpdates(r){let i=o.get(),s=r.colorScheme??i.colorScheme;if(!i.editable||!s)return;let a=qt(i);t(s,r.fontScheme??i.fontScheme,r.name??i.themeName),pptx.writeThemeParts(e.getHandler(),a,qt(o.get()),pptx.loadedThemeName(i.themeOptions,i.slideMasters));},updateTagCollections(r){o.get().editable&&(o.set({tagCollections:r}),n.commitChange());},updateActiveSlide(r){let i=o.get();!i.editable||!i.slides[i.currentSlide]||(n.pushHistory(),o.set({slides:pptx.updateSlide(i.slides,i.currentSlide,r)}),n.commitChange());},setTemplateBackground(r,i){let s=e.getHandler();!s||!o.get().editable||(s.setTemplateBackground(r,i),o.set({slideMasters:o.get().slideMasters.map(a=>a.path===r?{...a,backgroundColor:i}:a)}),n.commitChange());},getTemplateBackgroundColor(r){return e.getHandler()?.getTemplateBackgroundColor(r)},updateCanvasSize(r){!Number.isFinite(r.width)||!Number.isFinite(r.height)||o.get().editable&&(o.set({canvasSize:{width:Math.max(1,Math.round(r.width)),height:Math.max(1,Math.round(r.height))}}),n.commitChange());},updateSlideSize(r){!Number.isFinite(r.widthEmu)||!Number.isFinite(r.heightEmu)||r.widthEmu<=0||r.heightEmu<=0||o.get().editable&&(o.set({slideSize:{...r},canvasSize:pptx.slideSizeToCanvasPx(r)}),n.commitChange());},applySlideSizeRescale(r,i){if(!Number.isFinite(r.widthEmu)||!Number.isFinite(r.heightEmu)||r.widthEmu<=0||r.heightEmu<=0)return;let s=o.get();if(!s.editable)return;let a=pptx.resolveSlideSizeSelection({current:s.slideSize,canvas:s.canvasSize}).size;n.pushHistory(),o.set({slides:pptx.scaleSlidesForSizeChange(s.slides,a,r,i),slideSize:{...r},canvasSize:pptx.slideSizeToCanvasPx(r)}),n.commitChange();},updateTableStyleMap(r){let i=o.get();if(!i.editable)return;let s=pptx.applyTableStyleMapChange({tableStyleMap:i.tableStyleMap,tableStylesToDelete:i.tableStylesToDelete},r);o.set({tableStyleMap:s.tableStyleMap,tableStylesToDelete:s.tableStylesToDelete}),n.commitChange();},deleteTableStyle(r){let i=o.get();if(!i.editable)return;let s=pptx.applyTableStyleDelete({tableStyleMap:i.tableStyleMap,tableStylesToDelete:i.tableStylesToDelete},r);o.set({tableStyleMap:s.tableStyleMap,tableStylesToDelete:s.tableStylesToDelete}),n.commitChange();}}}function Tn(e,t,o,n,r){let i=Re(e,t,t("pptx.hyperlink.editTitle"),r&&{regions:r}),s=pptx.seedHyperlinkDraft(o),a=(d,u)=>{let m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-parity-select"),g=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");g.textContent=d;let x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"input");return x.type="text",x.value=u,m.append(g,x),i.body.appendChild(m),x},l=a(t("pptx.hyperlink.urlLabel"),s.url);l.placeholder=t("pptx.hyperlink.urlPlaceholder");let p=a(t("pptx.hyperlink.tooltipLabel"),s.tooltip);Ee(e,i.footer,[{id:"remove",label:t("pptx.hyperlinkDialog.removeLink"),align:"start",run:()=>{n(pptx.buildClearHyperlinkPatch()),i.close();}},{id:"cancel",label:t("pptx.common.cancel"),run:i.close},{id:"apply",label:t("pptx.hyperlinkDialog.apply"),variant:"primary",run:()=>{n(pptx.buildHyperlinkPatch(o,{url:l.value,tooltip:p.value})),i.close();}}]);}function ec(e,t,o){let n=Re(e,t,t("pptx.pasteSpecial.dialogTitle"),o.regions&&{regions:o.regions}),r="keep-source-formatting";Lo(e,n.body,"paste-special-format",pptx.PASTE_SPECIAL_OPTIONS.map(i=>({value:i.id,label:t(i.labelKey)})),r,i=>{r=i;}),fe(e,n.footer,[{id:"cancel",label:t("pptx.common.cancel")},{id:"ok",label:t("pptx.common.ok"),variant:"primary"}],i=>{n.close(),i==="ok"&&o.onConfirm(r);});}var Pn=new WeakMap;function aI(e,t){e.addEventListener("pointerdown",o=>{o.stopPropagation(),e.setPointerCapture(o.pointerId);}),e.addEventListener("pointermove",o=>{if(!e.hasPointerCapture(o.pointerId))return;let n=Pn.get(e),r=e.offsetParent;if(!n||!r)return;let i=r.getBoundingClientRect(),s=n.scale||1,a=n.axis==="h"?(o.clientY-i.top)/s:(o.clientX-i.left)/s;t.onMoveGuide(n.id,a);}),e.addEventListener("pointerup",o=>{try{e.releasePointerCapture(o.pointerId);}catch{}}),e.addEventListener("dblclick",o=>{o.stopPropagation();let n=Pn.get(e);n&&t.onRemoveGuide(n.id);});}function tc(e,t,o,n,r){let i=new Map;t.querySelectorAll(".pptxv-alignment-guide").forEach(a=>{let l=a.dataset.guideId;l!==void 0&&i.set(l,a);});let s=new Set;for(let a of o){s.add(a.id);let l=i.get(a.id);l||(l=e.createElement("div"),l.dataset.guideId=a.id,r&&aI(l,r),t.appendChild(l)),l.className=`pptxv-alignment-guide is-${a.axis}${r?" is-interactive":""}`,l.style[a.axis==="h"?"top":"left"]=`${a.position*n}px`,Pn.set(l,{id:a.id,axis:a.axis,scale:n});}for(let[a,l]of i)s.has(a)||(Pn.delete(l),l.remove());}function oc(e){let{doc:t,store:o,actions:n}=e,r=null,i=null,s=false,a=u=>{let{elementId:m,target:g,open:x}=u.detail;o.get().selectedElementId===m&&(x?n.openChartFormatPane(g):n.selectChartFormatTarget(g));},l=()=>{pptx.registerPptxWebControls();let u=t.createElement("pptx-ui-chart-format-pane");return u.addEventListener("chart-format-change",m=>n.applyChartFormatData(m.detail.chartData)),u.addEventListener("chart-format-target",m=>n.selectChartFormatTarget(m.detail.target)),u.addEventListener("chart-format-close",()=>n.closeChartFormatPane()),u},p=()=>{i?.remove(),i=null;},d=()=>{let u=o.get(),m=e.selectedElement(u),g=m?.type==="chart"&&m.chartData?m:void 0;if(u.chartFormatPaneOpen&&!g&&!s&&(s=true,queueMicrotask(()=>{s=false;let f=o.get();f.chartFormatPaneOpen&&e.selectedElement(f)?.type!=="chart"&&n.closeChartFormatPane();})),!r||!g||!u.chartFormatPaneOpen||u.presenting){p();return}i||(i=l()),i.isConnected||(r.querySelector('[data-pptx-chrome="body"]')??r).append(i),i.translateLabel=e.getTranslator(),i.disabled=!u.editable,i.chartData!==g.chartData&&(i.chartData=g.chartData);let x=so(u);i.target!==x&&(i.target=x);};return {attach(u){r?.removeEventListener(dom.CHART_FORMAT_REQUEST_EVENT,a),r=u,r.addEventListener(dom.CHART_FORMAT_REQUEST_EVENT,a),d();},detach(){r?.removeEventListener(dom.CHART_FORMAT_REQUEST_EVENT,a),r=null,p();},sync:d}}function xI(e){if(!e.editable||e.presenting||e.selectedElementIds.length!==1)return null;let t=$(e).find(o=>o.id===e.selectedElementId);return t&&t.type==="chart"?t:null}function nc(e){let{doc:t,t:o,store:n,ops:r}=e,i=t.createElement("div");i.className="pptxv-chart-quick-actions",i.setAttribute("data-pptx-chart-quick-actions","");let s=null;function a(f,h){let v=n.get();!v.editable||!$(v).some(S=>S.id===f)||(r.pushHistory(),n.set(J(v,$(v).map(S=>S.id===f?{...S,chartData:h}:S))),r.commitChange());}function l(f){f.preventDefault(),f.stopPropagation();}function p(f){s=s===f?null:f,x();}function d(f,h){let v=t.createElement("button");return v.type="button",v.className="pptxv-chart-quick-btn",v.disabled=!h,v.dataset.testid=`chart-quick-action-${f.id}`,v.setAttribute("aria-label",o(f.labelKey)),v.title=o(f.labelKey),v.style.left=`${f.x}px`,v.style.top=`${f.y}px`,v.style.width=`${f.size}px`,v.style.height=`${f.size}px`,v.appendChild(chunkLRW2J5GY_cjs.a(t,f.id==="elements"?"plus":f.id==="styles"?"paintbrush":"filter")),v.addEventListener("pointerdown",l),v.addEventListener("click",()=>p(f.id)),v}function u(f,h,v,S,y){let b=t.createElement("div");b.className="pptxv-chart-quick-card",b.dataset.testid="chart-quick-elements-popover",b.style.left=`${S}px`,b.style.top=`${y}px`;let C=t.createElement("h5");C.textContent=o("pptx.chart.quickElements"),b.appendChild(C);for(let E of f.elements){let w=t.createElement("label");w.className="row";let T=le(t);T.disabled=!v,T.checked=E.checked,T.dataset.testid=`chart-quick-element-${E.key}`,T.addEventListener("pointerdown",l),T.addEventListener("change",()=>{let P=h.chartData;P&&(a(h.id,pptx.applyChartElementToggle(P,E.key,T.checked)),x());});let A=t.createElement("span");A.textContent=o(E.labelKey),w.append(T,A),b.appendChild(w);}return b}function m(f,h,v,S,y){let b=t.createElement("div");b.className="pptxv-chart-quick-card pptxv-chart-quick-styles",b.dataset.testid="chart-quick-styles-popover",b.style.left=`${S}px`,b.style.top=`${y}px`;for(let C of f.styles.presets){let E=t.createElement("button");E.type="button",E.className="pptxv-chart-quick-swatch",E.classList.toggle("is-applied",C.applied),E.disabled=!v,E.dataset.testid=`chart-quick-style-${C.id}`,E.setAttribute("aria-label",o(C.labelKey)),E.setAttribute("aria-pressed",String(C.applied)),E.title=o(C.labelKey);let w=t.createElement("span");w.className="swatch-row";for(let T of C.colors.slice(0,5)){let A=t.createElement("span");A.style.backgroundColor=T,w.appendChild(A);}E.appendChild(w),E.addEventListener("pointerdown",l),E.addEventListener("click",()=>{let T=h.chartData;if(!T)return;let A=pptx.applyChartStylePreset(T,C.id);A&&a(h.id,A),x();}),b.appendChild(E);}return b}function g(f,h,v,S,y){let b=t.createElement("div");b.className="pptxv-chart-quick-card",b.dataset.testid="chart-quick-filters-popover",b.style.left=`${S}px`,b.style.top=`${y}px`;let C=t.createElement("h5");C.textContent=o("pptx.chart.quickFilters"),b.appendChild(C);for(let E of f.filters.series){let w=t.createElement("label");w.className="row";let T=le(t);T.disabled=!v,T.checked=E.visible,T.dataset.testid=`chart-quick-filter-${E.key}`,T.addEventListener("pointerdown",l),T.addEventListener("change",()=>{let P=h.chartData;if(!P)return;let M=E.seriesIndex!==void 0?pptx.hideChartSeries(P,E.seriesIndex):pptx.restoreFilteredSeries(P,E.filteredIndex);M&&a(h.id,M),x();});let A=t.createElement("span");A.className="name",A.textContent=E.name,w.append(T,A),b.appendChild(w);}return b}function x(){let f=n.get(),h=xI(f);if(i.replaceChildren(),!h||!h.chartData)return;let v=e.getScale()||1,S=pptx.buildChartQuickActionsDescriptor({isChartSelected:true,chartData:h.chartData,selectionBox:{x:h.x*v,y:h.y*v,width:h.width*v,height:h.height*v}});if(S){s&&!S.buttons.some(y=>y.id===s)&&(s=null);for(let y of S.buttons){if(i.appendChild(d(y,f.editable)),s!==y.id)continue;let b=y.x+pptx.CHART_QUICK_ACTION_BUTTON_SIZE+4,C=y.y;y.id==="elements"?i.appendChild(u(S,h,f.editable,b,C)):y.id==="styles"?i.appendChild(m(S,h,f.editable,b,C)):i.appendChild(g(S,h,f.editable,b,C));}}}return {root:i,mount(f){f.appendChild(i),x();},sync:x,dispose(){s=null,i.remove();}}}function ac(e){if(!e.editable||e.presenting||e.selectedElementIds.length!==1)return null;let t=$(e).find(o=>o.id===e.selectedElementId);return t&&t.type==="connector"?t:null}function sc(e){let{doc:t,store:o,ops:n}=e,r=t.createElement("div");r.className="pptxv-connector-endpoints",r.setAttribute("data-pptx-connector-endpoints","");let i=null,s=m=>{let g=r.getBoundingClientRect(),x=e.getScale()||1;return {x:(m.clientX-g.left)/x,y:(m.clientY-g.top)/x}},a=m=>{i&&(i={kind:i.kind,...s(m)},u());},l=m=>{let g=i;i=null,p();let x=o.get(),f=ac(x);if(!g||!f){u();return}let h=$(x),v=s(m),S=pptx.findConnectorSiteNear(pptx.collectConnectorSiteCandidates(h.filter(C=>C.id!==f.id)),v.x,v.y),y=pptx.resolveConnectorEndpointUpdate(f,h,g.kind,v,S),b=pptx.withConnectorEndpointUpdate(f,y);n.pushHistory(),o.set(J(x,h.map(C=>C.id===f.id?b:C))),n.commitChange();},p=()=>{window.removeEventListener("pointermove",a),window.removeEventListener("pointerup",l),window.removeEventListener("pointercancel",l);};function d(m,g){let x=t.createElement("button");x.type="button",x.className="pptxv-connector-endpoint",m.attached&&x.classList.add("is-attached"),x.dataset.pptxConnectorEndpoint=m.kind,x.dataset.pptxConnectorAttached=String(m.attached),x.setAttribute("aria-label",e.label(m.kind));let f=i?.kind===m.kind?i:m;return x.style.left=`${f.x*g}px`,x.style.top=`${f.y*g}px`,x.addEventListener("pointerdown",h=>{h.preventDefault(),h.stopPropagation(),i={kind:m.kind,...s(h)},window.addEventListener("pointermove",a),window.addEventListener("pointerup",l),window.addEventListener("pointercancel",l),u();}),x}function u(){let m=o.get(),g=ac(m);if(r.replaceChildren(),!g)return;let x=e.getScale()||1,f=$(m);if(i){let h=pptx.collectConnectorSiteCandidates(f.filter(S=>S.id!==g.id)),v=pptx.findConnectorSiteNear(h,i.x,i.y);for(let S of h){let y=t.createElement("div");y.className="pptxv-connection-site",y.setAttribute("data-pptx-connection-site",""),v?.elementId===S.elementId&&v.siteIndex===S.siteIndex&&y.classList.add("is-snapped"),y.style.left=`${S.x*x}px`,y.style.top=`${S.y*x}px`,r.appendChild(y);}}for(let h of pptx.getConnectorEndpointHandles(g))r.appendChild(d(h,x));}return {root:r,isActive:()=>i!==null,mount(m){m.appendChild(r),u();},sync:u,dispose(){p(),i=null,r.remove();}}}var lc="http://www.w3.org/2000/svg";function bi(e,t){e.style.left=`${t.left}px`,e.style.top=`${t.top}px`,e.style.width=`${t.width}px`,e.style.height=`${t.height}px`;}function pc(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-crop-overlay",{position:"absolute",overflow:"visible",zIndex:"50",pointerEvents:"none"});n.dataset.pptxCropOverlay="true";let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-crop-ghost",{position:"absolute",pointerEvents:"auto",cursor:"move"}),i=e.createElement("img");i.alt="",i.draggable=false,Object.assign(i.style,{display:"block",width:"100%",height:"100%",pointerEvents:"none",userSelect:"none",WebkitUserSelect:"none"}),r.appendChild(i);let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-crop-frame",{position:"absolute",boxSizing:"border-box",pointerEvents:"auto",cursor:"move"});s.dataset.pptxCropFrame="true";let a=d=>{d.button===0&&o.onPanPointerDown(d);};r.addEventListener("pointerdown",a),s.addEventListener("pointerdown",a),n.append(r,s);let l=new Map,p=d=>{let u=l.get(d);if(u)return u;let m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-crop-handle",{position:"absolute",pointerEvents:"auto",touchAction:"none"});m.dataset.pptxCropHandle=d,m.setAttribute("role","button"),m.setAttribute("aria-label",t);let g=e.createElementNS(lc,"svg");g.setAttribute("aria-hidden","true"),Object.assign(g.style,{position:"absolute",inset:"0",overflow:"visible"});let x=e.createElementNS(lc,"path");x.setAttribute("fill","#000000"),x.setAttribute("stroke","#ffffff"),g.appendChild(x),m.appendChild(g),m.addEventListener("pointerdown",h=>{h.button===0&&o.onHandlePointerDown(d,h);}),n.appendChild(m);let f={node:m,path:x,svg:g};return l.set(d,f),f};return {root:n,update(d,u,m){let g=pptx.buildCropOverlay(d,u);n.style.left=`${d.x}px`,n.style.top=`${d.y}px`,n.style.width=`${d.width}px`,n.style.height=`${d.height}px`,n.style.transform=d.rotation?`rotate(${d.rotation}deg)`:"",bi(r,g.ghost),r.style.clipPath=g.ghost.clipPath,r.style.opacity=String(g.ghost.opacity),i.style.transform=g.ghost.transform,m&&i.getAttribute("src")!==m&&(i.src=m),bi(s,g.frame);let x=u>0?1/u:1;s.style.outline=`${x}px solid rgba(0, 0, 0, 0.6)`;for(let f of g.handles){let h=p(f.id);bi(h.node,f),h.node.style.cursor=f.cursor,h.svg.setAttribute("width",String(f.width)),h.svg.setAttribute("height",String(f.height)),h.path.setAttribute("d",f.path),h.path.setAttribute("stroke-width",String(x));}},mount(d){if(!d){n.remove();return}(n.parentElement!==d||d.lastElementChild!==n)&&d.appendChild(n);},unmount(){n.remove();}}}var PI="[data-pptx-crop-controls]";function AI(e){return e instanceof HTMLElement&&(e.isContentEditable||["INPUT","TEXTAREA","SELECT"].includes(e.tagName))}function dc(e){let{doc:t,store:o,actions:n}=e,r=null,i=null,s=null,a=x=>x.cropSession?Y(x,x.cropSession.elementId):void 0,l=(x,f)=>{let h=a(o.get());if(!h)return;x.preventDefault(),x.stopPropagation(),s?.stop();let v=pptx.beginCropDrag(h),S=e.getScale()>0?e.getScale():1,y=x.clientX,b=x.clientY;o.set({interactionActive:true});let C=w=>{let T=pptx.toElementAxes((w.clientX-y)/S,(w.clientY-b)/S,v.rotation);n.previewCrop(f(v,T.dx,T.dy));},E=()=>{t.removeEventListener("pointermove",C),t.removeEventListener("pointerup",E),t.removeEventListener("pointercancel",E),s=null,o.set({interactionActive:false});};t.addEventListener("pointermove",C),t.addEventListener("pointerup",E),t.addEventListener("pointercancel",E),s={stop:E};},p=()=>(r??=pc(t,e.getTranslator()(pptx.CROP_HANDLE_ARIA_KEY),{onHandlePointerDown:(x,f)=>l(f,(h,v,S)=>pptx.dragCropHandle(h,x,v,S)),onPanPointerDown:x=>l(x,pptx.panCropImage)}),r),d=x=>{if(!o.get().cropSession||AI(x.target)||i&&x.target instanceof Node&&x.target!==t.body&&!i.contains(x.target))return;let f=pptx.cropModeKeyAction(x.key);f&&(x.preventDefault(),x.stopImmediatePropagation(),f==="commit"?n.commitCropMode():n.cancelCropMode());},u=x=>{if(!o.get().cropSession||s)return;let f=x.target instanceof Element?x.target:null;f&&(r?.root.contains(f)||f.closest(PI))||n.commitCropMode();},m=o.subscribe((x,f)=>{let h=x.cropSession;if(!h)return;let v=x.selectedElementIds.length===1&&x.selectedElementIds[0]===h.elementId;(x.currentSlide!==f.currentSlide||!v||!x.editable||x.presenting)&&n.commitCropMode();}),g=()=>{s?.stop(),r?.unmount(),t.removeEventListener("keydown",d,true),t.removeEventListener("pointerdown",u),i=null;};return {attach(x){g(),i=x,t.addEventListener("keydown",d,true),t.addEventListener("pointerdown",u);},sync(){let x=o.get(),f=x.editable&&!x.presenting?a(x):void 0;if(!f){r?.unmount();return}let h=p();h.update(f,e.getScale(),pptx.getImageSrc(f,new Map(x.mediaDataUrls))),h.mount(e.getStageWrap()?.querySelector(".pptxv-stage")??null);},isDragging:()=>s!==null,detach:g,destroy(){g(),m(),r=null;}}}function cc(e){if(e.length===0)return null;if(e.length>1){let o=pptx.selectionBounds(e);return o?{...o,rotation:o.rotation??0}:null}let t=e[0];return {x:t.x,y:t.y,width:t.width,height:t.height,rotation:t.rotation??0}}function mc(e,t){if(t.length!==1)return null;let o=pptx.parentSelection(e,t[0]),n=o?pptx.slideSpaceElement(e,o):null;return n?{x:n.x,y:n.y,width:n.width,height:n.height,rotation:0}:null}function xc(e,t,o,n){let r=n||1;return {x:(e-o.left)/r,y:(t-o.top)/r}}function hi(e){let t=null,o=a=>{let{x:l,y:p}=xc(a.clientX,a.clientY,e.getStageOrigin(),e.getScale());return pptx.pointFromPointerEvent(l,p,a)};function n(){window.removeEventListener("pointermove",r),window.removeEventListener("pointerup",i),window.removeEventListener("pointercancel",s);}function r(a){!t||a.pointerId!==t.pointerId||(t.points.length<pptx.MAX_DRAW_POINTS&&t.points.push(o(a)),e.onStrokePreview?.(t.points));}function i(a){if(!t||a.pointerId!==t.pointerId)return;t.points.length<pptx.MAX_DRAW_POINTS&&t.points.push(o(a));let l=t;n(),t=null,e.onStrokePreview?.(null),e.onCommitStroke({points:l.points,color:e.getColor(),width:e.getWidth(),tool:l.tool});}function s(a){!t||a.pointerId!==t.pointerId||(n(),t=null,e.onStrokePreview?.(null));}return {onStagePointerDown(a){if(a.button!==0)return;let l=e.getTool();if(l!=="select"){if(l==="eraser"){let p=pptx.resolveTopLevelElementId(a.target,e.getStageRoot());p&&(a.preventDefault(),a.stopPropagation(),e.onEraseAt(p));return}a.preventDefault(),a.stopPropagation(),t={tool:l,pointerId:a.pointerId,points:[o(a)]},e.onStrokePreview?.(t.points),window.addEventListener("pointermove",r),window.addEventListener("pointerup",i),window.addEventListener("pointercancel",s);}},isActive:()=>t!==null,dispose(){let a=t!==null;n(),t=null,a&&e.onStrokePreview?.(null);}}}function vi(e){let t=(0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"svg",{"aria-hidden":"true","data-pptx-ink-live-preview":"true"});return t.style.position="absolute",t.style.left="0",t.style.top="0",t.style.pointerEvents="none",t.style.zIndex="46",{root:t,mount(o){if(!o){t.remove();return}t.parentElement!==o&&o.appendChild(t);},update(o,n){if(!o){t.replaceChildren();return}let r=Math.max(n.width,1),i=Math.max(n.height,1);t.setAttribute("width",String(r)),t.setAttribute("height",String(i)),t.setAttribute("viewBox",`0 0 ${r} ${i}`),t.replaceChildren((0, chunkXCLRGHGD_cjs.a.buildStrokeSvg)(e,o,void 0));},destroy(){t.remove();}}}function Si(e){let{store:t,editActions:o,interactions:n}=e,r=vi(e.doc),i=l=>l==="highlighter"?"highlighter":l==="freeform"?"freeform":"pen",s=hi({getScale:e.getScale,getStageOrigin:e.getStageOrigin,getStageRoot:e.getStageRoot,getTool:()=>t.get().drawTool,getColor:()=>t.get().drawColor,getWidth:()=>t.get().drawWidth,onCommitStroke:l=>o.commitStroke(l),onEraseAt:l=>o.eraseInkElement(l),onStrokePreview:l=>{if(!l){r.update(null,t.get().canvasSize);return}r.mount(e.getStageRoot());let p=pptx.buildLiveInkStrokeView({points:[...l],color:t.get().drawColor,width:t.get().drawWidth,tool:i(t.get().drawTool)});r.update(p,t.get().canvasSize);}}),a=l=>l.editable&&!l.presenting&&l.drawTool!=="select";return {isActive:()=>s.isActive(),onStagePointerDown(l){if(a(t.get())){s.onStagePointerDown(l);return}n.onStagePointerDown(l);},onStageDblClick(l){a(t.get())||n.onStageDblClick(l);},syncCursor(l){if(!l)return;let p=t.get();l.dataset.drawTool=a(p)?p.drawTool:"select";},setTool(l){let p=t.get();p.drawTool!==l&&(l!=="select"&&n.closeInline(true),t.set({drawTool:l,selectedElementId:l==="select"?p.selectedElementId:null}));},setColor:l=>t.set({drawColor:l}),setWidth:l=>t.set({drawWidth:Math.max(1,Math.round(l))}),dispose:()=>{s.dispose(),r.destroy();}}}function zI(e,t,o){return e.map((n,r)=>r===t?{...n,comments:o(n.comments??[])}:n)}function gc(e){let t=()=>e.getUserName?.()||"You",o=s=>{let a=e.store.get();if(!a.editable||!a.slides[a.currentSlide])return null;let l=s(a.slides[a.currentSlide].comments??[]);return l?(e.ops.pushHistory(),e.store.set({slides:zI(a.slides,a.currentSlide,()=>l)}),e.ops.commitChange(),l):null},n=pptx.createCommentsPanelController({slides:()=>e.store.get().slides,canEdit:()=>e.store.get().editable,authorName:t,selectedElementId:()=>e.store.get().selectedElementId,commit:s=>{e.ops.pushHistory(),e.store.set({slides:s}),e.ops.commitChange();}}),r=e.store.get().slides;return e.store.subscribe(s=>{s.slides!==r&&(r=s.slides,n.pruneDrafts());}),{panel:{controller:n,slideIndex:()=>e.store.get().currentSlide,slideId:()=>{let s=e.store.get();return s.slides[s.currentSlide]?.id??""},canEdit:()=>e.store.get().editable},addComment(s,a,l){let p=o(d=>pptx.addCommentToList(d,s,t(),void 0,void 0,a,l));return p?p[p.length-1]?.id??null:null},addCommentReply(s,a,l){let p=o(u=>pptx.replyToCommentInList(u,s,a,t(),l));return p?p.find(u=>u.id===s)?.replies?.at(-1)?.id??null:null},editComment(s,a){o(l=>pptx.editCommentInList(l,s,a));},deleteComment(s){o(a=>pptx.removeCommentFromList(a,s));},toggleCommentResolved(s){o(a=>pptx.toggleCommentResolvedInList(a,s));},applyChanges(s){let a=e.store.get();if(!a.editable||s.length===0)return;let l=a.slides.map((p,d)=>{let u=s.find(m=>m.slideIndex===d);return u?{...p,comments:u.comments}:p});e.ops.pushHistory(),e.store.set({slides:l}),e.ops.commitChange();}}}function bc(e,t){let o=$(e).find(n=>n.id===t);if(o)return o;for(let n of e.slides){let r=n.elements.find(i=>i.id===t);if(r)return r}}var hc=(e,t)=>({...e,...t});function Ht(e,t,o){let n=$(e);return n.some(r=>r.id===t)?J(e,n.map(r=>r.id===t?hc(r,o):r)):{slides:e.slides.map(r=>r.elements.some(i=>i.id===t)?{...r,elements:r.elements.map(i=>i.id===t?hc(i,o):i)}:r)}}var YI=e=>({...pptx.cropFrameOf(e),...pptx.readCropInsets(e)});function vc(e,t){let o=e.querySelector(`${pptx.elementIdSelector(t)} img`);return o&&o.naturalWidth>0&&o.naturalHeight>0?{width:o.naturalWidth,height:o.naturalHeight}:void 0}function Sc(e){let{doc:t,store:o,ops:n}=e,r=p=>{if(!p.editable||p.selectedElementIds.length!==1)return;let d=n.selectedElement(p);return pptx.canCropElement(d)?d:void 0},i=p=>{let d=o.get(),u=d.cropSession,m=u?bc(d,u.elementId):r(d);if(!m)return;let g=p(m);if(u){o.set(Ht(d,m.id,g));return}n.pushHistory(),o.set(Ht(d,m.id,g)),n.commitChange();},s=()=>{let p=o.get();if(p.cropSession)return;let d=pptx.startCropSession(r(p));d&&o.set({cropSession:d});},a=()=>{let p=o.get(),d=p.cropSession;if(!d)return;let u=bc(p,d.elementId);if(!u||!pptx.cropSessionChanged(d,u)){o.set({cropSession:null});return}let m=YI(u);o.set({...Ht(p,d.elementId,pptx.cancelCropUpdate(d)),cropSession:null}),n.pushHistory(),o.set(Ht(o.get(),d.elementId,m)),n.commitChange();};return {toggleCropMode(){o.get().cropSession?a():s();},enterCropMode:s,commitCropMode:a,cancelCropMode:()=>{let p=o.get(),d=p.cropSession;d&&o.set({...Ht(p,d.elementId,pptx.cancelCropUpdate(d)),cropSession:null,interactionActive:false});},previewCrop(p){let d=o.get();d.cropSession&&o.set(Ht(d,d.cropSession.elementId,p));},cropToAspect:(p,d)=>i(u=>pptx.cropToAspectRatio(u,p,d)),cropFill:()=>i(p=>pptx.cropFill(p,vc(t,p.id))),cropFit:()=>i(p=>pptx.cropFit(p,vc(t,p.id)))}}function JI(e,t,o){let n=r=>{e.set({slides:r.slides,templateElementsBySlideId:r.templateElementsBySlideId,...r.theme?.colorScheme?{colorScheme:r.theme.colorScheme}:{},...r.theme?.fontScheme?{fontScheme:r.theme.fontScheme}:{},...r.theme?.formatScheme?{formatScheme:r.theme.formatScheme}:{},...r.theme?.name?{themeName:r.theme.name}:{}});};return pptx.createDeckStyleHost(()=>({read:()=>{let r=e.get();return {slides:r.slides,templateElementsBySlideId:r.templateElementsBySlideId,theme:{name:r.themeName,colorScheme:r.colorScheme,fontScheme:r.fontScheme,formatScheme:r.formatScheme},themeColorMap:r.colorScheme?(0, chunkQWQOQXPP_cjs.a.buildThemeColorMap)(r.colorScheme):void 0}},show:n,hold:r=>e.set({deckStyleHeld:r}),handler:()=>o(),selectedSlideIds:()=>{let r=e.get(),i=r.slides[r.currentSlide];return i?[i.id]:[]},apply:r=>{t.pushHistory(),n(r),t.commitChange();}}))}function yc(e){let{store:t,ops:o}=e,n=JI(t,o,e.getHandler??(()=>null));return {previewRibbonGalleryResult(r){t.get().editable&&n.preview(r);},endRibbonGalleryPreview:()=>n.endPreview(),heldDeckStyleState:()=>n.held(),applyRibbonGalleryResult(r){let i=t.get();if(i.editable){if(pptx.commitsThroughDeckStyle(r)){n.commit(r);return}if(n.endPreview(),r.kind!=="command"){if(r.kind==="replaceElement"){let s=$(i),a=pptx.replaceElementInList(s,r.elementId,r.elements);if(!a)return;o.pushHistory(),t.set({...J(i,a),selectedElementIds:r.elements.map(l=>l.id)}),o.commitChange();return}if(r.kind==="element"){let s=$(i);if(!s.some(a=>a.id===r.elementId))return;o.pushHistory(),t.set(J(i,s.map(a=>a.id===r.elementId?{...a,...r.patch}:a))),o.commitChange();}}}}}}function yi(e){let{store:t,ops:o}=e;return {commitStroke(n){let r=t.get();if(!r.editable||!r.slides[r.currentSlide])return;let i=pptx.strokeToInkElement(n);i&&(o.pushHistory(),t.set({slides:pptx.appendElementOnSlide(r.slides,r.currentSlide,i),selectedElementId:i.id}),o.commitChange());},eraseInkElement(n){let r=t.get();if(!r.editable)return  false;let i=pptx.findSlideElement(r.slides,r.currentSlide,n);if(!i||i.type!=="ink"&&i.type!=="contentPart")return  false;o.pushHistory();let s=r.selectedElementId===n?null:r.selectedElementId;return t.set({slides:pptx.removeElement(r.slides,r.currentSlide,n),selectedElementId:s}),o.commitChange(),true}}}var iR={width:320,height:80},aR={width:600,height:250},sR={width:200,height:150},Cc={width:240,height:0};function at(e,t){e.x=Math.max(0,Math.round((t.width-e.width)/2)),e.y=Math.max(0,Math.round((t.height-e.height)/2));}function Ci(e,t,o="rect",n={rows:3,columns:3}){let r,i;switch(e){case "text":r=(0, chunkQWQOQXPP_cjs.a.createTextElement)("Text",{fontSize:18,color:"#000000"}),i=iR;break;case "table":r={...pptx.newTableElement(n.rows,n.columns),id:(0, chunkQWQOQXPP_cjs.a.createEditorId)("table")},i=aR;break;case "shape":o==="connector"?(r=(0, chunkQWQOQXPP_cjs.a.createConnectorElement)({type:"straight",stroke:{color:"#000000",width:2}}),i=Cc):(r=(0, chunkQWQOQXPP_cjs.a.createShapeElement)(o),i=o==="line"?Cc:sR);break}return r.width=i.width,r.height=i.height,at(r,t),r}function lR(e,t){return new Promise(o=>{let n=new Image;n.onload=()=>{let r=n.width/Math.max(1,n.height),i=Math.min(t,n.width||t),s=Math.max(1,Math.round(i/(r||1)));o({width:i,height:s});},n.onerror=()=>o({width:t,height:Math.round(t*.6)}),n.src=e;})}function kn(e,t){return new Promise(o=>{let n=e.createElement("input");n.type="file",n.accept="image/*",n.style.display="none",e.body.appendChild(n);let r=()=>n.remove();n.addEventListener("cancel",()=>{r(),o(null);}),n.addEventListener("change",()=>{let i=n.files?.[0];if(r(),!i){o(null);return}let s=new FileReader;s.onload=async()=>{let a=typeof s.result=="string"?s.result:"";if(!a){o(null);return}let l=Math.round(t.width*.6),{width:p,height:d}=await lR(a,l),u={id:(0, chunkQWQOQXPP_cjs.a.createEditorId)("image"),type:"image",name:"Image",x:0,y:0,width:p,height:d,imageData:a};at(u,t),o(u);},s.onerror=()=>o(null),s.readAsDataURL(i);}),n.click();})}function wi(e,t){return new Promise(o=>{let n=e.createElement("input");n.type="file",n.accept="video/*,audio/*",n.style.display="none",e.body.appendChild(n);let r=()=>n.remove();n.addEventListener("cancel",()=>{r(),o(null);}),n.addEventListener("change",()=>{let i=n.files?.[0];if(r(),!i){o(null);return}pptx.mediaElementFromFile(i,t,e).then(o);}),n.click();})}var wc={width:400,height:80},Ec={width:600,height:340},Tc={width:200,height:40};function Ei(e,t,o){let n=pptx.createDefaultChartElement(e,void 0,o);return at(n,t),n}function Ti(e,t,o){let n={id:(0, chunkQWQOQXPP_cjs.a.createEditorId)("smartart"),type:"smartArt",x:0,y:0,width:Ec.width,height:Ec.height,smartArtData:pptx.buildSmartArtPresetData(e,t,r=>(0, chunkQWQOQXPP_cjs.a.createEditorId)(`smartart-node-${r}`))};return at(n,o),n}function Pi(e,t){let o="[Equation]",n={id:(0, chunkQWQOQXPP_cjs.a.createEditorId)("equation"),type:"shape",x:0,y:0,width:wc.width,height:wc.height,text:o,textStyle:{fontSize:18,fontFamily:"Cambria Math"},textSegments:[{text:o,style:{fontSize:18,fontFamily:"Cambria Math"},equationXml:e}]};return at(n,t),n}function Ai(e,t){let o=pptx.buildActionButtonElement(e,(0, chunkQWQOQXPP_cjs.a.createEditorId)("actionbutton"));return o?(at(o,t),o):null}function ki(e,t){return pptx.substituteFieldText(e,e,{slideNumber:t.slideNumber,headerText:"Header",footerText:"Footer"})}function Ii(e,t,o){let n=`{${crypto.randomUUID().toUpperCase()}}`,r={id:(0, chunkQWQOQXPP_cjs.a.createEditorId)("field"),type:"shape",x:0,y:0,width:Tc.width,height:Tc.height,text:t,textStyle:{fontSize:14},textSegments:[{text:t,style:{fontSize:14},fieldType:e,fieldGuid:n}]};return at(r,o),r}function kc(e,t,o){let n=new Set(t.map(({row:r,column:i})=>`${r}:${i}`));return {...e,rows:e.rows.map((r,i)=>({...r,cells:r.cells.map((s,a)=>n.has(`${i}:${a}`)?pptx.withCellStyle(s,o):s)}))}}function Ic(e,t,o){switch(o){case "insertRowAbove":return pptx.insertTableElementRow(e,t.row,"above");case "insertRowBelow":return pptx.insertTableElementRow(e,t.row,"below");case "deleteRow":return pptx.removeTableElementRow(e,t.row);case "insertColumnLeft":return pptx.insertTableElementColumn(e,t.column,"left");case "insertColumnRight":return pptx.insertTableElementColumn(e,t.column,"right");case "deleteColumn":return pptx.removeTableElementColumn(e,t.column)}}function Rc(e,t,o){if(!e.columnWidths[t]||e.columnWidths.length<2)return e;let n=Math.min(.95,Math.max(.05,o/100));return {...e,columnWidths:pptx.redistributeColumnWidth(e.columnWidths,t,n)}}function Mc(e,t,o){return {...e,rows:e.rows.map((n,r)=>r===t?{...n,height:Math.max(1,o)}:n)}}function Dc(e,t){let o=t.map(({row:n,column:r})=>({row:n,col:r}));return pptx.canMergeCells(o,e)?pptx.mergeCells(o,e):e}function Lc(e,t){let o=e.rows[t.row]?.cells[t.column],n=Math.max(1,o?.rowSpan??1),r=Math.max(1,o?.gridSpan??1),i=pptx.computeSplitCell(e,t.row,t.column);return i?{...e,rows:i.map((s,a)=>({...s,cells:s.cells.map((l,p)=>a>=t.row&&a<t.row+n&&p>=t.column&&p<t.column+r?{...l,hMerge:void 0,vMerge:void 0}:l)}))}:e}function Mi(e){return {toggleElementLock:()=>e(t=>({locks:pptx.elementLockTogglePatch(!pptx.isElementLocked(t))})),setTextVerticalAlign:t=>e(o=>pptx.vAlignPatch(o,t)),setTextWrap:t=>e(o=>pptx.textWrapPatch(o,t)),setAutoFitMode:t=>e(o=>pptx.autoFitModePatch(o,t)),setTextAdvanced:t=>e(o=>pptx.textAdvancedPatch(o,t)),setTextStyle:(t,o)=>e(n=>{if(!("textStyle"in n))return {};if(o&&n.textSegments?.length){let r=Rt(),i=r!==void 0?pptx.remapTextToSegments(r,n.textSegments,n.textStyle):n.textSegments;return {textSegments:pptx.applyStyleToSelectedSegments(i,o,t).newSegments,...r!==void 0?{text:r}:{}}}return pptx.applyTextStyleUpdate(n,t,null).patch}),setStrokeOpacity:t=>e(o=>Ue(o,{strokeOpacity:t})),patchSelectedElement:t=>e(()=>t),setImageEffects:t=>e(o=>(0, chunkQWQOQXPP_cjs.a.isImageLikeElement)(o)?{imageEffects:{...o.imageEffects,...t}}:{}),setElementAction:(t,o)=>e(()=>({[t==="click"?"actionClick":"actionHover"]:(0, chunkQWQOQXPP_cjs.a.elementActionToPptxAction)(o)})),setOleName:t=>e(o=>o.type==="ole"?pptx.buildOleObjectNamePatch(t):{}),setOleContent:t=>e(o=>o.type==="ole"?t:{}),setChartData:t=>e(o=>o.type==="chart"?{chartData:t}:{}),setMediaProperties:t=>e(o=>o.type==="media"?t:{}),setTableOptions:(t,o)=>e(n=>n.type!=="table"||!n.tableData?{}:{tableData:{...n.tableData,...t,rows:o?n.tableData.rows.map(r=>({...r,cells:r.cells.map(i=>pptx.withCellStyle(i,o))})):n.tableData.rows}}),setTableData:(t,o)=>e(n=>n.type==="table"?{tableData:t,...o?{rawXml:o}:{}}:{}),setTableCellStyle:(t,o,n)=>e(r=>r.type!=="table"||!r.tableData?.rows[t]?.cells[o]?{}:{tableData:{...r.tableData,rows:r.tableData.rows.map((i,s)=>s===t?{...i,cells:i.cells.map((a,l)=>l===o?pptx.withCellStyle(a,n):a)}:i)}}),setTableCellStyles:(t,o)=>e(n=>n.type==="table"&&n.tableData?{tableData:kc(n.tableData,t,o)}:{}),mutateTableStructure:(t,o)=>e(n=>{if(n.type!=="table"||!n.tableData)return {};let r=Ic(n,t,o);return r===n?{}:{tableData:r.tableData,rawXml:r.rawXml}}),setTableColumnWidth:(t,o)=>e(n=>n.type==="table"&&n.tableData?{tableData:Rc(n.tableData,t,o)}:{}),setTableRowHeight:(t,o)=>e(n=>n.type==="table"&&n.tableData?{tableData:Mc(n.tableData,t,o)}:{}),mergeTableCells:t=>e(o=>o.type==="table"&&o.tableData?{tableData:Dc(o.tableData,t)}:{}),splitTableCell:t=>e(o=>o.type==="table"&&o.tableData?{tableData:Lc(o.tableData,t)}:{}),replaceSmartArtData:t=>e(o=>Ri(o,()=>t)),setSmartArtLayout:t=>e(o=>Ri(o,n=>pptx.switchSmartArtLayoutData(n,t))),setSmartArtColorScheme:t=>e(o=>Ri(o,n=>pptx.setSmartArtInspectorColor(n,t)))}}function Ri(e,t){if(e.type!=="smartArt"||!e.smartArtData)return {};let o=t(e.smartArtData),n={width:e.width,height:e.height};return {smartArtData:pptx.reflowSmartArtData(o,e.id,n)}}function Hc(e){let{store:t,ops:o,applyToSelected:n}=e,r=()=>t.get().editable?o.selectedElement():void 0,i=(a,l)=>pptx.createLiveColorInput({read:()=>{let p=r();return p&&{key:p.id,color:a(p),value:p}},patch:l,lookup:p=>Y(t.get(),p),preview:(p,d)=>{t.get().editable&&o.previewElement(d,p);},commit:p=>n(()=>p),remember:p=>$e(t,p)}),s={fill:i(pptx.fillColorOf,(a,l)=>Ue(a,pptx.shapeFillChange(l,void 0))),line:i(pptx.strokeColorOf,(a,l)=>Ue(a,pptx.strokeColorChange(a,l))),text:i(pptx.textColorOf,(a,l)=>"textStyle"in a?pptx.textStylePatch(a,{color:l,colorRef:void 0}):{})};return {liveColor(a,l,p){s[a][l](p);},previewShapeStyle(a,l){let p=t.get(),d=l?Y(p,l):r();p.editable&&d&&o.previewElement(d.id,Ue(d,a));},shapeStyleOf(a){let l=Y(t.get(),a);return l&&(0, chunkQWQOQXPP_cjs.a.hasShapeProperties)(l)?l.shapeStyle:void 0}}}function Di(e){return {slides:e.slides,width:e.canvasSize.width,height:e.canvasSize.height,widthEmu:e.slideSize?.widthEmu,heightEmu:e.slideSize?.heightEmu,slideSizeType:e.slideSize?.type,slideMasters:e.slideMasters,presentationProperties:e.presentationProperties,customShows:e.customShows,sections:e.sections}}function Li(e){return e.masterViewTarget?{tab:e.masterViewTab,...e.masterViewTarget}:null}function jR(e,t){let o=e[t.masterIndex];return t.layoutIndex===null?o?.name??"":o?.layouts?.[t.layoutIndex]?.name??""}async function YR(e,t){let o=[];for(let s of t){o.push({id:s.path,rId:"",slideNumber:0,elements:s.elements??[]});for(let a of s.layouts??[])o.push({id:a.path,rId:"",slideNumber:0,elements:a.elements??[]});}let{paths:n,refs:r}=pptx.collectImagePaths(o);if(n.size===0)return [...t];let i=new Map;return await Promise.all(Array.from(n).map(async s=>{try{let a=await e.getImageData(s);a&&i.set(s,a);}catch{}})),t.map(s=>({...s,elements:pptx.applyImagePathPatches(s.elements??[],i,r),layouts:s.layouts?.map(a=>({...a,elements:pptx.applyImagePathPatches(a.elements??[],i,r)}))}))}function Vc(e){let{doc:t,store:o,ops:n}=e;return {async runMasterViewCrudAction(r){let i=e.getTranslator(),s=o.get(),a=Li(s),l=e.getHandler();if(!a||!l||!s.editable)return;let p=Di(s);if(!pptx.masterViewCrudActions(p,a).find(x=>x.id===r)?.enabled)return;let u;if(r==="renameLayout"||r==="renameMaster"){let x=await pptx.promptNameDialog(i("pptx.masterView.renamePrompt"),jR(s.slideMasters,a),{t:i,host:t});if(!x)return;u=x;}let m=await pptx.applyMasterViewCrudAction(l,p,r,a,{name:u});if(!m.ok){await pptx.alertNoticeDialog(i(pptx.masterViewCrudFailureKey(r,m.reason)),{t:i,host:t});return}n.pushHistory(),e.setHandler(m.handler,true);let g=await YR(m.handler,m.data.slideMasters??[]);o.set({slideMasters:g,masterViewTarget:{masterIndex:m.target.masterIndex,layoutIndex:m.target.layoutIndex},selectedElementId:null,selectedElementIds:[]}),pptx.forgetStepsUsingRemovedParts(x=>n.history.forget(x),p,m.data),n.commitChange();}}}function QR(e){let t=new Map($(e).map(o=>[o.id,o]));return e.selectedElementIds.map(o=>t.get(o)).filter(o=>o!==void 0)}function Bc(e){let{store:t,ops:o}=e;return {mergeShapes(n){let r=t.get();if(!r.editable)return;let i=pptx.planMergeShapes(n,QR(r));if(!i)return;let s=i.created.map(a=>a.id);o.pushHistory(),t.set({...J(r,pptx.applyMergeShapesPlan($(r),i)),selectedElementId:s.at(-1)??null,selectedElementIds:s}),o.commitChange();}}}function Oi(e,t){let o=(n,r)=>{t.pushHistory(),e.set({sections:n,slides:r}),t.commitChange();};return {commitSummaryZoom({sections:n,slides:r}){e.get().editable&&o(n,r);},addSection(n,r=e.get().currentSlide){let i=e.get(),s=n.trim();if(!i.editable||!s||!i.slides[r])return null;let a=pptx.addSection(i.sections,i.slides,s,r),l=a.sections.find(p=>!i.sections.some(d=>d.id===p.id));return o(a.sections,a.slides),l?.id??null},renameSection(n,r){let i=e.get(),s=r.trim(),a=i.sections.find(p=>p.id===n);if(!i.editable||!a||!s||a.name===s)return;let l=pptx.renameSection(i.sections,i.slides,n,s);o(l.sections,l.slides);},deleteSection(n){let r=e.get();if(!r.editable||!r.sections.some(s=>s.id===n))return;let i=pptx.deleteSection(r.sections,r.slides,n);o(i.sections,i.slides);},moveSection(n,r){let i=e.get(),s=r==="up"?pptx.moveSectionUp(i.sections,n):pptx.moveSectionDown(i.sections,n);!i.editable||s===i.sections||o(s,i.slides);},moveSlidesToSection(n,r){let i=e.get();if(!i.editable||n.length===0)return;let s=pptx.moveSlidesToSection(i.sections,i.slides,n,r);s.sections!==i.sections&&o(s.sections,s.slides);},toggleSection(n){let r=e.get();r.sections.some(i=>i.id===n)&&e.set({sections:r.sections.map(i=>i.id===n?{...i,collapsed:!i.collapsed}:i)});}}}function mo(e){return e.map((t,o)=>({...t,slideNumber:o+1}))}function Hi(e){let{store:t,ops:o}=e;function n(r,i,s,a){let l=e.getHandler();return l?l.applyLayoutToSlide(r,i,[...t.get().slides]).then(async p=>{let d=await l.getTemplateElementsForSlide(p.id),u=t.get(),m="none",g=[...u.slides];a?{slides:g,completion:m}=pptx.placeInsertedLayout(g,a,p):u.slides[r]?.id===s&&(m="replace"),m!=="none"&&(a||(o.pushHistory(),g[r]=p),t.set({slides:g,templateElementsBySlideId:{...u.templateElementsBySlideId,[p.id]:d}}),o.commitChange());},()=>false).then(p=>p!==false).catch(()=>false):Promise.resolve(false)}return {addSlide(){let r=t.get();if(!r.editable)return;o.pushHistory();let i=r.currentSlide+1,s=pptx.createBlankSlide(i+1),a=mo([...r.slides.slice(0,i),s,...r.slides.slice(i)]);t.set({slides:a,currentSlide:i,selectedElementId:null,selectedElementIds:[]}),o.commitChange();},duplicateSlide(){let r=t.get(),i=r.slides[r.currentSlide];if(!r.editable||!i)return;o.pushHistory();let s=r.currentSlide+1,a={...(0, chunkQWQOQXPP_cjs.a.duplicateSlide)(i,r.slides.length+1),id:pptx.makeSlideId()},l=r.templateElementsBySlideId[i.id]??[],p=mo([...r.slides.slice(0,s),a,...r.slides.slice(s)]);t.set({slides:p,templateElementsBySlideId:{...r.templateElementsBySlideId,[a.id]:l.map(chunkQWQOQXPP_cjs.a.cloneElement)},currentSlide:s,selectedElementId:null,selectedElementIds:[]}),o.commitChange();},deleteSlide(){let r=t.get();if(!r.editable||r.slides.length<=1)return;o.pushHistory();let i=mo(r.slides.filter((l,p)=>p!==r.currentSlide)),s=Math.min(r.currentSlide,i.length-1),a={...r.templateElementsBySlideId};delete a[r.slides[r.currentSlide].id],t.set({slides:i,templateElementsBySlideId:a,currentSlide:s,selectedElementId:null,selectedElementIds:[]}),o.commitChange();},insertSlideFromLayout(r,i){let s=t.get();if(!s.editable||!r)return;o.pushHistory();let a=s.currentSlide+1,l={...pptx.createBlankSlide(a+1),layoutPath:r,...i?{layoutName:i}:{}},p=mo([...s.slides.slice(0,a),l,...s.slides.slice(a)]);t.set({slides:p,currentSlide:a,selectedElementId:null,selectedElementIds:[]}),o.commitChange(),n(a,r,l.id,t.get().slides[a]);},insertSlideFromTemplate(r){let i=t.get();if(!i.editable)return;o.pushHistory();let s=i.currentSlide+1,a=pptx.buildSlideTemplateSlide(r,pptx.makeSlideId(),s+1,{slideWidth:i.canvasSize.width,slideHeight:i.canvasSize.height,scheme:pptx.templateSchemeFromTheme(i.colorScheme)}),l=mo([...i.slides.slice(0,s),a,...i.slides.slice(s)]);t.set({slides:l,currentSlide:s,selectedElementId:null,selectedElementIds:[]}),o.commitChange();},getTemplateScheme(){return pptx.templateSchemeFromTheme(t.get().colorScheme)},applyLayout(r){let i=t.get(),s=i.slides[i.currentSlide];return !i.editable||!s||!r?Promise.resolve(false):n(i.currentSlide,r,s.id)},resetSlide(){let r=t.get(),i=r.slides[r.currentSlide],s=pptx.resetSlideLayoutPath(i);!r.editable||!i||!s||n(r.currentSlide,s,i.id);}}}var mM=24;function uo(e,t){return He(e)?pptx.applyTextStyleUpdate(e,t,null).patch:{}}function In(e,t,o,n){if(!He(e))return {};let r=o?.text??Rt(),i=r===void 0?e:{...e,text:r,textSegments:o?.textSegments??pptx.remapTextToSegments(r,e.textSegments,e.textStyle)},s=pptx.getInlineEditorSelectionResult(i.textSegments,{preserveCaret:true});return s.kind!=="supported"||s.snapshot&&s.snapshot.elementId!==e.id?{}:{...r===void 0?{}:{text:r},...pptx.toggleSelectionBullets(i,t,s.selection,s.snapshot?.textSegments,n).patch}}function Rn(e,t){let o=rt(e).paragraphMarginLeft,n=Math.max(0,o+t*mM);return uo(e,{paragraphMarginLeft:n})}function Fi(e,t){return uo(e,{align:t})}function Vi(e,t){return uo(e,{lineSpacing:t})}function Gc(e,t){return uo(e,{textDirection:t})}function Uc(e,t){return uo(e,{columnCount:Math.max(1,Math.round(t))})}function qc(e){return e.selectedTableCells.length>0?e.selectedTableCells.map(({row:t,column:o})=>({row:t,col:o})):e.selectedTableCell?[{row:e.selectedTableCell.row,col:e.selectedTableCell.column}]:void 0}function Wc(e,t,o){if(t.type!=="table")return;let n=qc(e.get());return pptx.tableCellsTextStylePatch(t,n,o(pptx.tableCellsTextFormat(t,n)))}function Kc(e,t,o){if(t.type==="table")return pptx.tableCellsChangeCasePatch(t,qc(e.get()),o)}function Bi(e,t,o){let n=()=>({listConversionScope:o?.()}),r=Wc.bind(null,e),i=a=>t(l=>r(l,p=>({[a]:!p[a]}))??Ir(l,a)),s=a=>({fontSize:Math.min(400,Math.max(1,a))});return {toggleBold:()=>i("bold"),toggleItalic:()=>i("italic"),toggleUnderline:()=>i("underline"),toggleStrikethrough:()=>i("strikethrough"),toggleTextShadow:()=>t(a=>r(a,l=>pptx.tableTextShadowUpdate(!!l.textShadowColor))??Hr(a)),changeFontSize:a=>t(l=>r(l,p=>s((p.fontSize??18)+a))??Rr(l,a)),stepFontSize:a=>t(l=>r(l,p=>s(pptx.stepFontSizePt(p.fontSize??18,a)))??lp(l,a)),setFontSize:a=>t(l=>r(l,()=>s(a))??oo(l,a)),setFontFamily:a=>t(l=>r(l,()=>({fontFamily:a}))??Lr(l,a)),setTextColor:(a,l)=>{$e(e,a),t(p=>r(p,()=>({color:a}))??Mr(p,a,l));},setHighlightColor:a=>{$e(e,a),t(l=>r(l,()=>({highlightColor:a}))??Dr(l,a));},setCharacterSpacing:a=>t(l=>r(l,()=>({characterSpacing:a}))??Or(l,a)),changeCase:a=>t((l,p)=>{let d=Kc(e,l,a);if(d)return d;if(!p)return Fr(l,a);let{text:u,textSegments:m}=pptx.transformInlineListCase(p,null,a);return {text:u,textSegments:m}}),clearFormatting:()=>t(a=>r(a,()=>({bold:false,italic:false,underline:false,strikethrough:false,highlightColor:void 0,characterSpacing:0,...pptx.tableTextShadowUpdate(true)}))??Vr(a)),patchSelectedTextStyle:a=>t(l=>Ye(l,a)),toggleBulletList:()=>t((a,l)=>In(a,"bullet",l,n())),toggleNumberedList:()=>t((a,l)=>In(a,"numbered",l,n())),increaseIndent:()=>t(a=>Rn(a,1)),decreaseIndent:()=>t(a=>Rn(a,-1)),setTextAlign:a=>t(l=>Fi(l,a)),setLineSpacing:a=>t(l=>Vi(l,a)),setTextDirection:a=>t(l=>Gc(l,a)),setColumnCount:a=>t(l=>Uc(l,a))}}function zi(e){let{store:t,ops:o}=e;return {applyTransition(n,r,i,s){let a=t.get(),l=a.slides[a.currentSlide];if(!a.editable||!l)return;let p=Math.max(0,Math.round(r));o.pushHistory();let d=s?{advanceOnClick:s.onClick,advanceAfterMs:s.afterMs}:{};if(i){let u={type:n,durationMs:p,...d};t.set({slides:pptx.updateAllSlides(a.slides,{transition:u})});}else {let u={...l.transition,type:n,durationMs:p,...d};t.set({slides:pptx.updateSlide(a.slides,a.currentSlide,{transition:u})});}o.commitChange();},applyTransitionDraft(n,r){let i=t.get(),s=i.slides[i.currentSlide];if(!i.editable||!s)return;let a=pptx.applyRibbonTransitionDraft(s,n),l=new Set(pptx.ribbonTransitionTargets(i.slides.length,i.currentSlide,r));o.pushHistory(),t.set({slides:i.slides.map((p,d)=>l.has(d)?{...p,transition:{...a}}:p)}),o.commitChange();},applyTransitionChange(n){let r=t.get(),i=r.slides[r.currentSlide];if(!r.editable||!i)return;o.pushHistory();let s=pptx.mergeSlideTransition(i.transition,n);t.set({slides:pptx.updateSlide(r.slides,r.currentSlide,{transition:s})}),o.commitChange();}}}var EM=new Set(["showGuides","snapToGrid","snapToShape"]);function Ni(e){return EM.has(e)}function Yc(e){return {autoSave:true,spellCheck:false,reducedMotion:false,showGrid:e.showGrid,showRulers:e.showRulers,snapToGrid:e.snapToGrid,snapToObjects:e.snapToShape,showGuides:e.showGuides}}function _i(e,t){let o=pptx.viewerPreferencesFromViewProperties({viewProperties:t},Yc(e));return {snapToGrid:o.snapToGrid,snapToShape:o.snapToObjects??e.snapToShape,showGuides:o.showGuides??e.showGuides}}function Gi(e,t,o){let n=Yc({...e,[t]:o}),r=pptx.viewPropertiesPatchFromPreferences(n);return {...e.viewProperties,slideViewPr:{...e.viewProperties?.slideViewPr,...r.slideViewPr},...r.gridSpacing?{gridSpacing:r.gridSpacing}:{}}}function Ui(e){let{doc:t,store:o,ops:n}=e,r=ii(o,n),i=fi({store:o,ops:n,getHandler:e.getHandler}),s=a=>{if(!a)return;let l=o.get();if(!(!l.editable||!l.slides[l.currentSlide]))return n.pushHistory(),o.set({slides:pptx.appendElementOnSlide(l.slides,l.currentSlide,a),selectedElementId:a.id,selectedElementIds:[a.id]}),n.commitChange(),a.id};return {insertElement:s,...Bi(o,r,e.getListConversionScope),...mi({store:o,ops:n,applyToSelected:r}),...gi({store:o,ops:n}),...Hi({store:o,ops:n,getHandler:e.getHandler}),...xi({store:o,ops:n}),...zi({store:o,ops:n}),...ai({store:o,ops:n}),...Mi(r),...Hc({store:o,ops:n,applyToSelected:r}),...yi({store:o,ops:n}),...i,...yc({store:o,ops:n,getHandler:e.getHandler}),...Bc({store:o,ops:n}),...Sc({doc:t,store:o,ops:n}),...hd({store:o,applyToSelected:r}),sections:Oi(o,n),masterView:Vc({doc:t,getTranslator:e.getTranslator,store:o,ops:n,getHandler:e.getHandler,setHandler:e.setHandler}),comments:gc({store:o,ops:n,getUserName:e.getUserName}),toggleFormatPainter(){let a=o.get();o.set({formatPainterSourceId:a.formatPainterSourceId?null:a.selectedElementId});},setShapeFill:(a,l,p=true)=>{p&&$e(o,a),r(d=>Ue(d,pptx.shapeFillChange(a,l)));},setShapeStroke:(a,l,p=true)=>{p&&$e(o,a),r(d=>Ue(d,pptx.strokeColorChange(d,a,l)));},setShapeStrokeWidth:a=>r(l=>Ue(l,{strokeWidth:Math.max(0,a)})),setShapeStyle:a=>r(l=>Ue(l,a)),setShapeType:a=>r(l=>l.type==="shape"?{shapeType:a}:{}),pushRecentColor:a=>$e(o,a),setGeometry(a){r(l=>{let p={};return a.x!==void 0&&Number.isFinite(a.x)&&(p.x=Math.round(a.x)),a.y!==void 0&&Number.isFinite(a.y)&&(p.y=Math.round(a.y)),a.width!==void 0&&Number.isFinite(a.width)&&(p.width=Math.max(chunkQWQOQXPP_cjs.a.MIN_ELEMENT_SIZE,Math.round(a.width))),a.height!==void 0&&Number.isFinite(a.height)&&(p.height=Math.max(chunkQWQOQXPP_cjs.a.MIN_ELEMENT_SIZE,Math.round(a.height))),a.rotation!==void 0&&Number.isFinite(a.rotation)&&(p.rotation=a.rotation),l.type==="zoom"&&l.zoomType==="summary"&&a.summaryTargets?{...p,summaryTargets:a.summaryTargets}:l.type==="zoom"&&l.zoomType!=="summary"?{...p,...a.zoomImageType!==void 0?{zoomImageType:a.zoomImageType,imagePath:a.imagePath,imageData:a.imageData}:{},...a.returnToParent!==void 0?{returnToParent:a.returnToParent}:{},...a.zoomShowBackground!==void 0?{zoomShowBackground:a.zoomShowBackground}:{},...a.transitionDurationMs!==void 0?{transitionDurationMs:a.transitionDurationMs}:{}}:p});},insert(a,l,p){let d=o.get();if(!d.slides[d.currentSlide])return;let u=Ci(a,d.canvasSize,l,p);u.type==="text"?pptx.insertTextBoxForEditing(u,s,e.enterInlineEdit):s(u);},async insertImage(){let a=o.get();!a.editable||!a.slides[a.currentSlide]||s(await kn(t,a.canvasSize));},async insertMedia(){let a=o.get();!a.editable||!a.slides[a.currentSlide]||s(await wi(t,a.canvasSize));},insertChart(a=pptx.DEFAULT_INSERT_CHART_KIND,l){let p=o.get();p.slides[p.currentSlide]&&s(Ei(a,p.canvasSize,l));},insertSmartArt(a,l){let p=o.get();p.slides[p.currentSlide]&&s(Ti(a,l,p.canvasSize));},insertEquation(a){let l=o.get();l.slides[l.currentSlide]&&s(Pi(a,l.canvasSize));},updateEquation:(a,l)=>n.updateEquation(a,l),insertActionButton(a){let l=o.get();l.slides[l.currentSlide]&&s(Ai(a,l.canvasSize));},insertField(a,l){let p=o.get();if(!p.slides[p.currentSlide])return;let d=l??ki(a,{slideNumber:p.currentSlide+1});s(Ii(a,d,p.canvasSize));},duplicateSelected:()=>{n.duplicateSelected();},deleteSelected:()=>n.deleteSelected(),selectAll(){let a=o.get(),l=$(a).filter(p=>pptx.isElementIdInteractive(p.id,a.editTemplateMode)).map(p=>p.id);l.length>0&&n.select(l.at(-1)??null,l);},toggleViewOption(a){let l=o.get(),p=!l[a];o.set(Ni(a)?{[a]:p,viewProperties:Gi(l,a,p)}:{[a]:p});for(let d of t.querySelectorAll(".pptxv"))d.classList.toggle(`pptxv-${a}`,p);},addGuide(a,l){let p=o.get(),d=pptx.createGuide(`guide-${Date.now()}`,a,p.canvasSize);o.set({guides:[...p.guides,l===void 0?d:{...d,position:l}]});},activateEyedropper:()=>o.set({eyedropperActive:true}),toggleSpellCheck:()=>o.set({spellCheckEnabled:!o.get().spellCheckEnabled}),async replaceSelectedImage(){let a=await kn(t,o.get().canvasSize);!a||a.type!=="image"||r(l=>l.type==="image"?{imageData:a.imageData,imagePath:a.imagePath,svgData:a.svgData,svgPath:a.svgPath}:{});},resetSelectedImage:()=>r(a=>(0, chunkQWQOQXPP_cjs.a.isImageLikeElement)(a)?pptx.imageResetPatch():{}),resetSelectedCrop:()=>r(a=>(0, chunkQWQOQXPP_cjs.a.isImageLikeElement)(a)&&pptx.canInteractWithElement(a,"crop")?pptx.cropResetPatch():{})}}function xo(e){let t=e,o=new Map,n=false,r=()=>{n=true;try{let i=!0;for(let s=1;i;s++){if(s>100)throw new Error("Store listeners kept changing the state: one never settles.");i=!1;for(let a of Array.from(o.keys())){let l=o.get(a);if(l===void 0||l===t)continue;let p=t;o.set(a,p),a(p,l),i||=t!==p;}}}finally{n=false;}};return {get:()=>t,set:i=>{let s=false;for(let a of Object.keys(i))if(i[a]!==t[a]){s=true;break}s&&(t={...t,...i},n||r());},subscribe:i=>(o.has(i)||o.set(i,t),()=>{o.delete(i);})}}function go(e){return {slides:[],sections:[],presentationProperties:{},viewProperties:void 0,headerFooter:{},coreProperties:void 0,appProperties:void 0,customProperties:[],customShows:[],modernCommentAuthors:[],commentAuthors:[],activeCustomShowId:null,embeddedFonts:[],outlineFontsTick:0,embedFonts:true,customFontFamilies:[],hostFontFamilies:[],signatures:void 0,isPasswordProtected:false,presentationPassword:null,templateElementsBySlideId:{},slideMasters:[],themeOptions:[],notesMaster:void 0,notesCanvasSize:void 0,handoutMaster:void 0,hasMacros:false,masterViewTab:"slides",handoutSlidesPerPage:4,masterViewTarget:null,canvasSize:{width:pptx.DEFAULT_CANVAS_WIDTH,height:pptx.DEFAULT_CANVAS_HEIGHT},slideSize:void 0,mediaDataUrls:new Map,colorScheme:void 0,fontScheme:void 0,formatScheme:void 0,themeName:void 0,deckStyleHeld:false,tagCollections:[],tableStyleMap:void 0,tableStylesDefaultId:void 0,tableStylesToDelete:[],currentSlide:0,zoom:"fit",loading:false,deckLoad:0,error:null,presenting:false,endOfShow:false,enteringBackward:false,editable:false,protectedView:false,selectedElementId:null,selectedElementIds:[],selectedTableCell:null,selectedTableCells:[],selectedTextRange:null,chartPartSelection:null,findMatches:[],findMatchIndex:-1,chartFormat:null,chartFormatPaneOpen:false,formatPainterSourceId:null,editTemplateMode:false,dirty:false,interactionActive:false,notesExpanded:false,inspectorOpen:pptx.initialInspectorOpen(e),remotePresences:[],cursors:[],followedClientId:null,clipboardPayload:null,pasteOptionsToolbar:null,drawTool:"select",editPointsElementId:null,freeformTool:null,drawColor:pptx.DEFAULT_STROKE_COLOR,drawWidth:3,showGrid:false,showRulers:false,snapToGrid:false,snapToShape:true,showGuides:true,guides:[],eyedropperActive:false,cropSession:null,spellCheckEnabled:false,externalContentEnabled:false,externalContentBarClosed:false,readOnlyRecommendation:null,readOnlyBannerDismissed:false,readOnlyEditAnyway:false,modifyVerifier:void 0,readOnlyPasswordPromptOpen:false,readOnlyPasswordError:null,readOnlyCheckingPassword:false,readOnlyPasswordCheck:0,compatToasts:[],runProgramNotices:[]}}function qe(e,t){return t<=0?0:Math.min(Math.max(Math.trunc(e),0),t-1)}var Mn=(e,t=pptx.DEFAULT_FIND_REPLACE_OPTIONS.includeNotes,o=pptx.DEFAULT_FIND_REPLACE_OPTIONS.includeChartTitles,n=pptx.DEFAULT_FIND_REPLACE_OPTIONS.includeChartData)=>({matchCase:e,includeNotes:t,includeChartTitles:o,includeChartData:n}),GM=(e,t)=>e.matchCase===t.matchCase&&e.includeNotes===t.includeNotes&&e.includeChartTitles===t.includeChartTitles&&e.includeChartData===t.includeChartData;function Wi(e){let{store:t,ops:o}=e,n=pptx.createFindReplaceController({slides:()=>t.get().slides,commit:a=>{o.pushHistory(),t.set({slides:[...a]}),o.commitChange();},navigate:({slideIndex:a,elementId:l})=>{let p=t.get();p.currentSlide!==a&&t.set({currentSlide:qe(a,p.slides.length)}),o.select(l);}}),r=()=>n.getSnapshot().session;n.subscribe(()=>{let a=r(),l=t.get();(l.findMatches!==a.matches||l.findMatchIndex!==a.current)&&t.set({findMatches:a.matches,findMatchIndex:a.current});});let i=(a,l)=>r().query===a&&GM(r().options,l),s=(a,l,p)=>!t.get().editable||!a?false:(i(a,p)||n.search({query:a,options:p}),n.setReplacement(l),true);return {replacementAvailability(a,l,p,d,u){let m=Mn(l,p,d,u);return i(a,m)?pptx.findReplacementAvailability(r().matches,r().current):pptx.findReplacementAvailability(pptx.findInSlides(t.get().slides,a,m),0)},search(a,l,p,d,u){return n.search({query:a,options:Mn(l,p,d,u)}),r().matches.length},replaceCurrent(a,l,p,d,u,m){let g=Mn(p,d,u,m);return s(a,l,g)?n.replaceCurrent():0},replaceAll(a,l,p,d,u,m){let g=Mn(p,d,u,m);return s(a,l,g)?n.replaceAll():0},next:n.next,previous:n.previous,status:()=>pptx.findReplaceStatus(r()),close:n.close,bar:n}}function Zc(e,t,o){let n=()=>{let l=o.store.get(),p=o.getHandler(),d=l.slides[l.currentSlide];return !l.editable||l.loading||l.error||l.presenting||l.masterViewTarget||l.editTemplateMode||l.drawTool!=="select"||o.isEditing()||!d||!p?null:{documentId:p,slideId:d.id,canvasSize:l.canvasSize}},r=()=>pptx.attachEditorImagePaste(e,{getCanvas:()=>t,getTarget:n,insertElement:o.insertElement}),i=n(),s=r(),a=o.store.subscribe(()=>{let l=n();(l?.documentId!==i?.documentId||l?.slideId!==i?.slideId||l?.canvasSize.width!==i?.canvasSize.width||l?.canvasSize.height!==i?.canvasSize.height)&&(s(),s=r()),i=l;});return ()=>{a(),s();}}function WM(e){return {getEditingElement:()=>{let t=e.inlineElementId();return t?Y(e.store.get(),t)??null:null},cancelEdit:()=>{e.inlineElementId()!==null&&e.closeInline(false);},updateElement:(t,o)=>{e.pushHistory(),e.previewElement(t,o),e.commitChange();},enterEdit:t=>e.openInlineEdit(t)}}function Qc(e,t){return pptx.attachInlineRichPaste(e,WM(t))}var $M=["prevSlide","nextSlide"];function Ki(e){let t={escape:()=>{!e.cancelFormatPainter()&&!e.closeShortcuts()&&!e.selectParent?.()&&e.deselect();},toggleShortcuts:()=>e.toggleShortcuts(),find:()=>e.toggleFind?.(),undo:()=>e.undo(),redo:()=>e.redo(),paste:()=>e.paste(),selectAll:()=>e.selectAll(),delete:()=>e.deleteSelected(),duplicate:()=>e.duplicateSelected(),copy:()=>e.copySelected(),cut:()=>e.cutSelected(),group:()=>e.groupSelected(),ungroup:()=>e.ungroupSelected(),nudge:(o,n)=>e.nudgeSelected(o,n),alignLeft:()=>e.setTextAlign?.("left"),alignCenter:()=>e.setTextAlign?.("center"),alignRight:()=>e.setTextAlign?.("right"),alignJustify:()=>e.setTextAlign?.("justify"),increaseFontSize:()=>e.stepFontSize?.("increase"),decreaseFontSize:()=>e.stepFontSize?.("decrease"),copyFormat:()=>e.copyFormat?.(),pasteFormat:()=>e.pasteFormat?.(),newSlide:()=>e.addSlide?.(),hyperlink:()=>e.openHyperlink?.(),findReplace:()=>e.toggleFindReplace?.(),clearFormatting:()=>e.clearFormatting?.(),cycleSelectionNext:()=>e.cycleSelection?.("next"),cycleSelectionPrev:()=>e.cycleSelection?.("prev"),editText:()=>e.editText?.(),pasteSpecial:()=>e.onPasteSpecial?.()};return o=>{e.isActive()&&pptx.dispatchEditorKey(o,{canPaste:e.canPaste?.(),hasSelection:e.getSelectedId()!==null,keyboard:e.getKeyboardCustomization?.(),passThrough:$M},t);}}var ZM=e=>t=>Y(e,t);function fo(e,t){return pptx.isElementIdInteractive(t,e.editTemplateMode)&&pptx.canInteractWithElement(Y(e,t),"select")}function bo(e,t,o){return pptx.filterInteractableIds(t,ZM(e),o)}function em(e,t){let o=e.selectedElementIds.length>1&&e.selectedElementIds.includes(t)?e.selectedElementIds:[t];return bo(e,o,"move").length>0}var QM=pptx.resolveElementInteractivity(void 0);function JM(e,t){let o={...e};for(let n of Object.keys(o))o[n]&&=t[n];return o}function Dn(e){return e.selectedElementIds.reduce((t,o)=>JM(t,pptx.resolveElementInteractivity(Y(e,o))),QM)}function tm(e,t){let o=e.store.get();!o.editable||!o.handoutMaster||o.handoutSlidesPerPage===t||(e.pushHistory(),e.store.set({handoutSlidesPerPage:t,handoutMaster:{...o.handoutMaster,slidesPerPage:t}}),e.commitChange());}function om(e,t){return {selectedElementId:e,selectedElementIds:t,selectedTableCell:null,selectedTableCells:[],selectedTextRange:null,chartPartSelection:null}}function nm(e){return {commitTableCell(t,o,n,r){let i=e.store.get(),s=Y(i,t);if(s?.type!=="table"||!s.tableData?.rows[o]?.cells[n])return;let a=e.transformCommittedText?e.transformCommittedText(r,pptx.getCellText(s,o,n)):r;e.pushHistory();let l=s.tableData.rows.map((p,d)=>({...p,cells:p.cells.map((u,m)=>d===o&&m===n?pptx.withCellText(u,a):u)}));e.store.set(J(i,Fe(i,t,p=>p.type==="table"?{...p,tableData:{...p.tableData,rows:l}}:p))),e.commitChange();},replaceTableElement(t){let o=e.store.get();Y(o,t.id)?.type==="table"&&(e.pushHistory(),e.store.set(J(o,Fe(o,t.id,()=>t))),e.commitChange());},endTableCellEdit(t,o,n,r){let i=e.store.get(),s=Y(i,t);if(s?.type!=="table")return;let a=pptx.resolveTableCellEditEnd(s,o,n,r,{...e.transformCommittedText?{transformText:e.transformCommittedText}:{}}),l=a.element,p=a.edit??a.select,d=p?{selectedTableCell:{row:p.row,column:p.col},selectedTableCells:[{row:p.row,column:p.col}]}:{};return l?(e.pushHistory(),e.store.set({...J(i,Fe(i,t,()=>l)),...d}),e.commitChange()):p&&e.store.set(d),a},updateEquation(t,o){let n=e.store.get(),r=Y(n,t);!r||!(0, chunkQWQOQXPP_cjs.a.hasTextProperties)(r)||!r.textSegments?.some(i=>i.equationXml)||(e.pushHistory(),e.store.set(J(n,Fe(n,t,i=>(0, chunkQWQOQXPP_cjs.a.hasTextProperties)(i)?{...i,textSegments:i.textSegments?.map(s=>{if(!s.equationXml)return s;let{equationSourceXml:a,...l}=s;return {...l,equationXml:o}})}:i))),e.commitChange());}}}var xD=800;function $i(e){let{store:t}=e,o=pptx.createEditorHistoryController(),n=0,r=(S=t.get())=>S.selectedElementId?Y(S,S.selectedElementId):void 0,i=(S,y=S?[S]:[])=>t.set(om(S,y)),s,a,l=()=>{let S=t.get(),y=s,b=a,E={slides:y&&b?S.slides.map((w,T)=>{if(T!==S.currentSlide&&y.slides[T]===w){let A=b.slides[T];if(A)return A}return pptx.cloneSlide(w)}):pptx.cloneSlides(S.slides),sections:y&&b&&y.sections===S.sections?b.sections:structuredClone(S.sections),coreProperties:y&&b&&y.coreProperties===S.coreProperties?b.coreProperties:structuredClone(S.coreProperties),appProperties:y&&b&&y.appProperties===S.appProperties?b.appProperties:structuredClone(S.appProperties),customProperties:y&&b&&y.customProperties===S.customProperties?b.customProperties:structuredClone(S.customProperties),templateElementsBySlideId:y&&b&&y.templateElementsBySlideId===S.templateElementsBySlideId?b.templateElementsBySlideId:pptx.cloneTemplateElementsBySlideId(S.templateElementsBySlideId),slideMasters:y&&b&&y.slideMasters===S.slideMasters?b.slideMasters:structuredClone(S.slideMasters),notesMaster:y&&b&&y.notesMaster===S.notesMaster?b.notesMaster:structuredClone(S.notesMaster),handoutMaster:y&&b&&y.handoutMaster===S.handoutMaster?b.handoutMaster:structuredClone(S.handoutMaster),handoutSlidesPerPage:S.handoutSlidesPerPage,presentationProperties:y&&b&&y.presentationProperties===S.presentationProperties?b.presentationProperties:structuredClone(S.presentationProperties),headerFooter:y&&b&&y.headerFooter===S.headerFooter?b.headerFooter:structuredClone(S.headerFooter),customShows:y&&b&&y.customShows===S.customShows?b.customShows:structuredClone(S.customShows),theme:qt(S)};return s=S,a=E,E},p=(S="")=>{o.record(l(),S),n=0,e.onHistoryChange();},d=()=>{t.set({dirty:true}),e.onHistoryChange(),e.onChange?.();},u=(S,y)=>{let b=t.get(),C=Fe(b,S,E=>({...E,...y}));t.set(J(b,C));},m=(S,y)=>u(S,y),g=S=>{if(S.length===0)return;if(S.length===1){let C=S[0];m(C.id,C.box);return}let y=t.get(),b=$(y);for(let{id:C,box:E}of S)b=Fe({...y,...J(y,b)},C,w=>({...w,...E}));t.set(J(y,b));},x=S=>{S&&(t.set({slides:pptx.cloneSlides(S.slides),sections:structuredClone(S.sections),coreProperties:structuredClone(S.coreProperties),appProperties:structuredClone(S.appProperties),customProperties:structuredClone(S.customProperties),templateElementsBySlideId:pptx.cloneTemplateElementsBySlideId(S.templateElementsBySlideId),slideMasters:structuredClone(S.slideMasters),notesMaster:structuredClone(S.notesMaster),handoutMaster:structuredClone(S.handoutMaster),handoutSlidesPerPage:S.handoutSlidesPerPage,presentationProperties:structuredClone(S.presentationProperties),headerFooter:structuredClone(S.headerFooter),customShows:structuredClone(S.customShows),currentSlide:qe(t.get().currentSlide,S.slides.length),interactionActive:false}),d());},f=S=>{let y=l(),b=S(y);b&&La(t,e.getHandler(),y.theme,b.theme),x(b);},h=nm({store:t,pushHistory:p,commitChange:d,transformCommittedText:e.transformCommittedText}),v={readInlineList:e.readInlineList,formatInlineList:e.formatInlineList,cancelInlineList:e.cancelInlineList,selectedElement:r,select:i,pushHistory:p,commitChange:d,patchGeometry:m,patchGeometries:g,previewElement:u,deleteSelected(){let S=t.get(),y=S.selectedElementId;!S.editable||!y||!r(S)||(p(),t.set({...J(S,$(S).filter(b=>!S.selectedElementIds.includes(b.id))),selectedElementId:null,selectedElementIds:[]}),d());},duplicateSelected(){let S=t.get(),y=S.selectedElementId;if(!S.editable||!y)return null;let b=r(S);if(!b)return null;let C=(0, chunkQWQOQXPP_cjs.a.duplicateElement)(b);return C.x+=20,C.y+=20,p(),t.set({...J(S,[...$(S),C]),selectedElementId:C.id,selectedElementIds:[C.id]}),d(),C.id},nudgeSelected(S,y){let b=t.get(),C=r(b),E=b.selectedElementId;if(!C||!E)return;let w=Date.now();w-n>xD&&p(),n=w,t.set(J(b,Fe(b,E,T=>({...T,x:C.x+S,y:C.y+y})))),d();},commitInlineText(S,y,b){let C=t.get(),E=Y(C,S);if(!E)return;let w=e.transformCommittedText?e.transformCommittedText(y,E.text):y;p();let T=typeof document<"u"?document.querySelector("[data-inline-editor]"):null,A=Ar(E,T),P=kr(E,T);t.set(J(C,Fe(C,S,M=>({...M,...Ko(E,w,b),...A!==void 0?{height:A}:{},...P!=="unchanged"?{textStyle:{...E.textStyle,autoFitFontScale:P.fontScale,autoFitLineSpacingReduction:P.lnSpcReduction}}:{}})))),d();},commitNotes(S,y){let b=t.get(),C=b.slides[b.currentSlide];!b.editable||!C||C.notes===S&&y===void 0||(p(),t.set({slides:pptx.updateSlideNotes(b.slides,b.currentSlide,S,y)}),d(),e.onNotesUpdate?.(S));},setHandoutSlidesPerPage(S){tm({store:t,pushHistory:p,commitChange:d},S);},applyFormatPainter(S,y){let b=t.get(),C=Y(b,S),E=Y(b,y);return !b.editable||!C||!E||S===y?false:(p(),t.set(J(b,Fe(b,y,w=>pptx.applyFormatToElement(w,pptx.copyFormatFromElement(C))))),d(),true)},...h,updateDocumentProperties(S,y,b){t.get().editable&&(p(),t.set({coreProperties:structuredClone(S),appProperties:structuredClone(y),customProperties:structuredClone(b)}),d());},updatePresentationProperties(S){t.get().editable&&(p(),t.set({presentationProperties:structuredClone(S)}),d());},updateSections(S){t.get().editable&&(p(),t.set({sections:structuredClone(S)}),d());},updateHeaderFooter(S){t.get().editable&&(p(),t.set({headerFooter:structuredClone(S)}),d());},updateCustomShows(S){t.get().editable&&(p(),t.set({customShows:structuredClone(S)}),d());},undo(){f(S=>o.undo(S)?.snapshot);},redo(){f(S=>o.redo(S)?.snapshot);},history:o,canUndo:()=>o.getSnapshot().canUndo,canRedo:()=>o.getSnapshot().canRedo,undoLabel:()=>o.getSnapshot().undoLabel,redoLabel:()=>o.getSnapshot().redoLabel,clearHistory(){o.clear(),n=0,e.onHistoryChange();},setHistoryDepth(S){o.setMaxDepth(S);},async save(S){let y=await v.serialize(S);return t.set({dirty:false}),y},async serialize(S){let y=e.getHandler();if(!y)throw new Error("No presentation is loaded.");let b=t.get(),C=e.getPendingInlineTextEdit?.(),E=C?e.transformCommittedText?.(C.snapshot.text,Y(b,C.snapshot.elementId)?.text)??C.snapshot.text:void 0,w=C&&"masterView"in C.target?pptx.overlayMasterViewInlineSnapshot(b,C.target.masterView,C.snapshot,E):null,T=pptx.buildSaveSlides(b.slides,b.templateElementsBySlideId).map(P=>C&&"slideId"in C.target&&P.id===C.target.slideId?{...P,elements:[...pptx.overlayInlineTextSnapshot(P.elements,C.snapshot,E)]}:P);return await pptx.saveDeckWithPassword(y,T,pptx.buildDeckSaveOptions({sections:b.sections,coreProperties:b.coreProperties,appProperties:b.appProperties,customProperties:b.customProperties,headerFooter:b.headerFooter,presentationProperties:b.presentationProperties,viewProperties:b.viewProperties,customShows:b.customShows,tagCollections:b.tagCollections,slideMasters:w?.slideMasters??b.slideMasters,notesMaster:w?.notesMaster??b.notesMaster,handoutMaster:w?.handoutMaster??b.handoutMaster,tableStyleMap:b.tableStyleMap,tableStylesDefaultId:b.tableStylesDefaultId,tableStylesToDelete:b.tableStylesToDelete,...S&&{outputFormat:S},slideSize:pptx.resolveSlideSizeSelection({current:b.slideSize,canvas:b.canvasSize}).size,embedFonts:b.embedFonts}),{password:b.presentationPassword,passwordProtected:b.presentationPassword!==null})}};return v}function am(e){let{doc:t,store:o,ops:n}=e,r=null,i=()=>{window.removeEventListener("pointermove",s),window.removeEventListener("pointerup",a),window.removeEventListener("pointercancel",a);};function s(l){if(!r||l.pointerId!==r.pointerId)return;let p=e.stagePoint(l);if(!p)return;let d=e.getScale();r.el.style.left=`${Math.min(r.startX,p.x)*d}px`,r.el.style.top=`${Math.min(r.startY,p.y)*d}px`,r.el.style.width=`${Math.abs(p.x-r.startX)*d}px`,r.el.style.height=`${Math.abs(p.y-r.startY)*d}px`;}function a(l){if(!r||l.pointerId!==r.pointerId)return;let p=e.stagePoint(l),d=o.get(),u=p?bo(d,pptx.computeMarqueeHitIds({startX:r.startX,startY:r.startY,currentX:p.x,currentY:p.y},$(d)),"select"):[],m=r.additive?pptx.mergeAdditiveSelection(d.selectedElementIds,u):u;r.el.remove(),r=null,i(),n.select(m.at(-1)??null,m);}return {isActive:()=>r!==null,begin(l){let p=e.stagePoint(l),d=e.getOverlayRoot();if(!p||!d)return;let u=t.createElement("div");u.className="pptxv-marquee",d.appendChild(u),r={pointerId:l.pointerId,startX:p.x,startY:p.y,additive:pptx.isAdditiveSelectionPress(l),el:u},window.addEventListener("pointermove",s),window.addEventListener("pointerup",a),window.addEventListener("pointercancel",a);},dispose(){r?.el.remove(),r=null,i();}}}function sm(e){let{event:t,elementId:o,state:n,store:r,ops:i}=e;if(n.eyedropperActive){let d=t.target instanceof Element?t.target:null,u=d?getComputedStyle(d):null,m=u?.backgroundColor||u?.color;return m&&e.onEyedropper?.(m),r.set({eyedropperActive:false}),true}let s=t.target instanceof Element?t.target.closest("td"):null;if(!o||s?.dataset.rowIndex===void 0||s.dataset.cellIndex===void 0)return  false;let a={row:Number(s.dataset.rowIndex),column:Number(s.dataset.cellIndex)},l=n.selectedTableCell,p=t.shiftKey&&n.selectedElementId===o&&l?CD(l,a,yD(n,o)):[a];return i.select(o,[o]),r.set({selectedTableCell:t.shiftKey&&l?l:a,selectedTableCells:p}),true}function ji(e,t,o=10){return t?{...e,x:Math.round(e.x/o)*o,y:Math.round(e.y/o)*o}:e}function lm(e){return e.snapToShape?$(e).map(({id:t,x:o,y:n,width:r,height:i})=>({id:t,x:o,y:n,width:r,height:i})):[]}var SD={rows:[],columnWidths:[]};function yD(e,t){let o=Y(e,t);return (o?.type==="table"?o.tableData:void 0)??SD}function CD(e,t,o){let n=pptx.computeSelectionRect(e.row,e.column,t.row,t.column,o);return pptx.rectToCells(n).map(({row:r,col:i})=>({row:r,column:i}))}function pm(e,t,o){let n=e?.getBoundingClientRect();return n&&t>0?{x:(o.clientX-n.left)/t,y:(o.clientY-n.top)/t}:null}function dm(e,t){if(t.size===0)return;let o=e.get(),n=$(o),r=pptx.rerouteConnectorsForMovedElements(n,t);r.length!==0&&e.set(J(o,pptx.applyReroutedConnectors(n,r)));}var kD={move:"move",resize:"resize",rotate:"rotate"};function um(e){let{store:t,ops:o}=e,n=[],r=null,i="move",s=new Set,a=l=>{let p=t.get(),d=vt(p,p.selectedElementIds);if(d.length>1&&p.selectedElementIds.includes(l))return pptx.selectionBounds(d)??void 0;let u=Y(p,l);return u?{x:u.x,y:u.y,width:u.width,height:u.height,rotation:u.rotation??0}:void 0};return pptx.createGestureController({getScale:e.getScale,getElementBox:a,getSiblings:()=>lm(t.get()),getStageOrigin(){let l=e.getOverlay()?.root.getBoundingClientRect();return {left:l?.left??0,top:l?.top??0}},onStart(l,p){let d=t.get();i=p,n=vt(d,d.selectedElementIds).map(({id:u,x:m,y:g,width:x,height:f,rotation:h})=>({id:u,x:m,y:g,width:x,height:f,rotation:h})),r=pptx.selectionBounds(n),s=new Set(bo(d,n.length>0?n.map(u=>u.id):[l],kD[p])),o.pushHistory(),t.set({interactionActive:true});},onPreview(l,p){let d=t.get();if(l=ji(l,d.snapToGrid,pptx.computeGridSpacingPx(d.viewProperties?.gridSpacing,10)),n.length>1&&r&&i!=="rotate"){let u=i==="move"?pptx.moveSelection(n,l.x-r.x,l.y-r.y):pptx.resizeSelection(n,r,l),m=[];for(let g of u)s.has(g.id)&&m.push({id:g.id,box:{...g,rotation:g.rotation??0}});if(o.patchGeometries)o.patchGeometries(m);else for(let{id:g,box:x}of m)o.patchGeometry(g,x);}else s.has(l.id)&&o.patchGeometry(l.id,l);e.getOverlay()?.setSnapLines(p,e.getScale());},onEnd(l,p,d){if(e.getOverlay()?.setSnapLines([],1),l&&n.length<=1&&s.has(d)){let u=t.get(),m=ji(l,u.snapToGrid,pptx.computeGridSpacingPx(u.viewProperties?.gridSpacing,10));o.patchGeometry(d,m);}t.set({interactionActive:false}),p&&(dm(t,new Set([...s,d])),o.commitChange());}})}function xm(e=300){let t=null;return (o,n,r)=>{if(o==="mouse"||!n)return t=null,false;let i=t!==null&&t.id===n&&r-t.time<e;return t=i?null:{id:n,time:r},i}}function gm(e){return e.masterViewTarget?{masterView:{tab:e.masterViewTab,...e.masterViewTarget}}:e.slides[e.currentSlide]?{slideId:e.slides[e.currentSlide].id}:void 0}function fm(e,t,o){let n=e.slides[e.currentSlide];return o&&!e.masterViewTarget&&n?.elements.some(r=>r.id===t)?{patcher:o,slideId:n.id}:void 0}function bm(e,t,o){let n=e.slides[e.currentSlide];if(!o?.readAccepted||!t||!("slideId"in t)||e.loading||e.masterViewTarget||n?.id!==t.slideId)return;let r=o.readAccepted();if(!r||!o.checkModel?.(n.elements.find(s=>s.id===r.elementId)))return;let i=pptx.overlayInlineTextSnapshot(n.elements,r);return i===n.elements?void 0:e.slides.map(s=>s===n?{...n,elements:[...i]}:s)}function hm(e,t,o){if(!(!t||!Yi(e,t))){if(o?.kind==="unsupported"&&(o.reason==="composition-active"||o.reason==="input-active"))throw new Error("Finish the current text input before saving.");if(o?.kind==="supported")return {snapshot:o.snapshot,target:t}}}function Yi(e,t){return !(!t||!e.editable||e.presenting||e.loading||e.error||"slideId"in t&&(e.masterViewTarget||e.slides[e.currentSlide]?.id!==t.slideId)||"masterView"in t&&JSON.stringify({tab:e.masterViewTab,...e.masterViewTarget})!==JSON.stringify(t.masterView))}function vm(e,t,o,n,r=()=>true){let i=pptx.createInlineListModelObserver(e);return {read(){let s=t();if(s?.checkModel){if(!r()||!s.checkModel(o())){n();return}return s.readList()}if(s?.readList()&&!r()){n();return}let a=o();if(a&&!s?.readList()&&s?.activateList(a)===false){let d=pptx.readEditableText(s.el);return n(),{kind:"unsupported",reason:"model-replaced",text:d}}let l=s?.readList();if(!l)return l;let p=i.check(a,l);if(p.kind==="retire")return n(),{kind:"unsupported",reason:"model-replaced",text:l.kind==="supported"?l.snapshot.text:l.text};if(p.kind==="format"){if(!s?.formatSnapshot(p.snapshot)){n();return}return s.readList()}return l},format(s){let a=t()?.formatSnapshot(s)??false;return a&&i.expect(s),a}}}var HD=2;function Sm(e){if(!e.editable||e.presenting||e.selectedElementIds.length!==1)return [];let t=e.selectedElementId?Y(e,e.selectedElementId):void 0;return t?pptx.getShapeAdjustmentHandleDescriptors(t):[]}function ym(e){let{store:t,ops:o}=e,n=null,r=l=>{if(!n)return;let{elementId:p}=n,d=t.get(),u=$(d);t.set(J(d,u.map(m=>m.id===p&&(0, chunkQWQOQXPP_cjs.a.hasShapeProperties)(m)?{...m,shapeAdjustments:{...m.shapeAdjustments,...l}}:m)));},i=()=>{window.removeEventListener("pointermove",s),window.removeEventListener("pointerup",a),window.removeEventListener("pointercancel",a);};function s(l){if(!n)return;let p=e.getScale(),d=p>0?p:1,u=(l.clientX-n.startClientX)/d,m=(l.clientY-n.startClientY)/d;if(!n.moved){if(Math.hypot(l.clientX-n.startClientX,l.clientY-n.startClientY)<=HD)return;n.moved=true,o.pushHistory(),t.set({interactionActive:true});}r(pptx.getDraggedShapeAdjustments(n,u,m));}function a(){let l=n?.moved??false;n=null,i(),l&&(t.set({interactionActive:false}),o.commitChange());}return {begin(l,p){let d=t.get(),u=d.selectedElementId,m=u?Y(d,u):void 0;!u||!m||!p||!(0, chunkQWQOQXPP_cjs.a.hasShapeProperties)(m)||(l.preventDefault(),l.stopPropagation(),n=pptx.beginShapeAdjustment(m,p,l.clientX,l.clientY),window.addEventListener("pointermove",s),window.addEventListener("pointerup",a),window.addEventListener("pointercancel",a));},isActive:()=>n!==null,dispose(){n=null,i();}}}function BD(e,t,o,n){for(let r of Array.from(e.querySelectorAll("[data-element-id]"))){if(r.getAttribute("data-element-id")!==t)continue;let i=r.querySelector(`td[data-row-index="${o}"][data-cell-index="${n}"]`);if(i)return i}return null}function Cm(e){let{doc:t,ops:o}=e,n=e.element.id,r,i=false,s=false,a=d=>{let u=r?.element;u&&!d.composedPath().includes(u)&&r?.destroy();},l=()=>{s=true,r=void 0,t.removeEventListener("pointerdown",a,true);},p=(d,u,m,g,x)=>{let f=t.createDocumentFragment();for(;d.firstChild;)f.appendChild(d.firstChild);r=pptx.openTableCellTextEditor({host:d,segments:pptx.tableCellEditorSegments(u.tableData?.rows[m]?.cells[g],u,m,g),caret:x,rtl:u.tableData?.rtl===true,onEnd:h=>{let v=r?.element;if(r=void 0,v?.remove(),i){d.replaceChildren(f),l();return}let S=o.endTableCellEdit(n,m,g,h);d.isConnected&&!S?.element&&d.replaceChildren(f);let y=S?.edit;if(!y){l();return}let b=C=>{let E=BD(t,n,y.row,y.col),w=o.selectedElement(),T=w?.id===n?w:void 0;E&&!s?p(E,T?.type==="table"?T:u,y.row,y.col,y.caret):C<3&&!s?requestAnimationFrame(()=>b(C+1)):l();};queueMicrotask(()=>b(0));}});};return t.addEventListener("pointerdown",a,true),p(e.cell,e.element,e.row,e.column,e.caret??"all"),{close(d){if(s)return;i=!d;let u=r;u?u.destroy():l();}}}function Ln(e){let t=e.elementId??pptx.resolveTopLevelElementId(e.event.target,e.stage),o=t?Y(e.state,t):void 0,n=o&&(0, chunkQWQOQXPP_cjs.a.hasTextProperties)(o)?o.textSegments?.find(i=>i.equationXml)?.equationXml:void 0;if(t&&n&&e.onEditEquation)return e.onEditEquation(t,n),{handled:true,tableSession:null};let r=e.cell??(e.event.target instanceof Element?e.event.target.closest("td"):null);return !r||o?.type!=="table"||!e.overlay||!pptx.canDrillDown(o)?{handled:false,tableSession:null}:{handled:true,tableSession:Cm({doc:e.doc,cell:r,element:o,row:Number(r.dataset.rowIndex),column:Number(r.dataset.cellIndex),ops:e.ops})}}var ND=500;function _D(e,t){return e.pointerType!=="touch"?null:(e.target instanceof Element?e.target.closest("td"):null)??t.elementsFromPoint?.(e.clientX,e.clientY).find(n=>n.localName==="td")??null}function wm(e,t,o){let n=_D(e,t),r=pptx.resolveTopLevelElementId(e.target,o)??pptx.resolveTopLevelElementId(n,o);return {cell:n,id:r}}function Em(){let e=null;return (t,o,n)=>{if(t.pointerType!=="touch"||!(t.target instanceof Element))return e=null,false;let r=n??t.target.closest("td");if(!r||!o)return e=null,false;let i=`${o}:${r.dataset.rowIndex}:${r.dataset.cellIndex}`,s=e?.key===i&&t.timeStamp-e.time<=ND;return e=s?null:{key:i,time:t.timeStamp},s}}function Tm(e){let t=Em(),o=n=>{let r=e.getState();if(!r.editable||r.presenting||n.button!==0)return;let{cell:i,id:s}=wm(n,e.doc,e.getStage());if(!i||!t(n,s,i))return;let a=Ln({event:n,state:r,doc:e.doc,stage:e.getStage(),overlay:e.getOverlay(),ops:e.ops,elementId:s,cell:i,onEditEquation:e.onEditEquation});a.handled&&(n.preventDefault(),n.stopPropagation(),e.onOpen(a.tableSession));};return e.doc.addEventListener("pointerdown",o,true),()=>e.doc.removeEventListener("pointerdown",o,true)}function Pm(e){let{doc:t,store:o,ops:n}=e,r=null,i=null,s,a,l=null,p=Tm({doc:t,getState:o.get,getStage:e.getStageRoot,getOverlay:()=>e.getOverlay()?.root??null,ops:n,onOpen:k=>l=k,onEditEquation:e.onEditEquation}),d=pptx.attachTableCellsPaste(t,()=>{let k=o.get(),D=n.selectedElement(k),H=k.selectedTableCell;if(!k.editable||D?.type!=="table"||!H)return;let F=k.selectedTableCells.length?k.selectedTableCells:[H];return {element:D,cells:F.map(({row:L,column:N})=>({row:L,col:N}))}},k=>n.replaceTableElement(k)),u=um({store:o,ops:n,getScale:e.getScale,getOverlay:e.getOverlay}),m=ym({store:o,ops:n,getScale:e.getScale}),g=k=>pm(e.getOverlay()?.root,e.getScale(),k),x=(k,D,H)=>pptx.resolveGroupPressTarget($(k),D,g(H),k.selectedElementIds),f=null,h=4,v=()=>t.defaultView,S=k=>{v()?.removeEventListener("pointerup",S);let D=f;f=null,!(!D||Math.abs(k.clientX-D.clientX)>h||Math.abs(k.clientY-D.clientY)>h||o.get().selectedElementId!==D.id)&&P(D.id,k);},y=(k,D)=>{f={id:k,clientX:D.clientX,clientY:D.clientY};let H=v();H?.removeEventListener("pointerup",S),H?.addEventListener("pointerup",S);},b=am({doc:t,store:o,ops:n,getScale:e.getScale,getOverlayRoot:()=>e.getOverlay()?.root??null,stagePoint:g}),C=xm(),E=k=>{l?.close(k),l=null;let D=r;k?D?.commit():D?.cancel();},w=()=>a?.read()??r?.readList(),T=k=>e.getStageRoot()?.querySelector(pptx.elementIdSelector(k))??null,A=(k,D)=>{T(k)?.classList.toggle("pptxv-inline-editing-source",D);},P=(k,D)=>{let H=o.get(),F=Y(H,k),L=e.getOverlay();!F||!to(F)||!L||r||(n.select(k),pptx.setPendingCaretPoint(D??null),L.setEditing(true),A(k,true),s=gm(H),i=k,r=$o({doc:t,overlayRoot:L.root,box:{x:F.x,y:F.y,width:F.width,height:F.height,rotation:F.rotation??0},scale:e.getScale(),element:F,spellCheck:H.spellCheckEnabled,collaboration:fm(H,k,e.getLivePatcher?.()),onInput:N=>e.onInlineTextInput?.(k,N),onCommit:(N,V)=>{e.flushInlineTextInput?.(),n.commitInlineText(k,N,V);},onSelectionChange:N=>o.set({selectedTextRange:N}),onLiveFormatKey:e.onInlineLiveFormatKey,onClose(){r=null,i=null,s=void 0,a=void 0,e.getOverlay()?.setEditing(false),A(k,false),e.onInlineTextInput?.(null,"");}}),a=vm(F,()=>r,()=>Y(o.get(),k),()=>E(false),()=>Yi(o.get(),s)&&H.editTemplateMode===o.get().editTemplateMode));},M=(k,D)=>{let H=o.get(),F=Ln({event:k,state:H,doc:t,ops:n,stage:e.getStageRoot(),overlay:e.getOverlay()?.root??null,onEditEquation:e.onEditEquation});if(F.handled){l=F.tableSession;return}let L=D?pptx.resolveGroupDoubleClickTarget($(H),D,g(k)):null;L&&fo(H,L)&&(L!==D&&n.select(L),P(L));};return {onStagePointerDown(k){let D=o.get();if(!D.editable||D.presenting||k.button!==0)return;let H=pptx.resolveTopLevelElementId(k.target,e.getStageRoot());if((r||l)&&E(true),sm({event:k,elementId:H,state:D,store:o,ops:n,onEyedropper:e.onEyedropper}))return;if(D.formatPainterSourceId){H&&fo(D,H)&&n.applyFormatPainter(D.formatPainterSourceId,H),o.set({formatPainterSourceId:null});return}let F=H!==null&&fo(D,H);if(C(k.pointerType,F?H:null,k.timeStamp||Date.now())){k.preventDefault(),M(k,H);return}if(!F){b.begin(k);return}if(pptx.isAdditiveSelectionPress(k)){let V=D.selectedElementIds.includes(H)?D.selectedElementIds.filter(O=>O!==H):[...D.selectedElementIds,H];n.select(V.at(-1)??null,V);return}let L=x(D,H,k);if(!fo(D,L))return;let N=D.selectedElementId===L&&D.selectedElementIds.length===1&&pptx.isGroupMember($(D),L)&&to(Y(D,L));(D.selectedElementId!==L||D.selectedElementIds.length!==1)&&n.select(L,[L]),em(o.get(),L)&&(k.preventDefault(),k.stopPropagation(),u.begin("move",L,k)),N&&y(L,k);},onStagePointerMove(k){if(!e.onCursorMove)return;let D=e.getOverlay()?.root.getBoundingClientRect(),H=e.getScale();!D||!(H>0)||e.onCursorMove((k.clientX-D.left)/H,(k.clientY-D.top)/H);},onStageDblClick(k){let D=o.get();if(!D.editable||D.presenting||r||l)return;let H=pptx.resolveTopLevelElementId(k.target,e.getStageRoot());M(k,H);},beginHandleGesture(k,D,H){let F=o.get(),L=F.selectedElementId,N=Dn(F);!L||(k==="resize"?!N.resizable:!N.rotatable)||(D.preventDefault(),D.stopPropagation(),u.begin(k,L,D,H));},beginAdjustGesture:(k,D)=>m.begin(k,D),closeInline:E,readInlineList:w,retainAcceptedInlineText(){let k=bm(o.get(),s,r);k&&o.set({slides:k});},formatInlineList:k=>a?.format(k)??false,readPendingInlineTextEdit:()=>hm(o.get(),s,w()),hasActivePointerInteraction:()=>u.isActive()||m.isActive()||b.isActive(),inlineActive:()=>r!==null||l!==null,inlineElementId:()=>r?i:null,openInlineEdit:k=>P(k),dispose(){v()?.removeEventListener("pointerup",S),f=null,E(false),p(),d(),u.dispose(),m.dispose(),b.dispose();}}}var Xi="#0ea5e9";function Im(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"svg",{role:"img","aria-label":t("pptx.animation.motionPath.overlay"),"data-pptx-motion-path-overlay":"true"});n.style.position="absolute",n.style.left="0",n.style.top="0",n.style.zIndex="45",n.style.pointerEvents="none";let r=(0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"path",{fill:"none",stroke:Xi,"stroke-width":2,"stroke-dasharray":"6 4","vector-effect":"non-scaling-stroke"}),i=(0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"circle",{r:5,fill:Xi,opacity:.55}),s=(0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"circle",{r:7,fill:"#ffffff",stroke:Xi,"stroke-width":2,"aria-label":t("pptx.animation.motionPath.endHandle"),"data-pptx-motion-path-handle":"end"});n.append(r,i,s);let a=null,l=null,p=(x,f)=>({originX:x.x+x.width/2,originY:x.y+x.height/2,slideWidth:f.canvasSize.width,slideHeight:f.canvasSize.height}),d=(x,f,h)=>{let v=pptx.motionPathToSvgD(x,f),S=pptx.motionPathEndPixel(x,f);(0, chunkXCLRGHGD_cjs.a.setSvgAttrs)(r,{d:v}),(0, chunkXCLRGHGD_cjs.a.setSvgAttrs)(i,{cx:f.originX,cy:f.originY}),(0, chunkXCLRGHGD_cjs.a.setSvgAttrs)(s,{cx:S.x,cy:S.y}),s.style.pointerEvents=h?"auto":"none",s.style.cursor=h?"move":"";},u=()=>{let x=l;l=null,e.defaultView?.removeEventListener("pointermove",m),e.defaultView?.removeEventListener("pointerup",g),e.defaultView?.removeEventListener("pointercancel",g),x&&x.draft!==x.basePath&&o(x.draft);};function m(x){if(!l||x.pointerId!==l.pointerId)return;let f=l.scale||1,h=(x.clientX-l.startClientX)/f,v=(x.clientY-l.startClientY)/f,S=pptx.motionPathEndPixel(l.basePath,l.frame),y=(S.x+h-l.frame.originX)/l.frame.slideWidth,b=(S.y+v-l.frame.originY)/l.frame.slideHeight;l.draft=pptx.setMotionPathEnd(l.basePath,y,b),d(l.draft,l.frame,true);}function g(x){l&&x.pointerId===l.pointerId&&u();}return s.addEventListener("pointerdown",x=>{let f=a?.element,h=a?.path;!f||!h||!a?.canEdit||!pptx.isEditableMotionPath(h)||(x.stopPropagation(),x.preventDefault(),l={pointerId:x.pointerId,startClientX:x.clientX,startClientY:x.clientY,basePath:h,frame:p(f,a),scale:a.scale,draft:h},e.defaultView?.addEventListener("pointermove",m),e.defaultView?.addEventListener("pointerup",g),e.defaultView?.addEventListener("pointercancel",g));}),{root:n,mount(x){if(!a?.element||!a.path){n.remove();return}x&&n.parentElement!==x?x.appendChild(n):x||n.remove();},update(x){a=x;let{element:f,path:h}=x;if(!f||!h){n.remove();return}l||((0, chunkXCLRGHGD_cjs.a.setSvgAttrs)(n,{width:x.canvasSize.width,height:x.canvasSize.height}),d(h,p(f,x),x.canEdit&&pptx.isEditableMotionPath(h)));},destroy(){u(),n.remove();}}}function Rm(e){let t=null;return {attach(){t?.destroy(),t=Im(e.doc,e.getTranslator(),e.onChangePath);},sync(){if(!t)return;let o=e.store.get(),n=o.editable&&!o.presenting,r=n?e.getSelectedElement(o):void 0,i=o.slides[o.currentSlide];t.update({element:r??null,path:r?pptx.motionPathFor(i?.animations??[],r.id):void 0,canvasSize:o.canvasSize,scale:e.getScale(),canEdit:n}),t.mount(e.getStageWrap()?.querySelector(".pptxv-stage")??null);},detach(){t?.destroy(),t=null;}}}function Mm(e,t,o,n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-context-menu");r.setAttribute("role","menu"),r.setAttribute("aria-label",t("pptx.editPoints.menu")),r.dataset.pptxEditPointsMenu="true",r.style.position="absolute",r.style.left=`${o.x}px`,r.style.top=`${o.y}px`,r.style.transform=`scale(${o.inverseScale})`,r.style.transformOrigin="0 0",r.style.zIndex="61";let i=s=>s.stopPropagation();r.addEventListener("pointerdown",i),r.addEventListener("mousedown",i),r.addEventListener("click",i),r.addEventListener("contextmenu",s=>{s.preventDefault(),s.stopPropagation();});for(let s of o.entries){if(s.separatorBefore){let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-context-menu-separator");l.setAttribute("role","separator"),r.appendChild(l);}let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-context-menu-item");if(a.type="button",a.dataset.pptxEditPointsCommand=s.id,s.checked===void 0)a.setAttribute("role","menuitem");else {a.setAttribute("role","menuitemcheckbox"),a.setAttribute("aria-checked",String(s.checked));let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");l.setAttribute("aria-hidden","true"),l.style.display="inline-block",l.style.width="12px",l.style.marginRight="6px",l.textContent=s.checked?"\u2713":"",a.appendChild(l);}a.appendChild(e.createTextNode(t(s.labelKey))),a.disabled=s.disabled===true,a.addEventListener("click",()=>n(s.id)),r.appendChild(a);}return r}function oL(e,t,o){t.replaceChildren();let n=r=>({[pptx.EDIT_POINTS_TARGET_ATTR]:r});t.appendChild((0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"rect",{width:"100%",height:"100%",fill:"transparent"}));for(let r of o.segments){let i=(0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"path",{d:r.d,fill:"none",stroke:"transparent","stroke-width":o.hitStrokeWidth,"pointer-events":"stroke",...n(r.target)});i.style.cursor="copy",t.appendChild(i);}t.appendChild((0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"path",{d:o.outlineD,fill:"none",stroke:pptx.EDIT_POINTS_STYLE.outlineColor,"stroke-width":o.outlineWidth,"pointer-events":"none"}));for(let r of o.handles){t.appendChild((0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"line",{x1:r.anchorX,y1:r.anchorY,x2:r.x,y2:r.y,stroke:pptx.EDIT_POINTS_STYLE.handleLineColor,"stroke-width":o.outlineWidth,"pointer-events":"none"}));let i=(0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"rect",{x:r.x-r.size/2,y:r.y-r.size/2,width:r.size,height:r.size,fill:pptx.EDIT_POINTS_STYLE.handleFill,stroke:pptx.EDIT_POINTS_STYLE.handleStroke,"stroke-width":o.outlineWidth,...n(r.target)});i.style.cursor="move",t.appendChild(i);}for(let r of o.nodes){let i=(0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"rect",{x:r.x-r.size/2,y:r.y-r.size/2,width:r.size,height:r.size,fill:r.selected?pptx.EDIT_POINTS_STYLE.selectedNodeFill:pptx.EDIT_POINTS_STYLE.nodeFill,stroke:r.selected?pptx.EDIT_POINTS_STYLE.selectedNodeStroke:pptx.EDIT_POINTS_STYLE.nodeStroke,"stroke-width":o.outlineWidth,"data-pptx-edit-points-node-type":r.type,"data-selected":r.selected?"true":void 0,...n(r.target)});i.style.cursor="move",t.appendChild(i);}}function Dm(e){let{doc:t,t:o}=e,n=e.element.id,r=e.canvasSize,i=e.scale,s=null,a=null,l=(0, chunkXCLRGHGD_cjs.a.createSvgEl)(t,"svg",{role:"application","aria-label":o("pptx.editPoints.overlay"),"data-pptx-edit-points-overlay":"true","data-pptx-edit-points-element":n});l.style.position="absolute",l.style.left="0",l.style.top="0",l.style.zIndex="60",l.style.touchAction="none";let p=()=>{(0, chunkXCLRGHGD_cjs.a.setSvgAttrs)(l,{width:r.width,height:r.height});let g=d.view(i);oL(t,l,g),s?.remove(),s=g.menu?Mm(t,o,g.menu,x=>d.runCommand(x)):null,s&&a&&a.appendChild(s);},d=new pptx.EditPointsSession(e.element,{onCommit:g=>e.onCommit(n,g),onExit:()=>e.onExit(),onChange:()=>p(),hiddenCommands:e.hiddenCommands}),u=g=>pptx.overlayPointerInput(g,l,r.width,r.height);l.addEventListener("pointerdown",g=>{g.stopPropagation(),g.button===0&&(g.preventDefault(),l.setPointerCapture?.(g.pointerId),d.pointerDown(u(g)));}),l.addEventListener("pointermove",g=>d.pointerMove(u(g))),l.addEventListener("pointerup",g=>{l.hasPointerCapture?.(g.pointerId)&&l.releasePointerCapture(g.pointerId),d.pointerUp(u(g));}),l.addEventListener("contextmenu",g=>{g.preventDefault(),g.stopPropagation(),d.contextMenu(u(g));});for(let g of ["mousedown","click","dblclick"])l.addEventListener(g,x=>x.stopPropagation());let m=t.defaultView?pptx.attachOverlayKeyboard(d,t.defaultView):()=>{};return p(),{elementId:n,root:l,mount(g){if(a=g,!g){l.remove(),s?.remove();return}l.parentElement!==g&&g.appendChild(l),s&&s.parentElement!==g&&g.appendChild(s);},update(g,x,f){let h=f!==i||x.width!==r.width||x.height!==r.height;r=x,i=f,d.reconcile(g),h&&p();},destroy(){m(),l.remove(),s?.remove(),s=null;}}}var Zi="#2f528f";function Lm(e){let{doc:t,t:o,tool:n}=e,r=e.canvasSize,i=(0, chunkXCLRGHGD_cjs.a.createSvgEl)(t,"svg",{role:"application","aria-label":o("pptx.freeformTool.overlay"),"data-pptx-freeform-tool-overlay":n});i.style.position="absolute",i.style.left="0",i.style.top="0",i.style.zIndex="60",i.style.cursor="crosshair",i.style.touchAction="none";let s=(0, chunkXCLRGHGD_cjs.a.createSvgEl)(t,"rect",{width:"100%",height:"100%",fill:"transparent"}),a=(0, chunkXCLRGHGD_cjs.a.createSvgEl)(t,"g",{"pointer-events":"none"});i.append(s,a);let l=()=>{(0, chunkXCLRGHGD_cjs.a.setSvgAttrs)(i,{width:r.width,height:r.height});let m=p.view();a.replaceChildren(),m.previewD&&a.appendChild((0, chunkXCLRGHGD_cjs.a.createSvgEl)(t,"path",{d:m.previewD,fill:"none",stroke:Zi,"stroke-width":m.strokeWidth,"pointer-events":"none"})),m.start&&a.appendChild((0, chunkXCLRGHGD_cjs.a.createSvgEl)(t,"circle",{cx:m.start.x,cy:m.start.y,r:m.start.size/2,fill:m.start.armed?Zi:"#ffffff",stroke:Zi,"stroke-width":m.strokeWidth,"pointer-events":"none","data-pptx-freeform-start":m.start.armed?"armed":"idle"}));},p=new pptx.FreeformToolSession({tool:n,onCommit:m=>e.onCommit(m),onCancel:()=>e.onCancel(),onChange:()=>l()});p.setScale(e.scale);let d=m=>pptx.clientToSlidePoint(i,m.clientX,m.clientY,r.width,r.height);i.addEventListener("pointerdown",m=>{m.stopPropagation(),m.preventDefault(),i.setPointerCapture?.(m.pointerId),p.pointerDown({...d(m),button:m.button});}),i.addEventListener("pointermove",m=>p.pointerMove(d(m))),i.addEventListener("pointerup",m=>{i.hasPointerCapture?.(m.pointerId)&&i.releasePointerCapture(m.pointerId),p.pointerUp();}),i.addEventListener("dblclick",m=>{m.stopPropagation(),p.doubleClick();}),i.addEventListener("contextmenu",m=>{m.preventDefault(),m.stopPropagation();});for(let m of ["mousedown","click"])i.addEventListener(m,g=>g.stopPropagation());let u=t.defaultView?pptx.attachOverlayKeyboard(p,t.defaultView):()=>{};return l(),{tool:n,root:i,mount(m){m?i.parentElement!==m&&m.appendChild(i):i.remove();},update(m,g){r=m,p.setScale(g),l();},destroy(){u(),i.remove();}}}function Hm(e){let{doc:t,store:o}=e,n=null,r=null,i=()=>e.getStageWrap()?.querySelector(".pptxv-stage")??null,s=()=>{let u=e.getCustomization?.();return u?pptx.isEditPointsEnabled(u):true},a=()=>{let u=n;n=null,u?.destroy();},l=()=>{let u=r;r=null,u?.destroy();},p=(u,m)=>{a(),r&&r.tool!==m&&l(),r??=Lm({doc:t,t:e.getTranslator(),tool:m,canvasSize:u.canvasSize,scale:e.getScale(),onCommit:g=>{o.set({freeformTool:null}),e.insertElement(g);},onCancel:()=>o.set({freeformTool:null})}),r.update(u.canvasSize,e.getScale()),r.mount(i());},d=(u,m)=>{l();let g=Y(u,m);if(!g||!pptx.canEditElementPoints(g)||!s()){a(),o.set({editPointsElementId:null});return}n&&n.elementId!==m&&a(),n??=Dm({doc:t,t:e.getTranslator(),element:g,canvasSize:u.canvasSize,scale:e.getScale(),hiddenCommands:e.getCustomization?.()?.hiddenEditPointsCommands,onCommit:(x,f)=>e.applyElementPatch(x,f),onExit:()=>{a(),o.set({editPointsElementId:null});}}),n.update(g,u.canvasSize,e.getScale()),n.mount(i());};return {startEditPoints(u){let m=o.get();return !m.editable||!s()||!pptx.canEditElementPoints(Y(m,u))?false:(o.set({editPointsElementId:u,freeformTool:null}),true)},armFreeformTool(u){o.set({freeformTool:u,...u?{editPointsElementId:null}:{}});},isEditingPoints(u){return u!==null&&o.get().editPointsElementId===u},sync(){let u=o.get(),m=u.editable&&!u.presenting;m&&u.freeformTool?p(u,u.freeformTool):m&&u.editPointsElementId?d(u,u.editPointsElementId):(l(),a());},detach(){l(),a();}}}function lL(e){let t=e?e.length===2?"corner":e==="n"||e==="s"?"horizontal-edge":"vertical-edge":"rotate",o=e?"var(--pptxv-resize-size, 10px)":"var(--pptxv-rotate-size, 12px)",{frame:n,artwork:r}=pptx.getSelectionControlArtworkStyle(t,{width:o,height:o,radius:e?"2px":"50%",fill:"#fff",borderColor:"var(--pptx-ring)"});return {frame:{...n,marginLeft:`calc(${n.width} / -2)`,marginTop:`calc(${n.height} / -2)`},artwork:r}}function Qi(e,t){let{frame:o,artwork:n}=lL(t);Object.assign(e.style,o);let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e.ownerDocument,"span","pptxv-control-artwork",n);r.setAttribute("data-pptx-handle-artwork",""),r.setAttribute("aria-hidden","true"),e.appendChild(r);}function ea(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-editor-overlay"),r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-group-frame");r.dataset.pptxEnteredGroup="",r.setAttribute("aria-hidden","true"),r.hidden=true,n.appendChild(r);let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-sel-box");i.style.borderColor=pptx.getSelectionOutlineColor("var(--pptx-ring)"),i.hidden=true,n.appendChild(i);let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-rotate-stem",{left:"50%",top:`${-pptx.ROTATE_STEM_PX}px`,height:`${pptx.ROTATE_STEM_PX}px`,background:pptx.getSelectionOutlineColor("var(--pptx-ring)")});i.appendChild(s);let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-rotate-knob",{left:"50%",top:`${-pptx.ROTATE_STEM_PX}px`});a.type="button",a.setAttribute("data-pptx-compact",""),a.dataset.pptxHandleKind="rotate",a.setAttribute("aria-label",t("pptx.selectionOverlay.rotate")),a.addEventListener("pointerdown",f=>o.onRotatePointerDown(f)),Qi(a),i.appendChild(a);let l,p,d=[];for(let f of pptx.RESIZE_HANDLES){let{fx:h,fy:v}=pptx.RESIZE_HANDLE_GEOMETRY[f],S=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-sel-handle",{left:`${h*100}%`,top:`${v*100}%`,cursor:pptx.RESIZE_HANDLE_GEOMETRY[f].cursor});S.type="button",S.setAttribute("data-pptx-compact",""),S.dataset.handle=f,S.dataset.pptxHandleKind="resize",S.setAttribute("aria-label",t("pptx.selectionOverlay.resize",{handle:f})),S.addEventListener("pointerdown",y=>o.onHandlePointerDown(f,y)),S.appendChild((0, chunkXCLRGHGD_cjs.a.createEl)(e,"span",void 0,pptx.getResizeHandleHitAreaStyle(f))),S.firstElementChild?.setAttribute("data-pptx-handle-hit",""),Qi(S,f),i.appendChild(S),d.push(S);}let u=[];function m(f){let h=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-adjust-handle");return h.type="button",h.setAttribute("data-pptx-compact",""),h.dataset.pptxHandleKind="adjust",h.setAttribute("aria-label",t("pptx.selectionOverlay.adjust")),h.addEventListener("pointerdown",v=>{let S=g[f];S&&o.onAdjustPointerDown(v,S);}),i.appendChild(h),h}let g=[],x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-snap-layer");return n.appendChild(x),{root:n,mount(f){n.parentElement!==f?(f.appendChild(n),p!==f&&(l?.(),p=f,l=pptx.attachRotateHandlePlacement(a,{stem:s}))):f.lastElementChild!==n&&f.appendChild(n);},setBox(f,h){if(!f){i.hidden=true;return}i.hidden=false,i.style.left=`${f.x*h}px`,i.style.top=`${f.y*h}px`,i.style.width=`${f.width*h}px`,i.style.height=`${f.height*h}px`,i.style.setProperty("--pptx-selection-width",`${f.width*h}px`),i.style.setProperty("--pptx-selection-height",`${f.height*h}px`),i.style.borderWidth=`${h}px`,i.style.transform=f.rotation?`rotate(${f.rotation}deg)`:"none";},setGroupFrame(f,h){if(!f){r.hidden=true;return}r.hidden=false,r.style.left=`${f.x*h}px`,r.style.top=`${f.y*h}px`,r.style.width=`${f.width*h}px`,r.style.height=`${f.height*h}px`;},setHandleVisibility({resizable:f,rotatable:h}){for(let v of d)v.hidden=!f;s.hidden=!h,a.hidden=!h;},setAdjustHandles(f,h){for(;u.length<f.length;)u.push(m(u.length));g=f,u.forEach((v,S)=>{let y=f[S];v.hidden=y===void 0,y&&(v.style.left=`${y.left*h}px`,v.style.top=`${y.top*h}px`,v.style.cursor=y.cursor,v.dataset.pptxAdjustKey=y.key);});},setSnapLines(f,h){x.replaceChildren();for(let v of f){let S=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div",`pptxv-snap-line pptxv-snap-${v.axis==="v"?"v":"h"}`);v.axis==="v"?S.style.left=`${v.position*h}px`:S.style.top=`${v.position*h}px`,x.appendChild(S);}},setEditing(f){n.classList.toggle("is-editing",f),i.style.zIndex=f?"7":"";},destroy(){l?.(),n.remove();}}}function ta(e){let{doc:t,store:o}=e,n=null,r=null,i=null,s=null,a=null,l=()=>{let I={editable:o.get().editable,canUndo:p.canUndo(),canRedo:p.canRedo(),undoLabel:p.undoLabel(),redoLabel:p.redoLabel()};e.getChrome().ribbon?.setEditState(I),e.getChrome().titleBar?.setEditState(I),e.getChrome().mobileToolbar?.setEditState(I);},p=$i({store:o,getHandler:e.getHandler,onChange:e.onChange,onNotesUpdate:e.onNotesUpdate,onHistoryChange:()=>l(),transformCommittedText:e.transformCommittedText,getPendingInlineTextEdit:()=>C.readPendingInlineTextEdit?.(),readInlineList:()=>C.readInlineList?.(),formatInlineList:I=>C.formatInlineList?.(I)??false,cancelInlineList:()=>C.closeInline(false)});p.history.subscribe(l);let d=Ui({doc:t,getTranslator:e.getTranslator,store:o,ops:p,getHandler:e.getHandler,setHandler:e.setHandler,getUserName:e.getUserName,getListConversionScope:e.getListConversionScope,enterInlineEdit:I=>{C.closeInline(true),C.openInlineEdit(I);}}),u=Wi({store:o,ops:p}),m=(I,B)=>{let _=o.get();!_.editable||!Y(_,I)||(p.pushHistory(),o.set(J(_,Fe(_,I,U=>({...U,...B})))),p.commitChange());},g=I=>{e.requestHostDialog?.({kind:"find"})||e.getChrome().ribbon?.toggleFindReplace(I);},x=()=>{let I=e.getCustomization?.();if(I&&!pptx.isDialogAvailable(I,"hyperlink"))return;let B=o.get(),_=B.selectedElementId?Y(B,B.selectedElementId):void 0;!_||e.requestHostDialog?.({kind:"hyperlink"})||Tn(t,e.getTranslator(),_,U=>m(_.id,U),e.getDialogRegions?.());},f=()=>{let I=o.get();I.formatPainterSourceId&&I.selectedElementId&&p.applyFormatPainter(I.formatPainterSourceId,I.selectedElementId);},h=I=>{let B=pptx.mapInlineTextFormatKey(I);if(B==="bold")return d.toggleBold(),true;if(B==="italic")return d.toggleItalic(),true;if(B==="underline")return d.toggleUnderline(),true;let{action:_}=pptx.mapCustomizedEditorKey(I,{isEditingText:true,canEdit:true,hasSelection:true},e.getKeyboardCustomization?.());switch(_){case "alignLeft":return d.setTextAlign("left"),true;case "alignCenter":return d.setTextAlign("center"),true;case "alignRight":return d.setTextAlign("right"),true;case "alignJustify":return d.setTextAlign("justify"),true;case "increaseFontSize":return d.stepFontSize("increase"),true;case "decreaseFontSize":return d.stepFontSize("decrease"),true;case "copyFormat":return d.toggleFormatPainter(),true;case "pasteFormat":return f(),true;case "hyperlink":return x(),true;case "clearFormatting":return d.clearFormatting(),true;case "find":return g("find"),true;case "findReplace":return g("replace"),true;default:return  false}},v=new Map,S=false;function y(){let I=e.getHandler();return I&&!S&&v.size===0&&(S=true,I.getLayoutPreviews().then(B=>{v=new Map(B.map(_=>[_.path,_])),b();}).catch(()=>{}).finally(()=>{S=false;})),v}let b=Sd({store:o,getChrome:e.getChrome,selectedElement:I=>p.selectedElement(I),layoutPreviews:y,getHandler:e.getHandler,updatePictureSlides:I=>{o.get().editable&&(p.pushHistory(),o.set({slides:I(o.get().slides)}),p.commitChange());},getHeldDeckStyle:()=>d.heldDeckStyleState()}),C=Pm({doc:t,store:o,ops:p,getScale:e.getScale,getOverlay:()=>n,getLivePatcher:e.getLivePatcher,getStageRoot:()=>s?.querySelector(".pptxv-stage")??null,onCursorMove:e.onCursorMove,onInlineTextInput:e.onInlineTextInput,flushInlineTextInput:e.flushInlineTextInput,onEditEquation:(I,B)=>{e.requestHostDialog?.({kind:"equation",existingOmml:B??null})||e.getChrome().ribbon?.openEquationEditor(I,B);},onEyedropper:I=>d.setShapeFill(I),onInlineLiveFormatKey:h}),E=Si({doc:t,store:o,editActions:d,interactions:C,getScale:e.getScale,getStageOrigin(){let I=n?.root.getBoundingClientRect();return {left:I?.left??0,top:I?.top??0}},getStageRoot:()=>s?.querySelector(".pptxv-stage")??null}),w=Rm({doc:t,store:o,getTranslator:e.getTranslator,getScale:e.getScale,getStageWrap:()=>s,getSelectedElement:I=>p.selectedElement(I),onChangePath:I=>d.setMotionPathData(I)}),T=Hm({doc:t,store:o,getTranslator:e.getTranslator,getScale:e.getScale,getStageWrap:()=>s,getCustomization:e.getCustomization,applyElementPatch:(I,B)=>m(I,B),insertElement:I=>d.insertElement(I)}),A=dc({doc:t,store:o,getTranslator:e.getTranslator,getScale:e.getScale,getStageWrap:()=>s,actions:d}),P=oc({doc:t,store:o,getTranslator:e.getTranslator,actions:d,selectedElement:I=>p.selectedElement(I)}),M=()=>{if(b(),P.sync(),w.sync(),T.sync(),A.sync(),!n)return;let I=o.get(),B=I.editable&&!I.presenting&&!I.cropSession,_=B?vt(I,I.selectedElementIds).filter(W=>!T.isEditingPoints(W.id)):[];n.setBox(cc(_),e.getScale()),n.setGroupFrame(B?mc($(I),I.selectedElementIds):null,e.getScale());let U=Dn(I);n.setHandleVisibility({resizable:U.resizable,rotatable:U.rotatable}),n.setAdjustHandles(I.cropSession?[]:Sm(I),e.getScale()),r?.sync(),i?.sync(),tc(t,n.root,I.showGuides?I.guides:[],e.getScale(),I.editable&&!I.presenting?{onMoveGuide:(W,Z)=>{let Q=o.get();o.set({guides:pptx.moveGuide(Q.guides,W,Z,Q.canvasSize)});},onRemoveGuide:W=>{o.set({guides:pptx.removeGuide(o.get().guides,W)});}}:void 0);},k=Ki({getKeyboardCustomization:e.getKeyboardCustomization,isActive:()=>{let I=o.get();return I.editable&&!I.presenting&&!C.inlineActive()},getSelectedId:()=>o.get().selectedElementId,deselect:()=>p.select(null),selectParent:()=>{let I=o.get(),B=I.selectedElementId?pptx.parentSelection($(I),I.selectedElementId):null;return B&&p.select(B),B!==null},deleteSelected:()=>p.deleteSelected(),duplicateSelected:()=>{p.duplicateSelected();},copySelected:()=>d.copy(),cutSelected:()=>d.cut(),paste:()=>d.paste(),canPaste:()=>{let I=o.get();return !!(I.clipboardPayload&&I.slides[I.currentSlide])},selectAll:()=>d.selectAll(),groupSelected:()=>d.groupSelected(),ungroupSelected:()=>d.ungroupSelected(),nudgeSelected:(I,B)=>p.nudgeSelected(I,B),undo:()=>p.undo(),redo:()=>p.redo(),cancelFormatPainter:()=>o.get().formatPainterSourceId?(o.set({formatPainterSourceId:null}),true):false,toggleShortcuts:()=>{e.requestHostDialog?.({kind:"shortcuts"})||e.getChrome().shortcuts.toggle();},toggleFind:()=>g("find"),closeShortcuts:()=>{let I=e.getChrome().shortcuts;return I.isOpen()?(I.close(),true):false},setTextAlign:I=>d.setTextAlign(I),stepFontSize:I=>d.stepFontSize(I),copyFormat:()=>d.toggleFormatPainter(),pasteFormat:f,addSlide:()=>d.addSlide(),openHyperlink:x,toggleFindReplace:()=>g("replace"),clearFormatting:()=>d.clearFormatting(),cycleSelection:I=>{let B=o.get(),_=$(B).map(W=>W.id),U=pptx.cycleSelectableElement(_,B.selectedElementId,I);U&&(p.select(U,[U]),pptx.announceSlideObject(t,U));},editText:()=>pptx.editSlideObjectText(t,o.get().selectedElementId),onPasteSpecial:()=>{let I=e.getCustomization?.();!o.get().clipboardPayload||I&&!pptx.isDialogAvailable(I,"pasteSpecial")||ec(t,e.getTranslator(),{onConfirm:B=>{let _=d.pasteWithFormat(B);if(!_||B!=="picture")return;let U=o.get().pasteOptionsToolbar?.find(W=>W.id===_)?.sourceClone;U&&requestAnimationFrame(()=>{an(t,_,U).then(W=>{W&&d.replaceElement(_,W);});});},regions:e.getDialogRegions?.()});}}),D=I=>{pptx.armEditorKeyboard(a),E.onStagePointerDown(I);},H,F,L=()=>{H?.(),H=void 0,F?.(),F=void 0,C.closeInline(true),C.closeInline(false),s?.removeEventListener("pointerdown",D),s?.removeEventListener("pointermove",C.onStagePointerMove),s?.removeEventListener("dblclick",E.onStageDblClick),a?.removeEventListener("keydown",k),s=null,a=null,n?.destroy(),n=null,r?.dispose(),r=null,i?.dispose(),i=null,w.detach(),T.detach(),A.detach(),P.detach();},N=o.subscribe((I,B)=>{if(B.editable&&!I.editable&&C.retainAcceptedInlineText?.(),C.readInlineList?.(),I.loading&&!B.loading&&C.closeInline(false),I.currentSlide!==B.currentSlide&&(C.closeInline(true),I.selectedElementId)){p.select(null);return}if((I.slides!==B.slides||I.templateElementsBySlideId!==B.templateElementsBySlideId||I.slideMasters!==B.slideMasters||I.notesMaster!==B.notesMaster||I.handoutMaster!==B.handoutMaster)&&I.selectedElementId&&!p.selectedElement(I)){p.select(null);return}I.editable!==B.editable&&(I.editable||(C.closeInline(true),I.selectedElementId&&p.select(null)),l()),(I.drawTool!==B.drawTool||I.editable!==B.editable)&&E.syncCursor(s),M();}),V=()=>{let I=o.get();return [I.slides,I.templateElementsBySlideId,I.slideMasters,I.sections]},O=pptx.createSaveRevisionController({getSources:V,serialize:()=>p.serialize(),markClean:()=>o.set({dirty:false}),discardRecovery:()=>e.discardRecoveryOnHostSave?.()}),R=async(I,B,_)=>{let U=pptx.savedPresentationRevision(V()),W=await p.serialize(_==="save"?void 0:I);await pptx.deliverSavedPresentation({storage:e.getStorage?.(),bytes:W,format:I,fileName:B,reason:_}),pptx.isCleanAfterSave(U,V())&&o.set({dirty:false});};return {attachChrome(){L();let I=e.getChrome();n=ea(t,e.getTranslator(),{onHandlePointerDown(B,_){C.beginHandleGesture("resize",_,B);},onRotatePointerDown(B){C.beginHandleGesture("rotate",B);},onAdjustPointerDown(B,_){C.beginAdjustGesture(B,_);}}),r=sc({doc:t,store:o,ops:p,getScale:e.getScale,label:B=>e.getTranslator()(B==="start"?"pptx.canvas.connectorEndpointStart":"pptx.canvas.connectorEndpointEnd")}),i=nc({doc:t,t:e.getTranslator(),store:o,ops:p,getScale:e.getScale}),w.attach(),s=I.stageWrap,a=I.root,A.attach(a),P.attach(a),H=Zc(a,s,{store:o,getHandler:e.getHandler,isEditing:C.inlineActive,insertElement:d.insertElement}),F=Qc(a,{store:o,inlineElementId:()=>C.inlineElementId(),closeInline:B=>C.closeInline(B),openInlineEdit:B=>C.openInlineEdit(B),pushHistory:()=>p.pushHistory(),previewElement:(B,_)=>p.previewElement(B,_),commitChange:()=>p.commitChange()}),s.addEventListener("pointerdown",D),s.addEventListener("pointermove",C.onStagePointerMove),s.addEventListener("dblclick",E.onStageDblClick),a.addEventListener("keydown",k),n.mount(s),r.mount(s),i.mount(s),l(),E.syncCursor(s),M();},detachChrome:L,onStageRendered(){n&&s&&(n.mount(s),r?.mount(s),i?.mount(s),M());},hasActivePointerInteraction:()=>C.hasActivePointerInteraction()||E.isActive()||A.isDragging()||!!r?.isActive(),capturesKeyboard(){let I=o.get();return I.editable&&(I.selectedElementId!==null||C.inlineActive())},reset(){C.closeInline(false),E.dispose(),p.clearHistory(),o.set({selectedElementId:null,selectedElementIds:[],dirty:false,interactionActive:false,drawTool:"select",editPointsElementId:null,freeformTool:null,formatPainterSourceId:null,cropSession:null,editTemplateMode:false,masterViewTarget:null,masterViewTab:"slides"}),l();},setEditable(I){o.set({editable:I,...I?{}:{editTemplateMode:false,selectedElementId:null,selectedElementIds:[]}});},undo:()=>p.undo(),redo:()=>p.redo(),canUndo:()=>p.canUndo(),canRedo:()=>p.canRedo(),setHistoryDepth:I=>p.setHistoryDepth(I),history:p.history,deleteSelected:()=>p.deleteSelected(),duplicateSelected:()=>p.duplicateSelected(),getSelectedElementId:()=>o.get().selectedElementId,selectElements:I=>p.select(I.at(-1)??null,I),applyElementPatch:m,commitElementUpdates(I,B){p.pushHistory(B),o.set({slides:I}),p.commitChange();},commitSlides(I,B=o.get().currentSlide){o.get().editable&&(p.pushHistory(),o.set({slides:I,currentSlide:Math.max(0,Math.min(B,I.length-1)),selectedElementId:null,selectedElementIds:[]}),p.commitChange());},setDrawTool:I=>E.setTool(I),setDrawColor:(I,B=true)=>{B&&$e(o,I),E.setColor(I);},setDrawWidth:I=>E.setWidth(I),startEditPoints:I=>T.startEditPoints(I),armFreeformTool:I=>T.armFreeformTool(I),getEditActions:()=>d,getFindReplaceActions:()=>u,commitNotes:(I,B)=>p.commitNotes(I,B),setHandoutSlidesPerPage:I=>p.setHandoutSlidesPerPage(I),updateDocumentProperties:(I,B,_)=>p.updateDocumentProperties(I,B,_),updatePresentationProperties:I=>p.updatePresentationProperties(I),updateSections:I=>p.updateSections(I),updateHeaderFooter:I=>p.updateHeaderFooter(I),updateCustomShows:I=>p.updateCustomShows(I),save:I=>p.save(I),getSaveRevision:()=>O.getRevision(),getSaveSnapshot:()=>O.snapshot(),acknowledgeSave:I=>O.acknowledge(I),downloadAs:(I,B)=>R(I,pptx.savedPresentationFileName(B,I),"saveAs"),downloadPptx:I=>R("pptx",pptx.savedPresentationFileName(I),"save"),destroy(){N(),A.destroy(),C.dispose(),E.dispose(),L();}}}function Nm(e,t,o){return pptx.resolveExternalContentView({host:t,options:o,enabled:e.externalContentEnabled,closed:e.externalContentBarClosed,content:[e.slides,e.templateElementsBySlideId,e.tableStyleMap]})}function _m(e,t,o){let n=pptx.createPptxHostFonts({target:()=>e.fonts,outlineCache:dom.glyphOutlineFontCache,onChange:r=>t.set({hostFontFamilies:[...r]})});return n.update(o),n}async function On(e){if(typeof e=="string"){let t=await fetch(e);if(!t.ok)throw new Error(`Failed to fetch presentation (${t.status}) from ${e}`);return t.arrayBuffer()}if(e instanceof Blob)return e.arrayBuffer();if(e instanceof Uint8Array){let t=new Uint8Array(e.byteLength);return t.set(e),t.buffer}return e}function oa(e){return {bannerHidden:e.readOnlyBannerDismissed,editAnyway:e.readOnlyEditAnyway??false,passwordPromptOpen:e.readOnlyPasswordPromptOpen,passwordError:e.readOnlyPasswordError,checkingPassword:e.readOnlyCheckingPassword,passwordCheck:e.readOnlyPasswordCheck??0}}function na(e){return {readOnlyBannerDismissed:e.bannerHidden,readOnlyEditAnyway:e.editAnyway,readOnlyPasswordPromptOpen:e.passwordPromptOpen,readOnlyPasswordError:e.passwordError,readOnlyCheckingPassword:e.checkingPassword,readOnlyPasswordCheck:e.passwordCheck}}function Gm(e){return {get:()=>oa(e.get()),set:t=>e.set(na(t))}}function ho(e){return pptx.readOnlyLocked(e.readOnlyRecommendation,{editAnyway:e.readOnlyEditAnyway??false})}var vo="pptx-vanilla-google-fonts";function Um(e,t){pptx.syncGoogleWebfontStylesheet(e,vo,t);}function qm(e){e.getElementById(vo)?.remove();}function $m(e){let{options:t,store:o}=e,n=null,r=[],i=0;function s(){dom.revokeBlobUrls(r),dom.revokeBlobUrls(o.get().mediaDataUrls.values()),r=[],n?.dispose(),n=null;}async function a(l,p="user",d){let u=++i,m=pptx.createProgressiveSlidePreview({getRoot:()=>e.getRoot?.(),isCurrent:()=>u===i,translate:e.getTranslator(),initialSlide:t.initialSlide});e.getEditor()?.reset(),o.set({loading:true,fontProgress:null,error:null});try{let g=await On(l),x=e.doc??(typeof document>"u"?void 0:document),f,h=(A,P)=>{u!==i||!x||(f=pptx.prepareDeckWebfonts({document:x,linkId:vo,slides:pptx.partitionTemplateElements([...A]).slides,embeddedFonts:P,googleFontsBase:e.getGoogleFontsBase?e.getGoogleFontsBase():pptx.resolveGoogleFontsCss2Base(t.googleFonts),hostFonts:e.getHostFonts?.(),onProgress:M=>{u===i&&o.set({fontProgress:M});}}));};x&&pptx.prefetchDeckWebfonts({document:x,linkId:vo,bytes:g,googleFontsBase:e.getGoogleFontsBase?e.getGoogleFontsBase():pptx.resolveGoogleFontsCss2Base(t.googleFonts)});let v=await dom.loadPresentation(g,{allowExternalImages:!0,limits:t.limits,onSlidesParsed:({slides:A,embeddedFonts:P})=>h(A,P),onSlideLoaded:m.show});f||h(v.slides,v.embeddedFonts);let S=pptx.partitionTemplateElements(v.slides);if(await f,u!==i){dom.revokeBlobUrls(v.blobUrls),v.handler.dispose();return}s(),n=v.handler,r=v.blobUrls,e.onContentApplying?.(p);let y=p==="user"&&!d?.skipProtectedView&&t.editable===!0&&(e.shouldOpenProtectedView?.()??!1),b=pptx.readOnlyRecommendation({modifyVerifier:v.modifyVerifier,customProperties:v.customProperties}),C=na(pptx.reduceReadOnlySession(oa(o.get()),{type:"reset"})),E=_i(o.get(),v.viewProperties),w=pptx.signatureLoadNotice(pptx.signatureStatusView(v.signatures,e.getLocale?.())),T=[...w?[w]:[],...pptx.compatibilityWarningToasts([...v.warnings,...v.slides.flatMap(A=>A.warnings??[])])];o.set({slides:S.slides,protectedView:y,readOnlyRecommendation:b.kind===null?null:b,...C,modifyVerifier:v.modifyVerifier??void 0,externalContentEnabled:!1,externalContentBarClosed:!1,compatToasts:T,...E,sections:v.sections,presentationProperties:v.presentationProperties,viewProperties:v.viewProperties,headerFooter:v.headerFooter,firstSlideNumber:v.firstSlideNumber,coreProperties:v.coreProperties,appProperties:v.appProperties,customProperties:v.customProperties,customShows:v.customShows,modernCommentAuthors:v.modernCommentAuthors,commentAuthors:v.commentAuthors,activeCustomShowId:pptx.resolveAuthoredCustomShowId(v.presentationProperties,v.customShows)??null,embeddedFonts:v.embeddedFonts,embedFonts:pptx.describeFontEmbedding(v.embeddedFonts.map(A=>A.name)).initialEnabled,signatures:v.signatures,isPasswordProtected:v.isPasswordProtected,templateElementsBySlideId:S.templateElementsBySlideId,slideMasters:v.slideMasters,themeOptions:v.themeOptions,notesMaster:v.notesMaster,notesCanvasSize:v.notesCanvasSize,handoutMaster:v.handoutMaster,hasMacros:v.hasMacros,masterViewTab:"slides",handoutSlidesPerPage:v.handoutMaster?.slidesPerPage??4,masterViewTarget:null,canvasSize:v.canvasSize,slideSize:v.slideSize,mediaDataUrls:v.mediaDataUrls,colorScheme:v.colorScheme,fontScheme:v.fontScheme,formatScheme:v.formatScheme,themeName:v.themeName,tagCollections:v.tagCollections,tableStyleMap:v.tableStyleMap,tableStylesDefaultId:v.tableStylesDefaultId,tableStylesToDelete:[],currentSlide:pptx.resolveInitialSlideIndex(t.initialSlide,S.slides.length),loading:!1,deckLoad:o.get().deckLoad+1,fontProgress:null}),e.setEditableForLoad?.(y?!1:t.editable===!0),e.onContentApplied?.(p),t.onLoad?.({slideCount:v.slides.length,canvasSize:v.canvasSize});}catch(g){if(u!==i)return;let x=e.getTranslator(),f=g instanceof chunkQWQOQXPP_cjs.a.EncryptedFileError?x("pptx.security.currentlyProtected"):pptx.pptxLoadErrorMessage(g,x);o.set({loading:false,fontProgress:null,error:f}),t.onError?.(f,g);}finally{m.dispose();}}return {load:a,releaseLoaded:s,getHandler:()=>n,setHandler:(l,p=false)=>{p||n?.dispose(),n=l;},invalidate:()=>{i++;}}}var $L=22;function jL(e){return e.map(t=>`${t.key}@${t.level}`).join("\0")}function Ym(e,t,o,n){t.querySelector(`[${pptx.OUTLINE_VIEW_ATTR}]`)?.remove();let r=n.slides,i="",s=false,a=new Map,l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-outline-view");l.setAttribute(pptx.OUTLINE_VIEW_ATTR,"true"),l.setAttribute("role","region"),l.setAttribute("aria-label",o("pptx.view.outlineView"));let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-outline-view-header"),d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-outline-view-title");d.textContent=o("pptx.view.outlineView");let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-outline-view-hint");u.textContent=o("pptx.outline.hint");let m=ne(e,{label:o("pptx.statusBar.normalView"),icon:"close",className:"pptxv-outline-view-btn",onClick:()=>{S(),n.onClose();}});p.append(d,u,m.btn);let g=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-outline-view-list");l.append(p,g);let x=pptx.createOutlineViewSession({slides:()=>r,canvasSize:()=>n.canvasSize,canEdit:()=>n.canEdit,commit:(b,C)=>{r=b,n.commit(b,C),h(),x.restoreFocus(g);}}),f=b=>{let C=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-outline-view-row",{paddingLeft:`${b.level*$L}px`}),E=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-outline-view-number");E.textContent=b.kind==="title"?String(b.slideIndex+1):"";let w=e.createElement("input");return w.type="text",w.className=`pptxv-outline-view-input${b.kind==="title"?" is-title":""}`,w.value=b.text,w.readOnly=!n.canEdit,w.setAttribute(pptx.OUTLINE_ROW_ATTR,b.key),w.setAttribute(pptx.OUTLINE_SLIDE_ATTR,String(b.slideIndex+1)),w.setAttribute(pptx.OUTLINE_LEVEL_ATTR,String(b.level)),w.setAttribute("aria-label",o(b.kind==="title"?"pptx.outline.titleLine":"pptx.outline.bodyLine")),w.addEventListener("input",()=>x.setText(b.key,w.value)),w.addEventListener("keydown",T=>x.handleKey(T,b.key)),a.set(b.key,w),C.append(E,w),C};function h(){let b=pptx.buildOutline(r),C=jL(b);if(C===i){for(let E of b){let w=a.get(E.key);w&&w.value!==E.text&&(w.value=E.text);}return}i=C,a.clear(),g.replaceChildren(...b.map(E=>f(E)));}let v=n.subscribe?.(b=>{!s&&b!==r&&(r=b,h());});function S(){s||(s=true,v?.(),y(),l.remove());}h(),t.appendChild(l);let y=pptx.listenForOutlineViewDismiss(e,()=>{S(),n.onClose();});return {el:l,close:S}}function Xm(e){let t=null,o=()=>{t?.close(),t=null;};return {open(){o();let n=e.store.get();t=Ym(e.doc,e.root(),e.t,{slides:n.slides,canvasSize:n.canvasSize,canEdit:n.editable,subscribe:r=>e.store.subscribe(i=>r(i.slides)),commit:(r,i)=>e.editor.commitSlides(r,i),onClose:()=>{t=null;}});},close:o}}function Qm(e,t,o,n){t.querySelector("[data-pptx-selection-pane]")?.remove();let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"aside","pptxv-workspace-pane");r.dataset.pptxSelectionPane="true";let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"header"),s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h2");s.textContent=o("pptx.selectionPane.title");let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");a.type="button",a.textContent="\xD7",a.setAttribute("aria-label",o("pptx.selectionPane.close")),i.append(s,a),r.appendChild(i);let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-workspace-list"),p=pptx.createSelectionPaneController({canEdit:()=>n.canEdit?.()??true,onRename:n.onRename,onReorder:n.onReorder}),d={elements:n.elements,selectedIds:n.selectedIds},u=null,m=new Map,g=()=>{for(let[v,S]of m)S.classList.toggle("is-selected",d.selectedIds.includes(v));},x=()=>{if(u===d.elements){g();return}if(u=d.elements,m.clear(),l.replaceChildren(),!d.elements.length){let v=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p");v.textContent=o("pptx.selectionPane.empty"),l.appendChild(v);return}for(let v of pptx.selectionPaneRows(d.elements)){let S=JL(e,o,v,n,p,d.selectedIds);m.set(v.element.id,S),l.appendChild(S);}};x(),r.appendChild(l);let f=n.subscribe?.(v=>{d=v,!l.querySelector(".pptxv-selection-rename")&&x();})??null,h={close(){f?.(),r.remove();}};return a.addEventListener("click",()=>{h.close(),n.onClose?.();}),t.appendChild(r),h}function JL(e,t,{element:o,index:n,label:r},i,s,a){let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-selection-row");l.draggable=i.canEdit?.()??true,l.dataset.index=String(n),l.classList.toggle("is-selected",a.includes(o.id));let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");p.textContent="\u2630";let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");d.type="button",d.dataset.pptxSelectionName="true",d.textContent=pptx.formatSelectionPaneLabel(r,t),d.addEventListener("click",()=>i.onSelect(o.id)),d.addEventListener("dblclick",()=>e0(e,t,l,d,o,n,s));let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");return u.type="button",u.textContent=o.hidden?"\u25CB":"\u25C9",u.setAttribute("aria-label",t(o.hidden?"pptx.selectionPane.show":"pptx.selectionPane.hide")),u.addEventListener("click",()=>i.onToggleHidden(o.id)),l.addEventListener("dragstart",m=>{m.dataTransfer?.setData("text/plain",String(n)),s.dragStart(n);}),l.addEventListener("dragover",m=>{m.preventDefault(),s.dragOver(n);}),l.addEventListener("dragend",()=>s.dragEnd()),l.addEventListener("drop",m=>{m.preventDefault(),s.drop(n);}),l.append(p,d,u),l}function e0(e,t,o,n,r,i,s){let a=n.textContent??"";if(!s.startRename(r.id,a))return;let l=e.createElement("input");l.type="text",l.className="pptxv-selection-rename",l.setAttribute("aria-label",t("pptx.selectionPane.renameElement")),l.value=a,n.hidden=true,o.insertBefore(l,n),l.focus(),l.select(),l.addEventListener("input",()=>s.setRenameDraft(l.value));let p=d=>{if(s.getSnapshot().renamingId!==r.id)return;let u=null;d?(s.setRenameDraft(l.value),u=s.commitRename()?l.value.trim():null):s.cancelRename(),pptx.restoreEditorKeyboardFocus(l),l.remove(),n.hidden=false,u!==null&&(n.textContent=u||pptx.formatSelectionPaneLabel(pptx.selectionPaneLabel({...r,name:""},i),t));};l.addEventListener("keydown",d=>{d.key==="Enter"?p(true):d.key==="Escape"&&p(false);}),l.addEventListener("blur",()=>p(true));}function t0(e,t){return e.length===t.length&&e.every((o,n)=>o===t[n])}function Jm(e){let t=null,o=()=>{t?.close(),t=null;},n=()=>{let r=e.store.get();return r.slides[r.currentSlide]};return {open(){o();let r=e.root(),i=r.querySelector('[data-pptx-chrome="body"]')??r;t=Qm(e.doc,i,e.t,{elements:n()?.elements??[],selectedIds:e.store.get().selectedElementIds,canEdit:()=>e.store.get().editable,subscribe:s=>{let a=n()?.elements??[],l=e.store.get().selectedElementIds;return e.store.subscribe(p=>{let d=p.slides[p.currentSlide]?.elements??[],u=p.selectedElementIds;d===a&&t0(u,l)||(a=d,l=u,s({elements:a,selectedIds:l}));})},onClose:()=>{t=null;},onSelect:s=>e.editor.selectElements([s]),onToggleHidden:s=>e.editor.applyElementPatch(s,{hidden:!n()?.elements.find(a=>a.id===s)?.hidden}),onRename:(s,a)=>e.editor.applyElementPatch(s,{name:a}),onReorder:(s,a)=>{let l=e.store.get(),p=l.slides[l.currentSlide];if(!p||s===a)return;let d=[...p.elements],[u]=d.splice(s,1);d.splice(a,0,u),e.editor.commitSlides(l.slides.map((m,g)=>g===l.currentSlide?{...m,elements:d}:m));}});},close:o}}function eu(e,t,o){e.textContent="";let n=e.ownerDocument,r=pptx.commentTextSegments(t,o);if(r.length===0)return e.textContent=t,e;for(let i of r){if(i.kind!=="mention"){e.appendChild(n.createTextNode(i.text));continue}let s=n.createElement("span");s.className=pptx.COMMENT_MENTION_CLASS,s.setAttribute(pptx.COMMENT_MENTION_ATTRIBUTE,i.personId||""),i.authorName&&(s.title=i.authorName),s.textContent=i.text,e.appendChild(s);}return e}function tu(e,t,o,n=()=>[]){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-comment-list"),i=()=>o.controller.getSnapshot(),s=()=>i().editingIdBySlideId[o.slideId()]??null,a=b=>i().replyDraftById[b]??"",l=b=>[...i().replyMentionsById[b]??[]],p=new Set,d=[],u=false,m=()=>{r.replaceChildren(...d.map(b=>y(b,u,0)));},g=(b,C)=>{let E=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-inspector-comment-action");return E.type="button",E.textContent=b,E.addEventListener("click",C),E},x=(b,C,E)=>{let w=e.createElement("textarea");return w.className="pptxv-inspector-comment-input",w.rows=2,w.value=b,w.placeholder=C,w.addEventListener("input",()=>E(w.value)),w},f=b=>{let C=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-comment-edit"),E=x(i().editDraftById[b.id]??"","",T=>o.controller.setEditDraft(b.id,T));E.setAttribute("aria-label",t("pptx.comments.edit"));let w=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-comment-actions");return w.append(g(t("pptx.comments.save"),()=>{o.controller.saveEdit(o.slideIndex(),b.id),m();}),g(t("pptx.comments.cancel"),()=>{o.controller.cancelEdit(o.slideId()),m();})),C.append(E,w),C},h=b=>{let C=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-comment-reply-form"),E=x(a(b.id),t("pptx.comments.replyPlaceholder",{author:b.author||t("pptx.comments.unknownAuthor")}),A=>o.controller.setReplyDraft(b.id,A));E.setAttribute("aria-label",t("pptx.comments.reply"));let w=tn({doc:e,t,field:E,getAuthors:n,getMentions:()=>l(b.id),onChange:A=>{E.value=A.text,o.controller.setReplyDraft(b.id,A.text,A.mentions);}}),T=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-comment-actions");return T.append(g(t("pptx.comments.addReply"),()=>{w.destroy(),o.controller.submitReply(o.slideIndex(),b.id),m();}),g(t("pptx.comments.cancel"),()=>{w.destroy(),o.controller.cancelReply(),m();})),C.append(E,w.el,T),C},v=(b,C)=>{let E=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-comment-actions");return E.appendChild(g(t("pptx.comments.edit"),()=>{o.controller.startEdit(o.slideId(),b.id),m();})),C===0&&E.appendChild(g(t("pptx.comments.reply"),()=>{o.controller.startReply(b.id),m();})),E.append(g(t(b.resolved?"pptx.comments.unresolve":"pptx.comments.resolve"),()=>o.controller.toggleResolved(o.slideIndex(),b.id)),g(t("pptx.comments.delete"),()=>o.controller.remove(o.slideIndex(),b.id))),E},S=(b,C,E)=>{let w=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-comment-replies-wrap"),T=b.replies??[],A=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-inspector-comment-replies-toggle");if(A.type="button",A.textContent=t("pptx.comments.repliesCount",{count:T.length}),A.setAttribute("aria-expanded",String(!p.has(b.id))),A.addEventListener("click",()=>{p.has(b.id)?p.delete(b.id):p.add(b.id),m();}),w.appendChild(A),!p.has(b.id)){let P=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-comment-replies");P.append(...T.map(M=>y(M,C,E+1))),w.appendChild(P);}return w};function y(b,C,E){let w=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-comment");w.dataset.commentId=b.id,w.classList.toggle("is-resolved",b.resolved===true),w.classList.toggle("is-reply",E>0);let T=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-inspector-comment-meta");if(T.textContent=b.author||t("pptx.comments.unknownAuthor"),b.resolved){let A=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-inspector-comment-badge");A.textContent=t("pptx.comments.resolved"),T.appendChild(A);}if(w.appendChild(T),s()===b.id)w.appendChild(f(b));else {let A=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-inspector-comment-text");eu(A,b.text,b.mentions),w.appendChild(A),C&&w.appendChild(v(b,E));}return (b.replies??[]).length>0&&w.appendChild(S(b,C,E)),i().replyingToId===b.id&&w.appendChild(h(b)),w}return {el:r,update(b,C){d=b,u=C,m();}}}var ra=Symbol("pptxv-comments-panel-dispose");function ou(e){let t=e.querySelector("[data-pptx-comments-panel]");return t?(t[ra]?.(),t.remove(),true):false}function nu(e,t,o,n,r,i){let s=t.querySelector("[data-pptx-comments-panel]");if(s){pptx.focusCommentsTaskPane(s);return}let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"aside","pptxv-workspace-pane"),l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"header"),p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h2");p.textContent=o("pptx.toolbar.comments"),l.append(p),a.appendChild(l);let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-workspace-list"),u=tu(e,o,r,n.getAuthors),m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p");m.textContent=o("pptx.comments.noneOnSlide"),d.append(u.el,m);let g=()=>{let T=n.getComments();m.hidden=T.length>0,u.update(T,true);},x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"textarea");x.dataset.pptxCommentDraft="",x.setAttribute("aria-label",o("pptx.comments.addComment")),x.placeholder=o("pptx.comments.addPlaceholder");let f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");f.type="button",f.dataset.pptxCommentPost="",f.textContent=o("pptx.comments.addComment");let h=()=>[...r.controller.getSnapshot().draftMentionsBySlideId[r.slideId()]??[]],v=r.slideId(),S=()=>{v=r.slideId(),x.value=r.controller.getSnapshot().draftBySlideId[v]??"",f.disabled=!x.value.trim();};x.addEventListener("input",()=>{r.controller.setDraft(r.slideId(),x.value),f.disabled=!x.value.trim();});let y=tn({doc:e,t:o,field:x,getAuthors:n.getAuthors,getMentions:h,onChange:T=>{x.value=T.text,r.controller.setDraft(r.slideId(),T.text,T.mentions),f.disabled=!x.value.trim();}});f.addEventListener("click",()=>{r.controller.add(r.slideIndex())&&S();}),S(),d.append(x,y.el,f),a.appendChild(d);let b=n.getComments(),C=()=>{E(),y.destroy(),w(),delete a[ra];},E=n.subscribe(()=>{if(!a.isConnected){C();return}r.slideId()!==v&&S();let T=n.getComments();T!==b&&(b=T,g());});a[ra]=C,g(),t.appendChild(a);let w=pptx.attachCommentsTaskPane(a,{label:o("pptx.toolbar.comments"),closeLabel:o("pptx.common.close"),close:()=>{C(),a.remove(),i?.();}});}function ru(e,t,o,n){t.querySelector("[data-pptx-compare-panel]")?.remove();let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"aside","pptxv-compare-panel");r.dataset.pptxComparePanel="true",r.setAttribute("aria-label",o("pptx.compare.title"));let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"header"),s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div"),a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h2");a.textContent=o("pptx.compare.title");let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p");l.textContent=o("pptx.compare.summary",{added:n.result.addedCount,removed:n.result.removedCount,changed:n.result.changedCount}),s.append(a,l);let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");p.type="button",p.textContent="\xD7",p.setAttribute("aria-label",o("pptx.compare.close")),i.append(s,p),r.appendChild(i);let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-compare-actions"),u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");u.type="button",u.textContent=o("pptx.compare.acceptAll"),u.addEventListener("click",()=>{n.onAcceptAll(),r.remove();}),d.appendChild(u),r.appendChild(d);let m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-compare-list"),g=n.result.diffs.filter(x=>x.status!=="unchanged");if(g.length===0){let x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p");x.textContent=o("pptx.compare.noDifferences"),m.appendChild(x);}for(let x of g)m.appendChild(l0(e,o,x,n.onAccept));r.appendChild(m),t.appendChild(r),p.addEventListener("click",()=>r.remove());}function l0(e,t,o,n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"article","pptxv-compare-row"),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"strong");i.textContent=`${t("pptx.compare.slideNumber",{number:Math.max(o.baseIndex,o.compareIndex)+1})} \xB7 ${t(`pptx.compare.status${p0(o.status)}`)}`;let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p");s.textContent=o.changes.map(d=>pptx.describeElementChange(d,t)).join("; ")||i.textContent;let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div"),l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");l.type="button",l.textContent=t("pptx.compare.reject");let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");return p.type="button",p.textContent=t("pptx.compare.accept"),l.addEventListener("click",()=>{r.classList.add("is-resolved"),l.disabled=true,p.disabled=true;}),p.addEventListener("click",()=>{n(o),r.classList.add("is-resolved"),l.disabled=true,p.disabled=true;}),a.append(l,p),r.append(i,s,a),r}function p0(e){return e.charAt(0).toUpperCase()+e.slice(1)}function wt(e,t,o,n=false){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");return r.type="button",r.textContent=t,r.disabled=n,r.addEventListener("click",o),r}function iu(e,t,o){let{slides:n,onSave:r,onSetActive:i,onRun:s}=o,a=Re(e,t,t("pptx.customShows.title"),o.regions&&{regions:o.regions}),l=pptx.createCustomShowsController(o.shows,o.activeShowId),p=o.activeShowId,d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-custom-shows-active"),u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");u.textContent=t("pptx.customShows.selectCustomShow");let m=re(e);m.setAttribute("aria-label",t("pptx.customShows.selectCustomShow")),m.addEventListener("change",()=>{p=m.value||null,i(p);}),d.append(u,m);let g=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-custom-shows"),x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-custom-shows-list"),f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-custom-shows-editor");g.append(x,f),a.body.append(d,g);let h=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label"),v=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");v.textContent=t("pptx.customShows.renameNameLabel");let S=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"input");S.setAttribute("aria-label",t("pptx.customShows.renameNameLabel")),S.addEventListener("change",()=>l.rename(S.value)),h.append(v,S);let y=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-custom-shows-lists");f.append(h,y);let b=(w,T,A,P)=>{let M=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div"),k=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"strong");k.textContent=w;let D=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"ul");D.setAttribute("role","listbox"),D.setAttribute("aria-label",w),D.setAttribute("aria-multiselectable","true");for(let H of T){let F=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"li");F.setAttribute("role","option"),F.setAttribute("aria-selected",String(H.selected)),F.tabIndex=0,F.textContent=`${H.number}. ${H.title}`.trim(),F.addEventListener("click",()=>A(H)),F.addEventListener("keydown",L=>{(L.key===" "||L.key==="Enter")&&(L.preventDefault(),A(H));}),P&&F.addEventListener("dblclick",()=>P(H)),D.appendChild(F);}return M.append(k,D),M},C=()=>{let w=l.view(n);x.replaceChildren();let T=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"ul");T.setAttribute("role","listbox"),T.setAttribute("aria-label",t("pptx.customShows.savedShows"));for(let k of w.shows){let D=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"li");D.setAttribute("role","option"),D.setAttribute("aria-selected",String(k.selected)),D.tabIndex=0,D.textContent=k.name,D.addEventListener("click",()=>l.select(k.id)),T.appendChild(D);}if(w.shows.length===0){let k=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p");k.textContent=t("pptx.customShows.empty"),x.appendChild(k);}x.append(T,wt(e,t("pptx.customShows.createNew"),()=>l.create(t("pptx.customShows.newDefaultName"))),wt(e,t("pptx.customShows.copy"),()=>l.copySelected(),!w.canEdit),wt(e,t("pptx.customShows.remove"),()=>l.removeSelected(),!w.canEdit)),f.hidden=!w.selected,w.selected&&e.activeElement!==S&&(S.value=w.selected.name);let A=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-custom-shows-actions");A.append(wt(e,t("pptx.customShows.add"),()=>l.addSelected(n),!w.canAdd),wt(e,t("pptx.customShows.remove"),()=>l.removeSelectedSlides(),!w.canRemoveSlides));let P=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-custom-shows-actions");P.append(wt(e,t("pptx.customShows.moveUp"),()=>l.moveUp(),!w.canMoveUp),wt(e,t("pptx.customShows.moveDown"),()=>l.moveDown(),!w.canMoveDown)),y.replaceChildren(b(t("pptx.customShows.slidesInPresentation"),w.presentationSlides,k=>l.toggleLeft(k.rId),k=>l.addSlide(k.rId)),A,b(t("pptx.customShows.slidesInShow"),w.showSlides,k=>l.toggleRight(k.position??0)),P),m.replaceChildren();let M=e.createElement("option");M.value="",M.textContent=t("pptx.customShows.allSlides"),m.appendChild(M);for(let k of w.shows){let D=e.createElement("option");D.value=k.id,D.textContent=k.name,m.appendChild(D);}m.value=w.shows.some(({id:k})=>k===p)?p??"":"";};l.subscribe(C);let E=()=>{let w=l.result(n);r(w.shows,w.slides),i(w.shows.some(({id:T})=>T===p)?p:null);};Ee(e,a.footer,[{id:"show",label:t("pptx.customShows.showButton"),align:"start",run:()=>{let w=l.getSnapshot().selectedId,T=l.getSnapshot().shows.find(A=>A.id===w);T&&(E(),i(T.id),s(T),a.close());}},{id:"cancel",label:t("pptx.common.cancel"),run:a.close},{id:"ok",label:t("pptx.common.ok"),variant:"primary",run:()=>{E(),a.close();}}]),C();}function au(e,t,o){let n=Re(e,t,t("pptx.headerFooter.title"),o.regions&&{regions:o.regions}),r=pptx.cloneHeaderFooterDraft(o.value),i=dt(e,n.body,t("pptx.headerFooter.dateAndTime"),!!r.hasDateTime),s=dt(e,n.body,t("pptx.headerFooter.slideNumber"),!!r.hasSlideNumber),a=dt(e,n.body,t("pptx.headerFooter.footer"),!!r.hasFooter),l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"input");l.type="text",l.value=r.footerText??"",l.placeholder=t("pptx.headerFooter.footerPlaceholder"),l.hidden=!a.checked,n.body.appendChild(l),a.addEventListener("change",()=>{l.hidden=!a.checked;});let p=d=>{o.onApply({...r,hasDateTime:i.checked,hasSlideNumber:s.checked,hasFooter:a.checked,footerText:l.value},d),n.close();};Ee(e,n.footer,[{id:"applyAll",label:t("pptx.headerFooter.applyToAll"),run:()=>p("all")},{id:"applyCurrent",label:t("pptx.headerFooter.applyToCurrent"),variant:"primary",run:()=>p("current")}]);}function su(e,t,o,n,r,i){let s=Re(e,t,t("pptx.print.title"),i&&{regions:i,region:"dialog.print"});if(s.replaced)return;let a=(h,v)=>{let S=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-parity-select"),y=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");y.textContent=h;let b=re(e);for(let[C,E]of v){let w=e.createElement("option");w.value=C,w.textContent=E,b.appendChild(w);}return S.append(y,b),s.body.appendChild(S),b},l=a(t("pptx.print.slideRange"),[["all",t("pptx.print.allSlides")],["current",t("pptx.print.currentSlide")],["custom",t("pptx.print.customRange")]]),p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-parity-range");p.hidden=true;let d=e.createElement("input");d.type="number",d.min="1",d.max=String(o),d.value="1";let u=e.createElement("input");u.type="number",u.min="1",u.max=String(o),u.value=String(o),p.append(d,e.createTextNode(t("pptx.slideShow.to")),u),s.body.appendChild(p),l.addEventListener("change",()=>{p.hidden=l.value!=="custom";});let m=a(t("pptx.print.printWhat"),[["slides",t("pptx.print.fullPageSlides")],["notes",t("pptx.print.notesPages")],["handouts",t("pptx.print.handouts")],["outline",t("pptx.print.outline")]]);r?.printWhat&&(m.value=r.printWhat);let g=a(t("pptx.print.orientation"),[["landscape",t("pptx.print.landscape")],["portrait",t("pptx.print.portrait")]]),x=a(t("pptx.print.colorMode"),[["color",t("pptx.print.color")],["grayscale",t("pptx.print.grayscale")],["blackAndWhite",t("pptx.print.blackAndWhite")]]);r?.colorMode&&(x.value=r.colorMode);let f=dt(e,s.body,t("pptx.print.frameSlides"),r?.frameSlides??false);Ee(e,s.footer,[{id:"cancel",label:t("pptx.common.cancel"),run:s.close},{id:"print",label:t("pptx.print.title"),variant:"primary",icon:"print",run:()=>{n({slideRange:l.value,customRangeFrom:Number(d.value),customRangeTo:Number(u.value),printWhat:m.value,orientation:g.value,colorMode:x.value,frameSlides:f.checked,scaleToFit:r?.scaleToFit??true}),s.close();}}]);}var C0=24;function pu(e,t,o,n){let r=n.slides.length,i=t.querySelector(`[${pptx.READING_VIEW_ATTR}]`);if(i&&((0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(i),i.remove()),r===0)return null;let s=pptx.openReadingView(n.initialSlideIndex,r),a={width:0,height:0},l=false,p=pptx.createPresentationKeyBuffer(),d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-reading-view");d.setAttribute(pptx.READING_VIEW_ATTR,"true"),d.setAttribute("role","region"),d.setAttribute("aria-label",o("pptx.view.readingView")),d.tabIndex=-1;let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-reading-view-viewport"),m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-reading-view-bar"),g=ne(e,{label:o("pptx.common.previous"),icon:"chevron-left",className:"pptxv-reading-view-btn",onClick:()=>S({command:"previous"})}),x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-reading-view-counter");x.setAttribute(pptx.READING_VIEW_COUNTER_ATTR,"true");let f=ne(e,{label:o("pptx.common.next"),icon:"chevron-right",className:"pptxv-reading-view-btn",onClick:()=>S({command:"next"})}),h=ne(e,{label:o("pptx.statusBar.normalView"),icon:"close",className:"pptxv-reading-view-btn",onClick:()=>S({command:"exit"})});m.append(g.btn,x,f.btn,h.btn),d.append(u,m);let v=()=>{let A=n.slides[s.slideIndex];x.textContent=pptx.formatSlideCounter(s.slideIndex,r),g.setDisabled(!pptx.canGoPrevious(s)),f.setDisabled(!pptx.canGoNext(s,r));let P=Math.max(n.canvasSize.width,1),M=Math.max(n.canvasSize.height,1),k=pptx.readingViewFitScale(n.canvasSize,a,C0),D=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-reading-view-stage",{width:`${P*k}px`,height:`${M*k}px`});D.setAttribute(pptx.READING_VIEW_STAGE_ATTR,"true"),D.setAttribute("aria-roledescription","slide"),A&&k>0&&D.appendChild(n.renderStage(A,k)),(0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(u),u.replaceChildren(D);},S=A=>{let P=s,M=pptx.applyReadingViewCommand(P,A,r);if(P.open&&!M.open){w(),n.onExit(P.slideIndex);return}s=M,v();},y=A=>{let{command:P,swallow:M,preventDefault:k}=pptx.handleReadingViewKey(A,p);M&&A.stopPropagation(),k&&A.preventDefault(),P.command!=="none"&&S(P);},b=()=>{let A=u.getBoundingClientRect();(A.width!==a.width||A.height!==a.height)&&(a={width:A.width,height:A.height},v());},C=e.defaultView?.ResizeObserver,E=C?new C(()=>b()):null;function w(){l||(l=true,e.removeEventListener("keydown",y,true),E?.disconnect(),(0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(d),d.remove());}e.addEventListener("keydown",y,true),t.appendChild(d);let T=u.getBoundingClientRect();return a={width:T.width,height:T.height},v(),E?.observe(u),d.focus(),{el:d,close:w}}var Hn=e=>new Date(Math.max(0,e)).toISOString().slice(14,19);function du(e,t,o,n){t.querySelector(".pptxv-rehearse")?.remove();let r=pptx.createPresentationRehearsalController(),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"aside","pptxv-rehearse");i.setAttribute("aria-label",o("pptx.rehearse.summaryTitle")),t.appendChild(i);let s=(g,x)=>{let f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");return f.type="button",f.textContent=g,f.addEventListener("click",x),f},a=(g,x)=>{let f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,g);return f.textContent=x,f},l=()=>{},p=()=>l(),d=g=>{if(g.active){i.setAttribute("role","status"),i.replaceChildren(a("span",`${o("pptx.rehearse.slide")} ${g.slideIndex+1}`),a("strong",`${o("pptx.rehearse.slideTime")}: ${Hn(g.slideElapsedMs)}`),a("span",`${o("pptx.rehearse.totalTime")}: ${Hn(g.totalElapsedMs)}`),s(o(g.paused?"pptx.rehearse.resume":"pptx.rehearse.pause"),()=>r.togglePause()));return}if(g.summaryOpen){i.setAttribute("role","dialog");let x=Object.entries(g.timings).map(([f,h])=>a("span",`${o("pptx.rehearse.slide")} ${Number(f)+1}: ${Hn(h)}`));i.replaceChildren(...x,a("strong",`${o("pptx.rehearse.totalPresentationTime")}: ${Hn(g.recordedTotalMs)}`),s(o("pptx.rehearse.saveTimings"),()=>{n.onSave({...r.save()}),p();}),s(o("pptx.rehearse.discard"),()=>{r.discard(),p();}));}},u=r.subscribe(()=>d(r.getSnapshot())),m=n.store.subscribe((g,x)=>{g.currentSlide!==x.currentSlide&&r.moveTo(g.currentSlide),x.presenting&&!g.presenting&&r.finish();});return l=()=>{u(),m(),r.dispose(),i.remove();},n.enterPresentation().then(()=>{r.start(n.store.get().currentSlide);}),p}var k0=(e,t,o)=>{pptx.downloadBlob(new Blob([t],{type:o}),e);};function cu(e){let{doc:t,t:o}=e,n=e.store??host.createChatHistoryStore(),r=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"section","pptxv-ai-settings"),i=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"div","pptxv-ai-settings-intro"),s=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"div"),a=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"p");a.textContent=o("pptx.ai.settingsSectionTitle");let l=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"p","pptxv-ai-settings-count");l.textContent=o("pptx.ai.exportLogsHint"),s.append(a,l),i.append(chunkLRW2J5GY_cjs.a(t,"bug"),s);let p=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"p","pptxv-ai-settings-count");p.textContent=o("pptx.ai.exportLogsCounting");let d=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"label","pptxv-ai-settings-detailed"),u=t.createElement("pptx-ui-checkbox");u.checked=true,u.setAttribute("aria-label",o("pptx.ai.exportLogsDetailed")),d.append(u,t.createTextNode(o("pptx.ai.exportLogsDetailed")));let m=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"div","pptxv-ai-settings-actions"),g=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"p","pptxv-ai-settings-status");g.setAttribute("role","status"),g.hidden=true;let x=(h,v)=>{let S=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"button","pptxv-ai-settings-btn");return S.type="button",S.append(chunkLRW2J5GY_cjs.a(t,"download"),t.createTextNode(o(h))),S.addEventListener("click",()=>{f(v);}),S},f=async(h,v)=>{let S=m.querySelectorAll("button");for(let y of S)y.disabled=true;try{let y=await host.collectStoredChats(n),b=host.exportAiChatLogs(y,{format:h,detailed:u.checked},k0);g.hidden=!1,g.textContent=b>0?o("pptx.ai.exportLogsDone",{count:b}):o("pptx.ai.noChatsToExport");}finally{for(let y of S)y.disabled=false;}};return m.append(x("pptx.ai.exportLogsJson","json"),x("pptx.ai.exportLogsMarkdown","markdown")),r.append(i,p,d,m,g),(async()=>{let h=0;try{h=(await n.listChats()).length;}catch{h=0;}p.textContent=o("pptx.ai.exportLogsStoredCount",{count:h});})(),r}function Xe(e,t,o,n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-options-action");return r.type="button",r.textContent=o,r.addEventListener("click",n),t.appendChild(r),r}function uu(){return {selectedId:null}}function mu(e,t,o,n,r,i,s){let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h4");if(a.textContent=n,o.appendChild(a),r.length===0){let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-options-addins-empty");d.textContent=t("pptx.options.addIns.description"),o.appendChild(d);return}let l=e.createElement("table"),p=e.createElement("tbody");for(let d of r){let u=e.createElement("tr");u.className=i.selectedId===d.id?"is-selected":"";let m=e.createElement("td");m.textContent=t(d.nameKey);let g=e.createElement("td");g.textContent=d.location;let x=e.createElement("td");x.textContent=t(`pptx.options.addInType.${d.type}`),u.append(m,g,x),u.addEventListener("click",()=>{i.selectedId=d.id,s();}),p.appendChild(u);}l.appendChild(p),o.appendChild(l);}function xu(e,t,o,n,r,i){let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-options-addins"),a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-options-addins-head");for(let d of ["name","location","type"]){let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");u.textContent=t(`pptx.options.addIns.${d}`),a.appendChild(u);}s.appendChild(a);let l=pptx.resolveViewerAddinRows(n);mu(e,t,s,t("pptx.options.addIns.active"),l.filter(d=>d.active),r,i),mu(e,t,s,t("pptx.options.addIns.inactive"),l.filter(d=>!d.active),r,i);let p=l.find(d=>d.id===r.selectedId);if(p){let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-options-addins-detail"),u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p");u.textContent=t(p.nameKey);let m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p");m.textContent=t(p.descriptionKey);let g=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p");g.textContent=p.location,d.append(u,m,g),s.appendChild(d);}o.appendChild(s);}function bu(){return {selectedAvailable:null,selectedCurrent:null}}function fu(e,t,o,n,r,i,s){let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-options-qa-col"),l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-options-qa-title");l.textContent=n;let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-options-qa-list");p.setAttribute("role","listbox"),p.setAttribute("aria-label",n);for(let d of r){let u=pptx.QUICK_ACCESS_COMMAND_CATALOG.find(g=>g.id===d);if(!u)continue;let m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button",i===d?"is-selected":"");m.type="button",m.setAttribute("role","option"),m.setAttribute("aria-selected",String(i===d)),m.textContent=t(u.labelKey),m.addEventListener("click",()=>s(d)),p.appendChild(m);}a.append(l,p),o.appendChild(a);}function hu(e,t,o,n,r,i){let s=n.getOptions().quickAccess.commandIds,a=pptx.availableQuickAccessCommands(s).map(f=>f.id),l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-options-qa");fu(e,t,l,t("pptx.options.quickAccess.chooseCommands"),a,r.selectedAvailable,f=>{r.selectedAvailable=f,i();});let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-options-qa-arrows"),d=Xe(e,p,`${t("pptx.options.quickAccess.add")} \xBB`,()=>{r.selectedAvailable&&(n.setQuickAccessCommands(pptx.addQuickAccessCommand(s,r.selectedAvailable)),r.selectedAvailable=null);});d.disabled=!r.selectedAvailable;let u=Xe(e,p,`\xAB ${t("pptx.options.quickAccess.remove")}`,()=>{r.selectedCurrent&&(n.setQuickAccessCommands(pptx.removeQuickAccessCommand(s,r.selectedCurrent)),r.selectedCurrent=null);});u.disabled=!r.selectedCurrent,l.appendChild(p),fu(e,t,l,t("pptx.options.quickAccess.currentCommands"),s,r.selectedCurrent,f=>{r.selectedCurrent=f,i();});let m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-options-qa-arrows"),g=Xe(e,m,"\u2191",()=>{r.selectedCurrent&&n.setQuickAccessCommands(pptx.moveQuickAccessCommand(s,r.selectedCurrent,"up"));});g.setAttribute("aria-label",t("pptx.options.quickAccess.moveUp")),g.disabled=!r.selectedCurrent;let x=Xe(e,m,"\u2193",()=>{r.selectedCurrent&&n.setQuickAccessCommands(pptx.moveQuickAccessCommand(s,r.selectedCurrent,"down"));});x.setAttribute("aria-label",t("pptx.options.quickAccess.moveDown")),x.disabled=!r.selectedCurrent,l.appendChild(m),o.appendChild(l),Xe(e,o,t("pptx.options.quickAccess.reset"),()=>{n.setQuickAccessCommands([...pptx.DEFAULT_QUICK_ACCESS_COMMAND_IDS]);});}function vu(e,t,o,n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-options-section"),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h3");i.textContent=t("pptx.options.ribbon.tabsTitle");let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-options-section-desc");s.textContent=t("pptx.options.ribbon.tabsDescription"),r.append(i,s);let a=new Set(n.getOptions().ribbon.hiddenTabIds),l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-options-ribbon-list");for(let p of pptx.TOOLBAR_TABS){let d=p.id==="file",u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label",`pptxv-parity-check${d?" is-locked":""}`),m=le(e);m.checked=d||!a.has(p.id),m.disabled=d,m.addEventListener("change",()=>{n.setRibbonTabHidden(p.id,!m.checked);}),u.append(m,e.createTextNode(t(p.labelKey))),l.appendChild(u);}r.appendChild(l),Xe(e,r,t("pptx.options.ribbon.reset"),()=>{n.reset("ribbon");}),o.appendChild(r),V0(e,t,o);}function V0(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-options-section"),r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h3");r.textContent=t("pptx.settings.keyboardShortcuts"),n.appendChild(r);let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-shortcut-list");for(let{actionKey:s,shortcut:a}of pptx.SHORTCUT_REFERENCE_ITEMS){let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div"),p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");p.textContent=t(s);let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"kbd");d.textContent=a,l.append(p,d),i.appendChild(l);}n.appendChild(i),o.appendChild(n);}function Su(e,t,o,n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"input","pptxv-visually-hidden");r.type="file",r.accept=pptx.CUSTOM_FONT_ACCEPT,r.hidden=true;let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-options-action");i.type="button",i.textContent=t("pptx.options.general.addFontFile"),i.disabled=!n.enabled,i.addEventListener("click",()=>r.click());let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-options-section-desc");if(s.setAttribute("role","alert"),s.hidden=true,s.textContent=t("pptx.options.general.customFontError"),r.addEventListener("change",()=>{let p=r.files?.[0];r.value="",p&&(s.hidden=true,pptx.registerCustomFont(p).then(d=>{d?(n.onRegistered(d.family),n.onRefresh()):s.hidden=false;}).catch(()=>{s.hidden=false;}));}),o.append(i,r,s),!n.enabled){let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-options-section-desc");p.textContent=t("pptx.options.general.customFontsDisabled"),o.appendChild(p);}let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-options-section-desc");if(a.textContent=t("pptx.options.general.customFontsAdded"),o.appendChild(a),n.families.length===0){let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-options-section-desc");p.textContent=t("pptx.options.general.customFontsEmpty"),o.appendChild(p);return}let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"ul","pptxv-options-font-list");for(let p of n.families){let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"li");d.textContent=p,d.style.fontFamily=p,l.appendChild(d);}o.appendChild(l);}function Cu(e,t,o){pptx.registerPptxWebControls();let{store:n}=o,r=e.createElement("pptx-ui-options-dialog"),i=o.customization??pptx.EMPTY_RESOLVED_CUSTOMIZATION,s=o.initialTab??"general",a=o.themeOptions.currentKey,l=o.localeOptions.currentCode,p=bu(),d=uu(),u=y=>{let b=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div");return b.slot=y,r.appendChild(b),b},m=()=>{for(let y of [...r.children])y.slot!=="body"&&y.remove();switch(s){case "general":{gl(e,u(pptx.optionsBlockSlot("themePicker")),o.themeOptions.catalog.map(y=>({key:y.key,label:t(y.labelKey),previewColor:y.theme?.colors?.primary??"#6b7280"})),a,y=>{let b=o.themeOptions.catalog.find(C=>C.key===y);b&&(a=y,o.themeOptions.onSelect(b.theme,y),m());}),Su(e,t,u(pptx.optionsBlockSlot("customFonts")),{enabled:n.getOptions().general.enableCustomFontUpload,families:o.customFonts?.list()??[],onRegistered:y=>o.customFonts?.register(y),onRefresh:m});break}case "save":{let y=u(pptx.optionsBlockSlot("clearCache")),b=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-options-section-desc");b.textContent=t("pptx.options.save.clearCacheDescription"),y.appendChild(b),Xe(e,y,t("pptx.options.save.clearCacheNow"),o.onClearCache);break}case "language":Lo(e,u(pptx.optionsBlockSlot("language")),"pptxv-options-locale",o.localeOptions.catalog.map(y=>({value:y.code,label:y.nativeLabel})),l,y=>{l=y,o.localeOptions.onSelect(y),h(),m();});break;case "ribbon":vu(e,t,u(pptx.optionsPaneSlot("ribbon")),n);break;case "quickAccess":hu(e,t,u(pptx.optionsPaneSlot("quickAccess")),n,p,m);break;case "addIns":xu(e,t,u(pptx.optionsPaneSlot("addIns")),o.addinStatus,d,m);break;case pptx.AI_OPTIONS_CATEGORY:u(pptx.optionsPaneSlot(pptx.AI_OPTIONS_CATEGORY)).appendChild(cu({doc:e,t,store:o.aiChatStore}));break;}},g=o.regions?.support,x=pt(o.regions,()=>{v(),S?.(),f.dispose(),r.remove();}),f=pptx.bindPptxOptionsDialog(r,{editor:o.editor??null,setOption:(y,b,C)=>n.setValue(y,b,C),restoreOptions:y=>n.setOptions(y),resetOptions:()=>n.reset(),close:x,categoryChanged:y=>{s=y,m();}},s),h=()=>f.sync({options:n.getOptions(),t,languageKey:l,customization:i,aiEnabled:o.aiEnabled===true,regionContext:g?.buildContext("dialog.options",x)??null}),v=n.subscribe(()=>{if(!r.isConnected){v();return}h(),m();}),S=g?.subscribe(()=>{r.isConnected&&h();});e.body.appendChild(r),h();}function wu(e,t,o,n,r,i=[],s){let a=Re(e,t,t("pptx.slideShow.setUpTitle"),s&&{regions:s}),l={...o},p=b=>{Object.assign(l,pptx.applySlideShowSettingsPatch(l,b,{slideCount:n,customShows:i}));},d=b=>{let C=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"fieldset"),E=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"legend");return E.textContent=b,C.appendChild(E),a.body.appendChild(C),C},u=d(t("pptx.slideShow.showType"));for(let[b,C]of [["presented","pptx.slideShow.presentedBySpeaker"],["browsed","pptx.slideShow.browsedByIndividual"],["kiosk","pptx.slideShow.browsedAtKiosk"]])Yt(e,u,t(C),"showType",(l.showType??"presented")===b).addEventListener("change",()=>{p({showType:b});});let m=d(t("pptx.slideShow.showSlides"));Yt(e,m,t("pptx.slideShow.allSlides"),"range",(l.showSlidesMode??"all")==="all").addEventListener("change",()=>{p({showSlidesMode:"all"});});let x=e.createElement("input");x.type="number",x.min="1",x.max=String(n),x.value=String(l.showSlidesFrom??1);let f=e.createElement("input");f.type="number",f.min="1",f.max=String(n),f.value=String(l.showSlidesTo??n);let h=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-parity-range"),v=Kt(e,"range");if(v.setAttribute("aria-label",t("pptx.slideShow.fromTo")),v.checked=l.showSlidesMode==="range",h.append(v,e.createTextNode(t("pptx.slideShow.from")),x,e.createTextNode(t("pptx.slideShow.to")),f),m.appendChild(h),v.addEventListener("change",()=>{p({showSlidesMode:"range"});}),i.length>0){let b=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-parity-range"),C=Kt(e,"range");C.setAttribute("aria-label",t("pptx.slideShow.customShow")),C.dataset.pptxShowSlidesCustom="true",C.checked=l.showSlidesMode==="customShow";let E=re(e);E.setAttribute("aria-label",t("pptx.slideShow.customShow"));for(let T of i){let A=e.createElement("option");A.value=T.id,A.textContent=T.name,E.appendChild(A);}E.value=l.showSlidesCustomShowId??i[0].id;let w=()=>{p({showSlidesMode:"customShow",showSlidesCustomShowId:E.value});};C.addEventListener("change",w),E.addEventListener("change",()=>{C.checked&&w();}),b.append(C,e.createTextNode(t("pptx.slideShow.customShow")),E),m.appendChild(b);}let S=d(t("pptx.slideShow.advanceSlides"));for(let[b,C]of [["manual","pptx.slideShow.manually"],["useTimings","pptx.slideShow.useTimings"]])Yt(e,S,t(C),"advance",(l.advanceMode??"useTimings")===b).addEventListener("change",()=>{l.advanceMode=b;});let y=d(t("pptx.slideShow.showOptions"));for(let[b,C,E]of [["loopContinuously","pptx.slideShow.loopContinuously",false],["showWithNarration","pptx.slideShow.showWithoutNarration",true],["showWithAnimation","pptx.slideShow.showWithoutAnimation",true],["showSubtitles","pptx.slideShow.showSubtitles",false]]){let w=dt(e,y,t(C),E?l[b]===false:!!l[b]);w.addEventListener("change",()=>{l[b]=E?!w.checked:w.checked;});}Ee(e,a.footer,[{id:"cancel",label:t("pptx.common.cancel"),run:a.close},{id:"ok",label:t("pptx.common.ok"),variant:"primary",run:()=>{l.showSlidesFrom=Number(x.value),l.showSlidesTo=Number(f.value),r(l),a.close();}}]);}function Eu(e){let{doc:t,t:o}=e,n=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"div","pptxv-context-menu",{left:`${e.x}px`,top:`${e.y}px`});n.dataset.pptxContextMenu="true",n.dataset.pptxSorterContextMenu="true",n.setAttribute("role","menu"),n.setAttribute("aria-label",o("pptx.slideSorter.title"));let r=null,i=()=>{n.remove(),r&&(t.removeEventListener("pointerdown",r,true),t.removeEventListener("keydown",r,true),r=null);};for(let d of pptx.buildSlideSorterContextMenuEntries(e.context)){if(d.separatorBefore){let m=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"div","pptxv-context-menu-separator");m.setAttribute("role","separator"),n.appendChild(m);}let u=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"button","pptxv-context-menu-item");u.type="button",u.setAttribute("role","menuitem"),u.textContent=pptx.slideSorterContextMenuLabel(o(d.labelKey),d,e.context.selectedCount),u.disabled=d.disabled===true,u.addEventListener("click",()=>{i(),e.onCommand(d.id);}),n.appendChild(u);}e.host.appendChild(n);let s=t.defaultView,a=n.getBoundingClientRect(),{left:l,top:p}=pptx.clampFlyoutPosition({x:e.x,y:e.y,width:a.width,height:a.height,viewportWidth:s?.innerWidth??a.right,viewportHeight:s?.innerHeight??a.bottom,margin:4});return n.style.left=`${l}px`,n.style.top=`${p}px`,r=d=>{if(d instanceof KeyboardEvent&&d.key!=="Escape")return;let u=d.target;u instanceof Node&&n.contains(u)||i();},t.addEventListener("pointerdown",r,true),t.addEventListener("keydown",r,true),i}var J0=.4;function Pu(e,t,o,n){t.querySelector("[data-pptx-slide-sorter]")?.remove();let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"section","pptxv-slide-sorter");r.dataset.pptxSlideSorter="true",r.setAttribute("role","dialog");let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"header"),s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h2");s.textContent=o("pptx.slideSorter.title");let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");a.textContent=o("pptx.slideSorter.slideCount",{count:n.slides.length});let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");l.type="button",l.textContent="\xD7",l.setAttribute("aria-label",o("pptx.slideSorter.close"));let p=e.createElement("pptx-ui-slide-clipboard");p.labels=pptx.slideClipboardLabels(o),p.copyAction=n.onCopySystem?()=>n.onCopySystem(g.selectedIndexes()):void 0,p.pasteAction=n.canEdit!==false&&n.onPasteSystem?()=>n.onPasteSystem(g.pasteInsertAt()):void 0,i.append(s,a,p,l),r.appendChild(i);let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-sorter-grid"),u=n.clipboard??{ids:[]},m=null,g=pptx.createSlideSorterController({slides:()=>n.slides,activeIndex:()=>n.current,canEdit:()=>n.canEdit!==false,clipboardTemplates:()=>n.clipboardTemplates,onOperation:(E,w)=>{for(let T of w)E==="delete"?n.onDelete(T):E==="duplicate"?n.onDuplicate(T):n.onToggleHidden(T);},onPaste:E=>n.onPaste?.(E),onMove:(E,w)=>n.onReorder(E,w),onClose:()=>y(),onUndo:n.onUndo,onRedo:n.onRedo},{initial:u.state}),x=()=>{let{sorter:E}=g.getSnapshot();u.state=E,u.ids=E.clipboardIds;let w=pptx.slideSorterView(g.getSnapshot(),n.slides);g.getSnapshot().menu||(m?.(),m=null),r.querySelectorAll('[data-pptx-chrome="sorter-tile"]').forEach((T,A)=>{let P=w.selectedIds.has(n.slides[A].id);T.dataset.pptxSelected=String(P),T.classList.toggle("is-current",P),T.classList.toggle("is-drop-target",g.getSnapshot().dragOverIndex===A);}),v.value!==E.zoom&&(v.value=E.zoom),d.style.gridTemplateColumns=`repeat(${w.gridColumns}, minmax(0, 1fr))`,f();},f=()=>{for(let E of d.querySelectorAll(".pptxv-sorter-thumb")){let w=E.firstElementChild,T=w?.offsetWidth??0,A=w?.offsetHeight??0;if(!w||T<=0||A<=0)continue;E.style.aspectRatio=`${T} / ${A}`;let P=E.clientWidth/T;P>0&&(w.style.transform=`scale(${P})`);}},h=typeof ResizeObserver>"u"?null:new ResizeObserver(()=>f());pptx.defineZoomSlider(e.defaultView?.customElements??customElements);let v=e.createElement("office-ui-zoom-slider");v.className="pptxv-sorter-zoom",v.setAttribute("min","50"),v.setAttribute("max","200"),v.setAttribute("step","10"),v.setAttribute("label",o("pptx.slideSorter.zoom")),v.setAttribute("slider-label",o("pptx.slideSorter.zoom")),v.setAttribute("out-label",o("pptx.slideSorter.zoomOut")),v.setAttribute("in-label",o("pptx.slideSorter.zoomIn")),v.value=g.getSnapshot().sorter.zoom,v.addEventListener("input",()=>g.setZoom(Number(v.value)));let S=g.subscribe(x);n.slides.forEach((E,w)=>{let T=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"article","pptxv-sorter-card");T.dataset.pptxChrome="sorter-tile",T.dataset.pptxTouchPress="menu dblclick",T.addEventListener("contextmenu",k=>{m?.(),m=null,g.openMenu(w,k.clientX,k.clientY)&&(k.preventDefault(),m=Eu({doc:e,t:o,host:r,x:k.clientX,y:k.clientY,context:pptx.slideSorterView(g.getSnapshot(),n.slides).menuContext,onCommand:D=>g.run(D)}));}),T.draggable=n.canEdit!==false,T.classList.toggle("is-current",w===n.current),T.classList.toggle("is-hidden",!!E.hidden);let A=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");A.type="button";let P=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-sorter-num");if(P.textContent=String(w+1),A.appendChild(P),n.renderSlide){let k=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-sorter-thumb");k.appendChild(n.renderSlide(E,J0)),A.appendChild(k),h?.observe(k);}A.setAttribute("aria-label",o("pptx.compare.slideNumber",{number:w+1}));let M=pptx.hiddenSlideCue(E.hidden,"sorter",w);if(M.marker&&M.labelId){T.setAttribute(pptx.HIDDEN_SLIDE_ATTRIBUTE,M.marker),A.setAttribute("aria-describedby",M.labelId);let k=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-sorter-hidden");k.id=M.labelId,k.textContent=o(pptx.HIDDEN_SLIDE_LABEL_KEY),A.appendChild(k);}A.addEventListener("click",k=>g.select(w,k)),A.addEventListener("dblclick",()=>{n.onSelect(w),r.remove();}),T.addEventListener("dragstart",k=>{k.dataTransfer?.setData("text/plain",String(w)),g.dragStart(w);}),T.addEventListener("dragover",k=>{k.preventDefault(),g.dragOver(w);}),T.addEventListener("dragleave",()=>g.dragLeave()),T.addEventListener("dragend",()=>g.dragEnd()),T.addEventListener("drop",k=>{k.preventDefault();let D=k.dataTransfer?.getData("text/plain");g.drop(w,D?Number(D):void 0);}),T.append(A),d.appendChild(T);}),r.appendChild(d);let y=()=>{m?.(),S(),h?.disconnect(),e.removeEventListener("keydown",b,true),r.remove();},b=E=>{if(!r.isConnected){S(),h?.disconnect(),e.removeEventListener("keydown",b,true);return}g.handleKeydown(E);};e.addEventListener("keydown",b,true);let C=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"footer","pptxv-sorter-footer");C.appendChild(v),r.appendChild(C),l.addEventListener("click",y),t.appendChild(r),x(),r.tabIndex=-1,r.focus();}function ku(e){let t=()=>e.store.get(),o=null,n=Xm(e),r=s=>!e.getCustomization||pptx.isDialogAvailable(e.getCustomization(),s),i=Jm(e);return {openSettings(s="general"){let a=e.getThemeState(),l=e.getLocaleState(),p=s==="shortcuts"?"ribbon":"general";Cu(e.doc,(d,u)=>e.t(d,u),{editor:e.root(),store:e.optionsStore,initialTab:p,aiEnabled:e.aiEnabled,customization:e.getCustomization?.(),regions:e.regions,addinStatus:e.getAddinStatus(),onClearCache:()=>e.clearOptionsCache(),themeOptions:{catalog:a.catalog,currentKey:a.key,onSelect:d=>e.setTheme(d)},localeOptions:{catalog:l.catalog,currentCode:l.code,onSelect:d=>e.setLocale(d)},customFonts:{list:()=>t().customFontFamilies,register:d=>e.registerCustomFont(d)}});},openSetUpSlideShow(){let s=t();wu(e.doc,e.t,s.presentationProperties,s.slides.length,a=>{e.editor.updatePresentationProperties(a),e.store.set({activeCustomShowId:pptx.resolveAuthoredCustomShowId(a,e.store.get().customShows)??null});},s.customShows,e.regions);},openHeaderFooter(){au(e.doc,e.t,{value:t().headerFooter,onApply:s=>e.editor.updateHeaderFooter(s),regions:e.regions});},openCompare(){e.getCustomization&&!pptx.isPanelVisible(e.getCustomization(),"comparePane")||cO(e);},openPrintDialog(){su(e.doc,e.t,t().slides.length,s=>{e.print(s);},pptx.resolveDefaultPrintSettings(e.optionsStore.getOptions()),e.regions);},startRehearsal(){du(e.doc,e.root(),e.t,{store:e.store,enterPresentation:()=>e.enterPresentation(),onSave:s=>e.editor.commitSlides(pptx.applyRehearsalTimings(t().slides,s))});},openSelectionPane(){e.getCustomization&&!pptx.isPanelVisible(e.getCustomization(),"selectionPane")||i.open();},openSlideSorter(){Iu(e);},openReadingView(){let s=t();o?.close(),o=pu(e.doc,e.root(),e.t,{slides:s.slides,canvasSize:s.canvasSize,initialSlideIndex:s.currentSlide,renderStage:(a,l)=>e.renderSlideNode(a,l),onExit:a=>{o=null,e.goToSlide(a);}});},closeReadingView(){o?.close(),o=null;},openOutlineView(){n.open();},closeOutlineView(){n.close();},openComments(s){let a=e.root(),l=a.querySelector(".pptxv-body")??a,p=d=>{a.dispatchEvent(new CustomEvent("pptx-comments-visibility",{detail:d}));};if(s&&ou(l)){p(false);return}nu(e.doc,l,e.t,{getComments:()=>{let d=t();return d.slides[d.currentSlide]?.comments??[]},getAuthors:()=>{let d=t();return en(d.modernCommentAuthors,d.commentAuthors)},subscribe:d=>e.store.subscribe(()=>d())},e.editor.getEditActions().comments.panel,()=>p(false)),p(true);},openHyperlink(){if(!r("hyperlink"))return;let s=t(),a=s.slides[s.currentSlide]?.elements.find(({id:l})=>l===s.selectedElementId);a&&Tn(e.doc,e.t,a,l=>e.editor.applyElementPatch(a.id,l),e.regions);},openCustomShows(){let s=t();iu(e.doc,e.t,{shows:s.customShows,slides:s.slides,activeShowId:s.activeCustomShowId,onSave:(a,l)=>{e.editor.updateCustomShows(a),l&&e.editor.commitSlides(l,t().currentSlide);},onSetActive:a=>e.store.set({activeCustomShowId:a}),onRun:a=>{let l=pptx.firstShowSlideIndex(pptx.resolveShowSlideIndexes(t().slides,a));l!==void 0&&e.goToSlide(l),e.enterPresentation();},regions:e.regions});}}}async function cO(e){let t=await pptx.openPptxFile();if(!t)return;let o=await dom.loadPresentation(t.buffer,{allowExternalImages:pptx.resolveAllowExternalContent(e.allowExternalContent,e.optionsStore.getOptions())});try{let n=pptx.compareSlides(e.store.get().slides,o.slides);ru(e.doc,e.root(),e.t,{result:n,onAccept:r=>e.editor.commitSlides(pptx.applyAcceptSlide(e.store.get().slides,r)),onAcceptAll:()=>e.editor.commitSlides(pptx.applyAcceptAllSlides(e.store.get().slides,n))});}finally{dom.revokeBlobUrls(o.blobUrls),o.handler.dispose();}}function Iu(e,t={ids:[]}){let o=e.store.get(),n=()=>Iu(e,t);Pu(e.doc,e.root(),e.t,{slides:o.slides,clipboardTemplates:o.templateElementsBySlideId,renderSlide:e.renderSlideNode,onCopySystem:e.slidePackageClipboard?r=>e.slidePackageClipboard.copy(r):void 0,onPasteSystem:e.slidePackageClipboard?async r=>{await e.slidePackageClipboard.paste(r),n();}:void 0,current:o.currentSlide,clipboard:t,canEdit:o.editable,onSelect:e.goToSlide,onReorder:(r,i)=>{e.slideOps.moveSlide(r,i),n();},onDelete:r=>{e.slideOps.deleteSlides([r]),n();},onDuplicate:r=>{e.slideOps.duplicateSlides([r]),n();},onUndo:()=>{e.editor.undo(),n();},onRedo:()=>{e.editor.redo(),n();},onPaste:r=>{e.slideOps.pasteSlides(r),n();},onToggleHidden:r=>{e.slideOps.toggleHideSlides([r]),n();}});}var fO=2.5,bO=14;function Mu(e,t){let o=e.getBoundingClientRect();return {x:Math.min(1,Math.max(0,(t.clientX-o.left)/Math.max(o.width,1))),y:Math.min(1,Math.max(0,(t.clientY-o.top)/Math.max(o.height,1)))}}function Du(e,t){let o=e.createElementNS("http://www.w3.org/2000/svg","path");return o.setAttribute("d",pptx.presentationInkPath(t.points)),o.setAttribute("fill","none"),o.setAttribute("stroke",t.color),o.setAttribute("stroke-width",String(t.width)),o.setAttribute("stroke-linecap","round"),o.setAttribute("stroke-linejoin","round"),o.setAttribute("vector-effect","non-scaling-stroke"),o.setAttribute("opacity",t.tool==="highlighter"?"0.4":"1"),o}function ia(e){let{stageWrap:t,slideIndex:o,tool:n}=e;if(t.querySelector(".pptxv-presentation-annotations")?.remove(),n==="none")return ()=>{};let r=t.ownerDocument,i=r.createElementNS("http://www.w3.org/2000/svg","svg");i.classList.add("pptxv-presentation-annotations"),i.setAttribute("viewBox","0 0 100 100"),i.setAttribute("preserveAspectRatio","none"),i.setAttribute("aria-label","Presentation annotations"),i.setAttribute("data-pptx-annotation-overlay",""),Object.assign(i.style,{position:"absolute",inset:"0",zIndex:String(pptx.annotationOverlayZIndex(e.blackout)),width:"100%",height:"100%",cursor:pptx.cursorForTool(n),touchAction:"none"});let s=[...e.strokes],a=null,l=null,p=r.createElementNS("http://www.w3.org/2000/svg","circle");p.setAttribute("r","10"),p.setAttribute("fill","#ef4444"),p.setAttribute("vector-effect","non-scaling-stroke"),p.style.filter="drop-shadow(0 0 8px #ef4444)",p.style.display="none";let d=()=>{i.replaceChildren(...s.filter(h=>h.slideIndex===o).map(h=>Du(r,h))),a&&i.append(Du(r,a)),n==="laser"&&i.append(p);},u=h=>{s=h,e.onChange(h),d();},m=h=>{h.preventDefault(),h.stopPropagation();let v=Mu(i,h);if(l=h.pointerId,i.setPointerCapture?.(h.pointerId),n==="eraser"){u(pptx.erasePresentationInkAt(s,o,v));return}(n==="pen"||n==="highlighter")&&(a={id:`presentation-ink-${crypto.randomUUID()}`,slideIndex:o,tool:n,color:n==="highlighter"&&e.color==="#ef4444"?"#fde047":e.color,width:n==="highlighter"?bO:fO,points:[v]},d());},g=h=>{let v=Mu(i,h);if(e.onPointerMove?.(v),n==="laser"){p.setAttribute("cx",String(v.x*100)),p.setAttribute("cy",String(v.y*100)),p.style.display="";return}l===h.pointerId&&(n==="eraser"?u(pptx.erasePresentationInkAt(s,o,v)):a&&(a=pptx.appendPresentationInkPoint(a,v),d()));},x=()=>{l=null,a?.points.length&&a.points.length>1&&u([...s,a]),a=null,d();},f=()=>{p.style.display="none",x();};return i.addEventListener("pointerdown",m),i.addEventListener("pointermove",g),i.addEventListener("pointerup",x),i.addEventListener("pointercancel",x),i.addEventListener("pointerleave",f),t.append(i),d(),()=>i.remove()}function aa(e,t,o,n){return new Promise(r=>{let i=e.createElement("div");i.className="pptxv-parity-backdrop pptxv-keep-annotations";let s=e.createElement("section");s.className="pptxv-parity-dialog",s.setAttribute("role","dialog"),s.setAttribute("aria-modal","true");let a=e.createElement("h2");a.textContent=t("pptx.keepAnnotations.title");let l=e.createElement("div");l.className="pptxv-parity-body",l.textContent=t("pptx.keepAnnotations.description",{count:o,slides:n});let p=e.createElement("footer");p.className="pptxv-parity-footer";let d=g=>{e.removeEventListener("keydown",u),i.remove(),r(g);},u=g=>{g.key==="Escape"&&d("discard");};e.addEventListener("keydown",u);let m=fe(e,p,[{id:"discard",label:t("pptx.keepAnnotations.discard")},{id:"keep",label:t("pptx.keepAnnotations.keep"),variant:"primary"}],g=>d(g==="keep"?"keep":"discard"));s.append(a,l,p),i.append(s),e.body.append(i),queueMicrotask(()=>m.focusAction("keep"));})}function sa(e){let t=pptx.createPresentationInkController(),o=()=>t.getSnapshot().strokes,n=()=>{},r=null,i=null,s=m=>[String(m.active),String(m.slideIndex),m.pointer?.tool??"none",m.pointer?.color??""].join("|"),a=()=>e.onStrokesChange?.([...o()]),l=()=>{n();let m=r,g=m?.pointer?.tool??"none";!m?.active||g==="none"||(n=ia({stageWrap:m.stageWrap,slideIndex:m.slideIndex,tool:g,color:m.pointer?.color??"#ef4444",blackout:m.blackout,strokes:[...o()],onChange(x){t.setStrokes(x),a();},onPointerMove:e.onPointerMove}));},p=()=>{t.clearAll(),a(),l();},d=()=>{t.setSlide(r?.slideIndex??0),t.clearSlide(),a(),l();},u=()=>{let m=e.getSlides(),g=pptx.applyPresentationInk(m,o(),{width:r?.canvasSize.width??960,height:r?.canvasSize.height??540});return g!==m&&e.commitSlides([...g]),g!==m};return {syncStage(m){let g=s(m),x=m.stageWrap.querySelector(".pptxv-presentation-annotations")===null,f=m.stageWrap!==r?.stageWrap||g!==i;r=m,i=g,(f||x)&&l();let h=m.stageWrap.querySelector(".pptxv-presentation-annotations");h&&(h.style.zIndex=String(pptx.annotationOverlayZIndex(m.blackout)));},getStrokes:o,setStrokes(m){t.setStrokes(m),a(),l();},hasAnnotations:()=>o().length>0,clearSlide:d,clear:p,async finishPresentation(){if(o().length===0)return "none";if(e.shouldPromptKeepAnnotations?.()===false)return p(),"discarded";let m=t.getSnapshot(),g=await aa(e.doc,e.t,m.strokes.length,pptx.presentationInkSlideCount(m));return g==="keep"&&u(),p(),g==="keep"?"kept":"discarded"},dispose(){n(),r=null;}}}function Lu(e){let t=sa({doc:e.doc,t:e.t,getSlides:()=>e.store.get().slides,commitSlides:o=>e.editor.commitSlides(o),shouldPromptKeepAnnotations:e.shouldPromptKeepAnnotations,onStrokesChange:o=>e.updateSnapshot({inkStrokes:o}),onPointerMove:({x:o,y:n})=>e.updateSnapshot({pointer:{...e.getSnapshot().pointer??{tool:"laser",color:"#ef4444"},x:o,y:n}})});return {sync(o){let n=e.store.get();t.syncStage({stageWrap:e.getChrome().stageWrap,active:n.presenting&&o.inkMarkupVisible!==false,slideIndex:n.currentSlide,canvasSize:n.canvasSize,pointer:o.pointer,blackout:o.blackout});},clearSlide:()=>t.clearSlide(),clear:()=>t.clear(),finish:()=>t.finishPresentation(),dispose:()=>t.dispose()}}async function Ou(e){let t=pptx.GALLERY_THEME_PRESETS.find(({id:s})=>s===e.presetId),o=e.loading.getHandler();if(!t||!o)return  false;let n=e.store.get(),r=await pptx.queueThemeWrite(o,()=>o.switchThemePreset({slides:pptx.buildSaveSlides(n.slides,n.templateElementsBySlideId),width:n.canvasSize.width,height:n.canvasSize.height,themeColorMap:n.colorScheme?{...n.colorScheme}:void 0,theme:{colorScheme:n.colorScheme}},t)),i=pptx.partitionTemplateElements(r.slides);return e.editor.commitSlides(i.slides,n.currentSlide),e.store.set({templateElementsBySlideId:i.templateElementsBySlideId,colorScheme:t.colorScheme,fontScheme:t.fontScheme,themeName:t.name}),true}function la(e){let t=null,o=false,n=()=>{o=false,t?.stop(),t=null;},r=()=>{let i=pptx.getSpeechRecognitionCtor();if(!i){e.emit({subtitlesVisible:true,caption:e.t("pptx.subtitles.notSupported")});return}t=new i,t.continuous=true,t.interimResults=true,t.lang=pptx.subtitleRecognitionLanguage(e.settings?.()??{spokenLanguage:"auto"},e.doc.defaultView?.navigator.language),t.onresult=s=>e.emit({subtitlesVisible:true,caption:pptx.mergeCaptionResults(s.resultIndex,s.results)}),t.onerror=()=>e.emit({subtitlesVisible:true,caption:e.t("pptx.subtitles.notSupported")}),t.onend=()=>{if(o)try{t?.start();}catch{}},t.start();};return {isActive:()=>o,toggle:()=>o?(n(),e.emit({subtitlesVisible:false,caption:void 0}),false):(o=true,e.emit({subtitlesVisible:true,caption:""}),r(),true),dispose:n}}function Vt(e,t,o){e.style.width=`${String(Math.round(t.width*o))}px`,e.style.height=`${String(Math.round(t.height*o))}px`,e.style.overflow="hidden",e.style.position="relative";}function pa(e,t){return e.width>0?t/e.width:1}function Hu(e,t,o){return e.width<=0||e.height<=0?1:Math.max(.01,Math.min(t/e.width,o/e.height))}function ca(e){let{doc:t,t:o}=e,n=t.createElement("div");n.className="pptxv-presenter-navigator",n.setAttribute("role","dialog"),n.setAttribute("aria-label",o(pptx.PRESENTER_NAVIGATOR_LABEL_KEYS.title));let r=t.createElement("header");r.className="pptxv-presenter-navigator-header";let i=t.createElement("h2");i.textContent=o(pptx.PRESENTER_NAVIGATOR_LABEL_KEYS.subtitle);let s=t.createElement("button");s.type="button",s.className="pptxv-presenter-navigator-close",s.dataset.pptxPresenterControl="navigator-close";let a=o(pptx.PRESENTER_NAVIGATOR_LABEL_KEYS.close);s.setAttribute("aria-label",a),s.title=a,s.textContent=a,s.addEventListener("click",e.close),r.append(i,s);let l=t.createElement("div");return l.className="pptxv-presenter-navigator-grid",e.slides.forEach((p,d)=>{let u=t.createElement("button");u.type="button",u.className="pptxv-presenter-navigator-tile",u.dataset.slideIndex=String(d),d===e.current&&(u.classList.add("is-current"),u.setAttribute("aria-current","true")),p.hidden===true&&(u.style.opacity=String(pptx.PRESENTER_LAYOUT_METRICS.hiddenSlideOpacity)),u.setAttribute("aria-label",o("pptx.presenter.slideLabel",{current:d+1,total:e.slides.length}));let m=t.createElement("div");m.className="pptxv-presenter-navigator-preview",m.setAttribute("aria-hidden","true"),m.append(e.renderSlide(p,e.tileScale)),Vt(m,e.canvas,e.tileScale);let g=t.createElement("span");g.className="pptxv-presenter-navigator-caption",g.textContent=String(d+1),u.append(m,g),u.addEventListener("click",()=>e.select(d)),l.append(u);}),n.append(r,l),n}function Vu(e,t,o){let n=e.createElement("div");n.className=o;let r=e.createElement("div");r.className="pptxv-presenter-heading",r.textContent=t;let i=e.createElement("div");return i.className="pptxv-presenter-readout",n.append(r,i),{root:n,value:i}}function ma(e){let{doc:t,t:o}=e,n=t.createElement("aside");n.className="pptxv-presenter-rail";let r=t.createElement("header");r.className="pptxv-presenter-rail-header";let i=Vu(t,o(pptx.PRESENTER_RAIL_LABEL_KEYS.currentTime),"pptxv-presenter-clock"),s=Vu(t,o(pptx.PRESENTER_RAIL_LABEL_KEYS.elapsed),"pptxv-presenter-elapsed");r.append(i.root,s.root);let a=t.createElement("nav");a.className="pptxv-presenter-rail-nav";let l=(k,D)=>{let H=t.createElement("button");H.type="button",H.className="pptxv-presenter-nav-btn",H.dataset.pptxPresenterControl=k;let F=o(D);H.setAttribute("aria-label",F),H.title=F;let L=t.createElement("span");L.textContent=F;let N=chunkLRW2J5GY_cjs.a(t,k==="prev"?"chevron-left":"chevron-right");return H.append(...k==="prev"?[N,L]:[L,N]),H.addEventListener("click",()=>e.move(k==="prev"?-1:1)),H},p=l("prev","pptx.presenter.prev"),d=t.createElement("span");d.className="pptxv-presenter-counter";let u=l("next","pptx.presenter.next");a.append(p,d,u);let m=t.createElement("section");m.className="pptxv-presenter-next",m.dataset.pptxPresenterNextPreview="true";let g=t.createElement("div");g.className="pptxv-presenter-heading",g.textContent=o(pptx.PRESENTER_RAIL_LABEL_KEYS.nextSlidePreview);let x=t.createElement("div");x.className="pptxv-presenter-next-body",m.append(g,x);let f=t.createElement("section");f.className="pptxv-presenter-notes",f.dataset.pptxPresenterNotes="true";let h=t.createElement("div");h.className="pptxv-presenter-notes-header";let v=t.createElement("div");v.className="pptxv-presenter-heading",v.textContent=o(pptx.PRESENTER_RAIL_LABEL_KEYS.speakerNotes);let S=pptx.NOTES_FONT_SIZE_DEFAULT,y=t.createElement("div");y.className="pptxv-presenter-notes-body";let b=t.createElement("span");b.className="pptxv-presenter-notes-size";let C=k=>{S=pptx.clampNotesFontSize(S+k),y.style.fontSize=`${String(S)}px`,b.textContent=`${String(S)}px`,w.disabled=S<=pptx.NOTES_FONT_SIZE_MIN,T.disabled=S>=pptx.NOTES_FONT_SIZE_MAX;},E=(k,D,H)=>{let F=t.createElement("button");F.type="button",F.className="pptxv-presenter-notes-btn",F.dataset.pptxPresenterControl=k;let L=o(D);return F.setAttribute("aria-label",L),F.title=L,F.append(chunkLRW2J5GY_cjs.a(t,H<0?"minus":"plus")),F.addEventListener("click",()=>C(H)),F},w=E("notes-font-decrease","pptx.presenter.decreaseFontSize",-pptx.NOTES_FONT_SIZE_STEP),T=E("notes-font-increase","pptx.presenter.increaseFontSize",pptx.NOTES_FONT_SIZE_STEP),A=t.createElement("div");A.className="pptxv-presenter-notes-controls",A.append(w,b,T),h.append(v,A),f.append(h,y),C(0),n.append(r,a,m,f);let P=k=>{y.replaceChildren();let D=k?.notesSegments;if(D?.length){for(let L of pptx.notesSegmentsToSpans(D)){if(L.kind==="break"){y.append(t.createElement("br"));continue}let N=t.createElement("span");N.textContent=L.text,Object.assign(N.style,L.style),y.append(N);}return}let H=k?.notes?.trim();if(H){y.textContent=H;return}let F=t.createElement("em");F.className="pptxv-presenter-empty",F.textContent=o(pptx.PRESENTER_RAIL_LABEL_KEYS.noNotes),y.append(F);};return {root:n,syncClock:(k,D)=>{i.value.textContent=pptx.formatTime(new Date(k)),s.value.textContent=pptx.formatElapsed(D);},syncSlide:()=>{let k=e.getSlides(),D=e.getCurrent();d.textContent=`${String(D+1)} / ${String(k.length)}`,p.disabled=pptx.presenterPrevDisabled(D),u.disabled=pptx.presenterNextDisabled(),(0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(x),x.replaceChildren();let H=pptx.nextPresentedSlide(k,D,e.getActiveCustomShow?.(),e.getAuthoredRange?.());if(H){let F=e.previewScale();x.append(e.renderSlide(H,F)),Vt(x,e.canvas(),F);}else {x.style.removeProperty("width"),x.style.removeProperty("height");let F=t.createElement("em");F.className="pptxv-presenter-empty",F.textContent=o(pptx.PRESENTER_RAIL_LABEL_KEYS.endOfPresentation),x.append(F);}P(k[D]);}}}function ua(e){pptx.registerPptxWebControls();let{doc:t,t:o}=e,n=t.createElement("pptx-ui-presenter-console");n.className="pptxv-presenter-strip";let r={"timer-toggle":e.toggleTimer,"timer-reset":e.resetTimer,"all-slides":e.showAllSlides,"zoom-reset":e.resetZoom,captions:e.toggleCaptions,audience:e.toggleAudience,"swap-displays":e.swapDisplays,end:e.end};n.addEventListener("presenter-console-request",s=>{let a=e.getSnapshot(),l=pptx.presenterConsoleAction(s.detail.id,a);if(l)switch(l.kind){case "pointer":e.setPointerTool(l.tool);break;case "blackout":e.setBlackout(l.value==="none"?a.blackout:l.value);break;case "zoom":e.stepZoom(l.direction);break;default:r[l.kind]();}});let i=()=>{n.state={...pptx.presenterConsoleViewState(e.getSnapshot(),e.isAudienceOpen()),translate:o};};return i(),{root:n,sync:i}}function fa(e){let{doc:t,t:o}=e,n=t.createElement("div");n.className="pptxv-presenter",n.setAttribute("role","region"),n.setAttribute("aria-label",o("pptx.presenter.presenterView"));for(let[b,C]of Object.entries(pptx.presenterConsoleCssVars()))n.style.setProperty(b,C);let r=ua({...e,showAllSlides:()=>g()}),i=t.createElement("div");i.className="pptxv-presenter-body";let s=t.createElement("div");s.className="pptxv-presenter-main",s.dataset.pptxPresenterSlide="true";let a=t.createElement("div");a.className="pptxv-presenter-main-frame";let l=t.createElement("div");l.className="pptxv-presenter-badge",s.append(a,l),s.addEventListener("click",()=>{pptx.presenterPaneAdvancesOnClick(e.getSnapshot().pointer?.tool)&&e.move(1);});let p=ma({doc:t,t:o,getSlides:e.getSlides,getCurrent:e.getCurrent,renderSlide:e.renderSlide,previewScale:()=>pa(e.canvasSize(),pptx.PRESENTER_LAYOUT_METRICS.nextPreviewWidth),canvas:e.canvasSize,getActiveCustomShow:e.getActiveCustomShow,getAuthoredRange:e.getAuthoredRange,move:e.move});i.append(s,p.root);let d=t.createElement("div");d.className="pptxv-presenter-progress",d.setAttribute("role","progressbar"),d.setAttribute("aria-valuemin","0"),d.setAttribute("aria-valuemax","100"),d.setAttribute("aria-label",o(pptx.PRESENTER_RAIL_LABEL_KEYS.timerProgress));let u=t.createElement("div");u.className="pptxv-presenter-progress-fill",d.append(u),n.append(r.root,i,d),e.container.append(n);let m=null;function g(){m&&(0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(m),m?.remove(),m=ca({doc:t,t:o,slides:e.getSlides(),current:e.getCurrent(),renderSlide:e.renderSlide,tileScale:pa(e.canvasSize(),pptx.PRESENTER_LAYOUT_METRICS.navigatorTileWidth),canvas:e.canvasSize(),select:b=>{e.navigate(b),x();},close:()=>x()}),n.append(m);}function x(){m&&(0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(m),m?.remove(),m=null;}function f(){let b=e.getSlides(),C=e.getCurrent(),E=b[C];if((0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(a),a.replaceChildren(),E){let w=h();a.append(e.renderSlide(E,w)),Vt(a,e.canvasSize(),w);}else {a.style.removeProperty("width"),a.style.removeProperty("height");let w=t.createElement("div");w.className="pptxv-presenter-empty",w.textContent=o(pptx.PRESENTER_RAIL_LABEL_KEYS.noSlides),a.append(w);}l.textContent=o(pptx.PRESENTER_RAIL_LABEL_KEYS.slideLabel,{current:C+1,total:b.length}),p.syncSlide(),v();}function h(){let b=pptx.PRESENTER_LAYOUT_METRICS.mainPadding*2;return Hu(e.canvasSize(),Math.max(1,s.clientWidth-b),Math.max(1,s.clientHeight-b))}function v(){let b=e.getSnapshot().zoom,C=b?.scale??1;a.style.transform=`scale(${String(C)})`,a.style.transformOrigin=`${String((b?.originX??.5)*100)}% ${String((b?.originY??.5)*100)}%`;}function S(){let b=e.getElapsedMs();p.syncClock(Date.now(),b);let C=pptx.presenterTimerProgress(b);d.setAttribute("aria-valuenow",String(Math.round(C.percent))),d.title=o("pptx.presenter.timerTitle",{elapsed:pptx.formatElapsed(b),segment:C.segment+1}),u.style.width=`${String(C.percent)}%`;}f(),S(),r.sync();let y=setInterval(S,1e3);return {syncSlide:f,syncSnapshot:()=>{r.sync(),v();},showAllSlides:()=>g(),dispose:()=>{clearInterval(y),x(),(0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(n),n.remove();}}}function ba(e,t){e.querySelectorAll(".pptxv-presenter-effect").forEach(r=>r.remove());let o=r=>{let i=e.ownerDocument.createElement("div");return i.className=`pptxv-presenter-effect ${r}`,e.append(i),i};if(t.blackout!=="none"){let r=o("blank");r.setAttribute("data-pptx-blackout",""),Object.assign(r.style,{position:"absolute",inset:"0",zIndex:String(pptx.PRESENT_BLACKOUT_Z),background:t.blackout,pointerEvents:"none"});}if(t.pointer?.tool==="laser"){let r=o("laser");Object.assign(r.style,{position:"absolute",zIndex:"76",width:"20px",height:"20px",left:`${t.pointer.x*100}%`,top:`${t.pointer.y*100}%`,transform:"translate(-50%,-50%)",borderRadius:"50%",background:"#ef4444",boxShadow:"0 0 20px 8px #ef444488"});}let n=t.inkStrokes?.filter(r=>r.slideIndex===t.slideIndex);if(n?.length){let r=e.ownerDocument.createElementNS("http://www.w3.org/2000/svg","svg");r.classList.add("pptxv-presenter-effect","ink"),r.setAttribute("viewBox","0 0 1 1"),r.setAttribute("preserveAspectRatio","none"),Object.assign(r.style,{position:"absolute",zIndex:"76",inset:"0",width:"100%",height:"100%",pointerEvents:"none"});for(let i of n){let s=e.ownerDocument.createElementNS("http://www.w3.org/2000/svg","polyline");s.setAttribute("points",i.points.map(({x:a,y:l})=>`${a},${l}`).join(" ")),s.setAttribute("fill","none"),s.setAttribute("stroke",i.color),s.setAttribute("stroke-width",String(i.width)),s.setAttribute("vector-effect","non-scaling-stroke"),s.setAttribute("stroke-linecap","round"),s.setAttribute("stroke-linejoin","round"),i.tool==="highlighter"&&s.setAttribute("stroke-opacity",".4"),r.appendChild(s);}e.appendChild(r);}if(t.subtitlesVisible&&t.caption){let r=o("caption");r.textContent=t.caption,Object.assign(r.style,{position:"absolute",zIndex:"77",left:"10%",right:"10%",bottom:"32px",padding:"12px 24px",borderRadius:"8px",background:"#000c",color:"#fff",textAlign:"center",fontSize:"20px"});}}function Bu(e){return {getResolved:()=>e.getResolved(),buildContext:(o,n)=>{let r=e.store.get();return {region:o,viewer:e.viewer,mode:e.viewer.getMode(),canEdit:r.editable&&!r.protectedView&&!ho(r),activeSlideIndex:r.currentSlide,slideCount:r.slides.length,selectedElementIds:r.selectedElementIds,locale:e.getLocale(),close:n}},subscribe(o){let n,r=()=>{n??=e.getOptionsStore()?.subscribe(o);};r();let i=e.store.subscribe(()=>{r(),o();});return ()=>{i(),n?.();}}}}var ZO={sldImg:"pptx.master.notesMasterSlideImage",body:"pptx.master.notesMasterBody",hdr:"pptx.master.notesMasterHeader",ftr:"pptx.master.notesMasterFooter",dt:"pptx.master.notesMasterDate",sldNum:"pptx.master.notesMasterPageNumber"};function Nu(e,t,o,n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div",`pptxv-master-page ${t}`);return r.style.width=`${o.width}px`,r.style.height=`${o.height}px`,r.style.backgroundColor=n??"#ffffff",r}function _u(e,t,o,n,r){if(!o){let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-master-canvas-empty");return l.dataset.testid="notes-master-empty",l.textContent=t("pptx.master.noNotesMaster"),l}let i=Nu(e,"pptxv-notes-master-page",n,o.backgroundColor);i.dataset.testid="notes-master-page";let s=o.placeholders??[{type:"sldImg"},{type:"body"},{type:"hdr"},{type:"ftr"},{type:"dt"},{type:"sldNum"}],a=pptx.resolveNotesSchematicBodyFontSizePx(o.notesStyle,r);for(let l of s){let p=pptx.NOTES_MASTER_PLACEHOLDER_RECTS[l.type];if(!p)continue;let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div",`pptxv-notes-region is-${l.type}`);d.dataset.region=l.type,d.style.left=`${p.x*n.width}px`,d.style.top=`${p.y*n.height}px`,d.style.width=`${p.w*n.width}px`,d.style.height=`${p.h*n.height}px`,l.type==="body"&&(d.style.fontSize=`${a}px`),d.textContent=t(ZO[l.type]??l.type),i.appendChild(d);}return i}var QO=pptx.computeHandoutSlotLayout;function Gu(e,t,o,n,r){if(!o){let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-master-canvas-empty");return s.dataset.testid="handout-master-empty",s.textContent=t("pptx.master.noHandoutMaster"),s}let i=Nu(e,"pptxv-handout-master-page",n,o.backgroundColor);i.dataset.testid="handout-master-page";for(let[s,a]of QO(r).entries()){let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-handout-slot");l.dataset.testid="handout-slot",l.style.left=`${a.x*n.width}px`,l.style.top=`${a.y*n.height}px`,l.style.width=`${a.w*n.width}px`,l.style.height=`${a.h*n.height}px`,l.textContent=t("pptx.master.handoutSlideSlot",{number:s+1}),i.appendChild(l);}for(let[s,a]of [["is-top-left","pptx.master.notesMasterHeader"],["is-top-right","pptx.master.notesMasterDate"],["is-bottom-left","pptx.master.notesMasterFooter"],["is-bottom-right","pptx.master.notesMasterPageNumber"]]){let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div",`pptxv-handout-corner ${s}`);l.textContent=t(a),i.appendChild(l);}return i}function Uu(e,t,o,n,r={}){let i=n?{fitPadding:0,maxFitScale:null}:o,a=r.viewport===e&&r.client!==void 0&&r.clientWidth!==void 0?r.clientWidth:e.clientWidth,l=pptx.editorViewportFitFor(a);{let{horizontal:d,vertical:u}=pptx.resolveViewportFitOptions(i,l).fitPadding,m=`${u}px ${d}px`;(r.viewport!==e||r.padding!==m)&&(e.style.padding=m,r.viewport=e,r.padding=m,r.client=void 0);}r.client===void 0&&(r.client=pptx.measureViewportClientSize(e),r.clientWidth=a);let p=r.client;return pptx.calculateViewportFit({viewportWidth:p.width,viewportHeight:p.height,canvasWidth:Math.max(t.width,1),canvasHeight:Math.max(t.height,1),...i},l).scale}function dH(e){let t=Li(e);return t?pptx.masterViewCrudActions(Di(e),t):[]}function Bn(e){let{doc:t,store:o,registry:n}=e,r=lr(),i=null,s=null,a=w=>{i=w;},l=new Map,p=(w,T)=>{let A=`${w}:${T}`,P=l.get(A);return P||(P=pptx.createElementRenderFailures(),l.set(A,P)),P},d=(w,T,A=false,P=false,M=o.get().canvasSize)=>{let k=o.get(),D=pptx.visibleTemplateElements(w,k.templateElementsBySlideId[w.id]??[]),H=D.length?{...w,elements:[...D,...w.elements]}:w;return (0, chunkXCLRGHGD_cjs.a.renderSlideStage)({document:t,slide:H,linkedContent:e.getLinkedContentAllowed(),canvasSize:M,mediaDataUrls:k.mediaDataUrls,colorScheme:k.colorScheme,fontScheme:k.fontScheme,formatScheme:k.formatScheme,tableStyleMap:k.tableStyleMap,fieldContext:Sn(k,w),findHighlights:P&&!A?pptx.findTextHighlightsByElement(k.findMatches,k.findMatchIndex,k.currentSlide):void 0,registry:n,t:e.getTranslator(),scale:T,gridSpacingPx:pptx.computeGridSpacingPx(k.viewProperties?.gridSpacing,10),smartArt3D:e.getSmartArt3D(),surfaceChart3D:e.getSurfaceChart3D(),barChart3D:e.getBarChart3D(),lineChart3D:e.getLineChart3D(),areaChart3D:e.getAreaChart3D(),pieChart3D:e.getPieChart3D(),presenting:A,slides:k.slides,currentSlideIndex:k.currentSlide,onZoomClick:e.onZoomClick,onSmartArtNodeTextChange:P?e.onSmartArtNodeTextChange:void 0,onSmartArtNodeFillChange:P?e.onSmartArtNodeFillChange:void 0,onChartPointChange:P?e.onChartPointChange:void 0,onTableResizeColumns:P?e.onTableResizeColumns:void 0,onTableResizeRow:P?e.onTableResizeRow:void 0,chartPartSelection:k.chartPartSelection,onChartPartSelect:P?e.onChartPartSelect:void 0,selectedElementIds:P?new Set(k.selectedElementIds):void 0,interactive:P,exposeElementIds:pptx.stageKeepsElementIds({interactive:P,presenting:A}),templateEditing:k.editTemplateMode||k.masterViewTarget!==null,presentationStates:A?r.elementStates:void 0,captureContext:A?a:void 0,onElementRenderError:e.getElementRenderErrorHandler?.(),elementRenderFailures:p(A,P)})},u=w=>{i&&s&&(0, chunkXCLRGHGD_cjs.a.reRenderPresentationElements)(i,s,w);},m={},g=()=>{m.client=void 0;},x=w=>{let T=o.get(),A=e.getChrome().viewport;return Uu(A,w,e.getFitOptions?.()??{},T.presenting,m)},f=w=>{let T=o.get();return T.zoom!=="fit"&&!T.presenting?T.zoom:x(w)},h=()=>f(o.get().canvasSize),v=()=>x(o.get().canvasSize),S,y=()=>{let w=o.get();return w.zoom!=="fit"?w.zoom:w.presenting?S??v():v()},b=()=>{let w=o.get().canvasSize;return f(w)/x(w)*100},C=()=>{g();let w=e.getChrome(),T=o.get(),A=T.masterViewTarget,P=A?pptx.masterViewPseudoSlide({slideMasters:T.slideMasters},{tab:"slides",masterIndex:A.masterIndex,layoutIndex:A.layoutIndex}):T.slides[T.currentSlide],M=A&&T.masterViewTab!=="slides",k=M?T.masterViewTab==="notes"?T.notesCanvasSize??pptx.DEFAULT_MASTER_PAGE_SIZE:pptx.DEFAULT_MASTER_PAGE_SIZE:T.canvasSize,D=M||!!P;w.setEmpty(!D);let H=f(k);T.presenting||(S=x(T.canvasSize)),w.stageWrap.style.width=`${k.width*H}px`,w.stageWrap.style.height=`${k.height*H}px`;let F=D&&T.editable&&!T.presenting&&!T.loading?Array.from(w.stageWrap.children).find(O=>O.classList.contains("pptxv-editor-overlay")&&O.querySelector("[data-inline-editor]")):void 0,L=(0, chunkXCLRGHGD_cjs.a.collectThreeViews)(w.stageWrap),N=null;if(M){let O=T.masterViewTab==="notes"?T.notesMaster:T.handoutMaster;if(O?.elements?.length)N=d({id:O.path,rId:"",slideNumber:0,elements:O.elements,backgroundColor:O.backgroundColor,backgroundImage:O.backgroundImage},H,false,true,k),N.dataset.testid=T.masterViewTab==="notes"?"notes-master-page":"handout-master-page";else {let R={width:k.width*H,height:k.height*H};N=T.masterViewTab==="notes"?_u(t,e.getTranslator(),T.notesMaster,R,H):Gu(t,e.getTranslator(),T.handoutMaster,R,T.handoutSlidesPerPage);}}else P&&(N=(0, chunkXCLRGHGD_cjs.a.withReusableThreeViews)(L,()=>d(P,H,T.presenting,true,k)),T.editable&&!T.presenting&&dom.appendCommentMarkers(t,N,P.comments??[],k,e.getTranslator(),e.onCommentMarkerClick));if((0, chunkXCLRGHGD_cjs.a.disposePptxRenderStage)(w.stageWrap),F)for(let O of Array.from(w.stageWrap.childNodes))O!==F&&O.remove();else w.stageWrap.replaceChildren();N&&P&&w.stageWrap.insertBefore(N,F??null);let V=H/x(k)*100;w.ribbon?.update({current:T.currentSlide,total:T.slides.length,zoomPercent:V}),w.statusBar?.update({current:T.currentSlide,total:T.slides.length,zoomPercent:V}),w.presentationTouchControls.update(T.currentSlide,T.slides.length),w.mobileActionSheets?.setThumbnailRenderer((O,R)=>d(O,R),T.canvasSize.width,T.canvasSize.height),w.mobileActionSheets?.update(T.currentSlide,T.slides,P?.comments??[]),w.notes.update({slide:M?void 0:P,editable:T.editable,notesStyle:T.notesMaster?.notesStyle}),e.onStageRendered?.(),N?(s=N,r.syncStage({doc:t,stageWrap:w.stageWrap,stage:N,slide:P,slideIndex:T.currentSlide,presenting:T.presenting,showWithAnimation:T.presentationProperties.showWithAnimation,mediaDataUrls:T.mediaDataUrls,getLinkedContentAllowed:e.getLinkedContentAllowed,reRenderElements:u,seedCompleted:T.enteringBackward===true,canvasSize:T.canvasSize,themeColorMap:T.colorScheme?(0, chunkQWQOQXPP_cjs.a.buildThemeColorMap)(T.colorScheme):void 0,pixelateMosaicAnimation:e.getPixelateMosaicAnimation()})):(s=null,i=null,r.reset());},E=(w=true)=>{let T=o.get(),A=e.getChrome().thumbnails;T.masterViewTarget?(A?.setVisible(false),e.getChrome().masterSidebar.setVisible(true),e.getChrome().masterSidebar.render({tab:T.masterViewTab,masters:T.slideMasters,active:T.masterViewTarget,canvasSize:T.canvasSize,notesBackground:T.notesMaster?.backgroundColor,notesPlaceholders:T.notesMaster?.placeholders,notesMasterPresent:!!T.notesMaster,handoutBackground:T.handoutMaster?.backgroundColor,handoutPlaceholders:T.handoutMaster?.placeholders,handoutMasterPresent:!!T.handoutMaster,handoutSlidesPerPage:T.handoutSlidesPerPage,editable:T.editable,crudActions:dH(T),onCrudAction:e.onMasterCrudAction,renderStage:d,onSelect:(P,M)=>{o.set({masterViewTarget:{masterIndex:P,layoutIndex:M},selectedElementId:null,selectedElementIds:[]});},onTabChange:P=>{o.set({masterViewTab:P,selectedElementId:null,selectedElementIds:[]});},onCollapse:()=>{o.set({masterViewTarget:null,masterViewTab:"slides",editTemplateMode:false,selectedElementId:null,selectedElementIds:[]});},onHandoutSlidesPerPageChange:P=>{e.onHandoutSlidesPerPageChange(P);},onMasterBackgroundColorChange:e.onMasterBackgroundColorChange})):(e.getChrome().masterSidebar.setVisible(false),A?.setVisible(true),A?.render(T.slides,T.canvasSize,d,T.sections,T.editable?{toggle:e.onSectionToggle,rename:e.onSectionRename,delete:e.onSectionDelete,move:e.onSectionMove,addAfter:e.onSectionAddAfter}:void 0,{forceRepaint:w}));};return {renderAll(){let w=e.getChrome(),T=o.get();w.setLoading(T.loading,T.fontProgress),w.setError(T.error),w.setPresenting(T.presenting),E(),C(),w.thumbnails?.setActive(T.currentSlide),w.notes.setExpanded(T.notesExpanded),w.ribbon?.setNotesExpanded(T.notesExpanded),w.mobileActionSheets?.setNotesExpanded(T.notesExpanded),w.ribbon?.setTemplateEditing(T.editTemplateMode),w.ribbon?.setViewOptions(T);},renderStage:C,invalidateViewportSize:g,renderThumbnails:E,renderSlideNode:(w,T)=>d(w,T),effectiveScale:h,editingScale:y,fitScale:v,zoomPercent:b,presentationPlayback:r}}function Wu(e){let t=gn(e.doc,e.onCreateGuide),o=i=>{if(i.selectedElementIds.length!==1)return null;let s=$(i).find(a=>a.id===i.selectedElementIds[0]);return s?{x:s.x,y:s.y,width:s.width,height:s.height}:null},n=()=>{let i=e.getStageWrap();if(!i)return;t.mount(i);let s=e.store.get();t.update({visible:s.showRulers&&!s.presenting,canvasSize:s.canvasSize,scale:e.getScale(),unit:e.getUnit?.()??"inches",selection:o(s),draggable:s.editable&&!s.presenting});},r=e.store.subscribe(n);return {sync:n,destroy(){r(),t.destroy();}}}var vH={active:true,toggleAvailable:true};function So(e){let{store:t}=e,o=()=>e.getActivation?.()??vH,n=false,r=0,i=()=>e.getDocument?.()??{filePath:e.filePath,fileName:e.fileName},s=pptx.createAutosaveController({getActivation:o,getFilePath:()=>i().filePath,getIntervalMs:e.getIntervalMs,serialize:async m=>{let g=e.getHandler();return g?pptx.saveDeckWithPassword(g,[...pptx.applyInlineTextDraft(t.get().slides,m)],void 0,pptx.recoverySnapshotIntent(e.getSaveIntent?.())):null},...e.getStorage?{getStorage:e.getStorage}:{},isHeld:()=>t.get().deckStyleHeld,...e.onSaved?{onSaved:e.onSaved}:{},writeSnapshot:pptx.saveAutosaveSnapshot}),a=pptx.autosaveStatusKind(s.getSnapshot().status),l=s.subscribe(()=>{let m=pptx.autosaveStatusKind(s.getSnapshot().status);m!==a&&(a=m,e.onStatus?.(m));}),p=pptx.createAutosaveRecoveryController({...e.getStorage?{getStorage:e.getStorage}:{},load:m=>e.loadFile?.(m),onOffered:m=>{e.onRecovery?.(m);let g=p.getSnapshot().prompt;g&&e.onRecoveryOffer?.({prompt:g,record:m});},probe:pptx.probeAutosaveRecovery,discardRecord:pptx.discardAutosaveRecovery}),d=m=>{p.check({loadKey:r,filePath:i().filePath,fileName:i().fileName,loading:m.loading,error:m.error,slideCount:m.slides.length,autosaveAllowed:e.isRecoveryAllowed?.()??true});},u=t.subscribe((m,g)=>{s.refresh(),m.loading&&!g.loading&&(r+=1),!m.deckStyleHeld&&!g.deckStyleHeld&&s.observe(m.dirty,[m.slides]),!m.dirty&&g.dirty&&s.getSnapshot().status.state!=="saving"&&s.markClean({saved:true}),d(m);});return s.observe(t.get().dirty,[t.get().slides]),d(t.get()),{saveNow:()=>s.getSnapshot().dirty&&o().active?s.saveNow():Promise.resolve(),noteInlineDraft:m=>s.noteInlineDraft(m),getStatus:()=>a,refresh:()=>s.refresh(),isEnabled:()=>o().active,getRecovery:()=>p,destroy(){n||(n=true,u(),l(),s.destroy(),p.destroy());}}}function ha(e,t,o,n){return new Promise(r=>{let i=false,s=false,a=t(o.titleKey),l=e.createElement("div");l.className="pptxv-parity-backdrop pptxv-autosave-recovery";let p=e.createElement("section");p.className="pptxv-parity-dialog",p.setAttribute("role","dialog"),p.setAttribute("aria-modal","true"),p.setAttribute("aria-label",a),p.setAttribute("data-pptx-autosave-recovery","true");let d=e.createElement("header");d.className="pptxv-parity-header";let u=e.createElement("h2");u.textContent=a,d.append(u);let m=e.createElement("div");m.className="pptxv-parity-body";let g=e.createElement("p");g.className="pptxv-autosave-recovery-message",g.textContent=t(o.messageKey,o.messageParams);let x=e.createElement("p");x.className="pptxv-autosave-recovery-age",x.textContent=t("pptx.autosave.recovery.savedLabel",{when:t(o.ageKey,o.ageParams)}),m.append(g,x);let f=e.createElement("footer");f.className="pptxv-parity-footer";let h=C=>[{id:"discard",label:t(o.discardKey),disabled:C},{id:"restore",label:t(o.restoreKey),variant:"primary",disabled:C}],v=C=>{s||(s=true,e.removeEventListener("keydown",S),l.remove(),r(C));},S=C=>{C.key==="Escape"&&!i&&v("dismiss");},y=()=>{i||(i=true,p.setAttribute("aria-busy","true"),b.state={actions:h(true)},(async()=>{try{await n?.(),v("discard");}catch{i=false,p.removeAttribute("aria-busy"),b.state={actions:h(false)};}})());},b=fe(e,f,h(false),C=>{C==="restore"?i||v("restore"):y();});e.addEventListener("keydown",S),p.append(d,m,f),l.append(p),e.body.append(l),queueMicrotask(()=>b.focusAction("restore"));})}function va(e){let t=e.hostAutosave??true,o,n=()=>pptx.resolveAutosaveActivation({hostAutosave:e.hostAutosave,userEnabled:t,canEdit:e.store.get().editable,filePath:e.getDocument?.().filePath??e.filePath}),r=null,i=false,s=async d=>{i=true;let u=p.getRecovery();try{await ha(e.doc,e.getTranslator(),d.prompt,()=>pptx.discardAutosaveRecovery(d.record,e.getStorage?.()))==="restore"?await u.restore():u.dismiss();}finally{i=false;}},a=()=>{let d=r;!d||i||!pptx.shouldShowAutosaveRecoveryPrompt({prompt:d.prompt,presenting:e.store.get().presenting})||(r=null,s(d).catch(()=>{}));},l=e.store.subscribe((d,u)=>{u.presenting&&!d.presenting&&a();}),p=So({store:e.store,getHandler:e.getHandler,filePath:e.filePath,fileName:e.fileName,...e.getDocument?{getDocument:e.getDocument}:{},...e.getStorage?{getStorage:e.getStorage}:{},getIntervalMs:()=>pptx.resolveAutosaveIntervalMs({hostIntervalMs:e.hostIntervalMs,optionsIntervalSeconds:o}),getSaveIntent:e.getSaveIntent,onStatus:e.onStatus,...e.onSaved?{onSaved:e.onSaved}:{},getActivation:n,isRecoveryAllowed:()=>e.hostAutosave!==false,onRecovery:e.onRecovery,loadFile:d=>e.loadFile(d),onRecoveryOffer:d=>{r=d,a();}});return {saveNow:()=>p.saveNow(),noteInlineDraft:d=>p.noteInlineDraft(d),isEnabled:()=>p.isEnabled(),isPreferred:()=>n().toggleAvailable&&t,getActivation:n,setEnabled(d){return !n().toggleAvailable||t===d?false:(t=d,p.refresh(),true)},setOptionsIntervalMs(d){o=typeof d=="number"&&Number.isFinite(d)?d/1e3:void 0;},destroy:()=>{l(),p.destroy();}}}var EH="Presenter";function $u(e,t){return {...e,userName:t?.trim()||EH,role:"owner"}}var Qu=0;function Ju(e,t){Qu+=1,t.id=`pptxv-modal-field-${Qu}`,e.setAttribute("for",t.id);}function ut(e,t,o,n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-modal-field"),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-modal-label");i.textContent=t,r.appendChild(i);let s=e.createElement("input");return s.type="text",s.className="pptxv-modal-input",s.placeholder=o,s.addEventListener("input",()=>n(s.value)),Ju(i,s),r.appendChild(s),{el:r,input:s}}function zn(e,t,o,n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-modal-field"),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-modal-label");i.textContent=o,r.appendChild(i);let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-modal-link-row");r.appendChild(s);let a=e.createElement("input");a.type="text",a.className="pptxv-modal-input",a.readOnly=true,a.addEventListener("focus",()=>a.select()),Ju(i,a),s.appendChild(a);let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-modal-btn");return l.type="button",l.textContent=t("pptx.broadcast.copyLinkBtn"),l.addEventListener("click",n),s.appendChild(l),{el:r,input:a,setValue(p){a.value=p;},setCopied(p){l.textContent=t(p?"pptx.share.copied":"pptx.broadcast.copyLinkBtn");}}}function Nn(e,t,o){let n=false,r,i=null,s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-modal-backdrop");s.hidden=true,s.addEventListener("pointerdown",v=>{v.target===s&&o.onClose();});let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-modal-panel");a.tabIndex=-1,a.setAttribute("role","dialog"),a.setAttribute("aria-modal","true"),a.addEventListener("pointerdown",v=>v.stopPropagation()),s.appendChild(a);let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-modal-header");a.appendChild(l);let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h2","pptxv-modal-title");l.appendChild(p);let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-modal-close");d.type="button",d.textContent="\xD7",d.setAttribute("aria-label",t("pptx.settings.close")),d.addEventListener("click",()=>o.onClose()),l.appendChild(d);let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-modal-body");a.appendChild(u);let m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-modal-footer");a.appendChild(m);function g(v){p.textContent=v,a.setAttribute("aria-label",v);}g(o.title);let x=()=>{let v=o.region?.regions(),S=o.region?.id;i=v&&S&&v.mount(S,a,{close:o.onClose})||null,u.hidden=m.hidden=i!==null;},f=()=>{i?.destroy(),i=null,u.hidden=m.hidden=false;};function h(){let v=o.themeHost?.(),S=v?.ownerDocument.defaultView;if(!v||!S)return;let y=S.getComputedStyle(v);for(let b of Object.keys(pptx.defaultCssVars())){let C=y.getPropertyValue(b).trim();C&&s.style.setProperty(b,C);}}return {el:s,bodyEl:u,footerEl:m,setTitle(v){g(v);},setOpen(v){v!==n&&(n=v,s.hidden=!v,v?(h(),x(),r=pptx.activateModalFocus(a,{onEscape:o.onClose})):(r?.(),r=void 0,f()));},destroy(){f(),r?.(),s.remove();}}}var AH=2e3;function ex(e,t,o,n,r){let i=pptx.seedBroadcastFields(),s=false,a=null,l=Nn(e,t,{title:t("pptx.broadcast.startTitle"),onClose:()=>l.setOpen(false),themeHost:n,...r&&{region:{regions:r,id:"dialog.broadcast"}}});e.body.appendChild(l.el);let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-modal-section"),d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-modal-desc");d.textContent=t("pptx.broadcast.idleDesc"),p.appendChild(d);let u=ut(e,t("pptx.broadcast.roomId"),t("pptx.broadcast.roomIdPlaceholder"),T=>{i={...i,roomId:T},w();});p.appendChild(u.el);let m=ut(e,t("pptx.broadcast.serverUrl"),t("pptx.broadcast.serverUrlPlaceholder"),T=>{i={...i,serverUrl:T},w();}),g=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-modal-hint");g.textContent=t("pptx.broadcast.p2pHint"),m.el.appendChild(g),p.appendChild(m.el);let x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-modal-section"),f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-modal-desc");f.textContent=t("pptx.broadcast.liveDesc"),x.appendChild(f);let h=zn(e,t,t("pptx.broadcast.viewerLink"),()=>{E();});x.appendChild(h.el);let v=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-modal-hint");v.textContent=t("pptx.broadcast.viewerHint"),x.appendChild(v);let S=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-modal-hint");S.textContent=t("pptx.broadcast.p2pServerValue"),x.appendChild(S);let y=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-modal-danger-btn");y.type="button",y.textContent=t("pptx.broadcast.stopBroadcast"),y.addEventListener("click",()=>o.onStop()),x.appendChild(y),l.bodyEl.append(p,x);let b=()=>[{id:"close",label:t("pptx.common.close")},...s?[]:[{id:"start",label:t("pptx.broadcast.startBroadcast"),variant:"primary",disabled:!pptx.canStartBroadcast(i)}]],C=fe(e,l.footerEl,b(),T=>{if(T==="close"){l.setOpen(false);return}let A=pptx.buildBroadcastConfig(i);A&&o.onStart(A);});async function E(){pptx.canUseClipboard(typeof navigator>"u"?void 0:navigator)&&(await navigator.clipboard.writeText(h.input.value),h.setCopied(true),a!==null&&clearTimeout(a),a=setTimeout(()=>h.setCopied(false),AH));}function w(){l.setTitle(t(s?"pptx.broadcast.broadcastingTitle":"pptx.broadcast.startTitle")),p.hidden=s,x.hidden=!s,C.state={actions:b()},g.hidden=pptx.resolveTransportForServerUrl(i.serverUrl)!=="webrtc",u.input.value=i.roomId,m.input.value=i.serverUrl;}return w(),{el:l.el,open(T,A,P){s=A,s||(i=pptx.seedBroadcastFields(T)),h.setValue(P),h.setCopied(false),w(),l.setOpen(true);},close(){l.setOpen(false);},setActive(T,A){s=T,h.setValue(A),w();},destroy(){a!==null&&clearTimeout(a),l.destroy();}}}var IH="M0 0 L0 16 L4.5 12.5 L8 20 L10.5 19 L7 11.5 L12 11 Z";function zt(e){let t=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-collab-cursors");t.setAttribute("aria-hidden","true"),t.dataset.exportIgnore="true";let o=new Map;function n(r){let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-collab-cursor");i.dataset.clientId=String(r),i.dataset.pptxRemoteCursor=String(r);let s=(0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"svg",{width:20,height:22,viewBox:"0 0 20 22",focusable:"false"});s.setAttribute("class","pptxv-collab-pointer");let a=(0, chunkXCLRGHGD_cjs.a.createSvgEl)(e,"path",{d:IH,stroke:"#ffffff","stroke-width":1});s.appendChild(a),i.appendChild(s);let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-collab-label");return i.appendChild(l),t.appendChild(i),{root:i,path:a,label:l}}return {el:t,update(r,i){let s=new Set;for(let a of r){s.add(a.clientId);let l=o.get(a.clientId);l||(l=n(a.clientId),o.set(a.clientId,l)),l.root.style.transform=`translate(${a.x*i}px, ${a.y*i}px)`,(0, chunkXCLRGHGD_cjs.a.setSvgAttrs)(l.path,{fill:a.color}),l.label.textContent=pptx.formatCursorLabel(a.userName),l.label.style.backgroundColor=a.color;}for(let[a,l]of o)s.has(a)||(l.root.remove(),o.delete(a));},destroy(){t.remove();}}}var tx={connected:"pptx.collaboration.status.connected",connecting:"pptx.collaboration.status.connecting",disconnected:"pptx.collaboration.status.disconnected",error:"pptx.collaboration.status.error"};function ox(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-collab-status");n.hidden=true,n.setAttribute("role","status"),n.setAttribute("data-testid","collaboration-status");let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-collab-status-dot");n.appendChild(r);let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-collab-status-text");n.appendChild(i);let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-collab-status-retry");return s.type="button",s.textContent=t("pptx.collaboration.retry"),s.hidden=true,s.addEventListener("click",o),n.appendChild(s),{el:n,update(a,l,p=null){n.hidden=a==="disconnected",r.className=`pptxv-collab-status-dot is-${a}`,i.textContent=a==="connected"?l===1?t("pptx.collaboration.onePersonHere"):t("pptx.collaboration.peopleHere",{count:l}):t(tx[a]),s.hidden=a!=="error";let d=pptx.collaborationFailureMessageKey(a,p);d?n.title=t(d):n.removeAttribute("title"),n.setAttribute("aria-label",t("pptx.collaboration.statusAriaLabel",{status:t(tx[a]),count:l}));},destroy(){n.remove();}}}var MH=2;function DH(e){let t=e.trim().split(/\s+/u);return t.length>=2&&t[0]&&t[t.length-1]?(t[0][0]+t[t.length-1][0]).toUpperCase():e.slice(0,MH).toUpperCase()||"?"}function nx(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-follow-bar");n.dataset.exportIgnore="true",n.hidden=true;let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-follow-status");n.appendChild(r);let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"ul","pptxv-follow-list");n.appendChild(i);let s=new Map;function a(p){if(r.replaceChildren(),!p){r.textContent=t("pptx.followMode.followCollaborator");return}r.append(`${t("pptx.followMode.following")} `);let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"strong");d.textContent=p.userName,r.appendChild(d),r.append(" ");let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-follow-stop");u.type="button",u.textContent=t("pptx.followMode.stop"),u.title=t("pptx.followMode.stopFollowing"),u.addEventListener("click",()=>o.onFollow(null)),r.appendChild(u);}function l(p){let d=s.get(p.clientId);if(d)return d;let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-follow-peer");u.type="button",u.appendChild((0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-follow-avatar")),u.appendChild((0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-follow-name"));let m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"li");return m.appendChild(u),i.appendChild(m),s.set(p.clientId,u),u}return {el:n,update(p,d){if(n.hidden=p.length===0,n.hidden)return;let u=p.find(g=>g.clientId===d)??null;a(u);let m=new Set;for(let g of p){m.add(g.clientId);let x=l(g),f=x.firstElementChild,h=x.lastElementChild;f.textContent=DH(g.userName),f.style.backgroundColor=g.userColor,h.textContent=g.userName;let v=g.clientId===d;x.classList.toggle("is-following",v),x.setAttribute("aria-pressed",String(v)),x.title=v?t("pptx.followMode.stopFollowingUser",{name:g.userName}):t("pptx.followMode.followUser",{name:g.userName}),x.onclick=()=>o.onFollow(v?null:g.clientId);}for(let[g,x]of s)m.has(g)||(x.closest("li")?.remove(),s.delete(g));},destroy(){n.remove();}}}var OH=20;function _n(e){let t=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-remote-selections");t.setAttribute("aria-hidden","true"),t.dataset.exportIgnore="true";let o=new Map;function n(r){let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-remote-selection");i.dataset.selectionKey=r;let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-remote-selection-label");return i.appendChild(s),t.appendChild(i),{root:i,label:s}}return {el:t,update(r,i,s,a){let l=new Map;for(let d of i)l.set(d.id,d);let p=new Set;for(let d of r){if(d.activeSlideIndex!==s||!d.selectedElementId)continue;let u=l.get(d.selectedElementId);if(!u)continue;let m=`${d.clientId}-${u.id}`;p.add(m);let g=o.get(m);g||(g=n(m),o.set(m,g)),g.root.dataset.pptxRemoteSelection=u.id,g.root.style.transform=`translate(${u.x*a}px, ${u.y*a}px)`,g.root.style.width=`${u.width*a}px`,g.root.style.height=`${u.height*a}px`,g.root.style.borderColor=d.userColor,g.label.textContent=pptx.formatCursorLabel(d.userName,OH),g.label.style.backgroundColor=d.userColor;}for(let[d,u]of o)p.has(d)||(u.root.remove(),o.delete(d));},destroy(){t.remove();}}}function px(e,t,o,n,r,i){let s=pptx.seedShareFields(),a=false,l="create",p="",d={status:"disconnected",connectedCount:0,config:null,remoteUsers:[]},u=false,m,g=Nn(e,t,{title:t("pptx.toolbar.share"),onClose:()=>g.setOpen(false),themeHost:n,...i&&{region:{regions:i,id:"dialog.share"}}});e.body.appendChild(g.el);let x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-modal-section"),f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-modal-desc");f.textContent=t("pptx.share.formDescription");let h=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-share-tabs");h.setAttribute("role","tablist");let v=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");v.type="button",v.textContent=t("pptx.share.createSession");let S=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");S.type="button",S.textContent=t("pptx.share.joinSession"),h.append(v,S);let y=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-share-error");y.setAttribute("role","alert"),y.setAttribute("data-testid","collaboration-failure"),y.hidden=true,x.append(h,f,y);let b=ut(e,t("pptx.share.invitationLabel"),t("pptx.share.invitationPlaceholder"),K=>{p=K,Q();});x.appendChild(b.el);let C=ut(e,t("pptx.share.roomId"),t("pptx.share.roomIdPlaceholder"),K=>{s={...s,roomId:K},Q();});x.appendChild(C.el);let E=ut(e,t("pptx.share.yourName"),t("pptx.share.yourNamePlaceholder"),K=>{s={...s,userName:K},Q();});x.appendChild(E.el);let w=ut(e,t("pptx.share.serverUrl"),t("pptx.share.serverPlaceholder"),K=>{s={...s,serverUrl:K},Q();}),T=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-modal-hint");T.textContent=t("pptx.share.p2pHint"),w.el.appendChild(T),x.appendChild(w.el);let A=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-modal-section"),P=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-share-status-row"),M=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-collab-status-dot");P.appendChild(M);let k=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-share-status-text");P.appendChild(k);let D=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-share-count");P.appendChild(D),A.appendChild(P);let H=zn(e,t,t("pptx.share.shareLink"),()=>{H.input.value&&e.defaultView?.navigator.clipboard.writeText(H.input.value).then(()=>{u=true,H.setCopied(true),clearTimeout(m),m=setTimeout(()=>{u=false,H.setCopied(false);},2e3);});});A.appendChild(H.el);let F=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-modal-hint");F.textContent=t("pptx.share.shareHint"),A.appendChild(F);let L=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-share-details"),N=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");L.appendChild(N);let V=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");L.appendChild(V),A.appendChild(L);let O=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-modal-hint");O.textContent=t("pptx.share.p2pServerValue"),A.appendChild(O);let R=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-modal-field"),I=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-modal-label");I.textContent=t("pptx.share.connectedUsers"),R.appendChild(I);let B=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-share-users-list");R.appendChild(B),A.appendChild(R);let _=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-modal-danger-btn");_.type="button",_.textContent=t("pptx.share.stopSharing"),_.addEventListener("click",()=>o.onStop()),A.appendChild(_),g.bodyEl.append(x,A);let U=()=>[{id:"cancel",label:t(a?"pptx.share.close":"pptx.share.cancel")},...a?[]:[{id:"start",label:t(l==="join"?"pptx.share.joinSession":"pptx.share.startSharing"),variant:"primary",disabled:l==="join"?!pptx.canJoinShare({invitation:p,userName:s.userName,serverUrl:s.serverUrl}):!pptx.canStartShare(s)}]],W=fe(e,g.footerEl,U(),K=>{if(K==="cancel"){g.setOpen(false);return}let j=l==="join"?pptx.buildJoinConfig({invitation:p,userName:s.userName,serverUrl:s.serverUrl}):pptx.buildShareConfig(s);j&&o.onStart(j);});function Z(){let K=d.config,j=pptx.shareFormFailureKey({mode:l,invitation:p},pptx.collaborationFailureMessageKey(d.status,d.failure??null));y.hidden=!j,y.textContent=j?t(j):"";let de=pptx.resolveTransportForServerUrl(K?.serverUrl??"")==="webrtc";M.className=`pptxv-collab-status-dot is-${d.status}`,k.textContent=d.status,D.textContent=t("pptx.collaboration.userCount",{count:d.connectedCount});let Se=K?pptx.buildCollaborationShareUrl(K,e.defaultView?{origin:e.defaultView.location.origin,pathname:e.defaultView.location.pathname}:void 0):"";H.el.hidden=!Se,F.hidden=!Se,H.setValue(Se),H.setCopied(u),L.hidden=!K,K&&(N.replaceChildren(`${t("pptx.share.room")} `,Object.assign(e.createElement("code"),{textContent:K.roomId})),V.replaceChildren(`${t("pptx.share.server")} `,Object.assign(e.createElement("code"),{textContent:de?t("pptx.share.p2pServerValue"):K.serverUrl}))),O.hidden=!!K||!de;let G=K?pptx.buildActiveSessionUsers({localUserName:K.userName,localUserInitials:r?.(),localUserColor:K.userColor,remoteUsers:d.remoteUsers}):[];R.hidden=G.length===0,B.replaceChildren(...G.map(X=>{let me=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-share-user"),ee=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-share-user-avatar");if(ee.style.backgroundColor=X.color,X.avatarUrl){let se=e.createElement("img");se.src=X.avatarUrl,se.alt="",ee.appendChild(se);}else ee.textContent=X.initials;me.appendChild(ee);let ce=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-share-user-name");ce.textContent=X.name,me.appendChild(ce);let pe=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-share-user-tag");return pe.textContent=X.isLocal?t("pptx.share.you"):t("pptx.notes.slideN",{n:X.slideNumber??1}),me.appendChild(pe),me}));}function Q(){g.setTitle(t(a?"pptx.share.collaborationActive":"pptx.toolbar.share")),x.hidden=a,A.hidden=!a,W.state={actions:U()},v.setAttribute("aria-selected",String(l==="create")),S.setAttribute("aria-selected",String(l==="join")),f.textContent=t(l==="join"?"pptx.share.joinDescription":"pptx.share.formDescription"),b.el.hidden=l!=="join",C.el.hidden=l==="join",T.hidden=pptx.resolveTransportForServerUrl(s.serverUrl)!=="webrtc",C.input.value=s.roomId,E.input.value=s.userName,w.input.value=s.serverUrl,b.input.value=p,Z();}return v.addEventListener("click",()=>{l="create",Q();}),S.addEventListener("click",()=>{l="join",Q();}),Q(),{el:g.el,open(K,j){a=j,a||(s=pptx.seedShareFields(K),p=""),Q(),g.setOpen(true);},close(){g.setOpen(false);},setActive(K){a=K,Q();},updateSession(K){d=K,Z();},destroy(){clearTimeout(m),g.destroy();}}}function dx(e){let{doc:t}=e,o=e.getTranslator(),n=e.getChrome(),r=null;function i(){if(!r)return "";let P=t.defaultView?.location;return pptx.buildBroadcastViewerUrl(r,P?{origin:P.origin,pathname:P.pathname}:void 0)}let s=()=>e.getChrome().root,a=px(t,o,{onStart:P=>{e.onStarted?.(P),e.startCollaboration(P).then(()=>a.setActive(e.getStatus()!=="error"));},onStop:()=>{e.stopCollaboration(),e.onStopped?.(),a.setActive(false),a.close();}},s,e.getUserInitials,e.getRegions),l=ex(t,o,{onStart:P=>{r=P;let M=$u(P,e.getAuthorName?.()??e.shareDefaults?.userName);e.onStarted?.(M),e.startCollaboration(M).then(()=>l.setActive(true,i()));},onStop:()=>{e.stopCollaboration(),e.onStopped?.(),r=null,l.setActive(false,""),l.close();}},s,e.getRegions),p=ox(t,o,()=>{let P=e.getConfig();P&&e.startCollaboration(P);}),d=null,u=null,m=()=>{let P=e.getStatus();a.open(e.shareDefaults,P!=="disconnected"&&P!=="error");},g=()=>{l.open({...r?{roomId:r.roomId}:{},serverUrl:r?.serverUrl??""},e.getStatus()!=="disconnected",i());},x=!pptx.isActionHidden("share",e.hiddenActions),f=n.ribbon?.el.querySelector(".pptxv-ribbon-primary")??null,h=n.ribbon?.el.querySelector("pptx-ui-ribbon-actions")??null;f&&(x&&h?(h.noShare=false,h.addEventListener("share-request",m)):x&&(d=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"button","pptxv-btn"),d.type="button",d.title=o("pptx.toolbar.share"),d.setAttribute("aria-label",o("pptx.toolbar.share")),d.appendChild(chunkLRW2J5GY_cjs.a(t,"share")),d.addEventListener("click",m),f.appendChild(d)),e.showCollaborationStatus!==false&&f.appendChild(p.el));let v=n.mobileToolbar?.collaborationHost??null;v&&x&&(u=(0, chunkXCLRGHGD_cjs.a.createEl)(t,"button","pptxv-mobile-toolbar-btn pptxv-mobile-share"),u.type="button",u.title=o("pptx.toolbar.share"),u.setAttribute("aria-label",o("pptx.toolbar.share")),u.appendChild(chunkLRW2J5GY_cjs.a(t,"share")),u.addEventListener("click",m),v.appendChild(u));let S=zt(t),y=_n(t),b=nx(t,o,{onFollow:P=>e.followUser(P)});function C(){let P=e.getChrome(),M=P.stageWrap;y.el.parentElement!==M&&M.appendChild(y.el),S.el.parentElement!==M&&M.appendChild(S.el),b.el.parentElement!==P.root&&P.root.appendChild(b.el);}function E(P){return e.getStatus()==="disconnected"?0:P.remotePresences.length+1}function w(P){return {status:e.getStatus(),failure:e.getFailure(),connectedCount:E(P),config:e.getConfig(),remoteUsers:P.remotePresences}}function T(P){if(C(),S.update(P.cursors,e.getScale()),y.update(P.remotePresences,P.slides[P.currentSlide]?.elements??[],P.currentSlide,e.getScale()),b.update(P.remotePresences,P.followedClientId),p.update(e.getStatus(),E(P),e.getFailure()),a.updateSession(w(P)),h&&x){let M=pptx.buildTabRowActionsState({translate:o,showComments:true,commentsOpen:false,showShare:x,isCollaborating:e.getStatus()==="connected",collaboratorCount:E(P)});h.sharePressed=M.sharePressed,h.shareTitle=M.shareTitle;}}T(e.store.get());let A=e.store.subscribe((P,M)=>{(P.cursors!==M.cursors||P.remotePresences!==M.remotePresences||P.followedClientId!==M.followedClientId||P.currentSlide!==M.currentSlide||P.slides!==M.slides||P.zoom!==M.zoom)&&T(P);});return {onStatusChange(P){T(e.store.get()),(P==="disconnected"||P==="error")&&(a.setActive(false),l.setActive(false,""));},openShare:m,openBroadcast:g,destroy(){A(),d?.remove(),u?.remove(),h&&(h.removeEventListener("share-request",m),h.noShare=true),p.destroy(),S.destroy(),y.destroy(),b.destroy(),a.destroy(),l.destroy();}}}function cx(e){let t=false,o=null;return {isReadOnly:()=>t,setReadOnly(n){n!==t&&(t=n,e.onReadOnlyChange?e.onReadOnlyChange(n):n?(o=e.store.get().editable,e.setEditable(false)):o!==null&&(e.setEditable(o),o=null));}}}function mx(e,t,o){let n=pptx.observeExternalCollaborationReadiness(e,{gate:o.gate,factories:o.factories,livePatcher:o.livePatcher,role:t.role,sessionIntent:t.sessionIntent,adoptSlides:o.adoptSlides,onRoomReplacedDeck:o.onRoomReplacedDeck,onStatus:o.setStatus,onReadOnlyChange:o.setReadOnly,onSuspend:o.cancelWriteBack,onReady:({seedEmptyRoom:r})=>{r&&o.resetBaseline(),o.flushLocal();}});return {contentLoaded(r){!n.handleLoad(r)&&n.canWrite()&&o.flushLocal();},dispose:n}}var Nt={loadYjs:()=>import('yjs'),loadWebsocket:()=>import('y-websocket'),loadWebrtc:()=>import('y-webrtc')};var KH=1e5;function ux(e){return e!==void 0&&e>0?e:KH}function xx(e,t,o,n){let r=pptx.createPresencePublisher(t,o),i=t.clientID??-1,s=0,a=pptx.createPresenceProjector();function l(){let{width:d,height:u}=n(),{list:m,cursors:g,changed:x}=a.project(t.getStates(),i,ux(d),ux(u),s);if(!x)return;let f=e.get().followedClientId;e.set({remotePresences:m,cursors:g,followedClientId:f!==null&&!m.some(h=>h.clientId===f)?null:f});}t.on("change",l),t.on("update",l);let p=setInterval(()=>r.flush(),pptx.PRESENCE_HEARTBEAT_MS);return l(),{setCursor(d,u,m=s){s=m,r.update({cursorX:d,cursorY:u,activeSlideIndex:m});},setSelection(d,u=s){s=u,r.update({selectedElementId:d,activeSlideIndex:u});},setActiveSlide(d){s=Math.max(0,Math.floor(d)),r.update({activeSlideIndex:s}),l();},followUser(d){e.set({followedClientId:d});},destroy(){clearInterval(p),t.off?.("change",l),t.off?.("update",l),r.dispose(),e.set({remotePresences:[],cursors:[],followedClientId:null});}}}function Ca(e,t,o){return pptx.createCollabProvider(e,t,o,Nt)}function gx(e,t){return pptx.openCollaborationYSession(e,t,{...Nt,createProvider:(o,n,r)=>Ca(o,n,r)})}function fx(e,t){let o="",n=false;function r(l,p,d,u){if(!l||!p||n||u)return  false;let m=e.get().slides,g=JSON.stringify(m);return g===o?false:(o=g,pptx.reconcileSlidesInYDoc(m,l,p),d&&t(d),true)}function i(l,p,d=false){if(!l)return  false;let u=pptx.readSlidesFromYDoc(l);return u.length===0&&!d?false:(s(u,p),true)}function s(l,p){o=JSON.stringify(l),n=true;try{e.set({slides:l,currentSlide:qe(e.get().currentSlide,l.length)});}finally{n=false;}t(p);}function a(){o="",n=false;}return {flushLocalSlides:r,applyRemoteSlides:i,adoptSlides:s,isApplyingRemote:()=>n,reset:a}}function bx(e,t){let o={active:false,config:null,status:"disconnected",synced:false,clientId:null},n=()=>pptx.buildCollaborationState({active:o.active,roomId:o.config?.roomId,status:o.status,synced:o.synced,clientId:o.clientId,userName:o.config?.userName,userColor:o.config?.userColor,remoteUsers:e.get().remotePresences,writeBack:pptx.writeBackReport(o.config,o.writeBack)}),r=pptx.createCollaborationStateReporter(a=>t?.(a)),i=()=>r.update(n()),s=e.subscribe((a,l)=>{a.remotePresences!==l.remotePresences&&i();});return {patch(a){Object.assign(o,a),i();},get:n,dispose:s}}function hx(e){return pptx.createWriteBackScheduler({getYDoc:e.getYDoc,...e.onWriteBackStatus?{onWriteBackStatus:e.onWriteBackStatus}:{},serialize:()=>{let t=e.getYDoc(),o=e.getHandler();return !t||!o?null:pptx.settleThemeWrites(o).then(()=>o.save(pptx.readSlidesFromYDoc(t),e.getSaveOptions?.()))}})}function xt(e){let{store:t}=e,o="disconnected",n=false,r=null,i=null,s=null,a=null,l=cx(e),p=null,d=null,u=null,m=false,g=null,x=pptx.createCollaborationLivePatcher(),f=bx(t,e.onStateChange),h=pptx.createRoomJoinTracker();function v(){t.set({deckLoad:t.get().deckLoad+1});}function S(F,L){return E.applyRemoteSlides(F,L)?(h.adopted()&&v(),true):false}function y(){let F=e.getHistory?.(),L=F!==void 0&&pptx.collaborationHistoryReady({hasDoc:i!==null,external:!!p?.externalSession,connected:o==="connected",synced:A.isOpen(),viewer:p?.role==="viewer"});L&&!g&&i?g=pptx.bindCollaborationHistory(F,i,Nt.loadYjs):!L&&g&&(g(),g=null);}function b(F){F!==o&&(o=F,f.patch({status:F}),y(),e.onStatusChange?.(F));}let C=hx({getYDoc:()=>i,getHandler:e.getHandler,getSaveOptions:e.getSaveOptions,onWriteBackStatus:()=>f.patch({writeBack:C.getState()})}),E=fx(t,F=>{(!F.externalSession||A.isOpen())&&C.schedule(F);});function w(){!p?.externalSession&&!h.mayWrite()||E.flushLocalSlides(i,s,p,l.isReadOnly())&&t.get().slides.length>0&&h.wrote();}let T=pptx.createSyncGate(()=>{f.patch({synced:true}),w(),y();}),A={...T,reset:()=>{T.reset(),f.patch({synced:false});}};function P(F,L,N){i=F.doc,s=F.factories,pptx.configureCollaborationMedia(L.externalSession?.doc??F.doc,{localMediaUrl:V=>t.get().mediaDataUrls.get(V)}),a=xx(t,F.awareness,{userName:L.userName,userColor:L.userColor??pptx.DEFAULT_CURSOR_COLOR,userAvatar:L.userAvatar,role:L.role},()=>({width:t.get().canvasSize.width,height:t.get().canvasSize.height})),L.externalSession||(h.attached(L.sessionIntent),d=pptx.observeYDocSlides(i,(V,O)=>{O?.origin===pptx.LOCAL_SYNC_ORIGIN||E.isApplyingRemote()||S(i,L);})),u=t.subscribe((V,O)=>{V.slides!==O.slides&&!V.deckStyleHeld&&!O.deckStyleHeld&&!m&&A.isOpen()&&w();}),n=true,f.patch({active:true,config:L,clientId:F.awareness.clientID??null}),y(),L.externalSession?r=mx(L.externalSession,L,{factories:F.factories,livePatcher:x,gate:A,setStatus:V=>k.setStatus(V),setReadOnly:l.setReadOnly,flushLocal:w,resetBaseline:E.reset,cancelWriteBack:C.cancel,adoptSlides:V=>E.adoptSlides(V,L),onRoomReplacedDeck:v}):x.configure(l.isReadOnly()?null:i,l.isReadOnly()?null:s);}function M(){g?.(),g=null,r?.dispose(),r=null,m=false,C.cancel(),E.reset(),d?.(),d=null,u?.(),u=null,a?.destroy(),a=null,i=null,s=null,x.configure(null,null),n=false,f.patch({active:false,config:null,clientId:null}),l.setReadOnly(false);}let k=pptx.createCollaborationSessionController({openSession:gx,gate:A,onBegin:F=>{p=F,l.setReadOnly(!!F.externalSession||F.role==="viewer");},onOpen:P,onClose:M,onRefused:F=>{let L=pptx.collaborationRefusalToast(F);t.set({compatToasts:[L,...t.get().compatToasts.filter(N=>N.id!==L.id)]});}});k.subscribe(()=>b(k.getSnapshot().status));function D(F){m=true;}function H(F){let L=m;if(m=false,!(!n||!i||!p)){if(r){r.contentLoaded(F);return}h.loaded(F),!(pptx.shouldRoomSlidesReplaceLoad(F,pptx.readSlidesFromYDoc(i).length)&&S(i,p))&&L&&A.isOpen()&&w();}}return {start:F=>k.start(F),stop:()=>k.stop(),isActive:()=>n,isReadOnly:l.isReadOnly,getStatus:()=>o,getFailure:()=>k.getSnapshot().failure,getState:f.get,setCursor:(F,L,N)=>a?.setCursor(F,L,N),setSelection:(F,L)=>a?.setSelection(F,L),setActiveSlide:F=>a?.setActiveSlide(F),followUser:F=>a?.followUser(F??null),getConfig:()=>p,beginContentLoad:D,notifyContentLoaded:H,livePatcher:x,destroy:()=>{k.destroy(),f.dispose();}}}function vx(e,t,o){let n=pptx.createBroadcastFollower();return e.subscribe((r,i)=>{if(!t.isActive())return;if(r.currentSlide!==i.currentSlide&&t.setActiveSlide(r.currentSlide),r.selectedElementId!==i.selectedElementId&&t.setSelection(r.selectedElementId??void 0,r.currentSlide),r.followedClientId!==null&&r.remotePresences!==i.remotePresences){let a=r.remotePresences.find(l=>l.clientId===r.followedClientId);a&&a.activeSlideIndex!==r.currentSlide&&o(a.activeSlideIndex);}if(r.remotePresences===i.remotePresences&&r.slides===i.slides)return;let s=n.step({localRole:t.getConfig()?.role,peers:r.remotePresences,slideCount:r.slides.length,followingPeer:r.followedClientId!==null,currentSlide:r.currentSlide});s!==null&&o(s);})}function v1(e,t){switch(e){case "saving":return t("pptx.autosave.saving");case "saved":return t("pptx.autosave.savedShort");case "error":return t("pptx.autosave.saveFailed");default:return ""}}function Sx(e){let{options:t}=e,o,n=()=>{if(!o)return;let{status:d,at:u}=o,m=e.getChrome();m.ribbon?.setAutosaveStatus(v1(d,e.getTranslator()),d),m.titleBar?.setAutosaveState(d),m.statusBar?.setAutosave(d==="saved"?{state:"saved",timestamp:u}:{state:d});},r=va({doc:e.doc,store:e.store,getHandler:e.getHandler,getTranslator:e.getTranslator,hostAutosave:t.autosave,hostIntervalMs:t.autosaveIntervalMs,filePath:pptx.resolveAutosaveFileKey(t.filePath??t.autosaveFilePath,t.fileName),fileName:t.fileName,...e.getDocument?{getDocument:e.getDocument}:{},getStorage:()=>e.getDocument?e.getDocument().storage:t.storage,getSaveIntent:()=>({password:e.store.get().presentationPassword,passwordProtected:e.store.get().isPasswordProtected}),onStatus:d=>{o={status:d,at:Date.now()},n(),t.onAutosaveStatus?.(d);},onSaved:d=>t.onAutosave?.(d),onRecovery:d=>t.onAutosaveRecovery?.(d),loadFile:d=>e.loadFile(d)}),i=null,s=xt({store:e.store,getHandler:e.getHandler,getSaveOptions:e.getSaveOptions,...e.getHistory?{getHistory:e.getHistory}:{},setEditable:e.setEditable,onReadOnlyChange:e.onCollaborationReadOnlyChange,onStatusChange:d=>{t.onCollaborationStatus?.(d),i?.(d);},onStateChange:d=>t.onCollaborationChange?.(d)});t.collaboration&&s.start(t.collaboration);let a=vx(e.store,s,e.goToSlide),l=()=>dx({doc:e.doc,store:e.store,getChrome:e.getChrome,getTranslator:e.getTranslator,getScale:e.getScale,startCollaboration:d=>s.start(d),stopCollaboration:()=>s.stop(),getStatus:()=>s.getStatus(),getFailure:()=>s.getFailure(),getConfig:()=>s.getConfig(),followUser:d=>s.followUser(d),shareDefaults:t.shareDefaults,getAuthorName:()=>t.authorName,onStarted:d=>t.onStartCollaboration?.(d),onStopped:()=>t.onStopCollaboration?.(),hiddenActions:e.getHiddenActions?e.getHiddenActions():t.hiddenActions,showCollaborationStatus:e.isShareAvailable?.()??true,getUserInitials:e.getUserInitials,getRegions:e.getRegions}),p=l();return i=d=>p.onStatusChange(d),{startCollaboration:d=>s.start(d),stopCollaboration:()=>s.stop(),isCollaborationReadOnly:()=>s.isReadOnly(),getCollaborationStatus:()=>s.getStatus(),getCollaborationState:()=>s.getState(),getCollaborationLivePatcher:()=>s.livePatcher,setCollaborationCursor:(d,u)=>s.setCursor(d,u,e.store.get().currentSlide),publishCollaborationInlineText:(d,u)=>{let m=e.store.get();pptx.reportInlineTextDraft({livePatcher:s.livePatcher,autosave:r},m.slides[m.currentSlide],d,u);},flushCollaborationLivePatch:()=>s.livePatcher.flush(),followCollaborationUser:d=>s.followUser(d),beginCollaborationContentLoad:d=>s.beginContentLoad(d),notifyCollaborationContentLoaded:d=>s.notifyContentLoaded(d),autosaveNow:()=>r.saveNow(),setAutosaveEnabled(d){r.setEnabled(d)&&t.onToggleAutosave?.(d);},isAutosaveEnabled:()=>r.isEnabled(),isAutosavePreferred:()=>r.isPreferred(),getAutosaveActivation:()=>r.getActivation(),setAutosaveIntervalMs:d=>r.setOptionsIntervalMs(d),openBroadcast:()=>p.openBroadcast(),openShare:()=>p.openShare(),remountUi(){p.destroy(),p=l(),p.onStatusChange(s.getStatus()),n();},destroy(){a(),p.destroy(),s.destroy(),r.destroy();}}}function yx(e,t,o){if(e===t)return  false;let n=new Set(e),r=new Set(t);return o.some(i=>(i.type==="chart"||i.type==="media")&&n.has(i.id)!==r.has(i.id))}function Gn(e){return e.masterViewTarget?"master":e.presenting?"present":e.editable?"edit":"preview"}function Un(e){let{renderer:t,callbacks:o}=e;return (n,r)=>{let i=e.getChrome();(n.loading!==r.loading||n.fontProgress!==r.fontProgress)&&i.setLoading(n.loading,n.fontProgress),n.error!==r.error&&i.setError(n.error),n.presenting!==r.presenting&&(i.setPresenting(n.presenting),i.statusBar?.setPresenting(n.presenting),o.onPresentationChange?.(n.presenting));let s=n.sections!==r.sections||n.canvasSize!==r.canvasSize||n.templateElementsBySlideId!==r.templateElementsBySlideId||n.slideMasters!==r.slideMasters||n.notesMaster!==r.notesMaster||n.handoutMaster!==r.handoutMaster||n.masterViewTarget!==r.masterViewTarget||n.masterViewTab!==r.masterViewTab||n.handoutSlidesPerPage!==r.handoutSlidesPerPage||n.headerFooter!==r.headerFooter||n.customProperties!==r.customProperties||n.tableStyleMap!==r.tableStyleMap||n.outlineFontsTick!==r.outlineFontsTick||n.externalContentEnabled!==r.externalContentEnabled;((n.slides!==r.slides||s)&&!n.interactionActive||r.interactionActive&&!n.interactionActive)&&t.renderThumbnails(s),(n.slides!==r.slides||n.templateElementsBySlideId!==r.templateElementsBySlideId||n.currentSlide!==r.currentSlide||n.zoom!==r.zoom||n.canvasSize!==r.canvasSize||n.presenting!==r.presenting||n.editTemplateMode!==r.editTemplateMode||n.slideMasters!==r.slideMasters||n.notesMaster!==r.notesMaster||n.handoutMaster!==r.handoutMaster||n.masterViewTarget!==r.masterViewTarget||n.masterViewTab!==r.masterViewTab||n.handoutSlidesPerPage!==r.handoutSlidesPerPage||n.headerFooter!==r.headerFooter||n.customProperties!==r.customProperties||n.tableStyleMap!==r.tableStyleMap||n.externalContentEnabled!==r.externalContentEnabled||n.findMatches!==r.findMatches||n.findMatchIndex!==r.findMatchIndex||n.outlineFontsTick!==r.outlineFontsTick&&!n.interactionActive||yx(r.selectedElementIds,n.selectedElementIds,$(n)))&&t.renderStage(),n.slides.length!==r.slides.length&&o.onSlideCountChange?.(n.slides.length);let a=Gn(n);a!==Gn(r)&&o.onModeChange?.(a),n.currentSlide!==r.currentSlide&&(i.thumbnails?.setActive(n.currentSlide),o.onSlideChange?.(n.currentSlide)),(n.slides!==r.slides||n.currentSlide!==r.currentSlide||n.zoom!==r.zoom)&&(i.statusBar?.update({current:n.currentSlide,total:n.slides.length,zoomPercent:t.zoomPercent()}),i.presentationTouchControls.update(n.currentSlide,n.slides.length),i.presentationToolbar.update({current:n.currentSlide,total:n.slides.length}),i.mobileActionSheets?.update(n.currentSlide,n.slides,n.slides[n.currentSlide]?.comments??[])),n.zoom!==r.zoom&&o.onZoomChange?.(t.editingScale()),n.selectedElementId!==r.selectedElementId&&o.onSelectionChange?.(n.selectedElementId),n.dirty!==r.dirty&&(i.statusBar?.setDirty(n.dirty),i.titleBar?.setDirty(n.dirty),o.onDirtyChange?.(n.dirty)),n.editable!==r.editable&&(i.root.classList.toggle("pptxv-editable",n.editable),i.notes.update({slide:n.slides[n.currentSlide],editable:n.editable,notesStyle:n.notesMaster?.notesStyle}),i.mobileActionSheets?.setEditable(n.editable)),n.protectedView!==r.protectedView&&i.setProtectedView(n.protectedView),n.signatures!==r.signatures&&i.setSignatures(n.signatures),(n.slides!==r.slides||n.templateElementsBySlideId!==r.templateElementsBySlideId||n.tableStyleMap!==r.tableStyleMap||n.externalContentEnabled!==r.externalContentEnabled||n.externalContentBarClosed!==r.externalContentBarClosed)&&i.setExternalContentBar(e.externalContentBarInChrome(n)),(n.readOnlyRecommendation!==r.readOnlyRecommendation||n.readOnlyBannerDismissed!==r.readOnlyBannerDismissed||n.readOnlyPasswordPromptOpen!==r.readOnlyPasswordPromptOpen||n.readOnlyPasswordError!==r.readOnlyPasswordError||n.readOnlyCheckingPassword!==r.readOnlyCheckingPassword)&&i.setReadOnlyRecommendation(n.readOnlyRecommendation,n.readOnlyBannerDismissed,{promptOpen:n.readOnlyPasswordPromptOpen,error:n.readOnlyPasswordError,checking:n.readOnlyCheckingPassword}),(n.compatToasts!==r.compatToasts||n.inspectorOpen!==r.inspectorOpen)&&i.setCompatToasts(n.compatToasts,n.inspectorOpen?pptx.INSPECTOR_PANEL_DEFAULT_WIDTH:0),n.runProgramNotices!==r.runProgramNotices&&i.setRunProgramNotices(n.runProgramNotices),n.notesExpanded!==r.notesExpanded&&(i.notes.setExpanded(n.notesExpanded),i.ribbon?.setNotesExpanded(n.notesExpanded),i.statusBar?.setNotesExpanded(n.notesExpanded),i.mobileActionSheets?.setNotesExpanded(n.notesExpanded)),n.editTemplateMode!==r.editTemplateMode&&i.ribbon?.setTemplateEditing(n.editTemplateMode),(n.showGrid!==r.showGrid||n.showRulers!==r.showRulers||n.showGuides!==r.showGuides||n.snapToGrid!==r.snapToGrid||n.snapToShape!==r.snapToShape)&&i.ribbon?.setViewOptions(n),n.hasMacros!==r.hasMacros&&i.ribbon?.setHasMacros(n.hasMacros),n.presentationProperties.showSubtitles!==r.presentationProperties.showSubtitles&&i.ribbon?.setSubtitlesVisible(!!n.presentationProperties.showSubtitles),(n.currentSlide!==r.currentSlide||n.slides[n.currentSlide]?.hidden!==r.slides[r.currentSlide]?.hidden)&&i.ribbon?.setHideSlideActive(!!n.slides[n.currentSlide]?.hidden);}}var Cx=`
.pptxv-account { display: flex; flex-direction: column; gap: 28px; max-width: 640px; margin-top: 24px; }
.pptxv-account-section { padding: 20px; border: 1px solid var(--pptx-border); border-radius: 8px; background: var(--pptx-card); color: var(--pptx-card-foreground); }
.pptxv-account-section h2 { margin: 0 0 14px; font-size: 14px; }
.pptxv-account-section p { margin: 6px 0; color: var(--pptx-muted-foreground); font-size: 12px; line-height: 1.6; }
.pptxv-account-profile-row { display: flex; align-items: center; gap: 16px; }
.pptxv-account-avatar { display: grid; width: 52px; height: 52px; flex: none; place-items: center; border-radius: 50%; color: #fff; font-size: 18px; font-weight: 600; }
.pptxv-account-name-field { display: flex; flex: 1; flex-direction: column; gap: 6px; font-size: 11px; color: var(--pptx-muted-foreground); }
.pptxv-account-name-field input { padding: 8px 10px; border: 1px solid var(--pptx-border); border-radius: 5px; background: var(--pptx-muted); color: var(--pptx-foreground); font-size: 13px; }
.pptxv-account-swatch-label { margin-top: 16px !important; font-size: 11px !important; }
.pptxv-account-color-swatch { width: 26px; height: 26px; border: 2px solid transparent; border-radius: 50%; cursor: pointer; }
.pptxv-account-color-swatch:hover { border-color: var(--pptx-border); }
.pptxv-account-color-swatch.is-active { border-color: var(--pptx-foreground); }
.pptxv-account-privacy { font-size: 11px !important; }
.pptxv-account-notice { color: var(--pptx-primary) !important; font-weight: 600; }
`;var wx=`
.pptxv-ai-toggle.is-active { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-ai-toggle-floating {
	position: absolute;
	top: 8px;
	right: 8px;
	z-index: 12;
	background: var(--pptx-card);
	border: 1px solid var(--pptx-border);
	box-shadow: 0 1px 3px rgb(0 0 0 / 0.18);
}

/* \u2500\u2500 Panel shell (sibling of the inspector inside .pptxv-body) \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-ai-panel {
	position: relative;
	display: flex;
	flex-direction: column;
	flex: none;
	width: 320px;
	min-height: 0;
	border-left: 1px solid var(--pptx-border);
	background: var(--pptx-card);
	color: var(--pptx-card-foreground);
}
.pptxv-ai-panel[hidden] { display: none; }
.pptxv-ai-panel.is-loading { opacity: 0.7; }

.pptxv-ai-header {
	display: flex;
	align-items: center;
	gap: 6px;
	flex: none;
	padding: 8px 12px;
	border-bottom: 1px solid var(--pptx-border);
	font-weight: 600;
}
.pptxv-ai-header svg { width: 16px; height: 16px; color: var(--pptx-primary); }
.pptxv-ai-close {
	margin-left: auto;
	display: inline-flex;
	align-items: center;
	justify-content: center;
	padding: 4px;
	border: none;
	border-radius: 4px;
	background: transparent;
	color: var(--pptx-muted-foreground);
	cursor: pointer;
}
.pptxv-ai-close:hover { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-ai-close svg { color: currentColor; }

/* \u2500\u2500 Transcript \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-ai-messages {
	flex: 1;
	min-height: 0;
	overflow-y: auto;
	padding: 10px 12px;
	display: flex;
	flex-direction: column;
	gap: 10px;
}
.pptxv-ai-empty {
	margin: auto;
	padding: 12px;
	color: var(--pptx-muted-foreground);
	font-size: 0.8125rem;
	text-align: center;
}
.pptxv-ai-msg { display: flex; gap: 8px; max-width: 100%; }
.pptxv-ai-msg-avatar {
	flex: none;
	display: flex;
	align-items: center;
	justify-content: center;
	width: 24px;
	height: 24px;
	margin-top: 2px;
	border-radius: 50%;
	background: color-mix(in srgb, var(--pptx-primary) 15%, transparent);
	color: var(--pptx-primary);
}
.pptxv-ai-msg-avatar svg { width: 14px; height: 14px; }
.pptxv-ai-msg-user .pptxv-ai-msg-avatar {
	background: var(--pptx-secondary);
	color: var(--pptx-muted-foreground);
}
.pptxv-ai-msg-body { display: flex; flex-direction: column; gap: 6px; min-width: 0; flex: 1; }
.pptxv-ai-msg-text {
	font-size: 0.8125rem;
	line-height: 1.5;
	white-space: pre-wrap;
	overflow-wrap: anywhere;
	color: var(--pptx-foreground);
}
.pptxv-ai-msg-user .pptxv-ai-msg-text {
	align-self: flex-start;
	padding: 7px 10px;
	border-radius: 10px;
	border-bottom-left-radius: 3px;
	background: var(--pptx-primary);
	color: var(--pptx-primary-foreground);
}

/* \u2500\u2500 Friendly tool-call activity cards \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-ai-tool { font-size: 0.75rem; }
.pptxv-ai-tool-head { display: flex; align-items: center; gap: 6px; }
.pptxv-ai-tool-icon {
	flex: none;
	width: 14px;
	height: 14px;
	color: var(--pptx-muted-foreground);
}
.pptxv-ai-tool-name { min-width: 0; overflow-wrap: anywhere; color: var(--pptx-foreground); }
.pptxv-ai-tool-state {
	margin-left: auto;
	display: inline-flex;
	align-items: center;
	gap: 3px;
	flex: none;
	padding: 1px 6px;
	border-radius: 4px;
	font-size: 0.625rem;
	background: var(--pptx-muted);
	color: var(--pptx-muted-foreground);
}
.pptxv-ai-tool-state svg { width: 11px; height: 11px; }
.pptxv-ai-tool-state.is-done {
	background: color-mix(in srgb, var(--pptx-primary) 12%, transparent);
	color: var(--pptx-primary);
}
.pptxv-ai-tool-state.is-error {
	background: color-mix(in srgb, var(--pptx-destructive) 15%, transparent);
	color: var(--pptx-destructive);
}
.pptxv-ai-tool-state.is-running::before {
	content: '';
	width: 7px;
	height: 7px;
	border-radius: 50%;
	background: currentColor;
	animation: pptxv-ai-pulse 1s ease-in-out infinite;
}
@keyframes pptxv-ai-pulse { 0%, 100% { opacity: 0.35; } 50% { opacity: 1; } }
.pptxv-ai-tool-error { margin: 2px 0 0 20px; font-size: 0.6875rem; color: var(--pptx-destructive); }
.pptxv-ai-tool-details { margin: 2px 0 0 20px; }
.pptxv-ai-tool-details summary {
	cursor: pointer;
	list-style: none;
	font-size: 0.625rem;
	color: var(--pptx-muted-foreground);
}
.pptxv-ai-tool-details summary::-webkit-details-marker { display: none; }
.pptxv-ai-tool-details summary:hover { color: var(--pptx-foreground); }
.pptxv-ai-tool-raw {
	margin-top: 2px;
	font-family: ui-monospace, monospace;
	font-size: 0.625rem;
	color: var(--pptx-muted-foreground);
	overflow-wrap: anywhere;
}

/* \u2500\u2500 Staged-proposal review \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-ai-proposals {
	flex: none;
	max-height: 40%;
	overflow-y: auto;
	padding: 8px 12px;
	border-top: 1px solid var(--pptx-border);
	background: color-mix(in srgb, var(--pptx-secondary) 30%, transparent);
}
.pptxv-ai-proposals[hidden] { display: none; }
.pptxv-ai-proposals-header {
	display: flex;
	align-items: center;
	justify-content: space-between;
	margin-bottom: 6px;
}
.pptxv-ai-proposals-title { font-size: 0.75rem; font-weight: 700; }
.pptxv-ai-proposals-discarded {
	margin: 0;
	color: var(--pptx-muted-foreground);
	font-size: 0.75rem;
}
.pptxv-ai-proposal {
	margin-bottom: 8px;
	padding: 8px;
	border: 1px solid var(--pptx-border);
	border-radius: 8px;
	background: var(--pptx-card);
}
.pptxv-ai-proposal-eyebrow {
	margin-bottom: 3px;
	font-size: 0.625rem;
	font-weight: 700;
	text-transform: uppercase;
	letter-spacing: 0.04em;
	color: var(--pptx-primary);
}
.pptxv-ai-proposal-label { font-size: 0.8125rem; font-weight: 600; }
.pptxv-ai-proposal-btn { display: inline-flex; align-items: center; gap: 4px; }
.pptxv-ai-proposal-btn svg { width: 13px; height: 13px; }
.pptxv-ai-proposal-summary {
	margin: 5px 0 8px;
	padding-left: 16px;
	color: var(--pptx-muted-foreground);
	font-size: 0.75rem;
	line-height: 1.4;
}
.pptxv-ai-proposal-notice { margin: 0 0 8px; font-size: 0.75rem; font-weight: 500; }
.pptxv-ai-proposal-notice.is-conflict { color: var(--pptx-destructive, #dc2626); }
.pptxv-ai-proposal-actions { display: flex; gap: 6px; }
.pptxv-ai-proposal-btn {
	padding: 4px 12px;
	border: 1px solid var(--pptx-border);
	border-radius: 6px;
	background: var(--pptx-card);
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 0.75rem;
	cursor: pointer;
}
.pptxv-ai-proposal-btn:hover { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-ai-proposal-btn.is-accept, .pptxv-ai-proposal-btn.is-accept-all {
	border-color: var(--pptx-primary);
	background: var(--pptx-primary);
	color: var(--pptx-primary-foreground);
}
.pptxv-ai-proposal-btn:focus-visible { outline: 2px solid var(--pptx-ring); outline-offset: 1px; }

/* \u2500\u2500 Error line + composer \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-ai-error {
	flex: none;
	padding: 6px 12px;
	color: var(--pptx-destructive);
	font-size: 0.75rem;
}
.pptxv-ai-error[hidden] { display: none; }
.pptxv-ai-composer {
	display: flex;
	align-items: flex-end;
	gap: 6px;
	flex: none;
	padding: 8px 12px;
	border-top: 1px solid var(--pptx-border);
}
.pptxv-ai-input {
	flex: 1;
	min-width: 0;
	max-height: 120px;
	padding: 7px 9px;
	border: 1px solid var(--pptx-border);
	border-radius: 8px;
	background: var(--pptx-muted);
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 0.8125rem;
	line-height: 1.4;
	resize: vertical;
}
.pptxv-ai-input:focus-visible { outline: 2px solid var(--pptx-ring); outline-offset: -1px; }
.pptxv-ai-send {
	display: inline-flex;
	align-items: center;
	justify-content: center;
	flex: none;
	width: 34px;
	height: 34px;
	border: none;
	border-radius: 8px;
	background: var(--pptx-primary);
	color: var(--pptx-primary-foreground);
	cursor: pointer;
}
.pptxv-ai-send svg { width: 16px; height: 16px; }
.pptxv-ai-send:disabled { opacity: 0.5; cursor: default; }
.pptxv-ai-panel.is-busy .pptxv-ai-send { background: var(--pptx-destructive); }

@media (max-width: 1023px) {
	.pptxv-ai-panel {
		position: absolute;
		inset: 0 0 0 auto;
		width: min(360px, 100%);
		z-index: 14;
		box-shadow: -4px 0 16px rgb(0 0 0 / 0.24);
	}
}

/* \u2500\u2500 Mobile: bottom sheet instead of a full-width drawer that hides the
   canvas. Anchored above the mobile bottom-action nav (56px + safe area) so
   the slide stage stays visible and tappable above the sheet. Uses the same
   breakpoint as the rest of the mobile chrome (mobile-sheet-css.ts). \u2500\u2500\u2500\u2500\u2500\u2500 */
@media (max-width: 767px), (max-width: 1023px) and (max-height: 520px) {
	.pptxv-ai-panel {
		inset: auto 0 calc(56px + env(safe-area-inset-bottom)) 0;
		width: auto;
		height: min(75dvh, 640px);
		z-index: 46;
		overflow: hidden;
		border-left: 0;
		border-top: 1px solid var(--pptx-border);
		border-radius: 16px 16px 0 0;
		box-shadow: 0 -12px 36px rgb(0 0 0 / 0.35);
	}
	.pptxv.pptxv-presenting .pptxv-ai-panel { display: none; }
	/* Touch target: matches MIN_TOUCH_TARGET_PX (44) from pptx-viewer-shared's
	   render/responsive module. */
	.pptxv-ai-close,
	.pptxv-ai-send { min-width: 44px !important; min-height: 44px !important; }
}
`;var Ex=`
/* \u2500\u2500 Focused-target bar \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-ai-focus {
	flex: none;
	border-bottom: 1px solid var(--pptx-border);
	background: color-mix(in srgb, var(--pptx-secondary) 30%, transparent);
}
.pptxv-ai-focus-row { display: flex; flex-wrap: wrap; align-items: center; gap: 4px; padding: 6px 10px; }
.pptxv-ai-focus-label {
	font-size: 0.625rem;
	font-weight: 700;
	text-transform: uppercase;
	letter-spacing: 0.04em;
	color: var(--pptx-muted-foreground);
}
.pptxv-ai-focus-chip {
	max-width: 10rem;
	overflow: hidden;
	text-overflow: ellipsis;
	white-space: nowrap;
	padding: 1px 8px;
	border-radius: 999px;
	font-size: 0.6875rem;
	background: var(--pptx-muted);
	color: var(--pptx-muted-foreground);
}
.pptxv-ai-focus-chip.is-strong {
	background: color-mix(in srgb, var(--pptx-primary) 15%, transparent);
	color: var(--pptx-primary);
}
.pptxv-ai-focus-pinned {
	padding: 1px 6px;
	border-radius: 999px;
	font-size: 0.625rem;
	font-weight: 600;
	background: color-mix(in srgb, var(--pptx-primary) 15%, transparent);
	color: var(--pptx-primary);
}
.pptxv-ai-focus-actions { margin-left: auto; display: inline-flex; align-items: center; gap: 2px; }
.pptxv-ai-focus-btn {
	display: inline-flex;
	align-items: center;
	justify-content: center;
	padding: 4px;
	border: none;
	border-radius: 6px;
	background: transparent;
	color: var(--pptx-muted-foreground);
	cursor: pointer;
}
.pptxv-ai-focus-btn svg { width: 14px; height: 14px; }
.pptxv-ai-focus-btn:hover { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-ai-focus-btn.is-active { background: var(--pptx-primary); color: var(--pptx-primary-foreground); }
.pptxv-ai-focus-merge {
	display: inline-flex;
	align-items: center;
	gap: 4px;
	padding: 3px 8px;
	border: none;
	border-radius: 6px;
	background: var(--pptx-primary);
	color: var(--pptx-primary-foreground);
	font: inherit;
	font-size: 0.6875rem;
	font-weight: 600;
	cursor: pointer;
}
.pptxv-ai-focus-merge svg { width: 12px; height: 12px; }
/* Touch target: matches MIN_TOUCH_TARGET_PX (44) from pptx-viewer-shared's
   render/responsive module, below MOBILE_BREAKPOINT (768). */
@media (max-width: 767px) {
	.pptxv-ai-focus-btn, .pptxv-ai-focus-merge, .pptxv-ai-focus-pick-done { min-width: 44px !important; min-height: 44px !important; }
}

/* \u2500\u2500 Pick-mode banner \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-ai-focus-pick {
	display: flex;
	align-items: center;
	gap: 8px;
	padding: 5px 10px;
	border-top: 1px solid color-mix(in srgb, var(--pptx-primary) 25%, transparent);
	background: color-mix(in srgb, var(--pptx-primary) 6%, transparent);
}
.pptxv-ai-focus-pick-icon { width: 14px; height: 14px; color: var(--pptx-primary); animation: pptxv-ai-pulse 1s ease-in-out infinite; }
.pptxv-ai-focus-pick-hint { font-size: 0.6875rem; font-weight: 600; color: var(--pptx-primary); }
.pptxv-ai-focus-pick-done {
	margin-left: auto;
	padding: 3px 10px;
	border: none;
	border-radius: 6px;
	background: var(--pptx-primary);
	color: var(--pptx-primary-foreground);
	font: inherit;
	font-size: 0.6875rem;
	font-weight: 600;
	cursor: pointer;
}

/* \u2500\u2500 On-canvas focus / tool highlight rings \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-ai-hl-layer { position: absolute; inset: 0; pointer-events: none; z-index: 40; }
.pptxv-ai-hl {
	position: absolute;
	border-radius: 3px;
	box-sizing: border-box;
	border: 2px solid color-mix(in srgb, #3b82f6 55%, transparent);
	box-shadow: 0 0 10px 2px color-mix(in srgb, #3b82f6 18%, transparent);
	animation: pptxv-ai-ring-in 0.9s ease-out;
}
.pptxv-ai-hl-active {
	border-color: color-mix(in srgb, #3b82f6 90%, transparent);
	box-shadow: none;
	animation: pptxv-ai-ring-in 0.18s ease-out, pptxv-ai-ring-pulse 1s ease-out infinite;
}
@keyframes pptxv-ai-ring-in {
	0% { opacity: 0; transform: scale(1.04); }
	100% { opacity: 1; transform: scale(1); }
}
@keyframes pptxv-ai-ring-pulse {
	0% { box-shadow: 0 0 0 0 rgb(59 130 246 / 0.55); }
	70% { box-shadow: 0 0 0 6px rgb(59 130 246 / 0), 0 0 14px 4px rgb(59 130 246 / 0.28); }
	100% { box-shadow: 0 0 0 0 rgb(59 130 246 / 0), 0 0 10px 2px rgb(59 130 246 / 0.22); }
}

/* While the AI is active, tween colour changes on slide elements so an edit
   fades from its old value to the new one instead of snapping. */
.pptxv-stage[data-pptx-ai-active='true'] [data-element-id],
.pptxv-stage[data-pptx-ai-active='true'] [data-element-id] * {
	transition: color 0.5s ease, fill 0.5s ease, stroke 0.5s ease, background-color 0.5s ease,
		border-color 0.5s ease;
}

/* \u2500\u2500 Settings-dialog AI export section \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-ai-settings { display: flex; flex-direction: column; gap: 12px; }
.pptxv-ai-settings-intro {
	display: flex;
	gap: 8px;
	padding: 10px;
	border: 1px solid var(--pptx-border);
	border-radius: 8px;
	background: color-mix(in srgb, var(--pptx-muted) 40%, transparent);
}
.pptxv-ai-settings-intro svg { width: 16px; height: 16px; flex: none; color: var(--pptx-primary); }
.pptxv-ai-settings-count { font-size: 0.75rem; color: var(--pptx-muted-foreground); }
.pptxv-ai-settings-detailed { display: flex; align-items: center; gap: 8px; font-size: 0.75rem; }
.pptxv-ai-settings-actions { display: flex; flex-wrap: wrap; gap: 8px; }
.pptxv-ai-settings-btn {
	display: inline-flex;
	align-items: center;
	gap: 6px;
	padding: 6px 12px;
	border: 1px solid var(--pptx-border);
	border-radius: 6px;
	background: var(--pptx-card);
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 0.75rem;
	cursor: pointer;
}
.pptxv-ai-settings-btn svg { width: 13px; height: 13px; }
.pptxv-ai-settings-btn:hover { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-ai-settings-btn:disabled { opacity: 0.5; cursor: default; }
.pptxv-ai-settings-status { font-size: 0.75rem; color: var(--pptx-muted-foreground); }
`;var Tx=`
/* \u2500\u2500 Chat history: header "Chats" toggle + saved-chat dropdown \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-ai-chats {
	margin-left: auto;
	display: inline-flex;
	align-items: center;
	gap: 4px;
	padding: 4px 6px;
	border: none;
	border-radius: 4px;
	background: transparent;
	color: var(--pptx-muted-foreground);
	font: inherit;
	font-size: 0.75rem;
	font-weight: 500;
	cursor: pointer;
}
.pptxv-ai-chats:hover { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-ai-header .pptxv-ai-chats svg { width: 14px; height: 14px; color: currentColor; }
.pptxv-ai-chats + .pptxv-ai-close { margin-left: 0; }
.pptxv-ai-history {
	position: absolute;
	right: 8px;
	top: 40px;
	z-index: 40;
	width: 256px;
	border: 1px solid var(--pptx-border);
	border-radius: 8px;
	background: var(--pptx-card);
	color: var(--pptx-card-foreground);
	box-shadow: 0 12px 32px rgb(0 0 0 / 0.28);
}
.pptxv-ai-history[hidden] { display: none; }
.pptxv-ai-history-head {
	display: flex;
	align-items: center;
	justify-content: space-between;
	padding: 6px 10px;
	border-bottom: 1px solid var(--pptx-border);
}
.pptxv-ai-history-title {
	font-size: 0.6875rem;
	font-weight: 700;
	text-transform: uppercase;
	letter-spacing: 0.04em;
	color: var(--pptx-muted-foreground);
}
.pptxv-ai-history-new {
	display: inline-flex;
	align-items: center;
	gap: 4px;
	padding: 2px 6px;
	border: none;
	border-radius: 4px;
	background: var(--pptx-primary);
	color: var(--pptx-primary-foreground);
	font: inherit;
	font-size: 0.6875rem;
	font-weight: 500;
	cursor: pointer;
}
.pptxv-ai-history-new svg { width: 12px; height: 12px; }
.pptxv-ai-history-empty {
	margin: 0;
	padding: 16px 12px;
	text-align: center;
	font-size: 0.75rem;
	color: var(--pptx-muted-foreground);
}
.pptxv-ai-history-list {
	margin: 0;
	padding: 4px 0;
	list-style: none;
	max-height: 256px;
	overflow-y: auto;
}
.pptxv-ai-history-row { display: flex; align-items: center; gap: 4px; padding: 0 4px; }
.pptxv-ai-history-resume {
	display: flex;
	flex: 1;
	min-width: 0;
	align-items: flex-start;
	gap: 8px;
	padding: 6px 8px;
	border: none;
	border-radius: 4px;
	background: transparent;
	color: var(--pptx-muted-foreground);
	font: inherit;
	text-align: left;
	cursor: pointer;
}
.pptxv-ai-history-resume:hover { background: var(--pptx-accent); }
.pptxv-ai-history-resume.is-active {
	background: color-mix(in srgb, var(--pptx-accent) 60%, transparent);
}
.pptxv-ai-history-resume svg { flex: none; width: 14px; height: 14px; margin-top: 2px; }
.pptxv-ai-history-text { display: flex; min-width: 0; flex: 1; flex-direction: column; }
.pptxv-ai-history-name {
	overflow: hidden;
	text-overflow: ellipsis;
	white-space: nowrap;
	font-size: 0.75rem;
	font-weight: 500;
	color: var(--pptx-foreground);
}
.pptxv-ai-history-meta { font-size: 0.625rem; color: var(--pptx-muted-foreground); }
.pptxv-ai-history-delete {
	display: inline-flex;
	flex: none;
	padding: 4px;
	border: none;
	border-radius: 4px;
	background: transparent;
	color: var(--pptx-muted-foreground);
	cursor: pointer;
}
.pptxv-ai-history-delete svg { width: 14px; height: 14px; }
.pptxv-ai-history-delete:hover {
	background: color-mix(in srgb, var(--pptx-destructive) 10%, transparent);
	color: var(--pptx-destructive);
}
.pptxv-ai-history-hint {
	margin: 0;
	padding: 6px 10px;
	border-top: 1px solid var(--pptx-border);
	font-size: 0.625rem;
	color: var(--pptx-muted-foreground);
}
/* Touch target: matches MIN_TOUCH_TARGET_PX (44) from pptx-viewer-shared's
   render/responsive module, below MOBILE_BREAKPOINT (768). */
@media (max-width: 767px) {
	.pptxv-ai-chats, .pptxv-ai-history-new, .pptxv-ai-history-delete { min-width: 44px !important; min-height: 44px !important; }
}
`;var Px=`
.pptxv-motion-path-row { display: grid; gap: 2px; font-size: 11px; }
.pptxv-motion-path-row > span { color: var(--pptx-muted-foreground); }
.pptxv-motion-path-row select {
	width: 100%;
	padding: 3px 4px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-background);
	color: var(--pptx-foreground);
	font-size: 11px;
}
.pptxv-motion-path-hint { font-size: 10px; color: var(--pptx-muted-foreground); }
/* The on-canvas path overlay lives inside the scaled stage; only the end
   handle takes pointers so the slide underneath stays clickable. */
svg[data-pptx-motion-path-overlay] { pointer-events: none; }
svg[data-pptx-motion-path-overlay] [data-pptx-motion-path-handle] { pointer-events: auto; }
.pptxv-animation-timeline-list { display: grid; gap: 2px; max-height: 112px; overflow: auto; }
.pptxv-animation-timeline-row {
	display: grid;
	grid-template-columns: minmax(0, 1fr) 28px 28px;
	align-items: center;
	gap: 2px;
	padding: 2px 4px;
	border-radius: var(--pptx-radius);
	background: color-mix(in srgb, var(--pptx-muted) 65%, transparent);
}
.pptxv-animation-timeline-row.is-selected { outline: 1px solid var(--pptx-ring); }
.pptxv-animation-timeline-row.is-native { font-style: italic; opacity: 0.7; grid-template-columns: minmax(0, 1fr); }
.pptxv-animation-timeline-name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
`;var Ax=`
/* \u2500\u2500 Modal dialog (Share / Broadcast) \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-modal-backdrop {
	position: fixed;
	inset: 0;
	z-index: 1000;
	display: flex;
	align-items: center;
	justify-content: center;
	background: rgb(0 0 0 / 0.5);
}
.pptxv-modal-backdrop[hidden] { display: none; }
.pptxv-modal-panel {
	display: flex;
	flex-direction: column;
	max-height: 88vh;
	min-width: 320px;
	max-width: min(92vw, 480px);
	overflow: hidden;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-card);
	color: var(--pptx-card-foreground);
	box-shadow: 0 12px 36px rgb(0 0 0 / 0.35);
	overscroll-behavior: contain;
}
.pptxv-modal-panel:focus { outline: none; }
.pptxv-modal-header {
	display: flex;
	align-items: center;
	justify-content: space-between;
	gap: 12px;
	padding: 12px 16px;
	border-bottom: 1px solid var(--pptx-border);
}
.pptxv-modal-title { margin: 0; font-size: 14px; font-weight: 600; }
.pptxv-modal-close {
	display: inline-flex;
	align-items: center;
	justify-content: center;
	width: 24px;
	height: 24px;
	border: none;
	border-radius: 4px;
	background: transparent;
	color: var(--pptx-muted-foreground);
	font-size: 18px;
	line-height: 1;
	cursor: pointer;
}
.pptxv-modal-close:hover { background: var(--pptx-muted); color: var(--pptx-foreground); }
.pptxv-modal-body { overflow-y: auto; padding: 16px; }
.pptxv-modal-footer {
	display: flex;
	justify-content: flex-end;
	gap: 8px;
	padding: 12px 16px;
	border-top: 1px solid var(--pptx-border);
}
.pptxv-modal-section { display: flex; flex-direction: column; gap: 12px; }
.pptxv-modal-section[hidden] { display: none; }
.pptxv-share-tabs { display: grid; grid-template-columns: 1fr 1fr; gap: 4px; padding: 4px; border-radius: 8px; background: var(--pptx-muted); }
.pptxv-share-tabs button { border: 0; border-radius: 6px; background: transparent; color: var(--pptx-muted-foreground); padding: 6px 10px; font: 500 12px/1.2 inherit; cursor: pointer; }
.pptxv-share-tabs button[aria-selected='true'] { background: var(--pptx-background); color: var(--pptx-foreground); box-shadow: 0 1px 2px rgb(0 0 0 / 0.18); }
.pptxv-modal-desc { margin: 0; font-size: 13px; line-height: 1.5; color: var(--pptx-muted-foreground); }
.pptxv-modal-hint { margin: 4px 0 0; font-size: 11px; color: var(--pptx-muted-foreground); }
.pptxv-modal-hint[hidden] { display: none; }
.pptxv-share-error { margin: 0; padding: 8px 12px; border: 1px solid rgb(239 68 68 / 0.3); border-radius: 4px; background: rgb(239 68 68 / 0.1); font-size: 12px; font-weight: 500; color: #f87171; }
.pptxv-share-error[hidden] { display: none; }
.pptxv-modal-field { display: flex; flex-direction: column; gap: 6px; }
.pptxv-modal-label { font-size: 12px; font-weight: 500; }
.pptxv-modal-input {
	width: 100%;
	padding: 6px 10px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-background);
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 13px;
}
.pptxv-modal-input:focus-visible { outline: 2px solid var(--pptx-ring); outline-offset: -1px; }
.pptxv-modal-link-row { display: flex; align-items: center; gap: 8px; }
.pptxv-modal-link-row .pptxv-modal-input { flex: 1; }
.pptxv-modal-btn {
	padding: 6px 12px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-muted);
	color: var(--pptx-foreground);
	font-size: 12px;
	white-space: nowrap;
	cursor: pointer;
}
.pptxv-modal-btn:hover:not(:disabled) { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-modal-btn:disabled { opacity: 0.4; cursor: default; }
.pptxv-modal-btn-primary {
	border-color: var(--pptx-primary);
	background: var(--pptx-primary);
	color: var(--pptx-primary-foreground);
}
.pptxv-modal-danger-btn {
	width: 100%;
	padding: 8px 12px;
	border: 1px solid rgb(239 68 68 / 0.3);
	border-radius: var(--pptx-radius);
	background: rgb(239 68 68 / 0.1);
	color: #f87171;
	font-size: 12px;
	font-weight: 500;
	cursor: pointer;
}
.pptxv-modal-danger-btn:hover { background: rgb(239 68 68 / 0.2); }
/* Below this width, matches isDensePanelCompact()/MOBILE_BREAKPOINT (768) in
   pptx-viewer-shared: getDensePanelTouchTargetPx(width) returns
   MIN_TOUCH_TARGET_PX (44), so the header close button, the footer/danger
   buttons, the text inputs and the Create/Join mode-toggle tabs of every
   modal built on this shell (Share, Broadcast) clear a touch-sized hit area.
   The footer itself is already outside the panel's own scroll region (only
   .pptxv-modal-body scrolls, see above), so it stays visible without needing
   shouldStickyActionRow's position: sticky. */
@media (max-width: 767px) {
	.pptxv-modal-close { width: 44px; height: 44px; }
	.pptxv-modal-btn { min-height: 44px; }
	.pptxv-modal-danger-btn { min-height: 44px; }
	.pptxv-modal-input { min-height: 44px; }
	.pptxv-share-tabs button { min-height: 44px; }
}

/* \u2500\u2500 Share dialog: active-session status/details/connected-users \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-share-status-row { display: flex; align-items: center; gap: 8px; font-size: 13px; }
.pptxv-share-status-row .pptxv-collab-status-dot { flex-shrink: 0; }
.pptxv-share-status-text { font-weight: 500; text-transform: capitalize; }
.pptxv-share-count { margin-left: auto; display: inline-flex; align-items: center; gap: 4px; font-size: 12px; color: var(--pptx-muted-foreground); }
.pptxv-share-details { display: flex; align-items: center; gap: 12px; font-size: 11px; color: var(--pptx-muted-foreground); }
.pptxv-share-details code { font-family: monospace; color: var(--pptx-foreground); }
.pptxv-share-users-list {
	display: flex;
	flex-direction: column;
	max-height: 140px;
	overflow-y: auto;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-background);
}
.pptxv-share-user { display: flex; align-items: center; gap: 8px; padding: 6px 10px; border-bottom: 1px solid var(--pptx-border); }
.pptxv-share-user:last-child { border-bottom: none; }
.pptxv-share-user-avatar {
	display: inline-flex;
	align-items: center;
	justify-content: center;
	width: 24px;
	height: 24px;
	border-radius: 50%;
	overflow: hidden;
	color: #ffffff;
	font-size: 9px;
	font-weight: 600;
	flex-shrink: 0;
}
.pptxv-share-user-avatar img { width: 100%; height: 100%; object-fit: cover; }
.pptxv-share-user-name { font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.pptxv-share-user-tag { margin-left: auto; font-size: 10px; color: var(--pptx-muted-foreground); white-space: nowrap; }

/* \u2500\u2500 Remote-cursor overlay \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-collab-cursors {
	position: absolute;
	inset: 0;
	pointer-events: none;
	overflow: visible;
	z-index: 20;
}
.pptxv-collab-cursor {
	position: absolute;
	top: 0;
	left: 0;
	pointer-events: none;
	will-change: transform;
	transition: transform 90ms linear;
}
.pptxv-collab-pointer { display: block; filter: drop-shadow(0 1px 1px rgb(0 0 0 / 0.35)); }
.pptxv-collab-label {
	position: absolute;
	top: 16px;
	left: 12px;
	max-width: 150px;
	padding: 2px 6px;
	border-radius: 4px;
	color: #ffffff;
	font-size: 10px;
	font-weight: 500;
	line-height: 1.2;
	white-space: nowrap;
	overflow: hidden;
	text-overflow: ellipsis;
	box-shadow: 0 1px 2px rgb(0 0 0 / 0.3);
}

/* \u2500\u2500 Remote-selection overlay \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-remote-selections {
	position: absolute;
	inset: 0;
	pointer-events: none;
	overflow: visible;
	z-index: 19;
}
.pptxv-remote-selection {
	position: absolute;
	top: 0;
	left: 0;
	box-sizing: border-box;
	border: 2px solid currentcolor;
	border-radius: 2px;
	pointer-events: none;
	will-change: transform;
	transition: transform 90ms linear;
}
.pptxv-remote-selection-label {
	position: absolute;
	top: -18px;
	left: -2px;
	max-width: 150px;
	padding: 1px 5px;
	border-radius: 3px;
	color: #ffffff;
	font-size: 9px;
	font-weight: 500;
	line-height: 1.3;
	white-space: nowrap;
	overflow: hidden;
	text-overflow: ellipsis;
	pointer-events: none;
	box-shadow: 0 1px 2px rgb(0 0 0 / 0.3);
}

/* \u2500\u2500 Toolbar collaboration-status pill \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-collab-status {
	display: inline-flex;
	align-items: center;
	gap: 6px;
	padding: 0 6px;
	font-size: 11px;
	white-space: nowrap;
}
.pptxv-collab-status[hidden] { display: none; }
.pptxv-collab-status-dot {
	width: 8px;
	height: 8px;
	border-radius: 50%;
	background: var(--pptx-muted-foreground);
}
.pptxv-collab-status-dot.is-connected { background: #22c55e; }
.pptxv-collab-status-dot.is-connecting { background: #eab308; }
.pptxv-collab-status-dot.is-error { background: #ef4444; }
.pptxv-collab-status-text { color: var(--pptx-muted-foreground); }
.pptxv-collab-status-retry {
	border: none;
	background: transparent;
	color: var(--pptx-primary);
	font-size: 11px;
	text-decoration: underline;
	cursor: pointer;
}
.pptxv-collab-status-retry[hidden] { display: none; }

/* \u2500\u2500 Follow-mode bar \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
/* Mounted on the position:relative .pptxv root (not the stage wrap): a
   top-centre pill under the toolbar, matching React's fixed top-2 z-[1100]
   placement, so it never floats over the slide on small viewports. */
.pptxv-follow-bar {
	position: absolute;
	left: 50%;
	top: 8px;
	bottom: auto;
	z-index: 1100;
	display: flex;
	flex-wrap: wrap;
	align-items: center;
	gap: 10px;
	max-width: calc(100% - 24px);
	padding: 6px 10px;
	border-radius: var(--pptx-radius);
	background: color-mix(in srgb, var(--pptx-card) 95%, transparent);
	color: var(--pptx-card-foreground);
	font-size: 12px;
	transform: translateX(-50%);
	box-shadow: 0 4px 16px rgb(0 0 0 / 0.25);
}
.pptxv-follow-bar[hidden] { display: none; }
.pptxv-follow-status {
	display: inline-flex;
	align-items: center;
	gap: 6px;
	white-space: nowrap;
	color: var(--pptx-muted-foreground);
}
.pptxv-follow-stop {
	padding: 2px 8px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: transparent;
	color: var(--pptx-foreground);
	font-size: 11px;
	cursor: pointer;
}
.pptxv-follow-stop:hover { background: var(--pptx-muted); }
.pptxv-follow-list {
	display: flex;
	align-items: center;
	gap: 6px;
	margin: 0;
	padding: 0;
	list-style: none;
}
.pptxv-follow-peer {
	display: inline-flex;
	align-items: center;
	gap: 6px;
	padding: 2px 8px 2px 2px;
	border: 1px solid transparent;
	border-radius: 9999px;
	background: color-mix(in srgb, var(--pptx-muted) 60%, transparent);
	color: var(--pptx-foreground);
	cursor: pointer;
}
.pptxv-follow-peer:hover { background: var(--pptx-muted); }
.pptxv-follow-peer.is-following { border-color: var(--pptx-primary); background: color-mix(in srgb, var(--pptx-primary) 30%, transparent); }
.pptxv-follow-avatar {
	display: inline-flex;
	align-items: center;
	justify-content: center;
	width: 22px;
	height: 22px;
	border-radius: 50%;
	color: #ffffff;
	font-size: 10px;
	font-weight: 600;
	line-height: 1;
}
.pptxv-follow-name { max-width: 120px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

/* Presentation mode hides all collaboration chrome. */
.pptxv.pptxv-presenting .pptxv-collab-status,
.pptxv.pptxv-presenting .pptxv-follow-bar { display: none; }
`;var kx=`
.pptxv-props-overlay { position:fixed; inset:0; z-index:210; display:grid; place-items:center; background:#0009; }
.pptxv-props-scrim { position:absolute; inset:0; width:100%; height:100%; border:0; background:transparent; }
.pptxv-props-dialog { position:relative; width:min(680px,calc(100vw - 32px)); max-height:calc(100vh - 40px); overflow:auto; border:1px solid var(--pptx-border); border-radius:10px; background:var(--pptx-card); color:var(--pptx-card-foreground); box-shadow:0 24px 80px #0008; }
.pptxv-props-dialog header,.pptxv-props-dialog footer { display:flex; align-items:center; justify-content:space-between; gap:8px; padding:12px 16px; border-bottom:1px solid var(--pptx-border); }
.pptxv-props-dialog h2 { margin:0; font-size:16px; }
.pptxv-props-dialog button,.pptxv-props-dialog input,.pptxv-props-dialog select { border:1px solid var(--pptx-border); border-radius:5px; padding:6px 8px; background:var(--pptx-muted); color:inherit; }
.pptxv-props-tabs { display:flex; gap:4px; padding:8px 16px 0; }
.pptxv-props-tabs .is-active,.pptxv-props-dialog .is-primary { background:var(--pptx-primary); color:#fff; }
.pptxv-props-body { min-height:310px; padding:16px; }
.pptxv-props-grid { display:grid; grid-template-columns:1fr 1fr; gap:12px; }
.pptxv-props-grid label { display:grid; gap:4px; font-size:11px; color:var(--pptx-muted-foreground); }
.pptxv-props-grid input { color:var(--pptx-foreground); }
.pptxv-props-stats { display:grid; grid-template-columns:1fr auto; gap:8px 24px; margin:0; }
.pptxv-props-stats dt { color:var(--pptx-muted-foreground); }
.pptxv-props-stats dd { margin:0; }
.pptxv-props-custom { display:grid; gap:8px; }
.pptxv-props-custom-row { display:grid; grid-template-columns:1fr 1fr 100px 34px; gap:6px; }
.pptxv-props-dialog footer { justify-content:flex-end; border-top:1px solid var(--pptx-border); border-bottom:0; }
@media (max-width:600px) { .pptxv-props-grid,.pptxv-props-custom-row { grid-template-columns:1fr; } }
`;var Ix=`
.pptxv-marquee { position: absolute; z-index: 4; border: 1px solid var(--pptx-primary); background: color-mix(in srgb, var(--pptx-primary) 14%, transparent); pointer-events: none; }
/* --pptxv-grid-size is set inline on .pptxv-stage from the deck's authored
   viewProperties.gridSpacing (via computeGridSpacingPx); 10px matches this
   binding's existing default when the deck has none. */
.pptxv.pptxv-showGrid .pptxv-stage { background-image: linear-gradient(#cbd5e155 1px, transparent 1px), linear-gradient(90deg, #cbd5e155 1px, transparent 1px); background-size: var(--pptxv-grid-size, 10px) var(--pptxv-grid-size, 10px); }
/* \u2500\u2500 View > Rulers \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500
 * The strips are absolutely positioned OUTSIDE the stage wrap (negative
 * offsets), so the slide keeps its exact canvasSize * scale box and the
 * selection overlay (inset: 0 on the same wrap) stays aligned with it. That
 * costs two rules while rulers are on: the wrap must stop clipping (it is
 * overflow: hidden so slide content never bleeds) and must reserve a gutter
 * for the strips to occupy. Scoped to the non-presenting root because rulers
 * are an editing aid and the slide show restores the clip. */
.pptxv.pptxv-showRulers:not(.pptxv-presenting) .pptxv-stage-wrap {
	overflow: visible;
	margin: 20px 0 0 20px;
}
.pptxv-ruler-corner {
	position: absolute;
	top: -20px;
	left: -20px;
	z-index: 7;
	width: 20px;
	height: 20px;
	background: var(--pptx-muted, #f1f5f9);
	border-right: 1px solid var(--pptx-border, #cbd5e1);
	border-bottom: 1px solid var(--pptx-border, #cbd5e1);
}
.pptxv-ruler-corner[hidden] { display: none; }
.pptxv-ruler {
	position: absolute;
	z-index: 7;
	display: block;
	-webkit-user-select: none;
	user-select: none;
	touch-action: none;
}
.pptxv-ruler-h { top: -20px; left: 0; }
.pptxv-ruler-v { top: 0; left: -20px; }
.pptxv-ruler-h.is-draggable { cursor: row-resize; }
.pptxv-ruler-v.is-draggable { cursor: col-resize; }
.pptxv-ruler-bg { fill: var(--pptx-muted, #f1f5f9); }
.pptxv-ruler-edge { stroke: var(--pptx-border, #cbd5e1); stroke-width: 1; }
.pptxv-ruler-tick { stroke: var(--pptx-muted-foreground, #94a3b8); }
.pptxv-ruler-highlight { fill: var(--pptx-primary, #2563eb); opacity: 0.2; }
.pptxv-ruler-label { fill: var(--pptx-muted-foreground, #94a3b8); font-family: system-ui, sans-serif; }
.pptxv-alignment-guide { position: absolute; z-index: 6; pointer-events: none; background: #00a6ff; }
.pptxv-alignment-guide.is-h { left: 0; right: 0; height: 1px; }
.pptxv-alignment-guide.is-v { top: 0; bottom: 0; width: 1px; }
/* Draggable + double-click-to-remove (View > Guides, editable + not presenting). */
.pptxv-alignment-guide.is-interactive { pointer-events: auto; }
.pptxv-alignment-guide.is-interactive.is-h { cursor: row-resize; }
.pptxv-alignment-guide.is-interactive.is-v { cursor: col-resize; }
/* Colour swatch control (native <input type=color>, used by the inspector). */
.pptxv-color {
	display: inline-flex;
	align-items: center;
	justify-content: center;
	width: 28px;
	height: 28px;
	border-radius: var(--pptx-radius);
	cursor: pointer;
}
.pptxv-color:hover { background: var(--pptx-accent); }
.pptxv-color.is-disabled { opacity: 0.4; cursor: default; }
.pptxv-color-input {
	width: 20px;
	height: 20px;
	padding: 0;
	border: 1px solid var(--pptx-border);
	border-radius: 4px;
	background: none;
	cursor: pointer;
}
.pptxv-color-input:disabled { cursor: default; }

/* Numeric field */
.pptxv-field {
	display: inline-flex;
	align-items: center;
	gap: 4px;
	font-size: 12px;
	color: var(--pptx-muted-foreground);
}
.pptxv-field-label { white-space: nowrap; }
.pptxv-field-input {
	width: 64px;
	height: 26px;
	padding: 2px 6px;
	border: 1px solid var(--pptx-input);
	border-radius: var(--pptx-radius);
	background: var(--pptx-background);
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 12px;
}
.pptxv-field-compact .pptxv-field-input { width: 48px; }
.pptxv-field-input:focus-visible { outline: 2px solid var(--pptx-ring); outline-offset: -1px; }
.pptxv-field-input:disabled { opacity: 0.5; }

/* \u2500\u2500 Property inspector \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-inspector {
	flex: none;
	width: 288px;
	overflow-y: auto;
	border-left: 1px solid var(--pptx-border);
	background: var(--pptx-card);
	color: var(--pptx-card-foreground);
	font-size: 12px;
}
.pptxv-inspector[hidden] { display: none; }
/* React-style tab strip: [Elements | Properties | Comments]. */
.pptxv-inspector-tabs {
	display: flex;
	align-items: center;
	gap: 2px;
	padding: 6px 8px;
	border-bottom: 1px solid var(--pptx-border);
}
.pptxv-inspector-tab {
	display: inline-flex;
	align-items: center;
	gap: 4px;
	padding: 4px 8px;
	border: none;
	border-radius: 4px;
	background: var(--pptx-muted);
	color: var(--pptx-muted-foreground);
	font: inherit;
	font-size: 11px;
	cursor: pointer;
}
.pptxv-inspector-tab svg { flex: none; width: 14px; height: 14px; }
.pptxv-inspector-tab:hover { color: var(--pptx-foreground); background: var(--pptx-accent); }
.pptxv-inspector-tab.is-active { background: var(--pptx-primary); color: var(--pptx-primary-foreground, #fff); }
/* Below this width, matches isDensePanelCompact()/MOBILE_BREAKPOINT (768) in
   pptx-viewer-shared: getDensePanelTouchTargetPx(width) returns
   MIN_TOUCH_TARGET_PX (44), so the Elements/Properties/Comments tab buttons
   clear a touch-sized hit area. This binding's inspector pane has no inline
   close button (its visibility is toggled elsewhere), so there is nothing
   else to size here. */
@media (max-width: 767px) {
	.pptxv-inspector-tab { min-height: 44px; }
}
/* Elements tab: layer-order rows. */
.pptxv-inspector-layer-list { display: flex; flex-direction: column; gap: 2px; }
.pptxv-inspector-layer-row {
	display: flex;
	align-items: center;
	gap: 8px;
	width: 100%;
	padding: 4px 8px;
	border: none;
	border-radius: 4px;
	background: transparent;
	color: inherit;
	font: inherit;
	text-align: left;
	cursor: pointer;
}
.pptxv-inspector-layer-row:hover { background: var(--pptx-muted); }
.pptxv-inspector-layer-row.is-selected { background: color-mix(in srgb, var(--pptx-primary) 25%, transparent); color: var(--pptx-primary); }
.pptxv-inspector-layer-num { min-width: 16px; color: var(--pptx-muted-foreground); text-align: right; }
.pptxv-inspector-layer-label { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
/* No-selection Properties deck panel + Comments tab. */
.pptxv-inspector-row-value { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; text-align: right; }
.pptxv-inspector-deck[hidden] { display: none; }
.pptxv-inspector-deck-btn {
	width: 100%;
	margin-top: 4px;
	padding: 5px 8px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-muted);
	color: inherit;
	font: inherit;
	font-size: 11px;
	cursor: pointer;
}
.pptxv-inspector-deck-btn:hover { background: var(--pptx-accent); }
.pptxv-inspector-deck-btn:disabled { opacity: 0.5; cursor: default; }
.pptxv-inspector-deck-btn-row { display: grid; grid-template-columns: repeat(2, 1fr); gap: 6px; }
/* SLIDE SIZE card: the Landscape / Portrait segmented toggle. */
.pptxv-slide-size-orientation { display: grid; grid-template-columns: repeat(2, 1fr); gap: 6px; margin: 6px 0; }
.pptxv-slide-size-orientation button {
	padding: 5px 8px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-muted);
	color: inherit;
	font: inherit;
	font-size: 11px;
	cursor: pointer;
}
.pptxv-slide-size-orientation button:hover:not(:disabled) { background: var(--pptx-accent); }
.pptxv-slide-size-orientation button.is-active {
	border-color: var(--pptx-primary);
	background: var(--pptx-primary);
	color: var(--pptx-primary-foreground, #fff);
}
.pptxv-slide-size-orientation button:disabled { opacity: 0.5; cursor: default; }
.pptxv-inspector-theme-select { width: 100%; margin-bottom: 6px; }
.pptxv-inspector-override-rows { display: flex; flex-direction: column; gap: 5px; margin-top: 6px; }
.pptxv-inspector-override-row { display: grid; grid-template-columns: minmax(0, 1fr) 14px minmax(0, 1fr); align-items: center; gap: 6px; }
.pptxv-inspector-override-row .pptxv-inspector-row-label { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.pptxv-inspector-override-swatch {
	width: 14px;
	height: 14px;
	border: 1px solid var(--pptx-border);
	border-radius: 3px;
	flex-shrink: 0;
}
.pptxv-inspector-comment { padding: 6px 0; border-bottom: 1px solid color-mix(in srgb, var(--pptx-border) 60%, transparent); }
.pptxv-inspector-comment.is-resolved { opacity: 0.6; }
.pptxv-inspector-comment-meta { font-size: 11px; font-weight: 600; }
.pptxv-inspector-comment-text { margin: 2px 0 4px; }
.pptx-comment-mention { border-radius: 3px; padding: 0 2px; font-weight: 600; color: var(--pptx-primary, #6366f1); background: color-mix(in srgb, var(--pptx-primary, #6366f1) 15%, transparent); }
.pptxv-inspector-comment-actions { display: flex; gap: 6px; }
.pptxv-inspector-comment-action {
	padding: 2px 6px;
	border: none;
	border-radius: 4px;
	background: var(--pptx-muted);
	color: var(--pptx-muted-foreground);
	font: inherit;
	font-size: 10px;
	cursor: pointer;
}
.pptxv-inspector-comment-action:hover { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-inspector-comment-add[hidden] { display: none; }
.pptxv-inspector-comment-input {
	width: 100%;
	margin-top: 6px;
	padding: 6px 8px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-background);
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 12px;
	resize: vertical;
}
.pptxv-inspector-body { padding: 10px 12px; }
.pptxv-inspector-body[hidden] { display: none; }
.pptxv-inspector-empty { color: var(--pptx-muted-foreground); margin: 0; }
.pptxv-inspector-empty[hidden] { display: none; }
.pptxv-inspector-muted-text { font-size: 11px; color: var(--pptx-muted-foreground); }
.pptxv-ole-info { display: flex; flex-direction: column; gap: 6px; font-size: 11px; }
.pptxv-ole-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.pptxv-ole-row[hidden] { display: none; }
.pptxv-ole-row span:first-child { color: var(--pptx-muted-foreground); }
.pptxv-ole-value { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.pptxv-ole-badge {
	display: inline-flex;
	align-items: center;
	border-radius: 999px;
	padding: 1px 8px;
	font-size: 10px;
	font-weight: 500;
	background: rgba(34, 197, 94, 0.2);
	color: #4ade80;
}
.pptxv-ole-badge.is-linked { background: rgba(59, 130, 246, 0.2); color: #60a5fa; }
/*
 * A section is a CARD, the way React's inspector draws one (rounded, bordered,
 * card background, 8px of padding). Left as a bare bottom margin, the panel
 * read as one unbroken column of loose labels with nothing tying a heading to
 * the fields under it.
 */
.pptxv-inspector-section {
	margin-bottom: 10px;
	padding: 8px;
	border: 1px solid var(--pptx-border);
	border-radius: 6px;
	background: var(--pptx-card);
	color: var(--pptx-card-foreground);
}
.pptxv-inspector-section[hidden] { display: none; }
.pptxv-inspector-section-title {
	margin: 0 0 6px;
	font-size: 11px;
	font-weight: 600;
	text-transform: uppercase;
	letter-spacing: 0.04em;
	color: var(--pptx-muted-foreground);
}
.pptxv-inspector-lock-row {
	display: flex;
	align-items: center;
	justify-content: space-between;
}
.pptxv-inspector-lock-row .pptxv-inspector-section-title { margin: 0; }
.pptxv-inspector-lock-btn.is-active { color: #f59e0b; }
.pptxv-inspector-grid {
	display: grid;
	grid-template-columns: repeat(2, 1fr);
	gap: 6px 8px;
}
.pptxv-inspector-grid .pptxv-field { justify-content: space-between; }
.pptxv-inspector-grid .pptxv-field-input { width: 100%; }
.pptxv-inspector-row {
	display: flex;
	align-items: center;
	gap: 6px;
	margin-bottom: 8px;
}
.pptxv-inspector-row-label { color: var(--pptx-muted-foreground); }
.pptxv-inspector-fields-section { display: flex; flex-direction: column; gap: 4px; padding: 4px 0; border-bottom: 1px solid var(--pptx-border); }
.pptxv-inspector-fields-section:last-child { border-bottom: none; }
.pptxv-inspector-fields-title { font-size: 11px; font-weight: 600; color: var(--pptx-muted-foreground); }
/* Fill & Stroke: one group per target (picker, theme grid, recent colours). */
.pptxv-inspector-color-group { display: flex; flex-direction: column; gap: 4px; margin-bottom: 10px; }
.pptxv-inspector-color-group > .pptxv-inspector-row { margin-bottom: 0; }
.pptxv-inspector-color-group > .pptxv-inspector-row > .pptxv-inspector-row-label { min-width: 32px; font-weight: 600; color: var(--pptx-foreground); }

/* Table quick-style preset swatch gallery. */
.pptxv-table-presets-label { display: block; margin: 8px 0 4px; font-size: 10px; color: var(--pptx-muted-foreground); }
.pptxv-table-presets-grid { display: grid; grid-template-columns: repeat(3, 1fr); gap: 6px; margin-bottom: 8px; }
.pptxv-table-preset-swatch {
	display: flex;
	flex-direction: column;
	height: 40px;
	padding: 0;
	overflow: hidden;
	border: 1px solid var(--pptx-border);
	border-radius: 5px;
	background: none;
	cursor: pointer;
}
.pptxv-table-preset-swatch:hover { border-color: var(--pptx-primary); }
.pptxv-table-preset-swatch span { flex: 1; }
.pptxv-table-preset-swatch span:last-child { border-top: 1px solid; }

/* Compact SmartArt layout switcher and editable text pane. */
.pptxv-smartart-label { display: block; margin-bottom: 6px; color: var(--pptx-muted-foreground); }
.pptxv-smartart-layout-grid { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 5px; margin-bottom: 10px; }
.pptxv-smartart-layout-button {
	min-width: 0;
	padding: 6px 3px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: transparent;
	color: var(--pptx-muted-foreground);
	font: inherit;
	font-size: 10px;
	cursor: pointer;
	overflow: hidden;
	text-overflow: ellipsis;
}
.pptxv-smartart-layout-button:hover { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-smartart-layout-button.is-active { border-color: var(--pptx-primary); background: color-mix(in srgb, var(--pptx-primary) 16%, transparent); color: var(--pptx-primary); }
/* Select / checkbox / range fields (text/image/table inspector sections). */
.pptxv-field-select,
.pptxv-field-checkbox,
.pptxv-field-range {
	display: flex;
	align-items: center;
	justify-content: space-between;
	gap: 8px;
	margin-bottom: 8px;
}
.pptxv-field-checkbox { justify-content: flex-start; }
.pptxv-field-checkbox .pptxv-field-label { order: 2; }
.pptxv-field-select-input {
	height: 26px;
	padding: 2px 6px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-background);
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 12px;
}
.pptxv-field-select-input:disabled { opacity: 0.5; }
.pptxv-field-range { flex-direction: column; align-items: stretch; }
.pptxv-inspector-fields { display: flex; flex-direction: column; }
.pptxv-inspector-fields-wide { grid-column: 1 / -1; }
.pptxv-inspector-gallery { display: grid; gap: 3px; }
.pptxv-inspector-gallery-grid { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 4px; }
.pptxv-inspector-gallery-item { display: flex; flex-direction: column; align-items: center; gap: 2px; padding: 2px; border: 1px solid var(--pptxv-border, var(--office-border, #d1d5db)); border-radius: 4px; background: none; color: inherit; cursor: pointer; }
.pptxv-inspector-gallery-item.is-active { border-color: var(--pptxv-accent, var(--office-accent, #2563eb)); }
.pptxv-inspector-gallery-preview { width: 100%; height: 32px; border-radius: 3px; background: var(--pptxv-muted, var(--office-surface, #f3f4f6)) center / cover no-repeat; }
.pptxv-inspector-gallery-caption { width: 100%; overflow: hidden; font-size: 9px; text-align: center; text-overflow: ellipsis; white-space: nowrap; }
.pptxv-duotone-presets { display: flex; flex-wrap: wrap; gap: 4px; margin-bottom: 8px; }
.pptxv-duotone-preset { width: 24px; height: 24px; padding: 0; border: 1px solid var(--pptx-border); border-radius: 50%; cursor: pointer; }
.pptxv-duotone-preset:disabled { opacity: 0.5; cursor: default; }
.pptxv-field-text { flex-direction: column; align-items: stretch; margin-bottom: 8px; }
.pptxv-field-text .pptxv-field-input { width: 100%; height: auto; min-height: 26px; box-sizing: border-box; resize: vertical; }
.pptxv-field-range-row { display: flex; align-items: center; gap: 8px; }
.pptxv-field-range-row input[type='range'] { flex: 1; }
.pptxv-field-range-readout {
	min-width: 34px;
	text-align: right;
	color: var(--pptx-muted-foreground);
	font-variant-numeric: tabular-nums;
}

/* Gradient fill sub-panel (Fill & Stroke section). */
.pptxv-inspector-gradient { margin: 4px 0 8px; padding-left: 4px; border-left: 2px solid var(--pptx-border); }
.pptxv-inspector-gradient[hidden] { display: none; }
.pptxv-inspector-gradient-stops { display: flex; flex-direction: column; gap: 4px; margin: 6px 0; }

/* Presentation mode hides all editing chrome (the ribbon is covered by
 * \`.pptxv.pptxv-presenting .pptxv-ribbon\` in css.ts). */
.pptxv.pptxv-presenting .pptxv-inspector { display: none; }

/* \u2500\u2500 Accessibility checker \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-accessibility-panel {
	position: absolute;
	top: 56px;
	right: 12px;
	z-index: 20;
	width: min(360px, calc(100% - 24px));
	max-height: min(560px, calc(100% - 72px));
	overflow: auto;
	border: 1px solid var(--pptx-border);
	border-radius: calc(var(--pptx-radius) + 2px);
	background: var(--pptx-card);
	color: var(--pptx-card-foreground);
	box-shadow: 0 16px 36px rgb(0 0 0 / 20%);
}
.pptxv-accessibility-panel[hidden] { display: none; }
.pptxv-accessibility-header { display: flex; align-items: center; justify-content: space-between; padding: 12px; border-bottom: 1px solid var(--pptx-border); }
.pptxv-accessibility-title { margin: 0; font-size: 13px; }
.pptxv-accessibility-close { border: 0; border-radius: var(--pptx-radius); background: transparent; color: var(--pptx-foreground); cursor: pointer; font: inherit; font-size: 12px; padding: 4px 7px; }
.pptxv-accessibility-close:hover { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-accessibility-summary { margin: 0; padding: 8px 12px; color: var(--pptx-muted-foreground); font-size: 11px; }
.pptxv-accessibility-list { padding: 0 8px 8px; }
.pptxv-accessibility-group { margin-top: 8px; }
.pptxv-accessibility-group-title { margin: 0 4px 5px; color: var(--pptx-muted-foreground); font-size: 10px; letter-spacing: .05em; text-transform: uppercase; }
.pptxv-accessibility-issue { display: grid; width: 100%; grid-template-columns: 1fr auto; gap: 3px 10px; margin: 3px 0; padding: 8px; border: 0; border-left: 3px solid var(--pptx-border); border-radius: var(--pptx-radius); background: var(--pptx-muted); color: inherit; cursor: pointer; font: inherit; text-align: left; }
.pptxv-accessibility-group.is-error .pptxv-accessibility-issue { border-left-color: #d64545; }
.pptxv-accessibility-group.is-warning .pptxv-accessibility-issue { border-left-color: #d9911b; }
.pptxv-accessibility-group.is-tip .pptxv-accessibility-issue { border-left-color: #4b8bc5; }
.pptxv-accessibility-issue:hover { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-accessibility-issue-type { font-size: 11px; }
.pptxv-accessibility-issue-message { grid-column: 1 / -1; color: var(--pptx-muted-foreground); font-size: 11px; line-height: 1.35; }
.pptxv-accessibility-issue:hover .pptxv-accessibility-issue-message { color: inherit; }
.pptxv-accessibility-issue-slide { color: var(--pptx-muted-foreground); font-size: 10px; }
.pptxv-accessibility-empty { margin: 12px 4px; color: var(--pptx-muted-foreground); font-size: 12px; text-align: center; }
.pptxv.pptxv-presenting .pptxv-accessibility-panel { display: none; }

/* \u2500\u2500 Keyboard-shortcut cheat sheet ("?") \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-shortcuts-panel {
	position: absolute;
	top: 56px;
	right: 12px;
	z-index: 40;
	width: min(384px, calc(100% - 24px));
	overflow: hidden;
	border: 1px solid var(--pptx-border);
	border-radius: calc(var(--pptx-radius) + 2px);
	background: var(--pptx-card);
	color: var(--pptx-card-foreground);
	box-shadow: 0 18px 50px rgb(0 0 0 / 30%);
}
.pptxv-shortcuts-panel[hidden] { display: none; }
.pptxv-shortcuts-header { display: flex; align-items: center; justify-content: space-between; padding: 9px 12px; border-bottom: 1px solid var(--pptx-border); }
.pptxv-shortcuts-title { margin: 0; font-size: 11px; font-weight: 600; letter-spacing: .08em; text-transform: uppercase; }
.pptxv-shortcuts-close { border: 0; border-radius: var(--pptx-radius); background: transparent; color: var(--pptx-foreground); cursor: pointer; font: inherit; font-size: 11px; padding: 5px 8px; }
.pptxv-shortcuts-close:hover { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-shortcuts-list { max-height: 280px; overflow: auto; padding: 8px; }
.pptxv-shortcuts-row { display: flex; align-items: center; justify-content: space-between; gap: 14px; padding: 7px 9px; border-radius: var(--pptx-radius); font-size: 12px; }
.pptxv-shortcuts-row:nth-child(odd) { background: var(--pptx-muted); }
.pptxv-shortcuts-keys { color: var(--pptx-muted-foreground); font: 11px ui-monospace, SFMono-Regular, Menlo, monospace; white-space: nowrap; }
.pptxv.pptxv-presenting .pptxv-shortcuts-panel { display: none; }

/* \u2500\u2500 Canvas right-click menu \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
/* Positioned at the pointer in viewport coordinates, so it is fixed rather
 * than absolute; it is mounted into the .pptxv root (not the body) so a host
 * ViewerTheme's inline --pptx-* overrides reach it. Every colour still carries
 * a literal fallback for the body-mounted case. */
.pptxv-context-menu {
	position: fixed;
	z-index: 1150;
	min-width: 184px;
	max-height: min(70vh, 560px);
	overflow-y: auto;
	padding: 4px;
	border: 1px solid var(--pptx-border, #e2e8f0);
	border-radius: 8px;
	background: var(--pptx-popover, var(--pptx-card, #ffffff));
	color: var(--pptx-popover-foreground, var(--pptx-card-foreground, #0f172a));
	box-shadow: 0 8px 24px rgb(0 0 0 / 24%);
}
.pptxv-context-menu-item {
	display: flex;
	align-items: center;
	width: 100%;
	padding: 6px 10px;
	border: none;
	border-radius: 6px;
	background: transparent;
	color: inherit;
	font: inherit;
	font-size: 0.8125rem;
	text-align: left;
	cursor: pointer;
}
.pptxv-context-menu-item:hover:not(:disabled) { background: var(--pptx-accent, #eef2f7); color: var(--pptx-accent-foreground, inherit); }
.pptxv-context-menu-item:disabled { opacity: .45; cursor: default; }
.pptxv-context-menu-item.is-danger { color: #d64545; }
.pptxv-context-menu-item.is-danger:hover:not(:disabled) { background: #d6454518; color: #d64545; }
.pptxv-context-menu-separator { height: 1px; margin: 4px 6px; background: var(--pptx-border, #e2e8f0); }

/* Floating value readout shown while a chart data point is dragged on canvas. */
.pptxv-chart-drag-badge {
	position: absolute;
	top: 4px;
	right: 4px;
	padding: 1px 6px;
	border-radius: 4px;
	background: #1e293b;
	color: #f8fafc;
	font-size: 10px;
	line-height: 1.5;
	pointer-events: none;
}

/* Inline title editor opened by double-clicking a chart's title. */
.pptxv-chart-title-input {
	position: absolute;
	left: 50%;
	top: 2px;
	transform: translateX(-50%);
	z-index: 10;
	width: 60%;
	box-sizing: border-box;
	text-align: center;
	font-size: 11px;
	padding: 2px 4px;
	border: 1px solid #cbd5e1;
	border-radius: 4px;
	background: #ffffff;
	color: #0f172a;
	box-shadow: 0 1px 2px rgba(0, 0, 0, 0.2);
}

/* Touch target: matches MIN_TOUCH_TARGET_PX (44) from pptx-viewer-shared's
   render/responsive module, below MOBILE_BREAKPOINT (768). The \`!important\`
   is load-bearing: this button lives inside \`.pptxv\`, so it is also matched
   by css.ts's baseline \`.pptxv :is(button, [role='button'])... { min-width:
   24px; min-height: 24px; }\`, whose chained :not() pseudo-classes give it
   higher specificity than a plain class selector. */
@media (max-width: 767px) {
	.pptxv-inspector-deck-btn { min-height: 44px !important; }
	.pptxv-inspector-tab { min-height: 44px !important; }
	.pptxv-inspector-lock-btn { min-width: 44px !important; min-height: 44px !important; }
	/* \`.pptxv-field-select-input\` (controls-extra.ts's shared \`makeSelectField\`
	   factory) backs many inspector <select> rows (Shape Type, ...), so fixing
	   it once here reaches all of them. A <select>, not a <button>, so css.ts's
	   button-only baseline does not apply and no \`!important\` is needed. */
	.pptxv-field-select-input { min-height: 44px; }
	/* Table style presets (table-section.ts): a 3-column gallery of named,
	   individually-labelled preview tiles ("Medium 1", ...) - plenty of room
	   per column to grow past its 40px desktop height, unlike a dense colour
	   swatch grid, so it gets the WCAG target rather than an exemption. */
	.pptxv-table-preset-swatch { height: 44px !important; }
}
`;var Rx=`
.pptxv-eqdlg-root[hidden] { display: none; }
.pptxv-eqdlg-backdrop { position: fixed; inset: 0; z-index: 1200; border: 0; background: rgb(0 0 0 / .55); }
.pptxv-eqdlg { position: fixed; z-index: 1201; top: 50%; left: 50%; display: flex; flex-direction: column; gap: 12px; width: min(600px, calc(100vw - 32px)); max-height: 85vh; overflow-y: auto; transform: translate(-50%, -50%); padding: 16px; border: 1px solid var(--pptx-border); border-radius: 10px; background: var(--pptx-background); color: var(--pptx-foreground); box-shadow: 0 24px 70px rgb(0 0 0 / .34); }
.pptxv-eqdlg-header { display: flex; align-items: center; justify-content: space-between; }
.pptxv-eqdlg-header h2 { margin: 0; font-size: 14px; }
.pptxv-eqdlg-close { border: 0; background: transparent; color: var(--pptx-muted-foreground); font-size: 18px; cursor: pointer; border-radius: var(--pptx-radius); padding: 0 6px; }
.pptxv-eqdlg-close:hover { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-eqdlg-preview { display: flex; align-items: center; justify-content: center; min-height: 72px; padding: 12px; border: 1px solid var(--pptx-border); border-radius: var(--pptx-radius); background: var(--pptx-muted); font-size: 22px; font-family: 'Cambria Math', 'STIX Two Math', serif; }
.pptxv-eqdlg-preview.is-empty { font-size: 12px; font-style: italic; font-family: inherit; color: var(--pptx-muted-foreground); }
.pptxv-eqdlg-field { display: flex; flex-direction: column; gap: 5px; }
.pptxv-eqdlg-label { font-size: 11px; font-weight: 500; color: var(--pptx-muted-foreground); }
.pptxv-eqdlg-input { width: 100%; padding: 6px 8px; border: 1px solid var(--pptx-border); border-radius: var(--pptx-radius); background: var(--pptx-muted); color: inherit; font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; font-size: 12px; resize: vertical; }
.pptxv-eqdlg-input:disabled { opacity: 0.4; }
.pptxv-eqdlg-hint { font-size: 10px; color: var(--pptx-muted-foreground); }
.pptxv-eqdlg-grid { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 6px; }
.pptxv-eqdlg-template { display: flex; flex-direction: column; align-items: center; gap: 4px; padding: 7px; border: 1px solid var(--pptx-border); border-radius: var(--pptx-radius); background: var(--pptx-muted); color: inherit; cursor: pointer; }
.pptxv-eqdlg-template:hover { background: var(--pptx-accent); }
.pptxv-eqdlg-template.is-active { border-color: var(--pptx-primary); background: color-mix(in srgb, var(--pptx-primary) 14%, transparent); }
.pptxv-eqdlg-template-math { display: flex; align-items: center; justify-content: center; height: 28px; overflow: hidden; font-size: 13px; font-family: 'Cambria Math', 'STIX Two Math', serif; }
.pptxv-eqdlg-template-label { width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; text-align: center; font-size: 9px; color: var(--pptx-muted-foreground); }
.pptxv-eqdlg-footer { display: flex; justify-content: flex-end; gap: 7px; }
@media (max-width: 767px) { .pptxv-eqdlg { top: auto; bottom: 0; width: 100%; max-height: 88dvh; transform: translateX(-50%); border-radius: 16px 16px 0 0; } }
`;var Mx=`
.pptxv-info-overlay{position:fixed;inset:0;z-index:220;display:grid;place-items:center;background:#0009}.pptxv-info-scrim{position:absolute;inset:0;width:100%;height:100%;border:0;background:transparent}.pptxv-info-dialog{position:relative;width:min(460px,calc(100vw - 32px));max-height:80vh;overflow:auto;border:1px solid var(--pptx-border);border-radius:12px;background:var(--pptx-card);color:var(--pptx-card-foreground);box-shadow:0 24px 80px #0008}.pptxv-info-dialog header,.pptxv-info-dialog footer{display:flex;align-items:center;gap:8px;padding:14px 18px;border-bottom:1px solid var(--pptx-border)}.pptxv-info-dialog header{justify-content:space-between}.pptxv-info-dialog h2,.pptxv-info-dialog h3,.pptxv-info-dialog p{margin:0}.pptxv-info-dialog h2{font-size:14px}.pptxv-info-dialog h3{font-size:12px}.pptxv-info-body{display:grid;gap:14px;padding:18px}.pptxv-info-dialog button,.pptxv-info-dialog input{border:1px solid var(--pptx-border);border-radius:6px;padding:7px 9px;background:var(--pptx-muted);color:inherit}.pptxv-info-dialog .is-primary{background:var(--pptx-primary);color:#fff}.pptxv-info-dialog .is-danger,.pptxv-info-error,.pptxv-info-row em.is-missing{color:#f87171}.pptxv-info-description,.pptxv-info-status,.pptxv-info-field span{color:var(--pptx-muted-foreground);font-size:12px}.pptxv-info-toggle{display:flex;align-items:center;gap:9px;font-size:12px}.pptxv-info-list{display:grid;gap:6px;max-height:280px;overflow:auto}.pptxv-info-row{display:flex;align-items:center;justify-content:space-between;gap:10px;padding:9px 10px;border-radius:8px;background:var(--pptx-muted);font-size:12px}.pptxv-info-badges{display:flex;align-items:center;gap:7px}.pptxv-info-badges b{padding:2px 5px;border-radius:4px;background:#16653455;color:#86efac;font-size:10px}.pptxv-info-badges em{color:#4ade80;font-style:normal}.pptxv-info-notice{display:flex;gap:10px;padding:12px;border:1px solid var(--pptx-border);border-radius:9px;background:var(--pptx-muted);font-size:12px}.pptxv-info-notice.is-signed,.pptxv-info-protected{border-color:#15803d66;background:#14532d33;color:#86efac}.pptxv-info-notice.is-warning{border-color:#b4530966;background:#78350f33;color:#fde68a}.pptxv-info-notice.is-danger{border-color:#b91c1c66;background:#7f1d1d33;color:#fca5a5}.pptxv-info-signature-state{font-style:normal;white-space:nowrap}.pptxv-info-signature-state.is-signed{color:#4ade80}.pptxv-info-signature-state.is-warning{color:#fbbf24}.pptxv-info-notice b{display:grid;width:20px;height:20px;flex:none;place-items:center;border:1px solid currentColor;border-radius:50%}.pptxv-info-protected{padding:9px;border:1px solid;border-radius:7px;font-size:12px}.pptxv-info-field{display:grid;gap:5px}.pptxv-info-strength{color:#eab308;letter-spacing:3px}.pptxv-info-error{min-height:14px;font-size:11px}.pptxv-info-spacer{flex:1}.pptxv-info-dialog footer{border-top:1px solid var(--pptx-border);border-bottom:0}
.pptxv-version-history{position:absolute;z-index:210;inset:0 0 0 auto;display:flex;width:min(320px,100%);flex-direction:column;border-left:1px solid var(--pptx-border);background:var(--pptx-background);color:var(--pptx-foreground);box-shadow:-18px 0 48px #0005}.pptxv-version-history>header{display:flex;min-height:48px;align-items:center;gap:9px;padding:0 12px;border-bottom:1px solid var(--pptx-border)}.pptxv-version-history h2{flex:1;margin:0;font-size:14px}.pptxv-version-history button{border:0;border-radius:6px;padding:6px 9px;background:transparent;color:inherit}.pptxv-version-history button:hover{background:var(--pptx-accent)}.pptxv-version-content{flex:1;overflow:auto;color:var(--pptx-muted-foreground);font-size:12px}.pptxv-version-empty{padding:32px 14px;text-align:center}.pptxv-version-content article{display:grid;grid-template-columns:1fr auto;gap:4px 12px;padding:14px;border-bottom:1px solid var(--pptx-border)}.pptxv-version-content article strong{color:var(--pptx-foreground);font-weight:500}.pptxv-version-content article p{grid-column:1/-1;margin:0;font-size:10px}.pptxv-version-content article footer{grid-column:1/-1;display:flex;gap:6px;margin-top:8px}.pptxv-version-content .is-primary{background:color-mix(in srgb,var(--pptx-primary) 20%,transparent);color:var(--pptx-primary)}.pptxv-version-content .is-danger{color:#f87171}@media(max-width:600px){.pptxv-info-dialog{position:fixed;inset:auto 0 0;width:100%;max-height:88dvh;border-radius:16px 16px 0 0}.pptxv-version-history{position:fixed;top:auto;height:min(72dvh,560px);border-top:1px solid var(--pptx-border);border-left:0}}
`;var Dx=`
.pptxv-inspector { font-family: var(--pptx-font, var(--office-font, system-ui, sans-serif)); }
/* \u2500\u2500 Inspector baseline for bare form markup \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-inspector :where(input:not([type='checkbox']):not([type='radio']):not([type='color']):not([type='range']):not([type='file']):not([type='button']):not([type='submit']):not([type='reset']):not([type='hidden']), textarea) {
	box-sizing: border-box;
	min-width: 0;
	height: 26px;
	margin: 0;
	padding: 2px 6px;
	border: 1px solid var(--pptx-input);
	border-radius: var(--pptx-radius);
	background: var(--pptx-background);
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 12px;
}
.pptxv-inspector :where(textarea) {
	display: block;
	width: 100%;
	height: auto;
	min-height: 52px;
	resize: vertical;
}
.pptxv-inspector :where(input, textarea)::placeholder { color: var(--pptx-muted-foreground); opacity: 1; }
.pptxv-inspector :where(input, textarea):disabled { opacity: 0.5; }
.pptxv-inspector :where(input[type='color']) {
	box-sizing: border-box;
	flex: none;
	width: 28px;
	height: 20px;
	margin: 0;
	padding: 0;
	border: 1px solid var(--pptx-border);
	border-radius: 4px;
	background: none;
	cursor: pointer;
}
.pptxv-inspector :where(fieldset) {
	min-width: 0;
	margin: 0 0 8px;
	padding: 0;
	border: 0;
}
.pptxv-inspector :where(legend) {
	margin-bottom: 4px;
	padding: 0;
	color: var(--pptx-foreground);
	font-size: 11px;
	font-weight: 600;
}

/* One field per row: caption on the left, control on the right. A checkbox
   or radio goes first and its caption follows it, as in PowerPoint's panes.
   Only unclassed labels (and the chart helpers' field classes, which carry no
   rule of their own) take part: a classed label such as \`.pptxv-field\` has its
   own layout, and these flex declarations would otherwise leak into it. */
.pptxv-inspector-section :where(label:not([class]), .pptxv-exhaustive-field, .pptxv-chart-filters-range-field) {
	display: flex;
	flex-wrap: wrap;
	align-items: center;
	gap: 4px 8px;
	min-width: 0;
	margin-bottom: 6px;
	color: var(--pptx-muted-foreground);
	font-size: 11px;
}
/* A field toggled off with the hidden attribute must stay off: the flex
   display above would otherwise override the user-agent display: none. */
.pptxv-inspector-section :where(label:not([class]), .pptxv-exhaustive-field, .pptxv-chart-filters-range-field)[hidden] { display: none; }
.pptxv-inspector-section :where(label:not([class]), .pptxv-exhaustive-field, .pptxv-chart-filters-range-field) > :where(input, textarea, select, pptx-ui-select) {
	flex: 0 1 60%;
	margin-left: auto;
}
.pptxv-inspector-section :where(label:not([class]), .pptxv-exhaustive-field, .pptxv-chart-filters-range-field) > :where(input[type='color']) {
	flex: none;
	margin-left: auto;
}
.pptxv-inspector-section :where(label:not([class]), .pptxv-exhaustive-field, .pptxv-chart-filters-range-field) > :where(pptx-ui-checkbox, pptx-ui-radio, input[type='checkbox'], input[type='radio']) {
	flex: none;
	order: -1;
}
.pptxv-inspector-section :where(label:not([class]), .pptxv-exhaustive-field, .pptxv-chart-filters-range-field) > :where(textarea) {
	flex-basis: 100%;
	margin-left: 0;
}

/* Chart sub-blocks: a gap and a rule between the groups instead of one run. */
.pptxv-inspector :where(.pptxv-chart-advanced, .pptxv-chart-exhaustive, .pptxv-chart-subtype, .pptxv-chart-filters, .pptxv-chart-usershapes) {
	margin-top: 8px;
	padding-top: 8px;
	border-top: 1px solid var(--pptx-border);
}
.pptxv-inspector :where(.pptxv-chart-advanced, .pptxv-chart-exhaustive, .pptxv-chart-subtype, .pptxv-chart-filters, .pptxv-chart-usershapes)[hidden] { display: none; }
.pptxv-inspector :where(.pptxv-chart-advanced, .pptxv-chart-exhaustive, .pptxv-chart-filters, .pptxv-chart-usershapes) :where(button:not([class]), .pptxv-chart-clear-series-color) {
	min-height: 24px;
	padding: 2px 8px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-secondary);
	color: var(--pptx-secondary-foreground);
	font: inherit;
	font-size: 11px;
	cursor: pointer;
}
.pptxv-inspector :where(.pptxv-chart-clear-series-color) { margin-bottom: 6px; }
.pptxv-inspector :where(.pptxv-chart-clear-series-color)[hidden] { display: none; }
`;var Lx=`
/* \u2500\u2500 Media \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-media-preview {
	display: block;
	width: 100%;
	max-height: 160px;
	margin-bottom: 8px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: #000;
}
.pptxv-media-preview[hidden] { display: none; }
.pptxv-media-poster {
	display: block;
	max-width: 100%;
	max-height: 96px;
	margin-bottom: 8px;
	border-radius: var(--pptx-radius);
	object-fit: contain;
}
.pptxv-media-poster[hidden],
.pptxv-media-poster:not([src]) { display: none; }
.pptxv-media-reset-trim {
	align-self: flex-start;
	margin: 2px 0 8px;
	padding: 2px 8px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-secondary);
	color: var(--pptx-secondary-foreground);
	font: inherit;
	font-size: 11px;
	cursor: pointer;
}
.pptxv-media-reset-trim:disabled { opacity: 0.5; cursor: default; }
.pptxv-media-metadata {
	display: block;
	margin-top: 6px;
	color: var(--pptx-muted-foreground);
	font-size: 10px;
	font-variant-numeric: tabular-nums;
	white-space: pre-line;
}

/* \u2500\u2500 Animation rows \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-effect-sound-row,
.pptxv-after-animation-row {
	display: flex;
	flex-direction: column;
	gap: 4px;
	margin-bottom: 8px;
	color: var(--pptx-muted-foreground);
	font-size: 11px;
}
.pptxv-effect-sound-controls {
	display: flex;
	align-items: center;
	gap: 6px;
	min-width: 0;
}
.pptxv-effect-sound-controls > :first-child { flex: 1; min-width: 0; }
.pptxv-effect-sound-preview {
	flex: none;
	width: 26px;
	height: 26px;
	padding: 0;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-secondary);
	color: var(--pptx-secondary-foreground);
	font-size: 10px;
	cursor: pointer;
}
.pptxv-effect-sound-preview:disabled { opacity: 0.5; cursor: default; }
/* The picker opens from the "Other sound..." option; the input itself stays out of sight. */
.pptxv-effect-sound-file-input {
	position: absolute;
	width: 1px;
	height: 1px;
	overflow: hidden;
	clip-path: inset(50%);
	white-space: nowrap;
}
.pptxv-after-animation-row > label,
.pptxv-after-animation-color {
	display: flex;
	align-items: center;
	justify-content: space-between;
	gap: 8px;
}
.pptxv-after-animation-row > label > :last-child { flex: 0 1 60%; min-width: 0; }
.pptxv-after-animation-color[hidden] { display: none; }

/* \u2500\u2500 Slide size: rescale prompt \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-slide-size-rescale {
	display: grid;
	gap: 6px;
	margin-top: 8px;
	padding: 8px;
	border: 1px solid var(--pptx-primary);
	border-radius: 6px;
	background: color-mix(in srgb, var(--pptx-primary) 8%, transparent);
}
.pptxv-slide-size-rescale[hidden] { display: none; }
.pptxv-slide-size-rescale-title { color: var(--pptx-foreground); font-size: 12px; font-weight: 600; }
.pptxv-slide-size-rescale-description { margin: 0; color: var(--pptx-muted-foreground); font-size: 11px; line-height: 1.4; }
.pptxv-slide-size-rescale-buttons { display: grid; grid-template-columns: repeat(auto-fit, minmax(96px, 1fr)); gap: 6px; }
.pptxv-slide-size-rescale-btn {
	min-height: 28px;
	padding: 4px 8px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-background);
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 11px;
	cursor: pointer;
}
.pptxv-slide-size-rescale-btn:hover { border-color: var(--pptx-primary); background: var(--pptx-accent); }

/* \u2500\u2500 Fill: pattern panel, alt text, tags \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-inspector-pattern {
	display: grid;
	gap: 6px;
	margin: 4px 0 8px;
	padding-left: 4px;
	border-left: 2px solid var(--pptx-border);
}
.pptxv-inspector-pattern[hidden],
.pptxv-inspector-pattern:empty { display: none; }
.pptxv-inspector-pattern-grid {
	display: grid;
	grid-template-columns: repeat(8, 1fr);
	gap: 4px;
	max-height: 160px;
	overflow-y: auto;
}
.pptxv-inspector-pattern-swatch {
	aspect-ratio: 1;
	padding: 0;
	border: 1px solid var(--pptx-border);
	border-radius: 4px;
	background-color: #ffffff;
	background-repeat: repeat;
	background-size: 8px 8px;
	cursor: pointer;
}
.pptxv-inspector-pattern-swatch[aria-pressed='true'] {
	border-color: var(--pptx-primary);
	outline: 2px solid var(--pptx-primary);
}
/*
 * Alt text and title stack their caption over a full-width field, as React's section does. Side by
 * side in the inline .pptxv-field box, the title's caption and a text input of the browser's default
 * width ran 10 px past the inspector, which then scrolled sideways.
 */
.pptxv-accessibility-alt,
.pptxv-accessibility-title-field {
	display: flex;
	flex-direction: column;
	align-items: stretch;
	gap: 4px;
}
.pptxv-accessibility-alt { margin-bottom: 8px; }
.pptxv-accessibility-alt-input,
.pptxv-accessibility-title-input { width: 100%; }
.pptxv-tags-toggle-label {
	color: var(--pptx-foreground);
	font-size: 11px;
	font-weight: 600;
}


/* \u2500\u2500 OLE editor dialog: nested deck tab \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-ole-edit-content { display: flex; flex-direction: column; gap: 8px; min-width: 0; }
.pptxv-ole-edit-deck-slide { display: flex; flex-direction: column; gap: 4px; color: var(--pptx-muted-foreground); }
.pptxv-ole-edit-deck-caption { font-size: 11px; font-weight: 600; }
.pptxv-ole-edit-deck-slide input {
	padding: 6px 8px;
	border: 1px solid var(--pptx-border);
	border-radius: 4px;
	background: var(--pptx-muted);
	color: var(--pptx-foreground);
	font: inherit;
}
`;var Ox=`
/* \u2500\u2500 3D text \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-text3d-options { display: grid; gap: 6px; }
.pptxv-text3d-options[hidden] { display: none; }
.pptxv-text3d-bevel {
	display: grid;
	gap: 4px;
	padding-left: 6px;
	border-left: 2px solid var(--pptx-border);
}
.pptxv-text3d-bevel-label { color: var(--pptx-muted-foreground); font-size: 10px; text-transform: uppercase; letter-spacing: 0.04em; }
.pptxv-text3d-color { display: flex; align-items: center; justify-content: space-between; gap: 8px; }

/* \u2500\u2500 Chart data sheet (the shared pptx-ui-chart-data-sheet styles itself) \u2500\u2500 */
.pptxv-chart-sheet { margin: 6px 0; }

/* \u2500\u2500 Table data grid \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-table-grid-header { display: flex; align-items: center; justify-content: space-between; gap: 4px; }
.pptxv-table-grid-toolbar { display: flex; flex-wrap: wrap; gap: 4px; margin-bottom: 6px; }
.pptxv-table-grid-toolbar[hidden] { display: none; }
.pptxv-table-grid-btn {
	padding: 2px 6px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-muted);
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 10px;
	cursor: pointer;
}
.pptxv-table-grid-btn:hover:not(:disabled) { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-table-grid-btn:disabled { opacity: 0.5; cursor: default; }
.pptxv-table-grid-scroll { overflow-x: auto; }
.pptxv-table-grid-body { display: flex; flex-direction: column; width: max-content; min-width: 100%; font-size: 11px; }
.pptxv-table-grid-row { display: flex; }
.pptxv-table-grid-head {
	display: flex;
	flex: 1 1 56px;
	align-items: center;
	justify-content: center;
	gap: 2px;
	min-width: 72px;
	margin: -1px 0 0 -1px;
	padding: 1px 3px;
	border: 1px solid var(--pptx-border);
	background: var(--pptx-muted);
	color: var(--pptx-muted-foreground);
	white-space: nowrap;
}
.pptxv-table-grid-gutter { flex: 0 0 38px; min-width: 38px; }
.pptxv-table-grid-cell {
	display: flex;
	flex: 1 1 56px;
	min-width: 72px;
	margin: -1px 0 0 -1px;
	padding: 1px;
	border: 1px solid var(--pptx-border);
}
.pptxv-table-grid-input {
	box-sizing: border-box;
	width: 100%;
	min-width: 0;
	padding: 2px 4px;
	border: none;
	background: transparent;
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 11px;
}
.pptxv-table-grid-input:focus-visible { outline: 2px solid var(--pptx-ring); outline-offset: -2px; }
.pptxv-table-grid-input:disabled { opacity: 0.6; }
.pptxv-table-grid-remove {
	padding: 0 2px;
	border: none;
	background: transparent;
	color: var(--pptx-muted-foreground);
	font: inherit;
	line-height: 1;
	cursor: pointer;
}
.pptxv-table-grid-remove[hidden] { display: none; }
.pptxv-table-grid-remove:hover { color: var(--pptx-destructive); }
/* Below this width, matches isDensePanelCompact()/MOBILE_BREAKPOINT (768) in
   pptx-viewer-shared: getDenseGridLayoutPlan(width) returns
   stickyFirstColumn: true, minCellWidthPx: 64, and
   getDensePanelTouchTargetPx(width) returns MIN_TOUCH_TARGET_PX (44). Pins
   the row-number gutter so a cell scrolled into view still reads against its
   row, and gives the add/remove controls a touch-sized hit area. */
@media (max-width: 767px) {
	.pptxv-table-grid-head:not(.pptxv-table-grid-gutter), .pptxv-table-grid-cell { min-width: 64px; }
	.pptxv-table-grid-gutter {
		min-width: 38px;
		position: sticky;
		left: 0;
		z-index: 1;
		background: var(--pptx-muted);
	}
	.pptxv-table-grid-btn { min-width: 44px !important; min-height: 44px !important; }
	.pptxv-table-grid-remove { min-width: 44px !important; min-height: 44px !important; }
}

/* \u2500\u2500 Media trim timeline \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-media-timeline { display: grid; gap: 2px; margin: 6px 0; }
.pptxv-media-timeline-times { display: flex; justify-content: space-between; }
.pptxv-media-timeline-time { color: var(--pptx-muted-foreground); font-size: 10px; font-variant-numeric: tabular-nums; }
.pptxv-media-timeline-bar {
	position: relative;
	height: 20px;
	border-radius: var(--pptx-radius);
	background: var(--pptx-muted);
	cursor: pointer;
	-webkit-user-select: none;
	user-select: none;
	touch-action: none;
}
.pptxv-media-timeline-region {
	position: absolute;
	top: 0;
	bottom: 0;
	border-radius: var(--pptx-radius);
	background: color-mix(in srgb, var(--pptx-primary) 30%, transparent);
	pointer-events: none;
}
.pptxv-media-timeline-playhead { position: absolute; top: 0; bottom: 0; width: 2px; background: #fff; pointer-events: none; }
.pptxv-media-timeline-marks { position: absolute; inset: 0; pointer-events: none; }
.pptxv-media-timeline-mark {
	position: absolute;
	top: 0;
	bottom: 0;
	width: 4px;
	margin-left: -2px;
	padding: 0;
	border: none;
	background: rgb(250 204 21 / 0.8);
	cursor: pointer;
	pointer-events: auto;
}
.pptxv-media-timeline-handle {
	position: absolute;
	top: 0;
	bottom: 0;
	width: 8px;
	margin-left: -4px;
	border-radius: 2px;
	background: var(--pptx-primary);
	cursor: ew-resize;
	touch-action: none;
}
.pptxv-media-timeline-handle[hidden] { display: none; }

/* \u2500\u2500 Slide transition direction picker \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-transition-directions { display: grid; gap: 4px; margin-bottom: 8px; }
.pptxv-transition-directions[hidden] { display: none; }
.pptxv-transition-dir-row { display: flex; flex-wrap: wrap; gap: 4px; }
.pptxv-transition-dir-grid { display: grid; grid-template-columns: repeat(3, 24px); gap: 3px; }
.pptxv-transition-dir-gap { display: block; }
.pptxv-transition-dir {
	min-width: 24px;
	height: 22px;
	padding: 0 4px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-muted);
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 11px;
	cursor: pointer;
}
.pptxv-transition-dir:hover:not(:disabled) { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-transition-dir.is-active { border-color: var(--pptx-primary); background: color-mix(in srgb, var(--pptx-primary) 20%, transparent); color: var(--pptx-primary); }
.pptxv-transition-pattern-btn {
	padding: 2px 8px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-muted);
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 11px;
	cursor: pointer;
}
.pptxv-transition-pattern-btn:hover:not(:disabled) { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-transition-pattern-btn.is-active { border-color: var(--pptx-primary); background: color-mix(in srgb, var(--pptx-primary) 20%, transparent); color: var(--pptx-primary); }
.pptxv-transition-sound { margin: 4px 0 0; color: var(--pptx-muted-foreground); font-size: 10px; }
.pptxv-transition-sound[hidden] { display: none; }
.pptxv-transition-preview { display: grid; gap: 3px; margin-top: 8px; }
.pptxv-transition-preview[hidden] { display: none; }
.pptxv-transition-preview-label { font-size: 10px; color: var(--pptx-muted-foreground); }
.pptxv-transition-preview-stage {
	position: relative;
	display: block;
	width: 100%;
	height: 64px;
	padding: 0;
	overflow: hidden;
	border: 1px solid var(--pptx-border);
	border-radius: 6px;
	background: var(--pptx-muted);
	cursor: pointer;
}
.pptxv-transition-preview-layer {
	position: absolute;
	inset: 0;
	display: flex;
	align-items: center;
	justify-content: center;
	color: var(--pptx-muted-foreground);
	font-size: 9px;
}
.pptxv-transition-preview-layer.is-incoming { background: color-mix(in srgb, var(--pptx-primary) 20%, transparent); }
.pptxv-transition-preview-layer.is-outgoing { background: var(--pptx-card); }

/* \u2500\u2500 Tags card \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-tags-toggle {
	display: flex;
	width: 100%;
	align-items: center;
	justify-content: space-between;
	padding: 0;
	border: none;
	background: transparent;
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 11px;
	cursor: pointer;
}
.pptxv-tags-count { color: var(--pptx-muted-foreground); font-size: 10px; }
.pptxv-tags-list { display: grid; gap: 4px; margin-top: 6px; }
.pptxv-tags-list[hidden] { display: none; }
.pptxv-tags-row { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) auto; gap: 4px; }
.pptxv-tags-input {
	min-width: 0;
	padding: 2px 4px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-background);
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 11px;
}
.pptxv-tags-remove {
	padding: 0 5px;
	border: none;
	border-radius: var(--pptx-radius);
	background: transparent;
	color: var(--pptx-muted-foreground);
	font: inherit;
	cursor: pointer;
}
.pptxv-tags-remove:hover { color: var(--pptx-destructive); }
.pptxv-tags-empty { margin: 6px 0 0; color: var(--pptx-muted-foreground); font-size: 10px; }
.pptxv-tags-empty[hidden] { display: none; }

/* \u2500\u2500 Alt text (image section) \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-image-alt { display: grid; gap: 3px; margin: 6px 0; }
.pptxv-image-alt-input {
	box-sizing: border-box;
	width: 100%;
	padding: 4px 6px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-background);
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 11px;
	resize: vertical;
}
.pptxv-image-alt-input:focus-visible { outline: 2px solid var(--pptx-ring); outline-offset: -1px; }

/* chart-exhaustive-controls.ts's field()/tokenSelect() factory backs dozens
   of chart/table controls (Chart type, Grouping, Alignment, ...) and carried
   no class of its own, so a touch-target fix here reaches all of them. */
@media (max-width: 767px) {
	.pptxv-exhaustive-field-control { min-height: 44px; min-width: 44px; }
	/* text-effects-controls.ts's own local field() helper carries no class of
	   its own either; target it through its section container. (Its Transform
	   gallery sizes its own tiles for touch.) */
	.pptxv-inspector-text-effects input {
		min-height: 44px;
	}
	/* Several other inspector sub-panels' own local field() helpers
	   (chart-filtered-series-section.ts, connector-arrow-controls.ts,
	   table-cell-formatting.ts, shape-effects-controls.ts) carry no class of
	   their own on the control either; same fix, through each section's own
	   container class. Buttons get !important (they must beat css.ts's
	   baseline button rules); selects/inputs do not need it. */
	.pptxv-chart-filters select, .pptxv-chart-filters input,
	.pptxv-inspector-connector-arrows select, .pptxv-inspector-connector-arrows input,
	.pptxv-inspector-table-cell select, .pptxv-inspector-table-cell input,
	.pptxv-inspector-table-cell-fill select, .pptxv-inspector-table-cell-fill input,
	.pptxv-inspector-shape-effects select, .pptxv-inspector-shape-effects input {
		min-height: 44px;
	}
	.pptxv-chart-filters button,
	.pptxv-inspector-connector-arrows button,
	.pptxv-inspector-table-cell button,
	.pptxv-inspector-table-cell-fill button,
	.pptxv-inspector-table-structure button,
	.pptxv-chart-usershapes button,
	.pptxv-inspector-shape-effects button {
		min-width: 44px !important;
		min-height: 44px !important;
	}
}
`;var Hx=`
/* \u2500\u2500 Docked Animation panel \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-inspector-animation {
	display: grid;
	gap: 6px;
	flex: none;
	padding: 8px 10px;
	border-top: 1px solid var(--pptx-border);
	max-height: 40%;
	overflow-y: auto;
	font-size: 11px;
}
.pptxv-inspector-animation[hidden] { display: none; }
.pptxv-anim-header { display: flex; align-items: center; justify-content: space-between; }
.pptxv-anim-preview-btn {
	padding: 2px 6px;
	border: none;
	border-radius: var(--pptx-radius);
	background: transparent;
	color: var(--pptx-primary);
	font-size: 10px;
	cursor: pointer;
}
.pptxv-anim-preview-btn:hover { background: var(--pptx-accent); }
.pptxv-anim-field { display: grid; gap: 2px; font-size: 11px; }
.pptxv-anim-field > span { color: var(--pptx-muted-foreground); }
.pptxv-anim-field :is(select, input) {
	min-width: 0;
	width: 100%;
	padding: 3px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-muted);
	color: var(--pptx-foreground);
}
.pptxv-anim-options { display: grid; gap: 6px; }
.pptxv-anim-options[hidden] { display: none; }
.pptxv-anim-direction { display: flex; flex-wrap: wrap; gap: 4px; align-items: center; }
.pptxv-anim-direction > span { flex-basis: 100%; }
.pptxv-anim-direction-btn {
	padding: 3px 6px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-muted);
	color: var(--pptx-muted-foreground);
	font-size: 10px;
	cursor: pointer;
}
.pptxv-anim-direction-btn:hover:not(:disabled) { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-anim-direction-btn.is-active {
	border-color: var(--pptx-primary);
	background: color-mix(in srgb, var(--pptx-primary) 20%, transparent);
	color: var(--pptx-primary);
}
.pptxv-anim-timeline { display: grid; gap: 4px; }
.pptxv-anim-timeline[hidden] { display: none; }
.pptxv-anim-bar {
	position: relative;
	height: 22px;
	overflow: hidden;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: color-mix(in srgb, var(--pptx-muted) 50%, transparent);
}
.pptxv-anim-bar-seg { position: absolute; top: 2px; bottom: 2px; border-radius: 2px; }
.pptxv-anim-bar-seg.is-entrance { background: rgb(34 197 94 / 0.6); }
.pptxv-anim-bar-seg.is-emphasis { background: rgb(234 179 8 / 0.6); }
.pptxv-anim-bar-seg.is-exit { background: rgb(239 68 68 / 0.6); }
.pptxv-anim-bar-seg.is-none { background: color-mix(in srgb, var(--pptx-muted-foreground) 40%, transparent); }
.pptxv-anim-bar-seg.is-selected { outline: 1px solid var(--pptx-ring); }
/* Below this width, matches isDensePanelCompact()/MOBILE_BREAKPOINT (768) in
   pptx-viewer-shared: getDensePanelTouchTargetPx(width) returns
   MIN_TOUCH_TARGET_PX (44) instead of DEFAULT_DENSE_BUTTON_PX (28), so the
   direction picker and the Preview button clear a touch-sized hit area. The
   panel is already single-column at every width. */
@media (max-width: 767px) {
	.pptxv-anim-direction-btn, .pptxv-anim-preview-btn {
		min-width: 44px !important;
		min-height: 44px !important;
	}
	/* animation-panel-fields.ts's animSelect/animNumber (Entrance/Emphasis/Exit
	   effect pickers, ...) carry no class of their own on the control. */
	.pptxv-inspector-animation select,
	.pptxv-inspector-animation input {
		min-height: 44px;
	}
}

/* \u2500\u2500 Comments tab: threads, replies, edit-in-place \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-inspector-comment-badge {
	margin-left: 6px;
	padding: 1px 6px;
	border-radius: 999px;
	background: rgb(34 197 94 / 0.25);
	color: rgb(34 197 94);
	font-size: 9px;
	font-weight: 500;
}
.pptxv-inspector-comment.is-reply {
	border-bottom: none;
	padding: 4px 0 4px 8px;
	border-left: 2px solid color-mix(in srgb, var(--pptx-primary) 40%, transparent);
}
.pptxv-inspector-comment-replies { margin-top: 4px; display: grid; gap: 2px; }
.pptxv-inspector-comment-replies-toggle {
	margin-top: 4px;
	padding: 0;
	border: none;
	background: transparent;
	color: var(--pptx-muted-foreground);
	font-size: 10px;
	text-align: left;
	cursor: pointer;
}
.pptxv-inspector-comment-replies-toggle:hover { color: var(--pptx-foreground); }
.pptxv-inspector-comment-edit,
.pptxv-inspector-comment-reply-form { display: grid; gap: 4px; margin-top: 4px; }
.pptxv-inspector-comment-reply-form {
	padding-left: 8px;
	border-left: 2px solid color-mix(in srgb, var(--pptx-primary) 40%, transparent);
}

/* \u2500\u2500 @-mention typeahead (new-comment / reply drafts) \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-comment-mention-suggestions {
	display: flex;
	flex-direction: column;
	gap: 1px;
	margin-top: 2px;
	padding: 2px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-card);
	max-height: 140px;
	overflow-y: auto;
}
.pptxv-comment-mention-option {
	padding: 4px 6px;
	border: none;
	border-radius: 3px;
	background: transparent;
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 11px;
	text-align: left;
	cursor: pointer;
}
.pptxv-comment-mention-option:hover,
.pptxv-comment-mention-option.is-active {
	background: var(--pptx-accent);
	color: var(--pptx-accent-foreground);
}

/* \u2500\u2500 Action Settings: custom-show "return after" checkbox \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-action-return-row {
	display: flex;
	align-items: center;
	gap: 6px;
	margin-top: 4px;
	font-size: 11px;
	color: var(--pptx-foreground);
}
.pptxv-action-return-row[hidden] { display: none; }

/* \u2500\u2500 Table style editor: touch target only \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500
   .pptxv-tse and .pptxv-tsef classes (table-style-editor.ts /
   table-style-editor-fields.ts) otherwise carry no CSS at all in this
   binding (unstyled/browser-default buttons) - out of scope to redesign
   here, but the Bold/Italic/Underline toggles and the editor's own action
   buttons still need to clear the WCAG touch target below the mobile
   breakpoint (768, MOBILE_BREAKPOINT / MIN_TOUCH_TARGET_PX in
   pptx-viewer-shared) since they are real, single-letter/narrow buttons. */
@media (max-width: 767px) {
	.pptxv-tsef-toggle, .pptxv-tse-btn, .pptxv-tse-parts button, .pptxv-tse-actions button, .pptxv-tse-header button {
		min-width: 44px !important;
		min-height: 44px !important;
	}
	/* Action Settings section (action-section.ts): the trigger-type and
	   custom-show <select>s carry no class of their own, so target them
	   through the fieldset wrapper. !important is load-bearing (see
	   css.ts's baseline .pptxv :is(button, [role='button'])... note above). */
	.pptxv-action-fieldset select {
		min-height: 44px !important;
	}
}
`;var Fx=`
/* \u2500\u2500 Table cell panels \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-inspector-table-cell,
.pptxv-inspector-table-cell-fill {
	display: grid;
	gap: 6px;
	margin-top: 8px;
}
.pptxv-inspector-table-cell[hidden],
.pptxv-inspector-table-cell-fill[hidden],
.pptxv-inspector-table-structure[hidden] { display: none; }
.pptxv-inspector-table-cell > strong { font-size: 11px; font-weight: 600; }
.pptxv-inspector-table-cell > label,
.pptxv-inspector-table-cell-fill > label {
	display: flex;
	align-items: center;
	justify-content: space-between;
	gap: 8px;
	min-width: 0;
	color: var(--pptx-muted-foreground);
	font-size: 11px;
}
.pptxv-inspector-table-cell input[type='number'],
.pptxv-inspector-table-cell-fill input[type='number'],
.pptxv-inspector-table-structure input[type='number'] {
	box-sizing: border-box;
	width: 64px;
	height: 24px;
	padding: 2px 6px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-background);
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 11px;
}
.pptxv-inspector-table-cell-fill > input[type='number'] { justify-self: end; }
.pptxv-inspector-table-cell input[type='color'],
.pptxv-inspector-table-cell-fill input[type='color'] {
	flex: none;
	width: 28px;
	height: 20px;
	padding: 0;
	border: 1px solid var(--pptx-border);
	border-radius: 4px;
	background: none;
	cursor: pointer;
}
.pptxv-inspector-table-structure {
	display: grid;
	grid-template-columns: repeat(3, minmax(0, 1fr));
	gap: 4px;
	margin-top: 8px;
}
.pptxv-inspector-table-structure button {
	min-width: 0;
	padding: 4px 6px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-muted);
	color: inherit;
	font: inherit;
	font-size: 11px;
	cursor: pointer;
}
.pptxv-inspector-table-structure button:hover:not(:disabled) { background: var(--pptx-accent); }
.pptxv-inspector-table-structure button:disabled { opacity: 0.5; cursor: default; }
.pptxv-inspector-table-structure input[type='number'] { width: 100%; }

/* \u2500\u2500 Theme Colors grid (ui/theme-color-swatch-grid.ts) \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
/* The grid itself is the shared pptx-ui-color-grid; only its spacing is host-owned. */
.pptxv-theme-swatch-grid { margin-top: 4px; }
`;var Vx=`
.pptxv-master-sidebar {
	display: flex;
	flex: none;
	flex-direction: column;
	width: 224px;
	min-height: 0;
	border-right: 1px solid var(--pptx-border);
	background: color-mix(in srgb, var(--pptx-card) 92%, transparent);
}
.pptxv-master-sidebar[hidden] { display: none; }
.pptxv-master-header { display: flex; align-items: center; justify-content: space-between; padding: 8px 12px; }
.pptxv-master-title { color: var(--pptx-muted-foreground); font-size: 10px; letter-spacing: 0.07em; text-transform: uppercase; }
.pptxv-master-collapse { width: 24px; height: 24px; border: 0; border-radius: 4px; background: transparent; color: var(--pptx-muted-foreground); cursor: pointer; font-size: 20px; line-height: 1; }
.pptxv-master-collapse:hover { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-master-collapse:focus-visible, .pptxv-master-tab:focus-visible, .pptxv-master-count:focus-visible, .pptxv-master-thumb:focus-visible { outline: 2px solid var(--pptx-ring); outline-offset: -2px; }
.pptxv-master-tabs { display: flex; padding: 0 4px; border-bottom: 1px solid var(--pptx-border); }
.pptxv-master-tab { flex: 1; padding: 6px 2px; border: 0; border-bottom: 2px solid transparent; background: transparent; color: var(--pptx-muted-foreground); cursor: pointer; font: inherit; font-size: 10px; }
.pptxv-master-tab.is-active { border-bottom-color: #f59e0b; color: #f59e0b; font-weight: 600; }
.pptxv-master-body { display: flex; flex: 1; flex-direction: column; gap: 8px; min-height: 0; overflow-y: auto; padding: 6px; }
/* "flex: none" is load-bearing here: the rail is a column flex container, so
   every thumb is a flex item and shrinks by default. With a dozen layouts that
   crushed each 72px preview frame down to 8px, which went unnoticed while the
   frames were empty. (No backticks in this file: it is one template literal.) */
.pptxv-master-thumb { display: flex; flex: none; flex-direction: column; gap: 4px; padding: 5px; border: 1px solid transparent; border-radius: 5px; background: transparent; color: var(--pptx-foreground); cursor: pointer; text-align: left; }
.pptxv-master-thumb.is-layout { margin-left: 14px; }
.pptxv-master-thumb:hover { background: var(--pptx-accent); }
.pptxv-master-thumb.is-active { border-color: var(--pptx-primary); background: color-mix(in srgb, var(--pptx-primary) 10%, transparent); }
.pptxv-master-thumb-name { overflow: hidden; font-size: 10px; text-overflow: ellipsis; white-space: nowrap; }
.pptxv-master-thumb-frame { position: relative; display: block; overflow: hidden; border: 1px solid var(--pptx-border); border-radius: 3px; background: #fff; }
.pptxv-master-card { padding: 8px; border: 1px solid var(--pptx-border); border-radius: 6px; background: color-mix(in srgb, var(--pptx-muted) 55%, transparent); }
.pptxv-master-card-label { margin-bottom: 6px; color: var(--pptx-muted-foreground); font-size: 10px; }
.pptxv-master-background { width: 100%; height: 32px; border: 1px solid var(--pptx-border); border-radius: 4px; }
.pptxv-master-crud { display: flex; flex-wrap: wrap; gap: 4px; }
.pptxv-master-crud-btn { padding: 4px 7px; border: 1px solid var(--pptx-border); border-radius: 4px; background: var(--pptx-card); color: var(--pptx-foreground); cursor: pointer; font: inherit; font-size: 10px; }
.pptxv-master-crud-btn:hover:not(:disabled) { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-master-crud-btn:disabled { opacity: 0.45; cursor: not-allowed; }
.pptxv-master-crud-btn:focus-visible { outline: 2px solid var(--pptx-ring); outline-offset: 1px; }
.pptxv-master-placeholder { display: flex; align-items: center; gap: 7px; margin-top: 4px; padding: 5px 6px; border-radius: 4px; background: color-mix(in srgb, var(--pptx-background) 65%, transparent); font-size: 10px; }
.pptxv-master-dot { width: 8px; height: 8px; flex: none; border-radius: 50%; background: rgb(34 197 94 / 0.65); }
.pptxv-master-dot.is-handout { background: rgb(168 85 247 / 0.65); }
.pptxv-master-empty { padding: 16px 8px; color: var(--pptx-muted-foreground); font-size: 11px; text-align: center; }
.pptxv-master-counts { display: grid; grid-template-columns: repeat(3, 1fr); gap: 4px; }
.pptxv-master-count { padding: 6px; border: 0; border-radius: 4px; background: var(--pptx-accent); color: var(--pptx-muted-foreground); cursor: pointer; font: inherit; font-size: 11px; }
.pptxv-master-count.is-active { background: var(--pptx-primary); color: var(--pptx-primary-foreground); }
.pptxv-master-page { position: relative; overflow: hidden; border: 1px solid #d1d5db; border-radius: 4px; background: #fff; box-shadow: 0 8px 24px rgb(0 0 0 / 0.18); }
.pptxv-master-canvas-empty { display: grid; width: 100%; height: 100%; place-items: center; color: var(--pptx-muted-foreground); }
.pptxv-notes-region { position: absolute; display: flex; overflow: hidden; align-items: center; justify-content: center; border: 1px dashed rgb(156 163 175 / 0.45); color: rgb(107 114 128 / 0.8); font-size: 10px; text-align: center; }
.pptxv-notes-region.is-sldImg { border-color: rgb(59 130 246 / 0.55); background: rgb(59 130 246 / 0.05); color: rgb(59 130 246 / 0.75); }
.pptxv-notes-region.is-body { border-color: rgb(34 197 94 / 0.55); background: rgb(34 197 94 / 0.05); color: rgb(34 197 94 / 0.75); }
.pptxv-handout-slot { position: absolute; display: flex; overflow: hidden; align-items: center; justify-content: center; border: 1px dashed rgb(96 165 250 / 0.55); background: rgb(239 246 255 / 0.35); color: rgb(96 165 250 / 0.7); font-size: 10px; font-weight: 500; }
.pptxv-handout-corner { position: absolute; padding: 1px 4px; border-color: rgb(209 213 219 / 0.5); border-style: dashed; color: rgb(107 114 128 / 0.55); font-size: 8px; }
.pptxv-handout-corner.is-top-left { top: 0; left: 0; border-right-width: 1px; border-bottom-width: 1px; }
.pptxv-handout-corner.is-top-right { top: 0; right: 0; border-bottom-width: 1px; border-left-width: 1px; }
.pptxv-handout-corner.is-bottom-left { bottom: 0; left: 0; border-top-width: 1px; border-right-width: 1px; }
.pptxv-handout-corner.is-bottom-right { right: 0; bottom: 0; border-top-width: 1px; border-left-width: 1px; }
@media (max-width: 767px), (max-width: 1023px) and (max-height: 520px) { .pptxv-master-sidebar { display: none; } }
.pptxv.pptxv-presenting .pptxv-master-sidebar { display: none; }
`;var Bx=`
/* \u2500\u2500 Sections + control rows \u2500\u2500 */
.pptxv-options-section { margin: 0 0 16px; }
.pptxv-options-section > h3 { margin: 0 0 4px; padding-bottom: 3px; border-bottom: 1px solid var(--pptx-border); color: var(--pptx-muted-foreground); font-size: 10px; font-weight: 700; text-transform: uppercase; letter-spacing: .04em; }
.pptxv-options-section-desc { margin: 0 0 8px; color: var(--pptx-muted-foreground); font-size: 11px; }
/* File > Options > General > Fonts: families added from a local file. */
.pptxv-options-font-list {
	margin: 4px 0 0;
	padding: 0;
	list-style: none;
	display: flex;
	flex-direction: column;
	gap: 2px;
	font-size: 12px;
}
.pptxv-options-action { padding: 6px 11px; border: 1px solid var(--pptx-border); border-radius: 4px; background: var(--pptx-muted); color: inherit; font: inherit; font-size: 12px; cursor: pointer; }
.pptxv-options-action:hover:not(:disabled) { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-options-action:disabled { opacity: .45; cursor: default; }

/* \u2500\u2500 Customize Ribbon pane \u2500\u2500 */
.pptxv-options-ribbon-list { display: flex; flex-direction: column; gap: 2px; padding: 6px; border: 1px solid var(--pptx-border); border-radius: 6px; }
.pptxv-options-ribbon-list .pptxv-parity-check.is-locked { opacity: .55; cursor: not-allowed; }

/* \u2500\u2500 Quick Access pane \u2500\u2500 */
.pptxv-options-qa { display: flex; align-items: stretch; gap: 10px; }
.pptxv-options-qa-col { flex: 1; min-width: 0; }
.pptxv-options-qa-title { margin: 0 0 4px; color: var(--pptx-muted-foreground); font-size: 11px; font-weight: 600; }
.pptxv-options-qa-list { display: flex; flex-direction: column; gap: 2px; height: 190px; overflow-y: auto; padding: 4px; border: 1px solid var(--pptx-border); border-radius: 6px; }
.pptxv-options-qa-list button { padding: 6px 8px; border: 0; border-radius: 4px; background: transparent; color: var(--pptx-foreground); font: inherit; font-size: 12px; text-align: left; cursor: pointer; }
.pptxv-options-qa-list button:hover { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-options-qa-list button.is-selected { background: color-mix(in srgb, var(--pptx-primary) 16%, transparent); color: var(--pptx-primary); }
.pptxv-options-qa-arrows { display: flex; flex-direction: column; justify-content: center; gap: 6px; }

/* \u2500\u2500 Add-ins pane \u2500\u2500 */
.pptxv-options-addins-head { display: grid; grid-template-columns: 1fr auto auto; gap: 8px; padding: 0 8px 4px; border-bottom: 1px solid var(--pptx-border); color: var(--pptx-muted-foreground); font-size: 10px; font-weight: 700; text-transform: uppercase; letter-spacing: .04em; }
.pptxv-options-addins h4 { margin: 12px 0 4px; font-size: 11px; }
.pptxv-options-addins table { width: 100%; border-collapse: collapse; text-align: left; }
.pptxv-options-addins td { padding: 5px 8px; border-bottom: 1px solid color-mix(in srgb, var(--pptx-border) 55%, transparent); font-size: 11px; }
.pptxv-options-addins td:nth-child(2) { color: var(--pptx-muted-foreground); font-family: ui-monospace, monospace; font-size: 10px; }
.pptxv-options-addins td:nth-child(3) { color: var(--pptx-muted-foreground); }
.pptxv-options-addins tr { cursor: pointer; }
.pptxv-options-addins tr:hover { background: var(--pptx-accent); }
.pptxv-options-addins tr.is-selected { background: color-mix(in srgb, var(--pptx-primary) 12%, transparent); }
.pptxv-options-addins-empty { padding: 4px 8px; color: var(--pptx-muted-foreground); font-style: italic; }
.pptxv-options-addins-detail { margin-top: 10px; padding: 10px; border: 1px solid var(--pptx-border); border-radius: 6px; background: var(--pptx-muted); }
.pptxv-options-addins-detail p { margin: 0 0 4px; font-size: 11px; }
.pptxv-options-addins-detail p:last-child { margin: 0; color: var(--pptx-muted-foreground); font-family: ui-monospace, monospace; font-size: 10px; }

/* \u2500\u2500 End of slide show (black slide) \u2500\u2500 */
.pptxv-endshow { position: absolute; inset: 0; z-index: 60; display: grid; place-items: center; border: 0; background: #000; color: #e5e7eb; font-size: 13px; cursor: pointer; }

/* \u2500\u2500 Option-driven viewer root classes \u2500\u2500 */
.pptxv.pptxv-reduced-motion *, .pptxv.pptxv-reduced-motion *::before, .pptxv.pptxv-reduced-motion *::after { animation-duration: 0.01ms !important; animation-iteration-count: 1 !important; transition-duration: 0.01ms !important; scroll-behavior: auto !important; }
.pptxv.pptxv-no-hw-accel * { will-change: auto !important; backface-visibility: visible !important; perspective: none !important; }
.pptxv.pptxv-compat-display .pptxv-stage-wrap { box-shadow: none; }
.pptxv.pptxv-compat-display .pptxv-stage { image-rendering: crisp-edges; text-rendering: optimizeSpeed; }
.pptxv.pptxv-no-show-popup .pptxv-presentation-touch-prev,
.pptxv.pptxv-no-show-popup .pptxv-presentation-touch-next,
.pptxv.pptxv-no-show-popup .pptxv-presentation-touch-counter { display: none !important; }
/* The desktop hover toolbar (createPresentationToolbar) sets its own inline
   opacity/pointer-events on mousemove; !important here is required to win
   over that inline style regardless of the JS auto-show timer. */
.pptxv.pptxv-no-show-popup .pptxv-present-toolbar-wrap { opacity: 0 !important; pointer-events: none !important; }
`;var zx=`
.pptxv-outline-view {
	position: fixed;
	inset: 0;
	z-index: 1300;
	display: flex;
	flex-direction: column;
	background: #171717;
	color: #f5f5f5;
	outline: none;
}
.pptxv-outline-view-header {
	display: flex;
	align-items: center;
	gap: 12px;
	padding: 8px 16px;
	border-bottom: 1px solid rgb(255 255 255 / 0.1);
}
.pptxv-outline-view-title { font-size: 13px; font-weight: 600; }
.pptxv-outline-view-hint {
	overflow: hidden;
	flex: 1;
	color: rgb(255 255 255 / 0.5);
	font-size: 11px;
	text-overflow: ellipsis;
	white-space: nowrap;
}
.pptxv-outline-view-btn {
	color: rgb(255 255 255 / 0.8);
	background: transparent;
	border: 0;
}
.pptxv-outline-view-btn:hover:not(:disabled) {
	color: #fff;
	background: rgb(255 255 255 / 0.15);
}
.pptxv-outline-view-list {
	flex: 1;
	min-height: 0;
	overflow: auto;
	padding: 12px 16px;
}
.pptxv-outline-view-row {
	display: flex;
	align-items: center;
	gap: 8px;
	padding: 2px 0;
}
.pptxv-outline-view-number {
	flex: none;
	width: 24px;
	color: rgb(255 255 255 / 0.4);
	font-size: 10px;
	font-variant-numeric: tabular-nums;
	text-align: right;
}
.pptxv-outline-view-input {
	width: 100%;
	min-width: 0;
	padding: 2px 4px;
	border: 0;
	border-radius: 3px;
	background: transparent;
	color: rgb(255 255 255 / 0.8);
	font: inherit;
	font-size: 13px;
	outline: none;
}
.pptxv-outline-view-input.is-title { color: #f5f5f5; font-size: 14px; font-weight: 600; }
.pptxv-outline-view-input:focus { background: rgb(255 255 255 / 0.1); }
.pptxv-outline-view-input:read-only { cursor: default; }
`;var Nx=`
.pptxv-sr-only {
	position: absolute;
	width: 1px;
	height: 1px;
	padding: 0;
	margin: -1px;
	overflow: hidden;
	clip: rect(0, 0, 0, 0);
	white-space: nowrap;
	border: 0;
}

.pptxv-run-program-notices {
	/* Position, size, stacking order and pointer-events come from
	   \`compatToastStackStyleAttr()\` (render/chrome-metrics), same anchor as
	   \`.pptxv-compat-toasts\` (see \`ui/run-program-notices.ts\`); the two never
	   compete for the same screen since these only appear while presenting. */
	align-items: flex-end;
	max-width: min(340px, calc(100% - 24px));
}
.pptxv-run-program-notice {
	display: flex;
	align-items: flex-start;
	gap: 8px;
	padding: 8px 10px;
	border-radius: 6px;
	border: 1px solid var(--pptx-border);
	background: var(--pptx-card);
	color: var(--pptx-card-foreground);
	box-shadow: 0 2px 8px rgba(0, 0, 0, 0.12);
	font-size: 12px;
	pointer-events: auto;
}
.pptxv-run-program-notice-message { flex: 1 1 auto; min-width: 0; word-break: break-word; }
.pptxv-run-program-notice-copy {
	flex: none;
	padding: 2px 6px;
	border: 1px solid var(--pptx-border);
	border-radius: 4px;
	background: transparent;
	color: var(--pptx-muted-foreground);
	font-size: 11px;
	cursor: pointer;
}
.pptxv-run-program-notice-copy:hover { background: var(--pptx-accent); color: var(--pptx-card-foreground); }
.pptxv-run-program-notice-dismiss {
	flex: none;
	display: flex;
	align-items: center;
	justify-content: center;
	width: 18px;
	height: 18px;
	padding: 0;
	border: none;
	background: transparent;
	color: inherit;
	cursor: pointer;
	border-radius: 4px;
}
.pptxv-run-program-notice-dismiss:hover { background: var(--pptx-accent); }
.pptxv-run-program-notice-dismiss svg { width: 12px; height: 12px; margin: 0; }
`;var _x=`
/* Hidden slide in the sorter: the card is already dimmed by \`.is-hidden\`, so
   this adds the two signals dimming cannot carry, because opacity is a
   colour-only cue: the shared diagonal slash across the slide number, and the
   state spelled out in words. */
.pptxv-sorter-num { display: inline-block; padding: 0 3px; }
.pptxv-sorter-card[data-pptx-slide-hidden] .pptxv-sorter-num { background-image: ${pptx.HIDDEN_SLIDE_SLASH_GRADIENT}; }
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
`;var Gx=`
.pptxv-present-toolbar-wrap { display: none; }
.pptxv.pptxv-presenting .pptxv-present-toolbar-wrap {
	position: absolute;
	bottom: var(--pptx-pt-bottom);
	left: 50%;
	z-index: var(--pptx-pt-z);
	display: block;
	transform: translateX(-50%);
	transition: opacity var(--pptx-pt-fade) ease;
}
`;var Ux=`
.pptxv-presentation-touch-controls { display: none; }
@media (any-pointer: coarse) {
	.pptxv.pptxv-presenting .pptxv-presentation-touch-controls { display: contents; }
	.pptxv-presentation-touch-controls .pptxv-btn { position: fixed; z-index: 90; display: flex; align-items: center; justify-content: center; width: 44px; height: 44px; padding: 0; border: 0; border-radius: 999px; background: rgb(0 0 0 / 55%); box-shadow: 0 4px 14px rgb(0 0 0 / 30%); color: #fff; font-size: 28px; touch-action: manipulation; }
	.pptxv-presentation-touch-controls .pptxv-btn:active { background: rgb(0 0 0 / 75%); }
	.pptxv-presentation-touch-controls .pptxv-btn:disabled { opacity: .3; }
	.pptxv-presentation-touch-controls svg { width: 26px; height: 26px; }
	.pptxv-presentation-touch-exit { top: calc(env(safe-area-inset-top, 0px) + 8px); right: calc(env(safe-area-inset-right, 0px) + 8px); }
	.pptxv-presentation-touch-prev { top: 50%; left: calc(env(safe-area-inset-left, 0px) + 8px); transform: translateY(-50%); }
	.pptxv-presentation-touch-next { top: 50%; right: calc(env(safe-area-inset-right, 0px) + 8px); transform: translateY(-50%); }
	.pptxv-presentation-touch-counter { position: fixed; z-index: 90; bottom: calc(env(safe-area-inset-bottom, 0px) + 8px); left: 50%; padding: 4px 12px; border-radius: 999px; background: rgb(0 0 0 / 55%); color: #fff; font: 12px ui-monospace, monospace; font-variant-numeric: tabular-nums; pointer-events: none; transform: translateX(-50%); }
}
`;var qx=`
/* The show toolbar stands down while the console is up: the console carries its
   own navigation, annotation tools and End control, and the bar sits at a
   higher stacking order, so leaving it up drew a second set of them on top. */
.pptxv.pptxv-presenter-open .pptxv-present-toolbar-wrap { display: none; }
.pptxv-presenter {
	position: absolute;
	inset: 0;
	z-index: var(--pptx-pv-z);
	display: flex;
	flex-direction: column;
	background: var(--pptx-card);
	color: var(--pptx-foreground);
	font-family: inherit;
}
/* The control strip is the shared pptx-ui-presenter-console; it styles itself. */
.pptxv-presenter-strip { flex: none; }

.pptxv-presenter-body { display: flex; flex: 1; min-height: 0; }
.pptxv-presenter-main {
	position: relative;
	display: flex;
	flex: var(--pptx-pv-main-flex);
	flex-direction: column;
	align-items: center;
	justify-content: center;
	min-width: 0;
	padding: var(--pptx-pv-main-pad);
	overflow: hidden;
	background: #000;
	cursor: pointer;
}
.pptxv-presenter-main-frame { transform-origin: 50% 50%; }
.pptxv-presenter-badge {
	margin-top: 12px;
	color: rgb(255 255 255 / 50%);
	font-family: ui-monospace, monospace;
	font-size: 12px;
	-webkit-user-select: none;
	user-select: none;
}

.pptxv-presenter-rail {
	display: flex;
	flex: var(--pptx-pv-rail-flex);
	flex-direction: column;
	min-width: var(--pptx-pv-rail-min);
	max-width: var(--pptx-pv-rail-max);
	border-left: 1px solid var(--pptx-border);
	background: var(--pptx-background);
}
.pptxv-presenter-rail-header {
	display: flex;
	align-items: center;
	justify-content: space-between;
	padding: 12px 16px;
	border-bottom: 1px solid var(--pptx-border);
}
.pptxv-presenter-elapsed { text-align: right; }
.pptxv-presenter-heading {
	color: var(--pptx-muted-foreground);
	font-size: 10px;
	letter-spacing: .08em;
	text-transform: uppercase;
}
.pptxv-presenter-readout {
	font-family: ui-monospace, monospace;
	font-size: 18px;
	font-variant-numeric: tabular-nums;
}
.pptxv-presenter-elapsed .pptxv-presenter-readout { color: var(--pptx-primary); }
.pptxv-presenter-rail-nav {
	display: flex;
	align-items: center;
	justify-content: space-between;
	padding: 8px 16px;
	border-bottom: 1px solid var(--pptx-border);
}
.pptxv-presenter-nav-btn {
	display: inline-flex;
	align-items: center;
	gap: 4px;
	padding: 6px 12px;
	border: 0;
	border-radius: 4px;
	background: var(--pptx-secondary);
	color: inherit;
	font-size: 12px;
	cursor: pointer;
}
.pptxv-presenter-nav-btn:disabled { opacity: .4; cursor: default; }
.pptxv-presenter-nav-btn svg { width: 14px; height: 14px; }
.pptxv-presenter-counter {
	font-family: ui-monospace, monospace;
	font-size: 14px;
	font-variant-numeric: tabular-nums;
}
.pptxv-presenter-next { padding: 12px 16px; border-bottom: 1px solid var(--pptx-border); }
.pptxv-presenter-next-body { margin-top: 8px; overflow: hidden; }
.pptxv-presenter-notes {
	display: flex;
	flex: 1;
	flex-direction: column;
	min-height: 0;
	padding: 12px 16px;
}
.pptxv-presenter-notes-header {
	display: flex;
	align-items: center;
	justify-content: space-between;
	margin-bottom: 8px;
}
.pptxv-presenter-notes-controls { display: flex; align-items: center; gap: 4px; }
.pptxv-presenter-notes-btn {
	display: inline-flex;
	align-items: center;
	justify-content: center;
	width: 22px;
	height: 22px;
	border: 0;
	border-radius: 4px;
	background: transparent;
	color: inherit;
	cursor: pointer;
}
.pptxv-presenter-notes-btn:disabled { opacity: .4; cursor: default; }
.pptxv-presenter-notes-btn svg { width: 14px; height: 14px; }
.pptxv-presenter-notes-size {
	min-width: 34px;
	font-family: ui-monospace, monospace;
	font-size: 10px;
	text-align: center;
}
.pptxv-presenter-notes-body {
	flex: 1;
	min-height: 0;
	padding: 8px 12px;
	border: 1px solid var(--pptx-border);
	border-radius: 4px;
	background: var(--pptx-secondary);
	line-height: 1.6;
	overflow-y: auto;
	white-space: pre-wrap;
}
.pptxv-presenter-empty { color: var(--pptx-muted-foreground); font-style: italic; }

.pptxv-presenter-progress {
	flex-shrink: 0;
	height: var(--pptx-pv-progress-h);
	background: var(--pptx-muted);
}
.pptxv-presenter-progress-fill {
	height: 100%;
	background: var(--pptx-primary);
	transition: width 1s linear;
}

.pptxv-presenter-navigator {
	position: absolute;
	inset: 0;
	z-index: var(--pptx-pv-nav-z);
	padding: 24px;
	overflow: auto;
	background: var(--pptx-card);
}
.pptxv-presenter-navigator-header {
	display: flex;
	align-items: center;
	justify-content: space-between;
	margin-bottom: 16px;
}
.pptxv-presenter-navigator-close {
	padding: 6px 12px;
	border: 0;
	border-radius: 4px;
	background: var(--pptx-secondary);
	color: inherit;
	cursor: pointer;
}
.pptxv-presenter-navigator-grid {
	display: grid;
	grid-template-columns: repeat(auto-fill, minmax(var(--pptx-pv-nav-track-min), 1fr));
	gap: var(--pptx-pv-nav-gap);
}
.pptxv-presenter-navigator-tile {
	position: relative;
	padding: 6px;
	border: 1px solid var(--pptx-border);
	border-radius: 6px;
	background: var(--pptx-secondary);
	color: inherit;
	cursor: pointer;
	overflow: hidden;
}
.pptxv-presenter-navigator-tile.is-current { border-color: var(--pptx-primary); border-width: 2px; }
.pptxv-presenter-navigator-preview { overflow: hidden; pointer-events: none; }
.pptxv-presenter-navigator-caption {
	display: block;
	margin-top: 6px;
	font-family: ui-monospace, monospace;
	font-size: 11px;
}
`;var Wx=`
.pptxv-reading-view {
	position: fixed;
	inset: 0;
	z-index: 1300;
	display: flex;
	flex-direction: column;
	background: #171717;
	outline: none;
}
.pptxv-reading-view-viewport {
	display: flex;
	flex: 1;
	min-height: 0;
	align-items: center;
	justify-content: center;
}
.pptxv-reading-view-stage {
	position: relative;
	overflow: hidden;
	background: #fff;
	box-shadow: 0 25px 50px -12px rgb(0 0 0 / 0.5);
}
.pptxv-reading-view-bar {
	display: flex;
	align-items: center;
	justify-content: center;
	gap: 12px;
	padding: 8px 16px;
	border-top: 1px solid rgb(255 255 255 / 0.1);
}
.pptxv-reading-view-counter {
	min-width: 64px;
	color: rgb(255 255 255 / 0.7);
	font-size: 12px;
	font-variant-numeric: tabular-nums;
	text-align: center;
}
.pptxv-reading-view-btn {
	color: rgb(255 255 255 / 0.8);
	background: transparent;
	border: 0;
}
.pptxv-reading-view-btn:hover:not(:disabled) {
	color: #fff;
	background: rgb(255 255 255 / 0.15);
}
.pptxv-reading-view-btn:disabled {
	opacity: .3;
	cursor: default;
}
`;var Kx=`
.pptxv-region { display: block; box-sizing: border-box; width: 100%; height: 100%; min-width: 0; min-height: 0; overflow: auto; }
.pptxv-region-replaced > :not(.pptxv-region) { display: none !important; }
.pptxv-notes.pptxv-region-replaced[data-collapsed='true'] { display: none; }
.pptxv-statusbar.pptxv-region { height: auto; flex: none; }
.pptxv-modal-panel > .pptxv-region,
.pptxv-parity-dialog > .pptxv-region { height: auto; flex: 1 1 auto; }
.pptxv-backstage main > .pptxv-region { height: auto; flex: 1 1 auto; }
`;var $x=`
/* \u2500\u2500 Ribbon shell and React-aligned command row \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-ribbon {
	display: flex;
	flex-direction: column;
	border-bottom: 1px solid var(--pptx-border);
	background: var(--pptx-card);
	color: var(--pptx-card-foreground);
	flex: none;
}
.pptxv-ribbon-primary {
	display: flex;
	align-items: center;
	justify-content: flex-end;
	gap: 4px;
	min-height: 26px;
	padding: 4px 8px;
	border-bottom: 1px solid var(--pptx-border);
}
.pptxv-ribbon-primary:empty { display: none; }
.pptxv-ribbon-primary[hidden] { display: none; }
/* \u2500\u2500 Tab bar: the shared pptx-ui-ribbon-tabs draws its tabs in its shadow root \u2500\u2500 */
pptx-ui-ribbon-tabs[hidden] { display: none; }

/* \u2500\u2500 Tab content + groups \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
/* One horizontal row (React: flex flex-nowrap + overflow-x) instead of the
 * old two-row wrap; each group is a column with its label below the buttons. */
.pptxv-ribbon-tab-content {
	display: flex;
	flex-wrap: nowrap;
	align-items: center;
	gap: 0;
	min-height: 82px;
	padding: 2px 4px;
	overflow-x: auto;
	overflow-y: hidden;
}
.pptxv-ribbon-tab-content[hidden] { display: none; }
/* Design tab theme galleries: .pptxv-btn is a fixed 28x28 icon-button
   primitive elsewhere in the ribbon, so it needs an auto-width override here
   to fit a swatch preview + label without overlapping its neighbours. */
.pptxv-theme-gallery { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; padding: 4px 8px; }
.pptxv-theme-gallery .pptxv-btn { width: auto; height: auto; gap: 6px; padding: 4px 10px 4px 4px; white-space: nowrap; }
.pptxv-theme-gallery-host { position: relative; display: inline-flex; }
/* The galleries are popovers hung off Browse Themes / Edit Theme, so they must
   float above the ribbon rather than widen it. */
.pptxv-theme-gallery-host > .pptxv-theme-gallery {
	position: absolute;
	top: calc(100% + 4px);
	left: 0;
	z-index: 30;
	max-width: 320px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-card);
	box-shadow: 0 8px 24px rgb(0 0 0 / 0.28);
}
.pptxv-theme-gallery[hidden] { display: none; }
.pptxv-theme-gallery .pptxv-btn[aria-checked='true'] { outline: 2px solid var(--pptx-primary); outline-offset: -2px; }
/* Design > Edit Theme docks the deck THEME EDITOR card, a column, not a chip row. */
.pptxv-theme-gallery-host > .pptxv-deck-theme-editor { display: block; width: 300px; max-height: 70vh; overflow-y: auto; padding: 0; }
.pptxv-theme-swatch-preview { display: block; width: 20px; height: 20px; flex: none; border: 1px solid var(--pptx-border); border-radius: 4px; }
.pptxv-shortcut-help { align-self: center; padding: 5px 8px; color: var(--pptx-muted-foreground); font-size: 11px; }
.pptxv-rgroup {
	display: flex;
	flex: none;
	flex-direction: column;
	align-items: center;
	justify-content: space-between;
	gap: 2px;
	padding: 2px 8px;
	border-right: 1px solid color-mix(in srgb, var(--pptx-border) 40%, transparent);
}
.pptxv-rgroup:last-child { border-right: none; }
.pptxv-rgroup-row { display: flex; flex-wrap: nowrap; align-items: center; gap: 2px; }
/* Sentence-case tiny muted label below each group (React: 9px, no uppercase). */
.pptxv-rgroup-label {
	font-size: 9px;
	line-height: 1;
	color: var(--pptx-muted-foreground);
}
.pptxv-rgroup .pptxv-btn.is-active { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
/* Labelled pill button (React's pill token): icon + text on a muted chip. */
.pptxv-btn.pptxv-btn-pill {
	width: auto;
	gap: 6px;
	padding: 0 10px;
	background: var(--pptx-muted);
	font-size: 12px;
	white-space: nowrap;
}
.pptxv-btn-label { font-size: 12px; }
/* Home > Arrange: group / ungroup / outline width. The spinner reuses the
   inspector's field styling but is narrower, since the ribbon row has no
   caption beside it. */
.pptxv-arrange-extras { display: inline-flex; align-items: center; gap: 2px; }
.pptxv-arrange-extras .pptxv-arrange-stroke { width: 52px; text-align: center; }

/* \u2500\u2500 Home > Slides split button (New Slide + layout caret) \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500*/
.pptxv-slides-split { position: relative; display: inline-flex; align-items: stretch; }
.pptxv-slides-split .pptxv-btn-pill { border-top-right-radius: 0; border-bottom-right-radius: 0; }
.pptxv-slides-caret {
	display: inline-flex;
	align-items: center;
	padding: 0 3px;
	border: none;
	border-left: 1px solid color-mix(in srgb, var(--pptx-border) 60%, transparent);
	border-radius: 0 var(--pptx-radius) var(--pptx-radius) 0;
	background: var(--pptx-muted);
	color: var(--pptx-foreground);
	cursor: pointer;
}
.pptxv-slides-caret:hover { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-slides-caret[hidden] { display: none; }
.pptxv-slides-caret svg { width: 12px; height: 12px; }
.pptxv-slides-menu-host { position: relative; display: inline-flex; }
/* Layout menus anchor to the left of their host (unlike the right-aligned
   primary-row menus, which the shared .pptxv-primary-menu rule right-aligns). */
.pptxv-layout-menu {
	right: auto;
	left: 0;
	display: grid;
	grid-template-columns: repeat(4, minmax(0, 1fr));
	gap: 8px;
	width: 620px;
	max-height: 520px;
	overflow-y: auto;
	padding: 12px;
}
.pptxv-layout-menu[hidden] { display: none; }
.pptxv-layout-tile {
	display: flex;
	min-width: 0;
	flex-direction: column;
	align-items: center;
	gap: 4px;
	border: 2px solid transparent;
	border-radius: var(--pptx-radius, 6px);
	background: transparent;
	color: inherit;
	padding: 4px;
	font: inherit;
	font-size: 11px;
	cursor: pointer;
}
.pptxv-layout-tile:hover { background: var(--pptx-accent); }
.pptxv-layout-tile-current {
	border-color: var(--pptx-primary, #2563eb);
	background: color-mix(in srgb, var(--pptx-primary, #2563eb) 12%, transparent);
}
.pptxv-layout-tile-thumb {
	position: relative;
	flex: none;
	overflow: hidden;
	border: 1px solid var(--pptx-border);
	border-radius: 2px;
}
/* The artwork is drawn at full slide size and the whole surface is scaled, so
   element positions need no conversion. */
.pptxv-layout-tile-surface { position: absolute; left: 0; top: 0; transform-origin: top left; }
.pptxv-layout-tile-frame {
	position: absolute;
	border-style: dashed;
	border-color: color-mix(in srgb, var(--pptx-muted-foreground) 70%, transparent);
	background: color-mix(in srgb, var(--pptx-background) 20%, transparent);
}
.pptxv-layout-tile-name {
	width: 100%;
	overflow: hidden;
	text-overflow: ellipsis;
	white-space: nowrap;
	text-align: center;
}

/* \u2500\u2500 Dropdown popover (font/size/spacing/case/line-spacing) \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500*/
.pptxv-dropdown { position: relative; display: inline-flex; }
.pptxv-dropdown-trigger {
	display: inline-flex;
	align-items: center;
	gap: 4px;
	height: 28px;
	padding: 0 6px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-background);
	color: inherit;
	font: inherit;
	font-size: 11px;
	cursor: pointer;
}
.pptxv-dropdown-trigger:hover:not(:disabled) { background: var(--pptx-accent); }
.pptxv-dropdown-trigger:disabled { opacity: 0.4; cursor: default; }
.pptxv-dropdown-trigger.is-active { background: var(--pptx-accent); }
.pptxv-dropdown-trigger svg { width: 12px; height: 12px; flex: none; }
.pptxv-dropdown-text { max-width: 96px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.pptxv-font-family-dd .pptxv-dropdown-text { max-width: 120px; }
.pptxv-font-size-dd .pptxv-dropdown-trigger { min-width: 44px; justify-content: space-between; }
.pptxv-dropdown-menu {
	/* Positioned by attachAnchoredPopup (position: fixed + inline top/left),
	   which escapes the ribbon row's overflow-x clip (issue #183). */
	z-index: 30;
	min-width: 140px;
	max-height: 240px;
	overflow-y: auto;
	padding: 4px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-card);
	color: var(--pptx-card-foreground);
	box-shadow: 0 6px 20px rgb(0 0 0 / 0.25);
}
.pptxv-dropdown-menu[hidden] { display: none; }
/* Non-selectable heading starting a dropdown group (the font list's theme /
   embedded / added-this-session / all sections). */
.pptxv-dropdown-group {
	padding: 6px 10px 2px;
	color: var(--pptx-muted-foreground);
	font-size: 10px;
	font-weight: 600;
	text-transform: uppercase;
	letter-spacing: 0.04em;
}
.pptxv-dropdown-item-hint {
	margin-left: auto;
	padding-left: 8px;
	color: var(--pptx-muted-foreground);
	font-size: 10px;
}
.pptxv-dropdown-item {
	display: block;
	width: 100%;
	padding: 6px 8px;
	border: none;
	border-radius: 4px;
	background: transparent;
	color: inherit;
	font: inherit;
	text-align: left;
	cursor: pointer;
}
.pptxv-dropdown-item:hover { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-dropdown-item.is-selected { font-weight: 600; color: var(--pptx-primary); }

/* B6: "Recent colours" row (ui/recent-colors-row.ts, the shared colour grid) under the
   property inspector's colour inputs. */
.pptxv-recent-colors { margin-top: 4px; }

/* \u2500\u2500 Find & Replace docked panel \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-findreplace {
	display: flex;
	flex-direction: column;
	gap: 4px;
	padding: 6px 8px;
	border-bottom: 1px solid var(--pptx-border);
	background: var(--pptx-muted);
}
.pptxv-findreplace[hidden] { display: none; }
.pptxv-findreplace-row { display: flex; flex-wrap: wrap; align-items: center; gap: 4px; }
.pptxv-findreplace-input {
	height: 28px;
	min-width: 140px;
	padding: 0 8px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-background);
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 12px;
}
.pptxv-findreplace-input:focus-visible { outline: 2px solid var(--pptx-ring); outline-offset: -1px; }
.pptxv-findreplace-checkbox {
	display: inline-flex;
	align-items: center;
	gap: 4px;
	font-size: 11px;
	color: var(--pptx-muted-foreground);
	cursor: pointer;
}
.pptxv-findreplace-status { font-size: 11px; color: var(--pptx-muted-foreground); }

/* \u2500\u2500 Format Background docked panel (same docked idiom as Find & Replace) \u2500\u2500 */
.pptxv-format-background-panel {
	display: flex;
	flex-direction: column;
	gap: 6px;
	padding: 6px 8px;
	border-bottom: 1px solid var(--pptx-border);
	background: var(--pptx-muted);
	color: var(--pptx-foreground);
	font-size: 12px;
}
.pptxv-format-background-panel[hidden] { display: none; }
.pptxv-format-background-row { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
.pptxv-format-background-label { font-weight: 600; }
.pptxv-format-background-hide-row {
	display: inline-flex;
	align-items: center;
	gap: 6px;
	font-size: 11px;
	color: var(--pptx-muted-foreground);
	cursor: pointer;
}

/* PowerPoint-style File backstage */
.pptxv-backstage{position:fixed;inset:0;z-index:200;display:flex!important;padding:0!important;background:var(--pptx-background,#fafafa);color:var(--pptx-foreground,#242424);font-family:Aptos,"Segoe UI",sans-serif}.pptxv-backstage>aside{width:148px;flex:none;display:flex;flex-direction:column;background:var(--pptx-secondary,#f5eee9);border-right:1px solid var(--pptx-border,#d7d7d7)}.pptxv-bs-back{height:48px;border:0;border-bottom:1px solid var(--pptx-border,#ddd);background:none;color:inherit;font-size:22px}.pptxv-bs-back:hover,.pptxv-backstage nav button:not(.active):hover,.pptxv-bs-recent>button:hover{background:var(--pptx-accent,#eadfd8)}.pptxv-backstage nav{display:flex;min-height:0;flex:1;flex-direction:column;overflow-y:auto;padding:8px 0}.pptxv-backstage nav i{flex:1}.pptxv-backstage nav button{min-height:40px;flex:none;padding:0 16px;border:0;border-left:2px solid transparent;background:none;color:inherit;text-align:left;font:12px inherit;white-space:pre}.pptxv-backstage nav button.active{border-left-color:var(--pptx-primary,#c43e1c);background:var(--pptx-card,#fff);color:var(--pptx-primary,#c43e1c)}.pptxv-backstage main{flex:1;min-width:0;overflow:auto;padding:20px clamp(32px,4vw,72px)}.pptxv-backstage h1{margin:0;font-size:24px;font-weight:600}.pptxv-backstage h2{margin:28px 0 18px;font-size:17px}.pptxv-bs-templates{display:grid;grid-template-columns:repeat(auto-fill,minmax(150px,1fr));gap:24px}.pptxv-bs-templates button{border:0;background:none;color:inherit;text-align:left}.pptxv-bs-templates button>b{display:block;aspect-ratio:16/9;border:1px solid var(--pptx-border,#ccc);box-shadow:0 1px 2px #0002;transition:.15s}.pptxv-bs-templates button:hover>b{transform:translateY(-2px);border-color:var(--pptx-primary,#c43e1c);box-shadow:0 7px 18px #0002}.pptxv-bs-templates strong,.pptxv-bs-templates small{display:block;margin-top:8px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;font-size:12px}.pptxv-bs-templates small{margin-top:2px;color:var(--pptx-muted-foreground,#777);font-size:10px}.pptxv-bs-search{display:flex;align-items:center;gap:8px;width:min(540px,100%);height:40px;margin-top:32px;padding:0 12px;border:1px solid var(--pptx-input,#888);background:var(--pptx-card,#fff);color:var(--pptx-muted-foreground,#666)}.pptxv-bs-search input{min-width:0;flex:1;height:100%;border:0;outline:none;background:transparent;color:var(--pptx-card-foreground,#242424);font-size:13px}.pptxv-bs-search:focus-within{border-color:var(--pptx-ring,#c43e1c)}.pptxv-bs-primary{margin-top:16px;padding:10px 20px;border:0;background:var(--pptx-primary,#c43e1c);color:var(--pptx-primary-foreground,#fff);font-weight:600}.pptxv-bs-recent{border-top:1px solid var(--pptx-border,#ddd)}.pptxv-bs-recent header,.pptxv-bs-recent>button{display:grid;grid-template-columns:1fr 120px 90px;align-items:center;padding:10px 12px}.pptxv-bs-recent header{font-size:11px;font-weight:600;color:var(--pptx-muted-foreground,#666)}.pptxv-bs-recent>button{width:100%;border:0;border-top:1px solid var(--pptx-border,#e5e5e5);background:none;color:inherit;text-align:left;font-size:11px}.pptxv-bs-recent .name{display:flex;min-width:0;align-items:center;gap:12px}.pptxv-bs-recent .name>b{display:grid;width:32px;height:32px;place-items:center;background:var(--pptx-primary,#d24726);color:var(--pptx-primary-foreground,#fff)}.pptxv-bs-recent .name strong,.pptxv-bs-recent .name small{display:block;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-size:13px;font-weight:400}.pptxv-bs-recent .name small,.pptxv-bs-recent p{color:var(--pptx-muted-foreground,#666);font-size:11px}.pptxv-bs-recent p{text-align:center}.pptxv-bs-actions{display:grid;max-width:900px;grid-template-columns:1fr 1fr;gap:20px;margin-top:32px}.pptxv-bs-actions button{display:flex;min-height:112px;gap:16px;padding:20px;border:1px solid var(--pptx-border,#ddd);background:var(--pptx-card,#fff);color:var(--pptx-card-foreground,#242424);text-align:left}.pptxv-bs-actions button:hover{border-color:var(--pptx-primary,#c43e1c);box-shadow:0 5px 15px #0002}.pptxv-bs-actions button>b{display:grid;width:40px;height:40px;flex:none;place-items:center;background:var(--pptx-accent,#fbe9e3);color:var(--pptx-primary,#c43e1c)}.pptxv-bs-actions strong,.pptxv-bs-actions small{display:block;font-size:15px}.pptxv-bs-actions small{margin-top:7px;color:var(--pptx-muted-foreground,#666);font-size:12px;line-height:1.5}.pptxv-bs-card{max-width:760px;margin-top:32px;padding:28px;border:1px solid var(--pptx-border,#ddd);background:var(--pptx-card,#fff);color:var(--pptx-card-foreground,#242424)}.pptxv-bs-card>b{display:grid;width:56px;height:56px;place-items:center;border-radius:50%;background:var(--pptx-primary,#c43e1c);color:var(--pptx-primary-foreground,#fff);font-size:20px}.pptxv-bs-card p,.pptxv-backstage footer{color:var(--pptx-muted-foreground,#666)}.pptxv-bs-card p{line-height:1.6}.pptxv-backstage footer{margin-top:48px;font-size:11px}@media(max-width:700px){.pptxv-backstage>aside{width:112px}.pptxv-bs-actions{grid-template-columns:1fr}.pptxv-bs-recent header,.pptxv-bs-recent>button{grid-template-columns:1fr 90px}.pptxv-bs-recent header span:last-child,.pptxv-bs-recent>button>span:last-child{display:none}}
.pptxv-backstage nav button{display:flex;align-items:center;gap:12px;white-space:normal}.pptxv-backstage nav button>span:first-child{display:grid;width:17px;flex:none;place-items:center}
.pptxv-bs-back-row{display:flex;height:40px;flex:none;border-bottom:1px solid var(--pptx-border,#ddd)}
.pptxv-bs-back{width:100%;height:40px;border-bottom:0}
.pptxv-backstage nav{padding:0 0 8px}
/* File > Open places ("This device" and the host's cloud providers). */
.pptxv-bs-places{display:block;max-width:900px}
/* Mobile: stack the backstage and turn the vertical rail into a horizontal,
   scrollable tab bar with a bottom indicator, and compact the content pane.
   Same breakpoint as the rest of the mobile chrome (mobile-sheet-css.ts). */
@media (max-width: 767px), (max-width: 1023px) and (max-height: 520px) {
	.pptxv-backstage { flex-direction: column; }
	.pptxv-backstage > aside { width: 100%; flex-direction: row; align-items: center; overflow-x: auto; border-right: 0; border-bottom: 1px solid var(--pptx-border, #d7d7d7); }
	.pptxv-bs-back { min-width: 48px; flex: none; height: 48px; border-bottom: 0; border-right: 1px solid var(--pptx-border, #ddd); }
	.pptxv-bs-back-row { width: 48px; height: 48px; border-bottom: 0; border-right: 1px solid var(--pptx-border, #ddd); }
	.pptxv-bs-back { width: 48px; height: 48px; border-right: 0; }
	.pptxv-backstage nav { flex-direction: row; align-items: center; flex-wrap: nowrap; overflow-y: visible; padding: 0; }
	.pptxv-backstage nav i { display: none; }
	.pptxv-backstage nav button { flex: none; white-space: nowrap; border-left: 0; border-bottom: 2px solid transparent; padding: 0 12px; }
	.pptxv-backstage nav button.active { border-left-color: transparent; border-bottom-color: var(--pptx-primary, #c43e1c); }
	.pptxv-backstage main { padding: 16px; }
}
`;var jx=`
/* \u2500\u2500 Primary-row quick actions \u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500\u2500 */
.pptxv-primary-sep { width: 1px; align-self: stretch; margin: 0 4px; background: color-mix(in srgb, var(--pptx-border) 40%, transparent); }
/* React-style "Present" split button + its options dropdown. */
.pptxv-present-split { position: relative; display: inline-flex; align-items: stretch; border-left: 1px solid var(--pptx-border); }
.pptxv-present-main {
	padding: 2px 8px;
	border: none;
	background: transparent;
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 12px;
	cursor: pointer;
}
.pptxv-present-main:hover { background: var(--pptx-accent); }
.pptxv-present-caret {
	display: inline-flex;
	align-items: center;
	padding: 0 4px;
	border: none;
	border-left: 1px solid var(--pptx-border);
	background: transparent;
	color: var(--pptx-foreground);
	cursor: pointer;
}
.pptxv-present-caret:hover, .pptxv-present-caret.is-active { background: var(--pptx-accent); }
.pptxv-present-caret svg { width: 12px; height: 12px; }
/* Right-aligned popover menus (Present options + "..." overflow). */
.pptxv-primary-menu {
	position: absolute;
	top: calc(100% + 4px);
	right: 0;
	z-index: 40;
	min-width: 190px;
	max-height: 320px;
	overflow-y: auto;
	padding: 4px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-card);
	color: var(--pptx-card-foreground);
	box-shadow: 0 6px 20px rgb(0 0 0 / 0.25);
}
.pptxv-primary-menu[hidden] { display: none; }
.pptxv-primary-menu-item {
	display: block;
	width: 100%;
	padding: 6px 8px;
	border: none;
	border-radius: 4px;
	background: transparent;
	color: inherit;
	font: inherit;
	font-size: 12px;
	text-align: left;
	white-space: nowrap;
	cursor: pointer;
}
.pptxv-primary-menu-item:hover { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-primary-menu-sep { margin: 4px 0; border-top: 1px solid color-mix(in srgb, var(--pptx-border) 60%, transparent); }
.pptxv-primary-menu-host { position: relative; display: inline-flex; }
/* Custom-shows quick action ("+ Show"). */
.pptxv-show-btn {
	padding: 2px 8px;
	border: none;
	border-radius: var(--pptx-radius);
	background: var(--pptx-muted);
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 11px;
	white-space: nowrap;
	cursor: pointer;
}
.pptxv-show-btn:hover { background: var(--pptx-accent); }
.pptxv-read-only-badge {
	display: inline-flex;
	align-items: center;
	padding: 1px 8px;
	border-radius: 3px;
	background: color-mix(in srgb, #d97706 90%, transparent);
	color: #fffbeb;
	font-size: 10px;
	white-space: nowrap;
}
.pptxv-read-only-badge[hidden] { display: none; }
/* \u2500\u2500 Tab-row right-side actions \u2500\u2500 */
/* Right side of the tab row: Record + Share, matching React's TabRowActions. */
.pptxv-tabrow-actions { display: inline-flex; align-items: center; gap: 4px; padding-right: 4px; }
.pptxv-tabrow-record {
	display: inline-flex;
	align-items: center;
	gap: 5px;
	padding: 3px 9px;
	border: none;
	border-radius: 3px;
	background: transparent;
	color: var(--pptx-muted-foreground);
	font: inherit;
	font-size: 11px;
	font-weight: 500;
	white-space: nowrap;
	cursor: pointer;
}
.pptxv-tabrow-record:hover { background: var(--pptx-accent); color: var(--pptx-foreground); }
.pptxv-tabrow-record-dot { width: 8px; height: 8px; border-radius: 50%; background: #ef4444; }
/* \u2500\u2500 Ribbon Display Options (Always show Ribbon / Show tabs only / Full-screen mode) \u2500\u2500 */
.pptxv-ribbon-display-btn {
	display: inline-flex;
	align-items: center;
	justify-content: center;
	width: 22px;
	height: 22px;
	padding: 0;
	border: none;
	border-radius: 3px;
	background: transparent;
	color: var(--pptx-muted-foreground);
	cursor: pointer;
}
.pptxv-ribbon-display-btn:hover, .pptxv-ribbon-display-btn.is-active { background: var(--pptx-accent); color: var(--pptx-foreground); }
/* Collapsed to the tab row, the chevron points the other way, as PowerPoint's pin does. */
.pptxv-ribbon[data-ribbon-display='tabs'] .pptxv-ribbon-display-btn svg { transform: rotate(180deg); }
/* The menu hangs under the right end of the tab row; the row itself scrolls and would clip it. */
.pptxv-ribbon-display-anchor { position: relative; height: 0; }
.pptxv-ribbon-display-menu { top: 2px; right: 6px; }
.pptxv-ribbon-display-sep { height: 1px; margin: 4px 0; background: var(--pptx-border); }
.pptxv-ribbon-display-menu .pptxv-primary-menu-item { padding-left: 26px; position: relative; }
.pptxv-ribbon-display-menu .pptxv-primary-menu-item[aria-checked='true']::before {
	content: '';
	position: absolute;
	left: 9px;
	top: 50%;
	width: 9px;
	height: 5px;
	border-left: 1.5px solid currentColor;
	border-bottom: 1.5px solid currentColor;
	transform: translateY(-70%) rotate(-45deg);
}
/* "Show tabs only": a chosen tab lays its commands over the slide instead of pushing it down. */
.pptxv-ribbon > [data-ribbon-overlay] {
	position: absolute;
	left: 0;
	right: 0;
	top: var(--pptxv-ribbon-overlay-top, 0);
	z-index: 35;
	border-bottom: 1px solid var(--pptx-border);
	/* Opaque: some themes make the card colour translucent, and this lies over the slide. */
	background: linear-gradient(var(--pptx-card), var(--pptx-card)), var(--pptx-background);
	box-shadow: 0 8px 20px rgb(0 0 0 / 0.2);
}
/* Full-screen mode: the title bar and the ribbon leave; the strip brings the ribbon back over the slide. */
.pptxv[data-ribbon-display='fullScreen'] > .pptxv-titlebar,
.pptxv[data-ribbon-display='fullScreen'] > .pptxv-qat-row,
.pptxv-ribbon[data-ribbon-display='fullScreen']:not([data-ribbon-peek]) { display: none; }
.pptxv-ribbon[data-ribbon-display='fullScreen'][data-ribbon-peek] {
	position: absolute;
	top: 0;
	left: 0;
	right: 0;
	z-index: 35;
	background: linear-gradient(var(--pptx-card), var(--pptx-card)), var(--pptx-background);
	box-shadow: 0 8px 20px rgb(0 0 0 / 0.2);
}
.pptxv-ribbon-reveal {
	flex: none;
	display: flex;
	align-items: center;
	justify-content: center;
	height: 14px;
	padding: 0;
	border: none;
	border-bottom: 1px solid var(--pptx-border);
	background: var(--pptx-card);
	color: var(--pptx-muted-foreground);
	font: inherit;
	font-size: 14px;
	line-height: 1;
	letter-spacing: 2px;
	cursor: pointer;
}
.pptxv-ribbon-reveal:hover { background: var(--pptx-accent); color: var(--pptx-foreground); }
`;var Yx=`
.pptxv-signature-badge-row {
	display: flex;
	align-items: center;
	padding: 4px 12px;
}
.pptxv-signature-badge-row[hidden] { display: none; }
.pptxv-signature-badge {
	--pptxv-signature-tone: var(--pptx-muted-foreground);
	display: inline-flex;
	align-items: center;
	gap: 4px;
	padding: 2px 8px;
	border: 1px solid color-mix(in srgb, var(--pptxv-signature-tone) 40%, transparent);
	border-radius: 6px;
	background: color-mix(in srgb, var(--pptxv-signature-tone) 14%, transparent);
	color: var(--pptxv-signature-tone);
	font: inherit;
	font-size: 11px;
	font-weight: 500;
	cursor: pointer;
}
.pptxv-signature-badge:hover { background: color-mix(in srgb, var(--pptxv-signature-tone) 24%, transparent); }
.pptxv-signature-badge:focus-visible { outline: 2px solid var(--pptx-ring); outline-offset: 1px; }
.pptxv-signature-badge[data-tone='success'] { --pptxv-signature-tone: #16a34a; }
.pptxv-signature-badge[data-tone='caution'] { --pptxv-signature-tone: #d97706; }
.pptxv-signature-badge[data-tone='danger'] { --pptxv-signature-tone: #dc2626; }
.pptxv-signature-badge svg { width: 14px; height: 14px; flex: none; }
.pptxv.pptxv-presenting .pptxv-signature-badge-row { display: none; }
@media (max-width: 767px), (max-width: 1023px) and (max-height: 520px) {
	.pptxv-signature-badge-row { display: none; }
}
`;var Xx=`
.pptxv-tpl-dialog-layer {
	position: fixed;
	inset: 0;
	z-index: 1200;
	display: flex;
	align-items: center;
	justify-content: center;
}
.pptxv-tpl-dialog-layer[hidden] { display: none; }
.pptxv-tpl-dialog-backdrop {
	position: absolute;
	inset: 0;
	width: 100%;
	height: 100%;
	padding: 0;
	border: 0;
	background: rgb(0 0 0 / 0.5);
	cursor: default;
}
.pptxv-tpl-dialog {
	position: relative;
	z-index: 1;
	display: flex;
	flex-direction: column;
	width: min(640px, 92vw);
	max-height: 80vh;
	overflow: hidden;
	border: 1px solid var(--pptx-border);
	border-radius: 8px;
	background: var(--pptx-background);
	color: var(--pptx-foreground);
	box-shadow: 0 20px 50px rgb(0 0 0 / 0.35);
}
.pptxv-tpl-dialog:focus { outline: none; }
.pptxv-tpl-dialog-header,
.pptxv-tpl-dialog-footer {
	display: flex;
	align-items: center;
	padding: 12px 16px;
}
.pptxv-tpl-dialog-header {
	justify-content: space-between;
	border-bottom: 1px solid var(--pptx-border);
}
.pptxv-tpl-dialog-heading { display: flex; flex-direction: column; gap: 2px; }
.pptxv-tpl-dialog-heading h2 { margin: 0; font-size: 14px; font-weight: 500; }
.pptxv-tpl-dialog-heading p { margin: 0; font-size: 11px; color: var(--pptx-muted-foreground); }
.pptxv-tpl-dialog-close {
	display: grid;
	width: 28px;
	height: 28px;
	padding: 0;
	place-items: center;
	border: 0;
	border-radius: var(--pptx-radius);
	background: transparent;
	color: inherit;
	font: inherit;
	font-size: 20px;
	line-height: 1;
	cursor: pointer;
}
.pptxv-tpl-dialog-close:hover { background: var(--pptx-muted); }
.pptxv-tpl-dialog-body { flex: 1; min-height: 0; overflow-y: auto; padding: 12px; }
.pptxv-tpl-options { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 8px; }
.pptxv-tpl-option {
	display: flex;
	min-width: 0;
	padding: 8px;
	align-items: center;
	flex-direction: column;
	gap: 4px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: transparent;
	color: inherit;
	font: inherit;
	cursor: pointer;
}
.pptxv-tpl-option:hover { background: color-mix(in srgb, var(--pptx-muted) 50%, transparent); }
.pptxv-tpl-option.is-selected {
	border-color: var(--pptx-primary);
	background: color-mix(in srgb, var(--pptx-primary) 20%, transparent);
}
.pptxv-tpl-preview { border-radius: var(--pptx-radius); }
.pptxv-tpl-option-label { font-size: 10px; line-height: 1.25; text-align: center; }
.pptxv-tpl-dialog-footer {
	justify-content: flex-end;
	gap: 8px;
	border-top: 1px solid var(--pptx-border);
}
.pptxv-tpl-dialog button:focus-visible { outline: 2px solid var(--pptx-ring); outline-offset: 1px; }

@media (max-width: 767px) {
	.pptxv-tpl-dialog-layer { align-items: flex-end; }
	.pptxv-tpl-dialog { width: 100%; max-height: 88dvh; border-radius: 16px 16px 0 0; }
	.pptxv-tpl-options { grid-template-columns: repeat(2, minmax(0, 1fr)); }
}
`;var Zx=pptx.TITLE_BAR_METRICS,A1=`
.pptxv {
	position: relative;
	display: flex;
	flex-direction: column;
	width: 100%;
	height: 100%;
	min-height: 0;
	overflow: hidden;
	background: var(--pptx-background);
	color: var(--pptx-foreground);
	font-family: var(--_pptx-font, system-ui, sans-serif);
	font-size: 14px;
	/* Text autosizing: the viewer scales the whole slide as one unit, so a
	 * mobile browser must not inflate the glyphs alone (it changes wrapping
	 * and clips text). Mirrors the React theme.css rule. */
	-webkit-text-size-adjust: none;
	text-size-adjust: none;
	/* Own stacking context: the slide, selection handles and every overlay inside stay
	 * below whatever the host page stacks above the viewer (a drawer, a dialog). */
	isolation: isolate;
}
.pptxv *, .pptxv *::before, .pptxv *::after { box-sizing: border-box; }
.pptxv:focus { outline: none; }
.pptxv:focus-visible { outline: 2px solid var(--pptx-ring); outline-offset: -2px; }
.pptxv :is(button, a, input, select, textarea, [tabindex]):not([data-pptx-search-input]):focus-visible { outline: 2px solid var(--pptx-ring) !important; outline-offset: 2px; }
.pptxv :is(button, [role='button']):not([role='switch']):not([data-pptx-compact]):not([data-pptx-backstage-nav-item]) { min-width: 24px; min-height: 24px; touch-action: manipulation; }
@media (prefers-reduced-motion: reduce) {
	.pptxv *, .pptxv *::before, .pptxv *::after { animation-duration: 0.01ms !important; animation-iteration-count: 1 !important; transition-duration: 0.01ms !important; scroll-behavior: auto !important; }
}
@media (forced-colors: active) {
	.pptxv :is(button, a, input, select, textarea, [tabindex]):not([data-pptx-search-input]):focus-visible { outline-color: Highlight; }
	.pptxv [data-pptx-search-surface]:focus-within { outline: 2px solid Highlight; outline-offset: 2px; }
	/* Contrast themes drop the accent fills that mark a pressed toggle, a selected tab or option and
	 * the current slide. !important keeps a more specific accent rule from winning over these. */
	.pptxv :is([aria-pressed='true'], [aria-selected='true']) {
		forced-color-adjust: none;
		background: Highlight !important;
		color: HighlightText !important;
	}
	.pptxv :is([aria-pressed='true'], [aria-selected='true']) * { color: inherit !important; }
	.pptxv [aria-current]:not([aria-current='false']) { outline: 2px solid Highlight !important; outline-offset: -2px; }
}

/* Ribbon shell layout (primary row + nav row + tab bar + groups) lives in
 * ribbon-css.ts; .pptxv-btn below is the shared icon-button primitive used by
 * both the ribbon and the inspector. */
.pptxv-btn {
	display: inline-flex;
	align-items: center;
	justify-content: center;
	width: 28px;
	height: 28px;
	padding: 0;
	border: none;
	border-radius: var(--pptx-radius);
	background: transparent;
	color: inherit;
	cursor: pointer;
}
/* Breathing room around a text label. Deliberately at .pptxv-btn's own
 * specificity and just after it, so it beats the padding: 0 above (a label
 * touching the button edge reads as one run of words in a ribbon row) while any
 * context that already dresses its own buttons, e.g. .pptxv-eqdlg-footer
 * button, still wins and keeps its dialog metrics. */
.pptxv-btn-text { padding: 0 6px; }
/* Hit-area contract for a button whose content is a TEXT label rather than a
 * 16px icon (makeButton's "text" option). The 28x28 box above cannot hold a
 * word and .pptxv-btn does not clip, so without this the label is painted, and
 * HIT-TESTED, outside the button's own rect and on top of its neighbours: a
 * click at one button's centre then activates the button beside it, because the
 * later sibling paints last. Sizing the box to its label, and refusing to
 * flex-shrink below it (which would re-create the overflow the moment a tab row
 * runs out of width), keeps every button's ink inside its own bounding rect, so
 * a coordinate click always reaches the control it looks like it is over. This
 * is authoritative on purpose; the specialisations that give a text button its
 * own metrics (.pptxv-btn-pill,
 * .pptxv-theme-gallery,
 * .pptxv-presentation-touch-controls) are declared later in the sheet at equal
 * specificity and keep winning. */
.pptxv-btn.pptxv-btn-text {
	width: auto;
	min-width: 28px;
	flex: none;
	white-space: nowrap;
}
.pptxv-btn:hover:not(:disabled) { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-btn:disabled { opacity: 0.4; cursor: default; }
.pptxv-btn.is-active { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-btn:focus-visible { outline: 2px solid var(--pptx-ring); outline-offset: 1px; }
.pptxv-btn svg { width: 16px; height: 16px; display: block; }
.pptxv-counter, .pptxv-zoom-label {
	padding: 0 8px;
	color: var(--pptx-muted-foreground);
	white-space: nowrap;
	font-variant-numeric: tabular-nums;
}
.pptxv-autosave-status {
	padding: 0 6px;
	font-size: 12px;
	white-space: nowrap;
	color: var(--pptx-muted-foreground);
}
.pptxv-autosave-status.is-saving { color: var(--pptx-accent-foreground); opacity: 0.8; }
.pptxv-autosave-status.is-error { color: #dc2626; }

/* Crash-recovery prompt (\`autosave/autosave-recovery-dialog\`). It reuses the
   \`pptxv-parity-*\` dialog shell, so only its own three classes are declared
   here; the shell rules live in \`parity-dialog-css\`. */
.pptxv-autosave-recovery .pptxv-parity-dialog { width: min(420px, calc(100vw - 32px)); }
.pptxv-autosave-recovery .pptxv-parity-footer { flex-wrap: wrap; }
.pptxv-autosave-recovery-message { margin: 0; overflow-wrap: anywhere; line-height: 1.45; }
.pptxv-autosave-recovery-age { margin: 0; color: var(--pptx-muted-foreground); font-size: 11px; }

/* \xE2\u201D\u20AC\xE2\u201D\u20AC PowerPoint-style title bar \xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC
   The shared pptx-ui-title-bar owns its own layout, metrics and responsive rules;
   only host-owned slotted parts (the AI toggle) are styled here. */
.pptxv-titlebar, .pptxv-qat-strip { display: block; }
.pptxv-titlebar-btn { width: 24px; height: 24px; }
.pptxv-titlebar-btn:hover:not(:disabled) { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-titlebar-btn:focus-visible { outline: 2px solid var(--pptx-ring); outline-offset: 1px; }
@media (max-width: 767px), (max-width: 1023px) and (max-height: 520px) { .pptxv-qat-row { display: none; } }

/* Quick Access Toolbar docked below the Ribbon (Options > Quick Access
   Toolbar > position); hidden and empty until the strip is moved in. */
.pptxv-qat-row[hidden] { display: none; }

/* Trust Center > Protected View banner: PowerPoint's persistent "this file
   is read-only until you Enable Editing" bar under the Ribbon. */
.pptxv-protected-view {
	display: flex;
	align-items: center;
	gap: 8px;
	padding: 6px ${Zx.paddingX}px;
	background: #fef3c7;
	color: #78350f;
	border-bottom: 1px solid #fcd34d;
	font-size: ${Zx.fontSize}px;
}
.pptxv-protected-view svg { width: 16px; height: 16px; flex: none; }
.pptxv-protected-view-text { flex: 1 1 auto; }
.pptxv-protected-view-enable {
	flex: none;
	padding: 3px 10px;
	border: 1px solid #b45309;
	border-radius: 4px;
	background: #fff;
	color: #78350f;
	font: inherit;
	font-weight: 600;
	cursor: pointer;
}
.pptxv-protected-view-enable:hover { background: #fde68a; }
/* The bar stays in the DOM and toggles "hidden", which its "display: flex" would
   override on a host page without a preflight reset. */
.pptxv-protected-view[hidden] { display: none; }

/* \xE2\u201D\u20AC\xE2\u201D\u20AC Body: thumbnail rail + viewport \xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC */
.pptxv-body { display: flex; flex: 1; min-height: 0; }
.pptxv-thumbs {
	flex: none;
	width: 168px;
	min-height: 0;
	border-right: 1px solid var(--pptx-border);
	background: var(--pptx-card);
	display: flex;
	flex-direction: column;
}
/* Scrollable slide list; the Add Slide footer stays pinned below it. */
.pptxv-thumbs-list {
	flex: 1;
	min-height: 0;
	overflow-y: auto;
	overflow-x: hidden;
	padding: 8px;
	display: flex;
	flex-direction: column;
	gap: 8px;
}
/* Virtualized rail: block layout for the absolute-positioned window. :where()
   keeps the .pptxv-thumbs-virtualized part at zero specificity so the mobile
   and presenting display:none rules on the rail still win. */
.pptxv-thumbs-window { gap: 8px; }
:where(.pptxv-thumbs-virtualized) .pptxv-thumbs-list { display: block; }
.pptxv-thumbs[hidden] { display: none; }
.pptxv-thumbs-footer {
	flex: none;
	padding: 6px 8px;
	border-top: 1px solid var(--pptx-border);
}
.pptxv-thumbs-footer[hidden] { display: none; }
.pptxv-thumbs-add {
	display: flex;
	width: 100%;
	align-items: center;
	justify-content: center;
	gap: 4px;
	padding: 4px 8px;
	border: 0;
	border-radius: 4px;
	background: transparent;
	color: var(--pptx-muted-foreground);
	font-size: 11px;
	cursor: pointer;
}
.pptxv-thumbs-add:hover { background: var(--pptx-accent); color: var(--pptx-foreground); }
.pptxv-thumbs-add svg { width: 12px; height: 12px; }
.pptxv-thumb {
	display: flex;
	align-items: flex-start;
	gap: 6px;
	padding: 0;
	border: none;
	background: transparent;
	color: inherit;
	cursor: pointer;
	text-align: left;
}
.pptxv-thumb-num {
	flex: none;
	width: 16px;
	font-size: 11px;
	color: var(--pptx-muted-foreground);
	line-height: 1.4;
}
.pptxv-thumb-frame {
	position: relative;
	overflow: hidden;
	border: 2px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: #fff;
}
.pptxv-thumb.is-active .pptxv-thumb-frame { border-color: var(--pptx-primary); }
.pptxv-thumb.is-selected { background: color-mix(in srgb, var(--pptx-primary) 12%, transparent); }
.pptxv-thumb.is-selected .pptxv-thumb-frame { border-color: color-mix(in srgb, var(--pptx-primary) 50%, transparent); }
.pptxv-thumb:focus-visible .pptxv-thumb-frame { outline: 2px solid var(--pptx-ring); }
/* Hidden slide (PowerPoint's Hide Slide): dim the preview and strike the slide
   number with the shared diagonal slash. The slash carries the meaning on its
   own, because dimming is a colour signal and a dark thumbnail looks dim too. */
.pptxv-thumb[data-pptx-slide-hidden] .pptxv-thumb-frame > :first-child { opacity: ${pptx.HIDDEN_SLIDE_DIM_OPACITY}; }
.pptxv-thumb[data-pptx-slide-hidden] .pptxv-thumb-num { background-image: ${pptx.HIDDEN_SLIDE_SLASH_GRADIENT}; }
.pptxv-thumb-hidden {
	position: absolute;
	right: 2px;
	bottom: 2px;
	z-index: 10;
	display: inline-flex;
	color: var(--pptx-muted-foreground);
}
.pptxv-thumb-hidden svg { width: 12px; height: 12px; }
.pptxv-sr-only {
	position: absolute;
	width: 1px;
	height: 1px;
	margin: -1px;
	padding: 0;
	overflow: hidden;
	clip-path: inset(50%);
	white-space: nowrap;
	border: 0;
}
.pptxv-thumb-section { display: flex; flex-direction: column; gap: 6px; }
.pptxv-thumb-section-header { display: flex; align-items: center; gap: 2px; min-width: 0; }
.pptxv-thumb-section-toggle {
	min-width: 0;
	flex: 1;
	border: 0;
	background: transparent;
	color: var(--pptx-foreground);
	font-size: 11px;
	font-weight: 600;
	text-align: left;
	cursor: pointer;
}
/* React's SectionBlock paints the same 10px p15:sectionPr/@clr dot. */
.pptxv-thumb-section-color { display: inline-block; flex: none; width: 10px; height: 10px; border-radius: 50%; }
.pptxv-thumb-section-rename {
	min-width: 0;
	flex: 1;
	padding: 0 4px;
	border: 1px solid var(--pptx-primary, #3b82f6);
	border-radius: 3px;
	background: var(--pptx-card);
	color: var(--pptx-card-foreground);
	font: inherit;
}
.pptxv-thumb-section-slides { display: flex; flex-direction: column; gap: 8px; }

/* \xE2\u201D\u20AC\xE2\u201D\u20AC Viewport / stage \xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC */
.pptxv-viewport {
	flex: 1;
	min-width: 0;
	overflow: auto;
	display: grid;
	/*
	 * Centred both ways, matching every other binding's canvas viewport
	 * (React/Vue/Angular now flex + 'margin: auto', Svelte flex + 'margin:
	 * auto'): the slide sits in the middle of the scroll area rather than
	 * pinned under the toolbar.
	 */
	place-items: center center;
	padding: 16px;
	background: var(--pptx-muted);
}
.pptxv-stage-wrap {
	position: relative;
	overflow: hidden;
	flex: none;
	box-shadow: 0 2px 12px rgb(0 0 0 / 0.25);
}
/* The slide surface must NOT inherit the chrome's typography. The .pptxv root
   sets font-size 14px for the ribbon/panels, and that cascaded into slide
   content that authors no size of its own (table cells are the visible case),
   so the same deck rendered its table text 14px here and 16px in the other
   four bindings, which take the document default. Restating the baseline on
   the stage keeps slide content independent of chrome styling. */
.pptxv-stage { background: #fff; font-size: 16px; }
/* In editor mode the slide surface must own all pointer/touch gestures so a
   finger drag/resize/rotate isn't stolen by the browser for panning or
   pinch-zoom. View-only mode keeps default touch behaviour so the deck scrolls. */
.pptxv-editable .pptxv-stage-wrap { touch-action: none; }
.pptxv-stage-wrap[data-draw-tool="pen"],
.pptxv-stage-wrap[data-draw-tool="freeform"],
.pptxv-stage-wrap[data-draw-tool="highlighter"] { cursor: crosshair; }
.pptxv-stage-wrap[data-draw-tool="eraser"] { cursor: cell; }
.pptxv-para { margin: 0; }

/* \xE2\u201D\u20AC\xE2\u201D\u20AC Selection overlay (editing) \xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC */
/* Every slide element carries an explicit numeric z-index (index-based, see
   element-styles.ts), so on a slide with more than 5 elements this host used
   to paint BEHIND later ones, hiding the selected element's own resize/rotate
   handles behind its own fill (worst on a rotated shape, where the rotate
   knob deliberately overlaps the box) and stealing their clicks. Pinned above
   any realistic per-slide element count, matching the React binding's
   'SelectionHandleOverlay' (z-index 58). */
.pptxv-editor-overlay {
	position: absolute;
	inset: 0;
	pointer-events: none;
	z-index: 58;
}
.pptxv-sel-box {
	position: absolute;
	box-sizing: border-box;
	border: 1px solid var(--pptx-ring);
	pointer-events: none;
	transform-origin: center;
}
/* The group a selected member sits in (selecting inside a group): a quiet
   dashed frame, like PowerPoint's, that never takes the pointer. */
.pptxv-group-frame {
	position: absolute;
	box-sizing: border-box;
	border: 1px dashed var(--pptx-ring);
	opacity: 0.7;
	pointer-events: none;
}
.pptxv-group-frame[hidden] {
	display: none;
}
.pptxv-sel-handle {
	--pptx-handle-hit-inset: 0px;
	position: absolute;
	padding: 0;
	border: 0;
	background: transparent;
	pointer-events: none;
	/* The handle must own its touch gesture (no scroll/zoom stealing). */
	touch-action: none;
}
.pptxv-control-artwork {
	box-sizing: border-box;
	border: 1px solid;
	box-shadow: 0 1px 2px rgb(0 0 0 / 0.3);
}
/*
 * The contenteditable surface double-click opens over a text element.
 *
 * It is mounted in the editor overlay, which is pointer-events: none, so it
 * has to take pointer events back or a click inside it never reaches the caret.
 * The position matters just as much: the surface is placed with left/top in
 * the overlay's space, and without this it laid out statically at the overlay's
 * origin - the right size, a whole slide away from the text it was editing.
 * Scoped to the text surface: the table-cell editor shares
 * .pptxv-inline-editor but is an input stretched inside its own cell.
 */
.pptxv-inline-text-editor {
	position: absolute;
	z-index: 6;
	box-sizing: border-box;
	outline: none;
	cursor: text;
	pointer-events: auto;
	white-space: pre-wrap;
	overflow-wrap: break-word;
	touch-action: none;
}
/*
 * While an element's own inline text editor is open (see
 * editor-stage-interactions.ts), suppress THIS element's static text render:
 * the editor surface above it has no opaque background of its own, so the two
 * rendering simultaneously produced a duplicated, offset "text shadow"
 * (issue #182).
 */
.pptxv-inline-editing-source > .pptxv-text,
.pptxv-inline-editing-source > .pptxv-wordart {
	visibility: hidden;
}
.pptxv-rotate-stem {
	position: absolute;
	left: 50%;
	width: 1px;
	margin-left: -0.5px;
	background: var(--pptx-ring);
	pointer-events: none;
}
.pptxv-rotate-knob {
	position: absolute;
	left: 50%;
	padding: 0;
	border: 0;
	background: transparent;
	cursor: grab;
	pointer-events: auto;
	/* The knob must own its touch gesture (no scroll/zoom stealing). */
	touch-action: none;
}
/* PowerPoint's shape-adjustment handle: the amber diamond that reshapes a
   preset (a:avLst) instead of resizing its box. Rotated 45deg rather than
   drawn as a path so it scales with the coarse-pointer bump below. */
.pptxv-adjust-handle {
	position: absolute;
	width: 10px;
	height: 10px;
	margin: -5px 0 0 -5px;
	padding: 0;
	border: 1px solid #b45309;
	border-radius: 1px;
	background: #fbbf24;
	transform: rotate(45deg);
	cursor: ew-resize;
	pointer-events: auto;
	/* The handle must own its touch gesture (no scroll/zoom stealing). */
	touch-action: none;
	box-shadow: 0 1px 2px rgb(0 0 0 / 0.3);
}
/* On coarse (touch) pointers a 10px handle is far too small to grab reliably;
   grow the resize/rotate/adjust hit targets to a finger-friendly size. */
@media (pointer: coarse) {
	.pptxv-sel-handle { --pptxv-resize-size: 22px; }
	.pptxv-rotate-knob { --pptxv-rotate-size: 24px; }
	.pptxv-adjust-handle { width: 20px; height: 20px; margin: -10px 0 0 -10px; }
}
/* Connector endpoint authoring: the two handles on a selected connector, and
   the candidate connection sites revealed while one is being dragged. A bound
   end is filled, a loose one hollow, so "is this connector actually attached?"
   is answerable at a glance. */
.pptxv-connector-endpoints {
	position: absolute;
	inset: 0;
	pointer-events: none;
	z-index: 6;
}
.pptxv-connector-endpoint {
	position: absolute;
	width: 10px;
	height: 10px;
	margin: -5px 0 0 -5px;
	padding: 0;
	border: 2px solid #fff;
	border-radius: 9999px;
	background: #fff;
	box-shadow: 0 0 0 1px #16a34a;
	cursor: crosshair;
	pointer-events: auto;
	touch-action: none;
}
.pptxv-connector-endpoint.is-attached {
	background: #16a34a;
}
.pptxv-connection-site {
	position: absolute;
	width: 8px;
	height: 8px;
	margin: -4px 0 0 -4px;
	border: 2px solid #3b82f6;
	border-radius: 9999px;
	background: rgb(96 165 250 / 0.6);
}
.pptxv-connection-site.is-snapped {
	background: #3b82f6;
}
@media (pointer: coarse) {
	.pptxv-connector-endpoint { width: 20px; height: 20px; margin: -10px 0 0 -10px; }
}
.pptxv-snap-layer {
	position: absolute;
	inset: 0;
	pointer-events: none;
}
/* PowerPoint's floating "Chart Elements"/"Chart Styles"/"Chart Filters"
   quick-action icons, shown just outside a selected chart's top-right
   corner. Unscaled, like the connector-endpoint layer above: geometry is
   already resolved to screen px by the shared descriptor before it reaches
   this stylesheet. */
.pptxv-chart-quick-actions {
	position: absolute;
	inset: 0;
	pointer-events: none;
	z-index: 6;
}
/* Fixed, opaque colours rather than --pptx-muted/--pptx-accent: this button
   floats over the SLIDE CANVAS (any colour, often white), not the app's own
   dark chrome those tokens are tuned for, so a theme's translucent
   --pptx-accent (meant for a dark backdrop) can leave the icon unreadable on
   hover against whatever the canvas shows through. */
.pptxv-chart-quick-btn {
	position: absolute;
	display: flex;
	align-items: center;
	justify-content: center;
	pointer-events: auto;
	border-radius: 4px;
	border: 1px solid #d1d5db;
	background: #ffffff;
	color: #374151;
	cursor: pointer;
}
.pptxv-chart-quick-btn svg {
	width: 14px;
	height: 14px;
}
.pptxv-chart-quick-btn:hover {
	background: #f3f4f6;
}
.pptxv-chart-quick-btn:disabled {
	opacity: 0.6;
	cursor: not-allowed;
}
.pptxv-chart-quick-card {
	position: absolute;
	pointer-events: auto;
	z-index: 10;
	display: flex;
	flex-direction: column;
	gap: 0.35rem;
	min-width: 11rem;
	padding: 0.5rem;
	border-radius: 6px;
	border: 1px solid var(--pptx-border, #444);
	background: var(--pptx-muted, #2a2a3d);
	box-shadow: 0 4px 16px rgb(0 0 0 / 0.35);
}
.pptxv-chart-quick-card h5 {
	font-size: 10px;
	font-weight: 600;
	text-transform: uppercase;
	letter-spacing: 0.05em;
	margin: 0;
}
.pptxv-chart-quick-card .row {
	display: flex;
	align-items: center;
	gap: 0.35rem;
	font-size: 11px;
	cursor: pointer;
}
.pptxv-chart-quick-card .name {
	overflow: hidden;
	text-overflow: ellipsis;
	white-space: nowrap;
}
.pptxv-chart-quick-styles {
	display: grid;
	grid-template-columns: repeat(3, 1fr);
	gap: 0.35rem;
	min-width: 12rem;
}
.pptxv-chart-quick-swatch {
	border-radius: 4px;
	overflow: hidden;
	border: 1px solid var(--pptx-border, #444);
	padding: 0;
	cursor: pointer;
}
.pptxv-chart-quick-swatch.is-applied {
	border-color: var(--pptx-primary, #6a8dff);
	box-shadow: 0 0 0 1px var(--pptx-primary, #6a8dff);
}
.pptxv-chart-quick-swatch .swatch-row {
	display: flex;
	height: 20px;
	width: 100%;
}
.pptxv-chart-quick-swatch .swatch-row > span {
	flex: 1 1 auto;
}
.pptxv-snap-line { position: absolute; background: var(--pptx-destructive); }
.pptxv-snap-v { top: 0; bottom: 0; width: 1px; }
.pptxv-snap-h { left: 0; right: 0; height: 1px; }

/* \xE2\u201D\u20AC\xE2\u201D\u20AC Speaker notes panel \xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC */
.pptxv-notes {
	display: flex;
	flex-direction: column;
	flex: none;
	border-top: 1px solid var(--pptx-border);
	background: var(--pptx-card);
	color: var(--pptx-card-foreground);
}
.pptxv-notes-header {
	display: flex;
	align-items: center;
	justify-content: space-between;
	width: 100%;
	padding: 6px 10px;
	border: none;
	background: transparent;
	color: var(--pptx-muted-foreground);
	font-size: 0.8125rem;
	font-weight: 600;
	text-align: left;
	cursor: pointer;
}
.pptxv-notes-header:hover { background: var(--pptx-accent); color: var(--pptx-accent-foreground); }
.pptxv-notes-header:focus-visible { outline: 2px solid var(--pptx-ring); outline-offset: -2px; }
.pptxv-notes-chevron { font-size: 0.75rem; }
.pptxv-notes-body { padding: 0 10px 10px; }
.pptxv-notes-body[hidden] { display: none; }
.pptxv-notes-toolbar { margin: 0 0 6px; } /* the row itself is the shared pptx-ui-notes-toolbar */
.pptxv-notes-rich-editor {
  box-sizing: border-box; width: 100%; min-height: 76px; max-height: 192px; overflow-y: auto;
  border: 1px solid var(--pptx-border); border-radius: 4px; background: var(--pptx-muted);
  color: var(--pptx-foreground); padding: 7px 9px; font-size: 0.75rem; line-height: 1.4; white-space: pre-wrap;
}
.pptxv-notes-rich-editor:focus-visible { outline: 2px solid var(--pptx-ring); outline-offset: -1px; }
.pptxv-notes-rich-editor[contenteditable='false'] { cursor: default; opacity: 0.85; }
.pptxv-notes-textarea {
	box-sizing: border-box;
	width: 100%;
	min-height: 80px;
	max-height: 200px;
	padding: 8px;
	border: 1px solid var(--pptx-border);
	border-radius: var(--pptx-radius);
	background: var(--pptx-muted);
	color: var(--pptx-foreground);
	font: inherit;
	font-size: 0.8125rem;
	line-height: 1.5;
	resize: vertical;
}
.pptxv-notes-textarea:focus-visible { outline: 2px solid var(--pptx-ring); outline-offset: -1px; }
.pptxv-notes-textarea:disabled,
.pptxv-notes-textarea:read-only { cursor: default; opacity: 0.85; }
.pptxv.pptxv-presenting .pptxv-notes { display: none; }
/* On phones the collapsed strip is pure clutter: the mobile action sheet's
   Notes button is the entry point, so hide the panel entirely until opened
   (React parity). */
@media (max-width: 767px), (max-width: 1023px) and (max-height: 520px) {
	.pptxv-notes[data-collapsed='true'] { display: none; }
}

/* \xE2\u201D\u20AC\xE2\u201D\u20AC Bottom status bar \xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC */
/* The row itself is the shared pptx-ui-status-bar; only visibility is host-owned. */
.pptxv.pptxv-presenting .pptxv-statusbar { display: none; }

@media (max-width: 767px), (max-width: 1023px) and (max-height: 520px) {
	.pptxv-ribbon,
	.pptxv-thumbs,
	.pptxv-inspector,
	.pptxv-statusbar { display: none; }
	.pptxv-viewport { padding: 10px; }
}

/* \xE2\u201D\u20AC\xE2\u201D\u20AC Placeholder (element types without a renderer yet) \xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC */
.pptxv-placeholder {
	display: flex;
	align-items: center;
	justify-content: center;
	border: 1px dashed var(--pptx-muted-foreground);
	border-radius: 4px;
	background: rgb(127 127 127 / 0.08);
}
.pptxv-placeholder-label {
	padding: 2px 8px;
	font-size: 12px;
	color: var(--pptx-muted-foreground);
	background: rgb(127 127 127 / 0.12);
	border-radius: 4px;
}

/* \xE2\u201D\u20AC\xE2\u201D\u20AC Media fallback chrome (authoring canvas only, see mediaFallbackVisual) \xE2\u201D\u20AC\xE2\u201D\u20AC */
.pptxv-media-badge {
	position: absolute;
	inset: 0;
	display: flex;
	flex-direction: column;
	align-items: center;
	justify-content: center;
	gap: 4px;
	font-size: 11px;
	color: rgb(255 255 255 / 0.8);
	filter: drop-shadow(0 1px 2px rgb(0 0 0 / 0.5));
	pointer-events: none;
}
.pptxv-media-badge svg {
	width: 48px;
	height: 48px;
}
.pptxv-media-badge-missing {
	color: rgb(255 255 255 / 0.6);
}
.pptxv-media-badge-missing svg {
	width: 32px;
	height: 32px;
}
.pptxv-media-placeholder {
	flex-direction: column;
	gap: 4px;
	color: var(--pptx-muted-foreground);
}
.pptxv-media-placeholder svg {
	width: 32px;
	height: 32px;
}

/* \xE2\u201D\u20AC\xE2\u201D\u20AC Overlays \xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC */
.pptxv-overlay {
	position: absolute;
	inset: 0;
	display: flex;
	align-items: center;
	justify-content: center;
	background: color-mix(in srgb, var(--pptx-background) 70%, transparent);
	z-index: 10;
}
.pptxv-overlay[hidden] { display: none; }
.pptxv-error-message { color: var(--pptx-destructive); padding: 0 24px; text-align: center; }
.pptxv-empty { color: var(--pptx-muted-foreground); }

/* \xE2\u201D\u20AC\xE2\u201D\u20AC In-content loading (e.g. a 3D chart scene probing/mounting three.js) \xE2\u201D\u20AC\xE2\u201D\u20AC */
.pptxv-chart3d-loading {
	width: 100%;
	height: 100%;
	display: flex;
	align-items: center;
	justify-content: center;
	gap: 8px;
	color: var(--pptx-muted-foreground);
	font-size: 12px;
}
.pptxv-spinner {
	width: 1.25rem;
	height: 1.25rem;
	border: 3px solid var(--pptx-border);
	border-top-color: var(--pptx-primary);
	border-radius: 50%;
	animation: pptxv-spin 0.8s linear infinite;
}
@keyframes pptxv-spin {
	to { transform: rotate(360deg); }
}

/* \xE2\u201D\u20AC\xE2\u201D\u20AC Presentation (fullscreen) mode \xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC\xE2\u201D\u20AC */
.pptxv.pptxv-presenting .pptxv-ribbon,
.pptxv.pptxv-presenting .pptxv-thumbs,
.pptxv.pptxv-presenting .pptxv-qat-row,
.pptxv.pptxv-presenting .pptxv-protected-view,
.pptxv.pptxv-presenting .pptxv-titlebar { display: none; }
/* A show letterboxes the slide in the middle of the black, so the editing
   canvas's top alignment is overridden back to centred here. */
.pptxv.pptxv-presenting .pptxv-viewport { background: #000; padding: 0; place-items: center; }
.pptxv.pptxv-presenting .pptxv-stage-wrap { box-shadow: none; }
/* A slide show is not a document: dragging across it must not select text the
   way it does on the editing canvas. */
.pptxv.pptxv-presenting .pptxv-stage-wrap,
.pptxv.pptxv-presenting .pptxv-stage-wrap * { -webkit-user-select: none; user-select: none; }
`;function yo(){let e=`${Dx}
${A1}
${Ix}
${$x}
${jx}
${kx}
${Mx}
${Xx}
${Rx}
${Ax}
${Ux}
${Gx}
${qx}
${Kl}
${Vx}
${_x}
${Bx}
${Px}
${Hx}
${Ox}
${Fx}
${Lx}
${Cx}
${wx}
${Tx}
${Ex}
${Wx}
${zx}
${Nx}
${Yx}
${Kx}
${pptx.EDITOR_CHROME_CSS}`;return pptx.withOfficeThemeCss(e,".pptxv, .pptxv-inspector")}var Qx="pptx-vanilla-viewer-styles";function qn(e){if(e.getElementById(Qx))return;let t=e.createElement("style");t.id=Qx,t.textContent=yo(),(e.head??e.documentElement).appendChild(t);}function wa(){return yo()}function Jx(e){if(!e.editable)return null;let t={selectedElementId:null,selectedElementIds:[]};return e.masterViewTarget?{...t,masterViewTarget:null,masterViewTab:"slides",editTemplateMode:false}:e.slideMasters.length>0?{...t,masterViewTarget:{masterIndex:0,layoutIndex:null},masterViewTab:"slides",editTemplateMode:true}:e.notesMaster||e.handoutMaster?{...t,masterViewTarget:{masterIndex:0,layoutIndex:null},masterViewTab:e.notesMaster?"notes":"handout",editTemplateMode:true}:{...t,editTemplateMode:!e.editTemplateMode}}function Ea(e,t){return t.find(o=>o.theme===e)?.key}function eg(e,t,o){let n=i=>i!==void 0&&o.some(s=>s.key===i),r=n(e.defaultThemeKey)?e.defaultThemeKey:n(t)?t:Ea(e.theme,o)??"default";return {key:r,theme:o.find(i=>i.key===r)?.theme??e.theme}}function tg(e){return e.availableLocales?e.availableLocales:Array.from(new Set(["en",...Object.keys(e.messages??{})])).map(o=>i18n.LOCALE_CATALOG.find(n=>n.code===o)??{code:o,label:o,nativeLabel:o})}function og(e,t,o){return e.defaultLocale?e.defaultLocale:t&&o.some(n=>n.code===t)?t:e.locale??"en"}function ng(e){let{doc:t,store:o,viewport:n}=e,r=null,i=null,s=()=>n.closest(".pptxv")??t.body,a=()=>{r?.close(),r=null,i?.close(),i=null;},l=(m,g)=>{i?.close();let x=St(o.get());i=Ne({doc:t,parent:s(),state:{x:m,y:g,label:e.getTranslator()("pptx.master.layout"),items:x.map(f=>({id:f.path,label:f.name}))},onRequest:f=>{a(),e.getEditActions().applyLayout(f);},onClose:a});},p=(m,g,x)=>{if("host"in m){a(),m.onSelect();return}let f=e.getEditActions();switch(m.id){case "paste":a(),f.paste();break;case "layout":r?.close(),r=null,l(g,x);break;case "reset-slide":a(),f.resetSlide();break;case "format-background":a(),o.set({selectedElementId:null,selectedElementIds:[],inspectorOpen:true});break;case "grid-and-guides":a(),f.toggleViewOption("showGrid");break;case "ruler":a(),f.toggleViewOption("showRulers");break;default:a();}},d=(m,g,x)=>{let f=e.getTranslator();r=Ne({doc:t,parent:s(),state:{x:g,y:x,label:f("pptx.canvasContextMenu.ariaLabel"),markers:["data-pptx-context-menu","data-pptx-canvas-context-menu"],items:pptx.contextMenuViewItems(m,f)},onRequest:h=>{let v=m.find(S=>S.id===h);v&&p(v,g,x);},onClose:a});},u=m=>{let g=o.get();if(!g.editable||g.presenting)return;let x=pptx.resolveContextMenuElementId(pptx.resolveTopLevelElementId(m.target,e.getStageRoot()),m.target,g.selectedElementId);if(x&&pptx.isElementIdInteractive(x,g.editTemplateMode))return;let f=pptx.customizeCanvasContextMenuEntries(pptx.buildCanvasContextMenuEntries({hasClipboard:g.clipboardPayload!==null,showGrid:g.showGrid,showRulers:g.showRulers}),e.getCustomization?.()??pptx.EMPTY_RESOLVED_CUSTOMIZATION,{slideIndex:g.currentSlide});f.length!==0&&(m.preventDefault(),a(),d(f,m.clientX,m.clientY));};return n.addEventListener("contextmenu",u),{destroy(){n.removeEventListener("contextmenu",u),a();}}}function gt(e,t,o,n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-info-overlay"),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-info-scrim"),s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-info-dialog"),a=pt(n,()=>r.remove());i.type="button",i.setAttribute("aria-label",t("pptx.common.close")),i.addEventListener("click",a),s.setAttribute("role","dialog"),s.setAttribute("aria-modal","true");let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"header"),p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h2");p.textContent=o;let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");d.type="button",d.textContent="\xD7",d.setAttribute("aria-label",t("pptx.common.close")),d.addEventListener("click",a),l.append(p,d);let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-info-body"),m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"footer");return s.append(l,u,m),r.append(i,s),e.body.appendChild(r),{overlay:r,body:u,footer:m,close:a}}function Co(e,t,o){Ee(e,o.footer,[{id:"done",label:t("pptx.common.done"),variant:"primary",run:o.close}]);}var rg={success:"is-signed",caution:"is-warning",danger:"is-danger",neutral:""},H1={"shield-check":"\u2713","shield-alert":"!","shield-x":"\xD7","shield-question":"?"};function Ta(e,t,o,...n){let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div",`pptxv-info-notice ${t}`.trim()),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"b");i.textContent=o;let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div");for(let[a,l]of n.entries()){let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p",a===0?"":"pptxv-info-description");p.textContent=l,s.appendChild(p);}return r.append(i,s),r}function ig(e,t,o,n){let r=gt(e,t,t("pptx.digitalSignatures.title"),n);if(r.overlay.dataset.pptxSignatureState=o.state,!o.present)return r.body.appendChild(Ta(e,"","i",t("pptx.digitalSignatures.noSignatures"))),Co(e,t,r),r.overlay;let i=Ta(e,rg[o.tone],H1[o.icon],o.label,o.description);i.dataset.pptxSignatureState=o.state,r.body.appendChild(i);let s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-info-list");for(let a of o.rows){let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-info-row");l.dataset.pptxSignatureRowState=a.state;let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div"),d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"strong");d.textContent=a.signer,p.appendChild(d);let u=[a.issuer?`${t("pptx.digitalSignatures.issuer")}: ${a.issuer}`:"",a.signedAt?`${o.signedAtCaption}: ${a.signedAt}`:""];for(let g of u.filter(Boolean)){let x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-info-description");x.textContent=g,p.appendChild(x);}let m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"em",`pptxv-info-signature-state ${rg[a.tone]}`.trim());m.textContent=a.label,l.append(p,m),s.appendChild(l);}return r.body.appendChild(s),r.body.appendChild(Ta(e,"is-warning","i",o.removedOnSave)),Co(e,t,r),r.overlay}function ag(e,t,o){let n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-props-overlay"),r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","pptxv-props-scrim");r.setAttribute("aria-label",t("pptx.common.close"));let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-props-dialog");i.setAttribute("role","dialog"),i.setAttribute("aria-modal","true"),i.setAttribute("aria-labelledby","pptxv-props-title");let s=structuredClone(o.core??{}),a=structuredClone(o.app??{}),l=o.custom.map(k=>({...k})),p=JSON.stringify({core:s,app:a,custom:l}),d=pt(o.owner,()=>n.remove());r.addEventListener("click",d);let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"header"),m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h2");m.id="pptxv-props-title",m.textContent=t("pptx.documentProperties.dialogTitle");let g=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");g.type="button",g.setAttribute("aria-label",t("pptx.common.close")),g.textContent="\xD7",g.addEventListener("click",d),u.append(m,g);let x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"nav","pptxv-props-tabs");x.setAttribute("aria-label",t("pptx.documentProperties.dialogTitle"));let f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-props-body"),h="summary",v={},S=()=>[{id:"cancel",label:t("pptx.common.cancel")},{id:"save",label:t("pptx.common.save"),variant:"primary",disabled:!o.editable||JSON.stringify({core:s,app:a,custom:l})===p}],y=()=>{v.element&&(v.element.state={actions:S()});},b=(k,D,H)=>{let F=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label"),L=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");L.textContent=k;let N=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"input");return N.value=D,N.disabled=!o.editable,N.addEventListener("input",()=>{H(N.value),y();}),F.append(L,N),F},C=()=>{let k=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-props-grid"),D=[["title","pptx.documentProperties.summary.title"],["subject","pptx.documentProperties.summary.subject"],["creator","pptx.documentProperties.summary.author"],["keywords","pptx.documentProperties.summary.keywords"],["category","pptx.documentProperties.summary.category"],["description","pptx.documentProperties.summary.description"]];for(let[H,F]of D)k.appendChild(b(t(F),s[H]??"",L=>s[H]=L));k.append(b(t("pptx.documentProperties.summary.manager"),a.manager??"",H=>{a.manager=H;}),b(t("pptx.documentProperties.summary.company"),a.company??"",H=>{a.company=H;})),f.replaceChildren(k);},E=()=>{let k=pptx.computeDocumentStatistics(o.slides,o.core),D=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"dl","pptxv-props-stats"),H=[["pptx.documentProperties.statistics.slides",k.slideCount],["pptx.documentProperties.statistics.hiddenSlides",k.hiddenSlideCount],["pptx.documentProperties.statistics.notes",k.noteCount],["pptx.documentProperties.statistics.elements",k.elementCount],["pptx.documentProperties.statistics.words",k.wordCount],["pptx.documentProperties.statistics.paragraphs",k.paragraphCount],["pptx.documentProperties.created",k.created??"-"],["pptx.documentProperties.modified",k.modified??"-"]];for(let[F,L]of H){let N=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"dt");N.textContent=t(F);let V=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"dd");V.textContent=String(L),D.append(N,V);}f.replaceChildren(D);},w=()=>{let k=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-props-custom");l.forEach((H,F)=>{let L=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-props-custom-row"),N=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"input");N.value=H.name,N.disabled=!o.editable,N.setAttribute("aria-label",t("pptx.documentProperties.custom.name")),N.addEventListener("input",()=>{H.name=N.value,y();});let V=H.type==="bool"?(0, chunkXCLRGHGD_cjs.a.createEl)(e,"select"):(0, chunkXCLRGHGD_cjs.a.createEl)(e,"input");if(V instanceof HTMLInputElement&&(V.type=H.type==="i4"?"number":"text"),V instanceof HTMLSelectElement)for(let[I,B]of [["true","pptx.documentProperties.custom.yes"],["false","pptx.documentProperties.custom.no"]]){let _=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"option");_.value=I,_.textContent=t(B),V.appendChild(_);}V.value=H.value,V.disabled=!o.editable,V.setAttribute("aria-label",t("pptx.documentProperties.custom.value")),V.addEventListener("input",()=>{H.value=V.value,y();});let O=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"select");O.disabled=!o.editable,O.setAttribute("aria-label",t("pptx.documentProperties.custom.type"));for(let[I,B]of [["lpwstr","pptx.documentProperties.custom.typeText"],["i4","pptx.documentProperties.custom.typeNumber"],["filetime","pptx.documentProperties.custom.typeDate"],["bool","pptx.documentProperties.custom.typeYesNo"]]){let _=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"option");_.value=I,_.textContent=t(B),O.appendChild(_);}O.value=H.type,O.addEventListener("change",()=>{H.type=O.value,H.type==="bool"&&!["true","false"].includes(H.value)&&(H.value="true"),y(),w();});let R=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");R.type="button",R.disabled=!o.editable,R.textContent="\xD7",R.setAttribute("aria-label",t("pptx.documentProperties.custom.deleteProperty")),R.addEventListener("click",()=>{l=l.filter((I,B)=>B!==F),y(),w();}),L.append(N,V,O,R),k.appendChild(L);});let D=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");D.type="button",D.disabled=!o.editable,D.textContent=t("pptx.documentProperties.custom.addProperty"),D.addEventListener("click",()=>{l=[...l,{name:"",value:"",type:"lpwstr"}],y(),w();}),k.appendChild(D),f.replaceChildren(k);},T=()=>{h==="summary"?C():h==="statistics"?E():w();},A=([k,D])=>{let H=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");H.type="button",H.textContent=t(D),H.addEventListener("click",()=>{h=k;for(let F of x.querySelectorAll("button"))F.classList.toggle("is-active",F===H);T();}),H.classList.toggle("is-active",k===h),x.appendChild(H);};[["summary","pptx.documentProperties.tabs.general"],["statistics","pptx.documentProperties.tabs.statistics"],["custom","pptx.documentProperties.tabs.custom"]].forEach(A);let M=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"footer");return v.element=fe(e,M,S(),k=>{k==="save"&&o.onSave(s,a,l),d();}),i.append(u,x,f,M),n.append(r,i),T(),e.body.appendChild(n),n}function sg(e,t,o){let n=gt(e,t,t("pptx.fonts.embedFonts"),o.owner),r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-info-description");r.textContent=t("pptx.fonts.embedDescription");let i=o.canEmbed!==false,s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-info-toggle"),a=le(e);a.checked=o.enabled,a.disabled=!i,a.addEventListener("change",()=>o.onToggle(a.checked));let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");l.textContent=t("pptx.fonts.enableEmbedding"),s.append(a,l);let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-info-status");p.textContent=t(i?"pptx.fonts.embedKeepsExisting":o.unavailableKey??"pptx.fonts.embedUnavailable");let d=pptx.collectUsedFonts(o.slides),u=new Set(o.embeddedFonts.map(h=>h.name)),m=pptx.describeEmbeddedFontRestrictions(o.embeddedFonts),g=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h3");g.textContent=`${t("pptx.fonts.usedFonts")} (${d.length})`;let x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-info-list"),f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-info-status");return f.textContent=t("pptx.fonts.scanning"),x.appendChild(f),pptx.scanAvailableFontFamilies(d).then(h=>{if(n.overlay.isConnected){x.replaceChildren();for(let v of d){let S=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-info-row"),y=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");y.textContent=v;let b=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span","pptxv-info-badges");if(u.has(v)){let w=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"b");w.textContent=t("pptx.fonts.embedded"),b.appendChild(w);}let C=m[v];if(C){let w=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"b");w.dataset.fontRestriction=C.licence,w.title=t(C.reasonKey),w.textContent=t(C.labelKey),b.appendChild(w);let T=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"small");T.dataset.fontRestrictionReason=C.licence,T.textContent=t(C.reasonKey),T.style.display="block",y.appendChild(T);}let E=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"em");E.classList.toggle("is-missing",!h.has(v)),E.textContent=h.has(v)?"\u2713":t("pptx.fonts.notFound"),b.appendChild(E),S.append(y,b),x.appendChild(S);}}}),n.body.append(r,s,p,g,x),Co(e,t,n),n.overlay}function pg(e,t,o){let n=gt(e,t,t("pptx.security.protectPresentation"),o.owner);if(o.protected){let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-info-protected");d.textContent=`\u2713 ${t("pptx.security.currentlyProtected")}`,n.body.appendChild(d);}let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-info-description");r.textContent=t("pptx.security.description");let i=lg(e,t("pptx.security.password")),s=lg(e,t("pptx.security.confirmPassword")),a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-info-strength"),l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-info-error");l.setAttribute("role","alert"),i.input.addEventListener("input",()=>{l.textContent="";let d=pptx.getPasswordStrength(i.input.value);a.textContent=i.input.value?"\u25CF".repeat(d+1):"";}),s.input.addEventListener("input",()=>l.textContent=""),n.body.append(r,i.label,a,s.label,l);let p=()=>{let d=pptx.validatePasswordPair(i.input.value,s.input.value);if(d){l.textContent=t(d==="required"?"pptx.security.errorPasswordRequired":d==="mismatch"?"pptx.security.errorPasswordMismatch":"pptx.security.errorPasswordTooShort");return}o.onSet(i.input.value),n.close();};return Ee(e,n.footer,[...o.protected?[{id:"remove",label:t("pptx.security.removePassword"),variant:"danger",align:"start",run:()=>{o.onRemove(),n.close();}}]:[],{id:"cancel",label:t("pptx.common.cancel"),run:n.close},{id:"save",label:t(o.protected?"pptx.security.updatePassword":"pptx.security.setPassword"),variant:"primary",run:p}]),n.overlay}function lg(e,t){let o=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"label","pptxv-info-field"),n=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");n.textContent=t;let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"input");return r.type="password",o.append(n,r),{label:o,input:r}}var q1=10;function dg(e){let{doc:t,store:o,getTranslator:n,onChoose:r}=e;pptx.registerPptxWebControls();let i=null,s;function a(){o.set({pasteOptionsToolbar:null});}function l(){s?.(),s=void 0,i?.remove(),i=null;}function p(u=0){l();let g=o.get().pasteOptionsToolbar?.[0]?.id;if(!g)return;let x=pptx.findCanvasElementNode(t,g,{canvasOnly:true});if(!x){let v=t.defaultView;if(v&&u<q1){let S=v.requestAnimationFrame(()=>p(u+1));s=()=>v.cancelAnimationFrame(S);}return}let f=x.getBoundingClientRect(),h=t.createElement("pptx-ui-paste-options");h.state={left:f.right,top:f.bottom,translate:n()},h.addEventListener("paste-options-request",v=>r(v.detail.format)),h.addEventListener("paste-options-dismiss",a),t.body.appendChild(h),i=h;}p();let d=o.subscribe((u,m)=>{u.pasteOptionsToolbar!==m.pasteOptionsToolbar&&p();});return {destroy(){d(),l();}}}function cg(e,t,o,n){let r=gt(e,t,t("pptx.digitalSignatures.strippedTitle"),n),i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-info-notice is-warning"),s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"b");s.textContent="!";let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div"),l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p");l.textContent=t("pptx.digitalSignatures.strippedMessage",{count:o});let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-info-description");return p.textContent=t("pptx.digitalSignatures.editWarning"),a.append(l,p),i.append(s,a),r.body.appendChild(i),fe(e,r.footer,[{id:"cancel",label:t("pptx.common.cancel")},{id:"confirm",label:t("pptx.digitalSignatures.strippedConfirm"),variant:"warning"}],r.close),r.overlay}function mg(e,t,o,n){t.querySelector(".pptxv-version-history")?.remove();let r=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"aside","pptxv-version-history");r.setAttribute("aria-label",o("pptx.versionHistory.title"));let i=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"header"),s=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"span");s.textContent="\u25F7";let a=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"h2");a.textContent=o("pptx.versionHistory.title");let l=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button");l.type="button",l.textContent="\xD7",l.setAttribute("aria-label",o("pptx.common.close")),l.addEventListener("click",()=>r.remove()),i.append(s,a,l);let p=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"div","pptxv-version-content");return p.textContent=o("pptx.common.loading"),r.append(i,p),t.appendChild(r),pptx.getAutosaveSnapshot(n.filePath,n.storage).then(d=>{if(p.replaceChildren(),!d){let S=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-version-empty");S.textContent=o("pptx.versionHistory.noVersions"),p.appendChild(S);return}let u=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"article"),m=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"strong");m.textContent=pptx.formatVersionTimestamp(d.timestamp);let g=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"small");g.textContent=pptx.formatRelativeTime(d.timestamp);let x=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p");x.textContent=pptx.formatBackstageSize(d.size);let f=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"footer"),h=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","is-primary");h.type="button",h.textContent=o("pptx.versionHistory.restore"),h.addEventListener("click",()=>{Promise.resolve(n.onRestore(d.data)).then(()=>r.remove());});let v=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"button","is-danger");v.type="button",v.textContent=o("pptx.common.delete"),v.addEventListener("click",()=>{pptx.deleteAutosaveSnapshot(d.key,n.storage).then(()=>u.remove()).catch(()=>{});}),f.append(h,v),u.append(m,g,x,f),p.appendChild(u);}).catch(()=>{p.replaceChildren();let d=(0, chunkXCLRGHGD_cjs.a.createEl)(e,"p","pptxv-version-empty");d.textContent=o("pptx.versionHistory.noVersions"),p.appendChild(d);}),r}function xg(e,t,o,n){let r=()=>{let d=e.get(),u=d.activeCustomShowId?d.customShows.find(({id:g})=>g===d.activeCustomShowId):void 0,m=pptx.resolveAuthoredSlideRange(d.presentationProperties,d.slides.length);return pptx.resolveShowSlideIndexes(d.slides,u,m)},i=(d,u=false)=>{e.set({currentSlide:qe(d,e.get().slides.length),endOfShow:false,enteringBackward:u});},s=pptx.createViewerZoomStore(),a=()=>{let{zoom:d,fitScale:u,manual:m}=s.getState();e.set({zoom:m?u*d:"fit"});};s.subscribe(a);let l=()=>{let d=t.fitScale();return s.dispatch({type:"set-fit-scale",fitScale:d}),d};return {next:()=>{let d=e.get();if(!d.presenting){if(d.endOfShow){e.set({endOfShow:false}),o?.();return}i(d.currentSlide+1);return}let u=t.presentationPlayback,m=pptx.resolveShowForward({currentIndex:d.currentSlide,currentSlide:d.slides[d.currentSlide],showOrder:r(),endOfShow:d.endOfShow,loop:d.presentationProperties.loopContinuously===true,endWithBlackSlide:n?.()!==false,zoomExcursion:u.peekZoomExcursion(),advanceBuild:()=>u.advance()});switch(m.kind){case "exit":e.set({endOfShow:false}),o?.();return;case "end-screen":e.set({endOfShow:true});return;case "go":m.zoomReturn&&u.consumeZoomReturnOnAdvance(d.currentSlide),i(m.index);break;}},prev:()=>{let d=e.get();if(!d.presenting){if(d.endOfShow){e.set({endOfShow:false});return}i(d.currentSlide-1,false);return}let u=t.presentationPlayback;if(!d.endOfShow&&!u.isSeededCompleted()&&u.retreat())return;let m=pptx.resolveShowBackward({currentIndex:d.currentSlide,showOrder:r(),endOfShow:d.endOfShow,seededCompleted:u.isSeededCompleted()});m.kind==="dismiss-end-screen"?e.set({endOfShow:false}):m.kind==="replay"?t.presentationPlayback.replayCurrentSlide(document):m.kind==="go"&&i(m.index,true);},firstSlide:()=>{let d=e.get();i(d.presenting?pptx.firstShowSlideIndex(r())??0:0);},lastSlide:()=>{let d=e.get();i(d.presenting?pptx.lastShowSlideIndex(r())??d.slides.length-1:d.slides.length-1);},goToSlide:i,navigateToZoomTarget:d=>{let u=e.get(),m=t.presentationPlayback.navigateToZoomTarget(d,u.currentSlide,u.slides);i(m);},firstShowSlideIndex:()=>pptx.firstShowSlideIndex(r())??0,presentationEntryIndex:()=>pptx.presentationEntrySlideIndex(e.get().currentSlide,r()),slideCount:()=>e.get().slides.length,currentSlide:()=>e.get().currentSlide,zoom:()=>t.editingScale(),setZoom:d=>{if(d==="fit"){s.dispatch({type:"zoom-to-fit"});return}let u=l();s.dispatch({type:"set-zoom",zoom:u>Number.EPSILON?d/u:d});},zoomIn:()=>{l(),s.dispatch({type:"zoom-in"});},zoomOut:()=>{l(),s.dispatch({type:"zoom-out"});},zoomToFit:()=>s.dispatch({type:"zoom-to-fit"})}}var mF=["pptxv-reduced-motion","pptxv-no-hw-accel","pptxv-compat-display"],fg=[["showGrid","showGrid"],["showRulers","showRulers"],["snapToGrid","snapToGrid"],["spellCheckEnabled","spellCheck"]];function bg(e,t){let o=pptx.createViewerOptionsStore(t),n=false,r=a=>{n=true;try{let l=pptx.viewerOptionsToPreferences(a),p=e.store.get(),d={};for(let[m,g]of fg)p[m]!==l[g]&&(d[m]=l[g]);Object.keys(d).length>0&&e.store.set(d);let u=e.root();if(u){u.classList.toggle("pptxv-showGrid",l.showGrid),u.classList.toggle("pptxv-showRulers",l.showRulers),u.classList.toggle("pptxv-snapToGrid",l.snapToGrid);let m=new Set(pptx.resolveOptionRootClasses(a,"pptxv"));for(let g of mF)u.classList.toggle(g,m.has(g));u.classList.toggle("pptxv-no-show-popup",!a.advanced.slideShowShowPopupToolbar);}e.isAutosaveEnabled()!==l.autoSave&&e.setAutosaveEnabled(l.autoSave),e.setAutosaveIntervalMs(pptx.resolveAutosaveIntervalSeconds(a)*1e3),e.setHistoryDepth(pptx.resolveHistoryDepth(a)),e.setRibbonHiddenTabs(a.ribbon.hiddenTabIds),e.setRibbonAutoCollapse(a.general.collapseRibbonAutomatically),e.setSearchCollapsed(a.general.collapseSearchByDefault),e.refreshQuickAccess(),e.applyScreenTips(),e.renderStage();}finally{n=false;}},i=o.subscribe(r),s=e.store.subscribe((a,l)=>{if(n)return;let p=o.getOptions(),d=false;for(let[u,m]of fg)a[u]!==l[u]&&pptx.viewerOptionsToPreferences(p)[m]!==a[u]&&(p=pptx.applyPreferenceToOptions(p,m,a[u]),d=true);d&&o.setOptions(p);});return {optionsStore:o,getOptions:()=>o.getOptions(),applyAll:()=>r(o.getOptions()),screenTip:(a,l,p)=>pptx.resolveScreenTip(o.getOptions(),a,l,p),transformCommittedText:(a,l)=>pptx.applyAutoCorrectToEdit(a,l,o.getOptions().proofing),notifyActionSuccess:()=>pptx.playFeedbackSound(o.getOptions()),notifyAutosaveEnabled(a){!n&&o.getOptions().save.autoSave!==a&&o.setValue("save","autoSave",a);},isProtectedView:()=>pptx.shouldOpenInProtectedView(o.getOptions()),dispose(){i(),s();}}}var ft=class extends wn{container;doc;options;store;renderer;t;currentTheme;availableThemes;availableLocales;currentThemeKey;currentLocale;cloudDocument=pptx.createCloudDocumentController();saveProgress=pptx.createSaveProgressController();unsubscribeSaveProgress;unsubscribeChartEngine;lifecycle;editor;exporter;loading;vba;slidePackageClipboard;importSlides=(t,o)=>this.slidePackageClipboard.importSlides(this.store.get().currentSlide+1,t,o);registry;sessions;controls;destroyed=false;releaseSvgIdScope;presenterSession=pptx.createPresenterSessionController({getSource:()=>{let t=this.loading.getHandler();return t?t.save(this.store.get().slides):null},onAudienceSnapshot:t=>{ba(this.lifecycle.chrome.root,t);},onAudienceSlide:t=>this.goToSlide(t),onAudienceExit:()=>{pptx.endAudienceDisplay(window)&&this.store.set({endOfShow:true});},onAudienceClosed:()=>this.presenterView?.syncSnapshot()});get presenterSnapshot(){return this.presenterSession.getSnapshot().snapshot}presenterView=null;presenterCaptions=null;presenterShowGuard=pptx.createPresenterShowGuard();hostFonts=null;embeddedFontsSheet=null;signatureWarningAcknowledged=false;detachSignatureWarning=null;detachOutlineFonts=null;webfontsToken=0;detachFontDownloads=null;detachExternalContentOption=null;outlineFonts=pptx.createEmbeddedOutlineFontsSlot(dom.glyphOutlineFontCache);requestedEditable=false;requestedReadOnly=false;readOnlyActions;annotations;parityWorkflows;aiChat=null;aiFocus=null;contextMenu=null;canvasContextMenu=null;pasteOptionsToolbar=null;rulers=null;optionsController;hostAllowExternalContent;ribbonAddIns;ribbonDisplay;customization;regionSupport=null;dialogRegions=null;chromeRegions=null;requestHostDialog(t){return  false}constructor(t,o={}){super(),this.container=t,this.doc=t.ownerDocument,this.releaseSvgIdScope=pptx.installSvgIdScope(this.doc),this.options=o,this.hostAllowExternalContent=o.allowExternalContent,this.customization=Wa(o),this.ribbonAddIns=o.ribbonAddIns??[],this.ribbonDisplay=pptx.createRibbonDisplayController({initial:o.ribbonDisplay,onChange:a=>this.options.onRibbonDisplayChange?.(a),onQuickAccessVisibleChange:a=>this.optionsController?.optionsStore.setValue("quickAccess","visible",a)}),this.requestedEditable=o.editable??false,this.requestedReadOnly=!!o.readOnly;let n=pptx.readStoredViewerPrefs();this.availableThemes=o.availableThemes??pptx.THEME_CATALOG,this.availableLocales=tg(o);let r=eg(o,n.themeKey,this.availableThemes);this.currentThemeKey=r.key,this.currentTheme=r.theme,this.currentLocale=og(o,n.localeCode,this.availableLocales),this.t=chunkQWQOQXPP_cjs.b(this.currentLocale,o.messages),this.unsubscribeSaveProgress=this.saveProgress.subscribe(()=>this.lifecycle?.chrome.statusBar?.setSaveProgress(this.saveProgress.getSnapshot())),this.registry=o.registry??(0, chunkXCLRGHGD_cjs.a.createLazyChartRegistry)(),this.unsubscribeChartEngine=(0, chunkXCLRGHGD_cjs.a.onPptxChartEngine)(()=>{this.destroyed||this.renderer.renderAll();}),this.store=xo(go(o.inspectorInitiallyOpen)),this.vba=pptx.mountPowerPointVba(t,{name:()=>this.getFileName(),locale:()=>this.getLocale(),readOnly:()=>!this.canMutate(),slides:()=>this.getSlides(),onChange:()=>{this.store.set({dirty:true}),o.onChange?.();}}),this.store.subscribe(a=>{this.destroyed||this.vba.document(a.loading||a.error?null:this.loading?.getHandler());}),this.readOnlyActions=pptx.readOnlySessionActions(Gm(this.store),{recommendation:()=>this.store.get().readOnlyRecommendation,modifyVerifier:()=>this.store.get().modifyVerifier}),this.loading=$m({options:o,store:this.store,getRoot:()=>this.lifecycle?.chrome.root,doc:this.doc,getTranslator:()=>this.t,getLocale:()=>this.currentLocale,getEditor:()=>this.editor,onContentApplying:a=>this.sessions?.beginCollaborationContentLoad(a),onContentApplied:a=>{this.sessions?.notifyCollaborationContentLoaded(a),a==="bootstrap"&&this.lifecycle?.chrome.ribbon?.showDefaultTab();},getGoogleFontsBase:()=>this.googleFontsBase(),getHostFonts:()=>this.hostFonts,shouldOpenProtectedView:()=>this.optionsController?.isProtectedView()??false,setEditableForLoad:a=>this.setEditable(a)}),this.renderer=Bn({doc:this.doc,store:this.store,registry:this.registry,getChrome:()=>this.lifecycle.chrome,getTranslator:()=>this.t,getFitOptions:()=>this.options,getSmartArt3D:()=>this.effective3DFlags().smartArt3D,getSurfaceChart3D:()=>this.effective3DFlags().surfaceChart3D,getBarChart3D:()=>this.effective3DFlags().barChart3D,getLineChart3D:()=>this.effective3DFlags().lineChart3D,getAreaChart3D:()=>this.effective3DFlags().areaChart3D,getPieChart3D:()=>this.effective3DFlags().pieChart3D,getLinkedContentAllowed:()=>this.linkedContentAllowed(),getElementRenderErrorHandler:()=>this.options.onElementRenderError,getPixelateMosaicAnimation:()=>this.optionsController?.getOptions().advanced.pixelateMosaicAnimation??false,onHandoutSlidesPerPageChange:a=>this.editor?.setHandoutSlidesPerPage(a),onMasterBackgroundColorChange:a=>this.editor?.getEditActions().setSlideBackgroundColor(a),onMasterCrudAction:a=>{this.editor?.getEditActions().masterView.runMasterViewCrudAction(a);},onSectionToggle:a=>this.editor?.getEditActions().sections.toggleSection(a),onSectionRename:(a,l)=>this.editor?.getEditActions().sections.renameSection(a,l),onSectionDelete:a=>this.editor?.getEditActions().sections.deleteSection(a),onSectionMove:(a,l)=>this.editor?.getEditActions().sections.moveSection(a,l),onSectionAddAfter:a=>this.editor?.getEditActions().sections.addSection(this.t("pptx.sections.defaultName"),a),onZoomClick:a=>this.controls.navigateToZoomTarget(a),onCommentMarkerClick:()=>this.parityWorkflows.openComments(),onSmartArtNodeTextChange:(a,l,p)=>{if(a.type!=="smartArt"||!a.smartArtData||!pptx.shouldCommitSmartArtNodeText(a.smartArtData,l,p))return;let d=(0, chunkQWQOQXPP_cjs.a.updateSmartArtNodeText)(a.smartArtData,l,p),u={width:a.width,height:a.height};this.editor?.applyElementPatch(a.id,{smartArtData:pptx.reflowSmartArtData(d,a.id,u)});},onSmartArtNodeFillChange:(a,l,p)=>{if(a.type!=="smartArt"||!a.smartArtData)return;let d=(0, chunkQWQOQXPP_cjs.a.setSmartArtNodeStyle)(a.smartArtData,l,{fillColor:p});if(d!==a.smartArtData){let u={width:a.width,height:a.height};this.editor?.applyElementPatch(a.id,{smartArtData:pptx.reflowSmartArtData(d,a.id,u)});}},onChartPointChange:(a,l)=>{a.type==="chart"&&this.editor?.applyElementPatch(a.id,{chartData:l});},onTableResizeColumns:(a,l)=>{a.type!=="table"||!a.tableData||this.editor?.applyElementPatch(a.id,{tableData:{...a.tableData,columnWidths:l}});},onTableResizeRow:(a,l,p)=>{if(a.type!=="table"||!a.tableData)return;let d=a.tableData.rows.map((u,m)=>m===l?{...u,height:p}:u);this.editor?.applyElementPatch(a.id,{tableData:{...a.tableData,rows:d}});},onChartPartSelect:(a,l)=>{this.store.set({chartPartSelection:{elementId:a.id,part:l}});},onStageRendered:()=>{this.editor?.onStageRendered(),this.rulers?.sync(),this.annotations?.sync(this.presenterSnapshot);}}),this.controls=xg(this.store,this.renderer,()=>{this.exitPresentation();},()=>this.optionsController?.getOptions().advanced.slideShowEndWithBlackSlide),qn(this.doc),this.hostFonts=_m(this.doc,this.store,o.fonts),this.lifecycle=ei(oi(this)),this.lifecycle.chrome.ribbon?.setRibbonAddIns(this.ribbonAddIns),this.lifecycle.chrome.ribbon?.syncRibbonDisplay(),this.editor=ta({doc:this.doc,store:this.store,getChrome:()=>this.lifecycle.chrome,getTranslator:()=>this.t,getDialogRegions:()=>this.getDialogRegions(),getScale:()=>this.renderer.effectiveScale(),getStorage:()=>this.documentView().storage,discardRecoveryOnHostSave:()=>this.discardRecoveryAfterHostSave(),getHandler:()=>this.loading.getHandler(),setHandler:(a,l)=>this.loading.setHandler(a,l),getUserName:()=>o.authorName||this.optionsController?.getOptions().general.userName,getListConversionScope:()=>this.options.listConversionScope,transformCommittedText:(a,l)=>this.optionsController?.transformCommittedText(a,l)??a,onChange:()=>{o.onChange?.(),this.emitContentChange();},onNotesUpdate:a=>o.onNotesUpdate?.(a),onCursorMove:(a,l)=>this.sessions.setCollaborationCursor(a,l),onInlineTextInput:(a,l)=>this.sessions.publishCollaborationInlineText(a,l),getLivePatcher:()=>this.sessions.getCollaborationLivePatcher(),flushInlineTextInput:()=>this.sessions.flushCollaborationLivePatch(),getKeyboardCustomization:()=>this.customization.getResolved().keyboard,getCustomization:()=>this.customization.getResolved(),requestHostDialog:a=>this.requestHostDialog(a)}),this.editor.attachChrome(),this.rulers=Wu({doc:this.doc,store:this.store,getStageWrap:()=>this.lifecycle?.chrome.stageWrap??null,getScale:()=>this.renderer.effectiveScale(),getUnit:()=>o.rulerUnit??"inches",onCreateGuide:(a,l)=>this.editor?.getEditActions().addGuide(a,l)}),this.annotations=Lu({doc:this.doc,t:this.t,store:this.store,editor:this.editor,getChrome:()=>this.lifecycle.chrome,getSnapshot:()=>this.presenterSnapshot,updateSnapshot:a=>this.updatePresenterSnapshot(a),shouldPromptKeepAnnotations:()=>this.optionsController?.getOptions().advanced.slideShowPromptKeepInkAnnotations??true}),this.exporter=Cn({doc:this.doc,container:this.container,getModalHost:()=>this.lifecycle.chrome.root,store:this.store,registry:this.registry,getTranslator:()=>this.t,getSmartArt3D:()=>this.effective3DFlags().smartArt3D,getSurfaceChart3D:()=>this.effective3DFlags().surfaceChart3D,getBarChart3D:()=>this.effective3DFlags().barChart3D,getLineChart3D:()=>this.effective3DFlags().lineChart3D,getAreaChart3D:()=>this.effective3DFlags().areaChart3D,getPieChart3D:()=>this.effective3DFlags().pieChart3D,getLinkedContentAllowed:()=>this.linkedContentAllowed(),getImageResolutionScale:()=>pptx.resolveImageResolutionScale(this.optionsController.getOptions()),getIncludeHiddenSlides:()=>this.optionsController.getOptions().advanced.printHiddenSlides,getPrintHighQuality:()=>this.optionsController.getOptions().advanced.printHighQuality,getPdfExportSettings:()=>pptx.resolvePdfExportSettings(this.optionsController.getOptions()),getFileName:()=>this.documentView().fileName,getHostFonts:()=>this.hostFonts,onPdfExportReport:a=>this.options.onPdfExportReport?.(a),notify:a=>this.store.set({compatToasts:[a,...this.store.get().compatToasts.filter(l=>l.id!==a.id)]}),dismissNotice:a=>this.store.set({compatToasts:this.store.get().compatToasts.filter(l=>l.id!==a)})}),this.optionsController=bg({store:this.store,root:()=>this.lifecycle?.chrome.root??null,isAutosaveEnabled:()=>this.sessions?.isAutosavePreferred()??true,setAutosaveEnabled:a=>this.setAutosaveEnabled(a),setAutosaveIntervalMs:a=>this.sessions?.setAutosaveIntervalMs(a),setHistoryDepth:a=>this.editor?.setHistoryDepth(a),setRibbonHiddenTabs:a=>this.lifecycle?.chrome.ribbon?.setHiddenOptionTabs(a),setRibbonAutoCollapse:a=>this.ribbonDisplay.setAutoCollapse(a),setSearchCollapsed:a=>this.lifecycle?.chrome.titleBar?.setSearchCollapsed(a),refreshQuickAccess:()=>{let a=this.getQuickAccessOptions();this.ribbonDisplay.setQuickAccessVisible(a.visible),this.ribbonDisplay.setQuickAccessAvailable(pptx.isPanelVisible(this.customization.getResolved(),"quickAccessToolbar")),this.lifecycle?.chrome.titleBar?.refreshQuickAccess(),this.lifecycle?.chrome.setQuickAccessPosition(a.position);},applyScreenTips:()=>this.lifecycle?.chrome.ribbon?.applyScreenTips(a=>this.optionsController.screenTip(a)),renderStage:()=>this.renderer.renderStage()},{initial:{save:{autoSave:o.autosave??true}}}),this.slidePackageClipboard=pptx.createSlidePackageClipboard({getSnapshot:()=>{let a=this.loading.getHandler(),l=this.store.get();return a?{handler:a,slides:l.slides,templateElementsBySlideId:l.templateElementsBySlideId,editable:l.editable,allowExternalImages:pptx.resolveAllowExternalContent(this.options.allowExternalContent,this.optionsController.getOptions())}:null},commit:a=>{this.loading.setHandler(a.handler,true);let l=this.store.get().mediaDataUrls;for(let[p,d]of a.mediaUrls)l.set(p,d);this.editor.commitSlides(a.slides,a.insertAt),this.store.set({templateElementsBySlideId:a.templateElementsBySlideId,slideMasters:a.data.slideMasters??[],themeOptions:a.data.themeOptions??[],notesMaster:a.data.notesMaster,mediaDataUrls:l});}});let i={slidePackageClipboard:this.slidePackageClipboard,doc:this.doc,t:this.t,store:this.store,editor:this.editor,optionsStore:this.optionsController.optionsStore,allowExternalContent:this.options.allowExternalContent,clearOptionsCache:()=>this.clearOptionsCache(),registerCustomFont:a=>{let l=this.store.get().customFontFamilies;l.includes(a)||this.store.set({customFontFamilies:[...l,a]});},aiEnabled:false,getCustomization:()=>this.customization.getResolved(),regions:this.getDialogRegions(),root:()=>this.lifecycle.chrome.root,setAutosaveEnabled:a=>this.setAutosaveEnabled(a),print:a=>this.print(a),goToSlide:a=>this.goToSlide(a),renderSlideNode:(a,l)=>this.renderer.renderSlideNode(a,l),enterPresentation:()=>this.enterPresentation(),setTheme:a=>this.setTheme(a),setLocale:a=>this.setLocale(a),getThemeState:()=>({key:this.currentThemeKey,catalog:this.availableThemes}),getLocaleState:()=>({code:this.currentLocale,catalog:this.availableLocales}),slideOps:{duplicateSlides:a=>this.duplicateSlides(a),pasteSlides:a=>this.pasteSlides(a),deleteSlides:a=>this.deleteSlides(a),toggleHideSlides:a=>this.toggleHideSlides(a),moveSlide:(a,l)=>this.moveSlide(a,l)},getAddinStatus:()=>{let a=!this.optionsController.getOptions().advanced.disable3DRendering;return {smartArt3d:a,model3d:a,collaboration:this.getCollaborationStatus()==="connected"}}};Object.defineProperty(i,"t",{get:()=>this.t}),Object.defineProperty(i,"aiEnabled",{get:()=>this.customization.isAiEnabled()}),this.parityWorkflows=ku(i),this.setupContextMenu(),this.pasteOptionsToolbar=dg({doc:this.doc,store:this.store,getTranslator:()=>this.t,onChoose:a=>{let l=this.store.get().pasteOptionsToolbar?.[0];if(this.store.set({pasteOptionsToolbar:null}),!!l){if(a==="picture"){an(this.doc,l.id,l.sourceClone).then(p=>{p&&this.editor.getEditActions().replaceElement(l.id,p);});return}this.editor.getEditActions().reformatPasted(l.id,l.sourceClone,a);}}}),this.effectiveEditable()&&(this.store.set({editable:true}),this.editor.setEditable(true)),this.store.subscribe(Un({getChrome:()=>this.lifecycle.chrome,renderer:this.renderer,callbacks:o,externalContentBarInChrome:a=>this.showsExternalContentBar()&&this.externalContentViewOf(a).barVisible}));let s=pptx.createRemoteValueNotifier();this.store.subscribe((a,l)=>{let p=a.slides===l.slides?void 0:s(a.slides);p&&this.store.set({compatToasts:[p,...a.compatToasts.filter(d=>d.id!==p.id)]});}),this.store.subscribe((a,l)=>{this.presenterSession.getSnapshot().role==="presenter"&&this.presenterSession.updateSnapshot({slideIndex:a.currentSlide}),this.annotations.sync(this.presenterSnapshot),l.presenting&&!a.presenting&&this.annotations.finish(),(a.currentSlide!==l.currentSlide||a.slides!==l.slides)&&this.presenterView?.syncSlide();}),this.detachSignatureWarning=this.store.subscribe((a,l)=>{if(!a.dirty||l.dirty||this.signatureWarningAcknowledged)return;let p=pptx.signatureStatusView(a.signatures,this.currentLocale);p.present&&(this.signatureWarningAcknowledged=true,cg(this.doc,this.t,p.count,this.getDialogRegions()));}),this.detachOutlineFonts=dom.glyphOutlineFontCache.subscribe(()=>{this.store.set({outlineFontsTick:this.store.get().outlineFontsTick+1});}),this.store.subscribe((a,l)=>{a.slides===l.slides&&a.embeddedFonts===l.embeddedFonts||(this.outlineFonts.set(a.embeddedFonts),this.embeddedFontsSheet??=pptx.createEmbeddedFontsSheet(this.doc,"pptx-vanilla-embedded-fonts"),this.embeddedFontsSheet.set(a.embeddedFonts),this.syncWebfonts(a.slides,a.embeddedFonts));}),this.sessions=Sx({doc:this.doc,store:this.store,options:o,getHandler:()=>this.loading.getHandler(),getHistory:()=>this.editor?.history,getSaveOptions:()=>{let a=this.store.get();return pptx.buildDeckSaveOptions({headerFooter:a.headerFooter,presentationProperties:a.presentationProperties,viewProperties:a.viewProperties,customShows:a.customShows,sections:a.sections,coreProperties:a.coreProperties,appProperties:a.appProperties,customProperties:a.customProperties,tagCollections:a.tagCollections,slideMasters:a.slideMasters,notesMaster:a.notesMaster,handoutMaster:a.handoutMaster,slideSize:pptx.resolveSlideSizeSelection({current:a.slideSize,canvas:a.canvasSize}).size,tableStyleMap:a.tableStyleMap,tableStylesDefaultId:a.tableStylesDefaultId,tableStylesToDelete:a.tableStylesToDelete,embedFonts:a.embedFonts})},getChrome:()=>this.lifecycle.chrome,getTranslator:()=>this.t,getScale:()=>this.renderer.effectiveScale(),setEditable:a=>this.setEditable(a),onCollaborationReadOnlyChange:()=>this.applyEditable(this.effectiveEditable()),goToSlide:a=>this.controls.goToSlide(a),loadFile:a=>this.loadDocument(a,{skipProtectedView:true}),getDocument:()=>{let a=this.documentView();return {storage:a.storage,filePath:this.autosaveFilePath(),fileName:a.fileName}},getUserInitials:()=>this.optionsController?.getOptions().general.userInitials,getRegions:()=>this.getDialogRegions(),getHiddenActions:()=>this.getChromeOptions().hiddenActions,isShareAvailable:()=>this.customization.isDialogAvailable("share")}),this.customization.bind(this.optionsController.optionsStore,()=>{this.applyEditable(this.effectiveEditable()),this.rebuildChrome();}),this.optionsController.applyAll(),this.detachExternalContentOption=this.optionsController.optionsStore.subscribeSelector(a=>a.trust.allowExternalContent,()=>this.redrawLinkedContent()),this.detachFontDownloads=this.optionsController.optionsStore.subscribeSelector(a=>a.trust.allowFontDownloads,()=>{let a=this.store.get();this.syncWebfonts(a.slides,a.embeddedFonts);}),this.pruneExpiredCache(),this.renderer.renderAll(),this.setupAiChat(),o.source!==void 0&&this.loading.load(o.source,"bootstrap"),this.connectAudienceRole();}googleFontsBase(){return pptx.resolveFontDownloadBase(this.options.googleFonts,this.optionsController?.getOptions()??pptx.DEFAULT_VIEWER_OPTIONS)}refreshWebfonts(){let t=this.store.get();this.syncWebfonts(t.slides,t.embeddedFonts);}isCollaborationReadOnly(){return this.sessions?.isCollaborationReadOnly()??false}syncWebfonts(t,o){let n=++this.webfontsToken;pptx.resolveGoogleWebfontHref(t,o,void 0,this.googleFontsBase()).then(r=>n!==this.webfontsToken?null:(Um(this.doc,r),r)),this.syncGlyphOutlineWebfonts(t,o,n);}syncGlyphOutlineWebfonts(t,o,n){pptx.loadDeckWebfontOutlines({slides:t,embeddedFonts:o,googleFontsBase:this.googleFontsBase(),cache:dom.glyphOutlineFontCache,isCancelled:()=>n!==this.webfontsToken}).then(r=>{r&&n===this.webfontsToken&&this.store.set({outlineFontsTick:this.store.get().outlineFontsTick+1});});}setupContextMenu(){this.contextMenu?.destroy(),this.contextMenu=dn({doc:this.doc,store:this.store,getTranslator:()=>this.t,viewport:this.lifecycle.chrome.viewport,getStageRoot:()=>this.lifecycle.chrome.stageWrap.querySelector(".pptxv-stage"),getEditActions:()=>this.editor.getEditActions(),selectElement:t=>this.editor.selectElements([t]),openComments:()=>this.parityWorkflows.openComments(),openHyperlink:()=>this.parityWorkflows.openHyperlink(),getAi:()=>this.aiFocus,getCustomization:()=>this.customization.getResolved(),startEditPoints:t=>this.editor.startEditPoints(t)}),this.canvasContextMenu?.destroy(),this.canvasContextMenu=ng({doc:this.doc,store:this.store,getTranslator:()=>this.t,viewport:this.lifecycle.chrome.viewport,getStageRoot:()=>this.lifecycle.chrome.stageWrap.querySelector(".pptxv-stage"),getEditActions:()=>this.editor.getEditActions(),getCustomization:()=>this.customization.getResolved()});}setupAiChat(){let t=chunkPCF72CT4_cjs.a.resolve(this.options.ai);if(this.aiChat?.destroy(),!this.options.ai||!t||!this.customization.isAiEnabled()){this.aiChat=null,this.aiFocus=null;return}let o=tr({store:this.store,requestOpen:()=>this.aiChat?.open()});this.aiFocus=o;let n=er({store:this.store,editor:this.editor,goToSlide:r=>this.controls.goToSlide(r),ensureEditable:()=>{this.store.get().editable||this.setEditable(true);},getHandler:()=>this.loading.getHandler(),applyThemeUpdates:r=>this.editor.getEditActions().applyThemeUpdates(r),getFocusedTargets:()=>o.getEffectiveTargets(),onCorePropertiesChanged:r=>this.options.onPropertiesChange?.(r)});this.aiChat=or({doc:this.doc,chrome:this.lifecycle.chrome,t:this.t,bridge:n,config:t.config,loadPanel:t.panel,store:this.store,controller:o,goToSlide:r=>this.controls.goToSlide(r)});}async loadFile(t,o){this.clearCloudFile(),await this.loadDocument(t,o);}async loadDocument(t,o){this.signatureWarningAcknowledged=false,await this.loading.load(t,"user",o);}async openCloudFile(t){this.cloudDocument.open(t),this.applyCloudDocument(),await this.loadDocument(t.bytes);}clearCloudFile(){this.cloudDocument.getSnapshot().file&&(this.cloudDocument.clear(),this.applyCloudDocument());}applyCloudDocument(){let t=this.getFileName();this.lifecycle?.chrome.titleBar?.setFileName(t),this.lifecycle?.chrome.ribbon?.setFileName(t),this.applyEditable(this.effectiveEditable());}documentView(){let t=pptx.resolveCloudDocumentView(this.cloudDocument.getSnapshot().file,{storage:this.options.storage,canEdit:true,fileName:this.options.fileName,filePath:this.options.filePath??this.options.autosaveFilePath});return t.storage?{...t,storage:this.saveProgress.wrap(t.storage)}:t}getFileName(){return this.documentView().fileName}getLocale(){return this.currentLocale}getCloudFiles(){return {providers:this.options.fileProviders??[],locale:this.currentLocale,open:t=>{this.openCloudFile(t);}}}openFile(){if(this.options.onOpenFile){this.options.onOpenFile();return}(async()=>{let t=await pptx.openPptxFile();t&&await this.loadFile(t.buffer);})();}openRecentFile(t){(async()=>{let o=await pptx.readBackstageRecentFile(t,this.options.storage);o&&await this.loadFile(o);})();}createPresentation(t){this.clearCloudFile(),this.editor.commitSlides(pptx.createBackstagePresentation(t),0),this.store.set({deckLoad:this.store.get().deckLoad+1});}async loadUrl(t){this.clearCloudFile(),this.signatureWarningAcknowledged=false,await this.loading.load(t);}next=()=>this.controls.next();prev=()=>this.controls.prev();goToSlide=t=>this.controls.goToSlide(t);toggleHideCurrentSlide=()=>this.toggleHideSlides([this.store.get().currentSlide]);goToFirstSlide=()=>this.controls.firstSlide();goToLastSlide=()=>this.controls.lastSlide();firstShowSlideIndex=()=>this.controls.firstShowSlideIndex();getSlideCount=()=>this.controls.slideCount();getCurrentSlide=()=>this.controls.currentSlide();getZoom=()=>this.controls.zoom();setZoom(t){this.controls.setZoom(t);}zoomIn=()=>this.controls.zoomIn();zoomOut=()=>this.controls.zoomOut();zoomToFit=()=>this.controls.zoomToFit();zoomReset=()=>this.controls.setZoom(1);goTo=t=>this.goToSlide(t);goPrev=()=>this.prev();goNext=()=>this.next();enterInContainerPresentation=()=>{this.store.set({presenting:true,endOfShow:false,enteringBackward:false,selection:[],selectedElementIds:[]});};getPresentationState=()=>{let t=this.store.get();return {...this.renderer.presentationPlayback.getState(),slideIndex:t.currentSlide,slideCount:t.slides.length,presenting:t.presenting,endOfShow:t.endOfShow}};completeCurrentStep=()=>this.renderer.presentationPlayback.completeCurrentStep();activateInteractiveTrigger=(t,o,n,r)=>this.renderer.presentationPlayback.activateInteractiveTrigger(t,o,n,r);getInteractiveTriggerGroup=(t,o,n)=>this.renderer.presentationPlayback.getInteractiveTriggerGroup(t,o,n);getDeckThumbnailModel=()=>{let t=this.store.get();return {slides:t.slides,templateElementsBySlideId:t.templateElementsBySlideId,canvasSize:t.canvasSize,mediaDataUrls:t.mediaDataUrls,headerFooter:t.headerFooter,customProperties:t.customProperties,firstSlideNumber:t.firstSlideNumber,tableStyleMap:t.tableStyleMap}};getContent=()=>this.save();getMode=()=>{let t=this.store.get();return t.masterViewTarget?"master":t.presenting?"present":t.editable?"edit":"preview"};setMode=t=>{if(t==="present"){this.enterPresentation();return}this.store.get().presenting&&this.exitPresentation(),this.setEditable(t==="edit"||t==="master"),t==="master"&&!this.store.get().masterViewTarget&&this.toggleMasterNavigation(),t!=="master"&&this.store.get().masterViewTarget&&this.toggleMasterNavigation();};getActiveSlideIndex=()=>this.getCurrentSlide();setActiveSlideIndex=t=>this.goToSlide(t);isDirty=()=>this.store.get().dirty;getSaveRevision=()=>this.editor.getSaveRevision();getSaveSnapshot=()=>this.editor.getSaveSnapshot();acknowledgeSave=t=>this.editor.acknowledgeSave(t);getSlides=()=>this.store.get().slides;getSlide=t=>this.store.get().slides[t];getActiveSlide=()=>this.getSlide(this.getCurrentSlide());getElements=(t=this.getCurrentSlide())=>this.getSlide(t)?.elements??[];getElementById=(t,o=this.getCurrentSlide())=>pptx.slideSpaceElement(this.getElements(o),t)??void 0;updateElements=async(t,o)=>{pptx.commitElementUpdateBatch(t,o,{getTarget:()=>{let n=this.store.get();return {canEdit:this.canMutate(),mode:this.getMode(),loaded:!n.loading&&!n.error,editTemplateMode:n.editTemplateMode}},getSlides:()=>this.store.get().slides,hasActivePointerInteraction:()=>this.editor.hasActivePointerInteraction(),commitPendingText:()=>this.container.querySelector("[data-inline-editor]")?.blur(),commitSlides:(n,r)=>this.editor.commitElementUpdates(n,r)});};canMutate(){let t=this.store.get();return t.editable&&!t.protectedView&&!ho(t)}updateElement=(t,o)=>{this.canMutate()&&this.editor.applyElementPatch(t,o);};addElement=t=>{let o=this.store.get(),n=pptx.prepareElementForInsertion(t,{canEdit:this.canMutate(),mode:this.getMode(),hasActiveSlide:!o.loading&&!o.error&&!!o.slides[o.currentSlide],editTemplateMode:o.editTemplateMode});if(n)return this.container.querySelector("[data-inline-editor]")?.blur(),this.editor.getEditActions().insertElement(n),n.id};deleteElements=t=>{this.canMutate()&&(this.editor.selectElements(t),this.editor.deleteSelected());};duplicateElement=t=>{if(this.canMutate())return this.editor.selectElements([t]),this.editor.duplicateSelected()??void 0};getSelectedElementIds=()=>[...this.store.get().selectedElementIds];selectElements=t=>this.editor.selectElements(t);clearSelection=()=>this.editor.selectElements([]);addSlide=(t=this.store.get().slides.length-1)=>{if(!this.canMutate()&&this.store.get().slides.length>0)return;let o=[...this.store.get().slides],n=Math.min(Math.max(t+1,0),o.length);o.splice(n,0,pptx.createBlankSlide(n+1,pptx.makeSlideId)),this.editor.commitSlides(this.renumber(o),n);};deleteSlides=t=>{if(!this.canMutate())return;let o=new Set(t),n=this.store.get().slides.filter((r,i)=>!o.has(i));n.length>0&&this.editor.commitSlides(this.renumber(n));};pasteSlides=t=>{if(!t.copies.length||!this.store.get().editable)return;let o=this.store.get();this.editor.commitSlides(pptx.insertSlidePaste(o.slides,t),t.insertAt),this.store.set({templateElementsBySlideId:pptx.applySlidePasteTemplates(o.templateElementsBySlideId,t)});};duplicateSlides=t=>{if(!this.canMutate())return;let o=new Set(t),n=this.store.get().slides.flatMap((r,i)=>o.has(i)?[r,{...(0, chunkQWQOQXPP_cjs.a.duplicateSlide)(r,i+1),id:pptx.makeSlideId()}]:[r]);this.editor.commitSlides(this.renumber(n));};moveSlide=(t,o)=>{if(!this.canMutate())return;let n=this.store.get().slides,r=[...n];if(!r[t]||o<0||o>=r.length||t===o)return;let[i]=r.splice(t,1);r.splice(o,0,i),this.editor.commitSlides(this.renumber(pptx.remapZoomTargets(n,r)),o);};toggleHideSlides=t=>{if(!this.canMutate())return;let o=new Set(t);this.editor.commitSlides(this.store.get().slides.map((n,r)=>o.has(r)?{...n,hidden:!n.hidden}:n));};renumber(t){return t.map((o,n)=>({...o,slideNumber:n+1}))}toggleNotes(){this.store.set({notesExpanded:!this.store.get().notesExpanded});}setTheme(t){this.lifecycle.appliedThemeVars=Pt(this.lifecycle.chrome.root,t,this.lifecycle.appliedThemeVars),this.currentTheme=t;let o=Ea(t,this.availableThemes);o!==void 0&&(this.currentThemeKey=o,this.options.onThemeChange?this.options.onThemeChange(o):pptx.writeStoredViewerPrefs({themeKey:o}));}setFonts(t){return this.hostFonts?this.hostFonts.update(t).then(()=>{}):Promise.resolve()}applyPresentationTheme(t){Ou({presetId:t,loading:this.loading,store:this.store,editor:this.editor});}openAccessibility(){pptx.isPanelVisible(this.customization.getResolved(),"accessibilityPane")&&this.lifecycle.chrome.accessibility.open(pptx.collectAccessibilityIssues(this.store.get().slides));}openSettings(t="general"){this.customization.isDialogAvailable("options")&&this.parityWorkflows.openSettings(t);}openSetUpSlideShow(){this.parityWorkflows.openSetUpSlideShow();}toggleSubtitles(){let t=this.store.get().presentationProperties;this.editor.updatePresentationProperties({...t,showSubtitles:!t.showSubtitles});}subtitleOptionsStore(){return this.optionsController?.optionsStore}openHeaderFooter(){this.parityWorkflows.openHeaderFooter();}openCompare(){this.parityWorkflows.openCompare();}openPrintDialog(){this.customization.isDialogAvailable("print")&&(this.exporter.preparePrint(),this.parityWorkflows.openPrintDialog());}startRehearsal(){this.parityWorkflows.startRehearsal();}openSelectionPane(){this.parityWorkflows.openSelectionPane();}openSlideSorter(){this.parityWorkflows.openSlideSorter();}openReadingView(){this.parityWorkflows.openReadingView();}openOutlineView(){this.parityWorkflows.openOutlineView();}openComments(t=false){this.parityWorkflows.openComments(t);}openHyperlink(){this.parityWorkflows.openHyperlink();}openCustomShows(){this.parityWorkflows.openCustomShows();}openDocumentProperties(){let t=this.store.get();ag(this.doc,this.t,{slides:t.slides,core:t.coreProperties,app:t.appProperties,custom:t.customProperties,editable:t.editable,onSave:(o,n,r)=>{this.editor.updateDocumentProperties(o,n,r),t.editable&&this.options.onPropertiesChange?.(o);},owner:this.getDialogRegions()});}openFontEmbedding(){let t=this.store.get(),o=pptx.describeFontEmbedding(t.embeddedFonts.map(n=>n.name));sg(this.doc,this.t,{slides:t.slides,embeddedFonts:t.embeddedFonts,enabled:t.embedFonts,canEmbed:o.interactive,unavailableKey:o.disabledReasonKey,onToggle:n=>this.store.set({embedFonts:n}),owner:this.getDialogRegions()});}openDigitalSignatures(){this.customization.isDialogAvailable("signatures")&&ig(this.doc,this.t,pptx.signatureStatusView(this.store.get().signatures,this.currentLocale),this.getDialogRegions());}openPasswordProtection(){this.customization.isDialogAvailable("passwordProtection")&&pg(this.doc,this.t,{protected:this.store.get().isPasswordProtected,onSet:t=>{this.store.set({isPasswordProtected:true,presentationPassword:t});},onRemove:()=>{this.store.set({isPasswordProtected:false,presentationPassword:null});},owner:this.getDialogRegions()});}openVersionHistory(){mg(this.doc,this.lifecycle.chrome.root,this.t,{filePath:this.autosaveFilePath(),storage:this.documentView().storage,onRestore:t=>this.loadDocument(t,{skipProtectedView:true})});}openPresenterView(){this.store.set({notesExpanded:true}),this.presenterView?.dispose(),this.presenterView=fa(this.buildPresenterViewOptions()),this.markPresenterConsoleOpen(true),this.store.get().presenting||this.enterPresentation();}openAudienceWindow(){if(this.closeAudienceWindow(),this.store.get().presenting&&this.presenterShowGuard.expectAudienceBounce(),!this.presenterSession.openAudience()){this.presenterShowGuard.disarm();return}this.presenterView?.syncSnapshot();}isAudienceWindowOpen(){return this.presenterSession.getSnapshot().audienceOpen}getPresenterSnapshot(){return this.presenterSnapshot}updatePresenterSnapshot(t){this.presenterSession.updateSnapshot(t),ba(this.lifecycle.chrome.root,this.presenterSnapshot),this.annotations.sync(this.presenterSnapshot),this.syncPresentationToolbar(),this.presenterView?.syncSnapshot();}buildPresenterViewOptions(){return {doc:this.doc,t:this.t,container:this.lifecycle.chrome.root,getSnapshot:()=>this.presenterSnapshot,getSlides:()=>this.store.get().slides,getCurrent:()=>this.getCurrentSlide(),getElapsedMs:()=>this.presenterSnapshot.elapsedMs??0,canvasSize:()=>this.store.get().canvasSize,getActiveCustomShow:()=>{let t=this.store.get();return t.activeCustomShowId?t.customShows.find(({id:o})=>o===t.activeCustomShowId)??null:null},getAuthoredRange:()=>{let t=this.store.get();return pptx.resolveAuthoredSlideRange(t.presentationProperties,t.slides.length)},renderSlide:(t,o)=>this.renderer.renderSlideNode(t,o),navigate:t=>this.goToSlide(t),move:t=>t===1?this.controls.next():this.controls.prev(),isAudienceOpen:()=>this.isAudienceWindowOpen(),toggleTimer:()=>this.updatePresenterSnapshot({paused:!this.presenterSnapshot.paused}),resetTimer:()=>this.updatePresenterSnapshot({paused:false,elapsedMs:0}),stepZoom:t=>this.updatePresenterSnapshot({zoom:pptx.stepPresenterZoom(this.presenterSnapshot.zoom??{scale:1,originX:.5,originY:.5},t)}),resetZoom:()=>this.updatePresenterSnapshot({zoom:{scale:1,originX:.5,originY:.5}}),setPointerTool:t=>this.updatePresenterSnapshot({pointer:{...this.presenterSnapshot.pointer??{x:.5,y:.5,color:"#ef4444"},tool:t}}),setBlackout:t=>this.updatePresenterSnapshot({blackout:this.presenterSnapshot.blackout===t?"none":t}),toggleCaptions:()=>this.togglePresenterCaptions(),toggleAudience:()=>this.isAudienceWindowOpen()?this.closeAudienceWindow():this.openAudienceWindow(),swapDisplays:()=>this.swapPresenterDisplays(),end:()=>{this.closeAudienceWindow(),this.exitPresentation();}}}clearPresentationAnnotations(){this.annotations.clearSlide();}markPresenterConsoleOpen(t){this.lifecycle.chrome.root.classList.toggle("pptxv-presenter-open",t);}syncPresentationToolbar(){this.lifecycle.chrome.presentationToolbar.update({tool:this.presenterSnapshot.pointer?.tool??"none",blackout:this.presenterSnapshot.blackout,inkSlides:(this.presenterSnapshot.inkStrokes??[]).map(t=>t.slideIndex),presenterViewActive:this.presenterView!==null});}togglePresenterView(){if(this.presenterView){this.closeAudienceWindow(),this.presenterView.dispose(),this.presenterView=null,this.presenterCaptions?.dispose(),this.presenterCaptions=null,this.markPresenterConsoleOpen(false),this.syncPresentationToolbar();return}this.openPresenterView(),this.syncPresentationToolbar();}showPresentationAllSlides(){this.presenterView||(this.openPresenterView(),this.syncPresentationToolbar()),this.presenterView?.showAllSlides();}shouldShowPresentationContextMenu(){return this.optionsController?.getOptions().advanced.slideShowShowMenuOnRightClick??true}togglePresenterCaptions(){this.presenterCaptions??=la({settings:()=>pptx.subtitleSettingsFromOptions(this.optionsController.getOptions()),doc:this.doc,t:this.t,emit:t=>this.updatePresenterSnapshot(t)}),this.presenterCaptions.toggle();}swapPresenterDisplays(){this.presenterSession.swapDisplays();}classifyPresentationExit(){return this.presenterShowGuard.classifyFullscreenExit()}connectAudienceRole(){this.presenterSession.connect();let t=pptx.parsePresentationSessionId(window.location.hash);t&&this.options.source===void 0&&pptx.loadPresentationDeck(t).then(async o=>{o&&(await this.loading.load(o,"bootstrap"),await this.enterPresentation());});}closeAudienceWindow(){this.presenterSession.closeAudience(),this.presenterView?.syncSnapshot();}setLocale(t){this.t=chunkQWQOQXPP_cjs.b(t,this.options.messages),this.currentLocale=t,this.rewordSignatureNotice(),this.rebuildChrome(),this.options.onLocaleChange?this.options.onLocaleChange(t):pptx.writeStoredViewerPrefs({localeCode:t});}setShowToolbar(t){this.customization.setShowToolbar(t)&&this.rebuildChrome();}setEditable(t){this.requestedEditable=t,this.applyEditable(this.effectiveEditable());}setReadOnly(t){this.requestedReadOnly=t,this.applyEditable(this.effectiveEditable());}effectiveEditable(){return this.requestedEditable&&!this.requestedReadOnly&&!this.sessions?.isCollaborationReadOnly()&&pptx.isEditingAllowed(this.customization.getResolved())&&!ho(this.store.get())&&this.documentView().canEdit}applyEditable(t){this.store.set({editable:t}),this.editor.setEditable(t);}enableEditingFromProtectedView(){this.store.set({protectedView:false}),this.setEditable(true);}editAnywayFromReadOnlyRecommendation(){this.readOnlyActions.editAnyway(),this.applyEditable(this.effectiveEditable());}dismissReadOnlyBanner(){this.readOnlyActions.dismiss();}enableExternalContent(){this.store.set({externalContentEnabled:true});}closeExternalContentBar(){this.store.set({externalContentBarClosed:true});}externalContentBarVisible(){return this.externalContentViewOf(this.store.get()).barVisible}linkedContentAllowed(){return this.externalContentViewOf(this.store.get()).allowed}externalContentViewOf(t){return Nm(t,this.hostAllowExternalContent,this.optionsController?.getOptions()??pptx.DEFAULT_VIEWER_OPTIONS)}redrawLinkedContent(){this.lifecycle.chrome.setExternalContentBar(this.externalContentBarInChrome()),this.renderer.renderThumbnails(),this.renderer.renderStage();}showsExternalContentBar(){return  true}externalContentBarInChrome(){return this.showsExternalContentBar()&&this.externalContentBarVisible()}setHostAllowExternalContent(t){this.hostAllowExternalContent=t,this.redrawLinkedContent();}cancelReadOnlyPasswordPrompt(){this.readOnlyActions.cancelPassword();}submitReadOnlyPassword(t){this.checkReadOnlyPassword(t);}async checkReadOnlyPassword(t){await this.readOnlyActions.submitPassword(t),this.destroyed||this.applyEditable(this.effectiveEditable());}rewordSignatureNotice(){let{compatToasts:t,signatures:o}=this.store.get(),n=pptx.signatureLoadNotice(pptx.signatureStatusView(o,this.currentLocale));n&&t.some(r=>r.id===pptx.SIGNATURE_NOTICE_ID)&&this.store.set({compatToasts:t.map(r=>r.id===pptx.SIGNATURE_NOTICE_ID?n:r)});}dismissCompatToast(t){this.store.set({compatToasts:this.store.get().compatToasts.filter(o=>o.id!==t)});}dismissAllCompatToasts(){this.store.set({compatToasts:[]});}addRunProgramNotice(t){this.store.set({runProgramNotices:[...this.store.get().runProgramNotices,t]});}dismissRunProgramNotice(t){this.store.set({runProgramNotices:this.store.get().runProgramNotices.filter(o=>o.id!==t)});}confirmExternalHyperlink(t){return pptx.shouldConfirmExternalHyperlink(this.optionsController.getOptions(),t)?pptx.confirmExternalHyperlinkDialog(t,{t:o=>this.t(o),host:this.container}):true}setEditTemplateMode(t){let o=this.store.get();!o.editable||o.editTemplateMode===t||this.store.set({editTemplateMode:t,selectedElementId:null,selectedElementIds:[]});}toggleTemplateEditing(){this.setEditTemplateMode(!this.store.get().editTemplateMode);}toggleMasterNavigation(){let t=Jx(this.store.get());t&&this.store.set(t);}undo=()=>this.editor.undo();redo=()=>this.editor.redo();toggleAutosave(){return this.setAutosaveEnabled(!this.sessions.isAutosavePreferred()),this.isAutosaveSwitchOn()}isAutosaveToggleAvailable=()=>this.sessions?.getAutosaveActivation().toggleAvailable??this.options.autosave!==false;isAutosaveSwitchOn=()=>this.sessions?.isAutosavePreferred()??this.isAutosaveToggleAvailable();getQuickAccessOptions(){return this.optionsController?.getOptions().quickAccess??pptx.DEFAULT_VIEWER_OPTIONS.quickAccess}quickAccessScreenTip(t){return this.optionsController?.screenTip(t)??t}getChartFollowDataPoint(){return this.optionsController?.getOptions().advanced.chartPropertiesFollowDataPoint??true}getTableStyleMap(){return this.store.get().tableStyleMap}getThemeColorMap(){let t=this.store.get().colorScheme;return t?(0, chunkQWQOQXPP_cjs.a.buildThemeColorMap)(t):void 0}getStorage(){return this.options.storage}getRecentPresentationsCount(){return this.optionsController?.getOptions().advanced.recentPresentationsCount??pptx.DEFAULT_VIEWER_OPTIONS.advanced.recentPresentationsCount}canUndo=()=>this.editor.canUndo();canRedo=()=>this.editor.canRedo();async save(t){let o=await this.editor.save(t);return this.afterSuccessfulSave(t??"pptx"),o}async downloadAs(t,o){try{await this.editor.downloadAs(t,o);}catch(n){this.reportSaveFailure(t,n);return}this.afterSuccessfulSave(t);}async downloadPptx(t){try{await this.editor.downloadPptx(t);}catch(o){this.reportSaveFailure("pptx",o);return}this.afterSuccessfulSave("pptx");}reportSaveFailure(t,o){console.error(`[PptxViewer] Save as .${t} failed:`,o),this.options.onError?.(pptx.saveFailureMessage(o),o),this.store.set({compatToasts:pptx.withSaveFailureToast(this.store.get().compatToasts)});}discardRecoveryAfterHostSave(){pptx.shouldDiscardAutosaveOnSuccessfulSave(this.optionsController.getOptions())&&pptx.deleteAutosaveSnapshot(this.autosaveFilePath(),this.documentView().storage).catch(()=>{});}afterSuccessfulSave(t){this.optionsController.notifyActionSuccess(),t==="pptx"&&pptx.shouldDiscardAutosaveOnSuccessfulSave(this.optionsController.getOptions())&&pptx.deleteAutosaveSnapshot(this.autosaveFilePath(),this.documentView().storage).catch(()=>{});}emitContentChange(){let t=this.options.onContentChange;t&&this.editor.save().then(t,o=>{this.options.onError?.(o instanceof Error?o.message:String(o),o);});}autosaveFilePath(){let t=this.documentView();return pptx.resolveAutosaveFileKey(t.filePath,t.fileName)}async pruneExpiredCache(){await pptx.pruneExpiredAutosaveSnapshots(this.optionsController.getOptions(),this.options.storage).catch(()=>{});}deleteSelected=()=>this.editor.deleteSelected();getSelectedElementId=()=>this.editor.getSelectedElementId();async enterPresentation(){this.controls.goToSlide(this.controls.presentationEntryIndex()),await this.lifecycle.presentation.enter();}async exitPresentation(){pptx.mayLeaveSlideShow()&&await this.lifecycle.presentation.exit();}getRegistry=()=>this.registry;getHandler=()=>this.loading.getHandler();startCollaboration(t){return this.sessions.startCollaboration(t)}stopCollaboration=()=>this.sessions.stopCollaboration();getCollaborationStatus=()=>this.sessions.getCollaborationStatus();getCollaborationState=()=>this.sessions.getCollaborationState();autosaveNow(){return this.sessions.autosaveNow()}setAutosaveEnabled(t){this.sessions.setAutosaveEnabled(t),this.lifecycle.chrome.titleBar?.setAutosaveEnabled(this.isAutosaveSwitchOn());}isAutosaveEnabled=()=>this.sessions.isAutosaveEnabled();openBroadcast(){this.customization.isDialogAvailable("broadcast")&&this.sessions.openBroadcast();}openShare(){this.customization.isDialogAvailable("share")&&this.sessions.openShare();}destroy(){this.releaseSvgIdScope?.(),!this.destroyed&&(this.destroyed=true,this.unsubscribeSaveProgress?.(),this.unsubscribeChartEngine?.(),this.slidePackageClipboard.dispose(),this.vba.dispose(),this.customization.destroy(),this.dialogRegions?.destroy(),pptx.shouldClearAutosaveCacheOnClose(this.optionsController.getOptions())&&this.clearOptionsCache(),this.aiChat?.destroy(),this.aiChat=null,this.aiFocus=null,this.contextMenu?.destroy(),this.contextMenu=null,this.canvasContextMenu?.destroy(),this.canvasContextMenu=null,this.pasteOptionsToolbar?.destroy(),this.pasteOptionsToolbar=null,this.rulers?.destroy(),this.rulers=null,this.parityWorkflows.closeReadingView(),this.parityWorkflows.closeOutlineView(),this.presenterSession.dispose(),this.sessions.destroy(),this.optionsController.dispose(),this.detachSignatureWarning?.(),this.detachOutlineFonts?.(),this.detachFontDownloads?.(),this.detachExternalContentOption?.(),this.loading.invalidate(),this.editor.destroy(),this.annotations.dispose(),this.exporter.destroy(),this.hostFonts?.dispose(),this.embeddedFontsSheet?.dispose(),this.embeddedFontsSheet=null,this.webfontsToken++,this.outlineFonts.release(),qm(this.doc),ti(this.lifecycle,()=>this.editor?.detachChrome()),this.chromeRegions?.destroy(),this.loading.releaseLoaded());}clearOptionsCache(){pptx.clearAutosaveSnapshots(this.options.storage).catch(()=>{});}effective3DFlags(){return pptx.resolve3DRenderingFlags({smartArt3D:this.options.smartArt3D??false,surfaceChart3D:this.options.surfaceChart3D??false,barChart3D:this.options.barChart3D??false,lineChart3D:this.options.lineChart3D??false,areaChart3D:this.options.areaChart3D??false,pieChart3D:this.options.pieChart3D??false},this.optionsController.getOptions())}getChromeOptions(){return this.customization.getChromeOptions()}setRibbonDisplay(t){this.ribbonDisplay.setMode(t);}getRibbonDisplay(){return this.ribbonDisplay.getSnapshot().mode}setRibbonAddIns(t){this.ribbonAddIns=t??[],this.lifecycle?.chrome.ribbon?.setRibbonAddIns(this.ribbonAddIns);}getRegionSupport(){return this.regionSupport??=Bu({viewer:this,store:this.store,getOptionsStore:()=>this.optionsController?.optionsStore,getResolved:()=>this.customization.getResolved(),getLocale:()=>this.currentLocale}),this.regionSupport}getChromeRegions(){return this.chromeRegions??=Qt(this.getRegionSupport()),this.chromeRegions}getDialogRegions(){return this.dialogRegions??=Qt(this.getRegionSupport()),this.dialogRegions}getResolvedCustomization(){return this.customization.getResolved()}rebuildChrome(){this.remountChrome(),this.editor.attachChrome(),this.setupContextMenu(),this.setupAiChat(),this.sessions.remountUi(),this.renderer.renderAll();}remountChrome(){ti(this.lifecycle,()=>this.editor?.detachChrome(),{keepRegions:true}),this.lifecycle=ei(oi(this)),this.lifecycle.chrome.ribbon?.setRibbonAddIns(this.ribbonAddIns),this.lifecycle.chrome.ribbon?.syncRibbonDisplay(),this.optionsController.applyAll();}};function Aa(e,t={}){return new ft(e,t)}function Tg(e){let{store:t}=e,o=zt(e.document),n=_n(e.document),r=false,i=false,s=false,a=false,l=()=>pptx.resolveCollaborationShellState({authorizedCanEdit:e.getCanEdit(),configured:r,readOnly:i,sourcePending:e.getSourcePending?.()??false,sourceError:e.getSourceError?.()??!!t.get().error,status:d.getStatus(),failure:d.getFailure(),remoteUsers:t.get().remotePresences}),p=()=>{if(!(s||a)){a=true;try{let m=l();t.get().editable!==m.canEdit&&t.set({editable:m.canEdit}),o.update(r?t.get().cursors:[],e.getScale?.()??1),n.update(m.remoteUsers,t.get().slides[t.get().currentSlide]?.elements??[],t.get().currentSlide,e.getScale?.()??1),e.onStateChange?.(m);}finally{a=false;}}},d=xt({store:t,getHandler:e.getHandler,getSaveOptions:e.getSaveOptions,...e.getHistory?{getHistory:e.getHistory}:{},setEditable:m=>t.set({editable:m}),onReadOnlyChange:m=>{i=m,p();},onStatusChange:p}),u=t.subscribe((m,g)=>{m.currentSlide!==g.currentSlide&&d.setActiveSlide(m.currentSlide),m.selectedElementId!==g.selectedElementId&&d.setSelection(m.selectedElementId??void 0,m.currentSlide),p();});return p(),{controller:d,cursorOverlay:o,selectionOverlay:n,getState:l,refresh:p,async setConfig(m){s||(r=!!m,m?await d.start(m):d.stop(),p());},destroy(){s||(s=true,u(),d.destroy(),o.destroy(),n.destroy());}}}chunkFRJYQEIV_cjs.b(ae,chunkXCLRGHGD_cjs.a);var Kn=class extends ft{onHostDialog;constructor(t,o,n){super(t,o),this.onHostDialog=n;}showsExternalContentBar(){return  false}requestHostDialog(t){return this.onHostDialog?.(t)??false}collaborationReadOnly(){return this.isCollaborationReadOnly()}liveOptionPort={startCollaboration:t=>this.startCollaboration(t),stopCollaboration:()=>this.stopCollaboration(),setGoogleFonts:t=>{this.customization.controller.setGoogleFonts(t),this.refreshWebfonts();},setFonts:t=>{this.setFonts(t);},setAllowExternalContent:t=>{this.customization.controller.setAllowExternalContent(t),this.setHostAllowExternalContent(t);}};destroy(){this.onHostDialog=void 0,super.destroy();}};function Pg(e){let t=()=>e.viewer()?.store.get()??null,o=i=>e.viewer()?.store.set(i),n=()=>o({dirty:true}),r=i=>{let s=t(),a=e.viewer();!s||!a||a.editor.updateDocumentProperties(i.coreProperties??s.coreProperties??{},i.appProperties??s.appProperties??{},i.customProperties??s.customProperties);};return {passwordProtection:{input:()=>({openPasswordSet:t()?.isPasswordProtected??false,recommendation:{kind:t()?.readOnlyRecommendation?.kind??null},hasModifyVerifier:t()?.modifyVerifier!==void 0,customProperties:t()?.customProperties??[]}),customProperties:()=>t()?.customProperties??[],applyOpenPassword:i=>o(i===null?{isPasswordProtected:false,presentationPassword:null}:{isPasswordProtected:true,presentationPassword:i}),applyCustomProperties:i=>r({customProperties:i}),markDirty:n},documentProperties:{current:()=>({core:t()?.coreProperties??{},custom:t()?.customProperties??[],app:t()?.appProperties??{}}),applyUpdate:i=>{let s=t();r({...i.core?{coreProperties:{...s?.coreProperties,...i.core}}:{},...i.app?{appProperties:{...s?.appProperties,...i.app}}:{},...i.custom?{customProperties:i.custom}:{}});}},fontEmbedding:{input:()=>{let i=t(),s=(i?.embeddedFonts??[]).map(a=>a.name);return {embedFonts:i?.embedFonts??false,embeddedFamilies:s,usedFamilies:i?pptx.collectUsedFonts(i.slides):[],descriptor:pptx.describeFontEmbedding(s)}},apply:i=>o({embedFonts:i}),markDirty:n},digitalSignatures:{summary:()=>t()?.signatures,content:()=>e.content(),markDirty:n},setUpSlideShow:{presentationProperties:()=>t()?.presentationProperties??{},slideCount:()=>t()?.slides.length??0,customShows:()=>t()?.customShows??[],save:i=>e.viewer()?.editor.updatePresentationProperties(i)},customShows:{customShows:()=>t()?.customShows??[],slides:()=>t()?.slides??[],activeId:()=>t()?.activeCustomShowId??null,commit:(i,s)=>{let a=e.viewer()?.editor;a?.updateCustomShows(i),s&&a?.commitElementUpdates(s);},start:i=>{let s=e.viewer();s&&(s.store.set({activeCustomShowId:i}),s.goToSlide(s.firstShowSlideIndex()),s.enterPresentation());}},shortcuts:{open:()=>e.shortcutsOpen(),setOpen:i=>e.setShortcutsOpen(i),toggle:()=>e.setShortcutsOpen(!e.shortcutsOpen()),translate:i=>e.translate(i)}}}var yV={ready:false,hasActiveSlide:false,canEdit:false,editing:false,canInsert:false,hasSelection:false,selectionHasHyperlink:false,selectionHasEquation:false,layoutCount:0,hasCurrentLayout:false,hasHandler:false};function $n(e){return e.slides[e.currentSlide]}function Eo(e){let t=e.selectedElementId??e.selectedElementIds[0];return t?Y(e,t)??null:null}function kg(e){return pptx.scopeLayoutOptionsToSlide(St(e),$n(e)?.layoutPath)}function CV(e){if(!e)return yV;let t=e.store.get(),o=Eo(t),n=$n(t);return {ready:!t.loading&&!t.error,hasActiveSlide:n!==void 0,canEdit:t.editable,editing:t.editable&&!t.presenting&&t.masterViewTarget===null,canInsert:!t.protectedView,hasSelection:o!==null,selectionHasHyperlink:!!o?.actionClick,selectionHasEquation:pptx.selectionEquation(o)!==null,layoutCount:kg(t).length,hasCurrentLayout:pptx.resetSlideLayoutPath(n)!==void 0,hasHandler:e.getHandler()!==null}}function Ig(e){let t=()=>e.viewer()?.store.get()??null,o=()=>e.viewer()?.editor.getEditActions(),n=r=>{let i=t(),s=i?Eo(i):null,a=e.viewer();return !s||!a?pptx.buildingBlockFailure("no-selection"):(a.editor.applyElementPatch(s.id,r),pptx.BUILDING_BLOCK_OK)};return {availabilityInput:()=>CV(e.viewer()),onCancel:()=>e.onCancel(),fileLimits:()=>e.options().fileLimits,onRequest:r=>e.options().onRequest?.(r),target:()=>{let r=t();return {deck:e.viewer()?.getHandler()??null,slideId:r?$n(r)?.id:void 0,slideIndex:r?.currentSlide??-1}},canvasSize:()=>t()?.canvasSize??{width:0,height:0},selectedElement:()=>{let r=t();return r?Eo(r):null},slideCount:()=>t()?.slides.length??0,activeSlide:()=>{let r=t();return r?$n(r):void 0},scopedLayouts:()=>{let r=t();return r?kg(r):[]},addElement:r=>o()?.insertElement(r),insertMediaFile:async(r,i)=>{let s=e.viewer();if(!s)return pptx.buildingBlockFailure("not-ready");let a=await pptx.mediaElementFromFile(r,s.store.get().canvasSize,s.doc);return a?i()?(s.editor.getEditActions().insertElement(a),pptx.BUILDING_BLOCK_OK):pptx.buildingBlockFailure("stale-target"):pptx.buildingBlockFailure("decode-failed")},applyHyperlink:r=>{let i=pptx.hyperlinkEditPatch(r);return i.ok?n({actionClick:i.actionClick}):i},removeHyperlink:()=>{let r=t(),i=r?Eo(r):null;return i&&!i.actionClick?pptx.buildingBlockFailure("no-hyperlink"):n({actionClick:void 0})},insertSmartArt:(r,i)=>o()?.insertSmartArt(r,i),insertChart:(r,i)=>o()?.insertChart(r,i),insertEquation:r=>o()?.insertEquation(r),updateEquation:r=>{let i=t(),s=i?Eo(i):null;s&&o()?.updateEquation(s.id,r);},findReplace:()=>e.findBar.port(),applyLayout:async r=>{if(!await o()?.applyLayout(r))throw new Error(`Layout ${r} was not applied`)}}}function Rg(e,t){return pptx.createBuildingBlockShell(()=>{let o=e();if(!o)return null;let n=o.store.get(),r=t(),i=o.getCollaborationState();return {shell:{authorizedCanEdit:r.canEdit===true,configured:i.active||!!pptx.resolveCollaborationConfig(r.collaboration),readOnly:o.collaborationReadOnly(),sourcePending:!!r.content&&n.loading,sourceError:!!n.error,status:o.getCollaborationStatus(),remoteUsers:n.remotePresences},collaboration:i}})}function Mg(e,t){if(!e)return {slides:[],activeSlideIndex:0,canvasSize:{width:960,height:540},onSelectSlide:()=>{}};let o=e.store.get(),n={slides:o.slides,templateElementsBySlideId:o.templateElementsBySlideId,activeSlideIndex:o.currentSlide,canvasSize:o.canvasSize,mediaDataUrls:o.mediaDataUrls,linkedContent:e.linkedContentAllowed(),sections:o.sections,canEdit:o.editable,headerFooter:o.headerFooter,customProperties:o.customProperties,t:e.t,onElementRenderError:(r,i)=>{let s=t.onElementRenderError;s?s(r,i):console.error(r,i);},onSelectSlide:r=>e.goToSlide(r),onAddSlide:()=>e.editor.getEditActions().addSlide(),onDuplicateSlides:r=>e.duplicateSlides(r),onDeleteSlides:r=>e.deleteSlides(r),onHideSlides:r=>e.toggleHideSlides(r)};if(o.firstSlideNumber!==void 0&&(n.firstSlideNumber=o.firstSlideNumber),o.colorScheme&&(n.colorScheme=o.colorScheme),o.fontScheme&&(n.fontScheme=o.fontScheme),o.formatScheme&&(n.formatScheme=o.formatScheme),o.tableStyleMap&&(n.tableStyleMap=o.tableStyleMap),t.onOpenLayoutGallery){let r=t.onOpenLayoutGallery;n.onOpenLayoutGallery=i=>r(i);}return n}function Dg(e,t,o){let n=t(),r=co(e,Mg(n.viewer,n.options)),i=o(()=>{let{viewer:s,options:a}=t();r.update(Mg(s,a));});return ()=>{i(),r.destroy();}}function Lg(e,t){let o=e.childNodes;o.length===t.length&&t.every((n,r)=>o[r]===n)||e.replaceChildren(...t);}function Og(e,t){let o=new Map,n=(r,i)=>{let s=o.get(r);return s||(s=e.createElement(i),o.set(r,s)),s};return (r,i,s,a)=>{let l=a?i.filter(p=>a.includes(p.id)):i;Lg(r,l.map(p=>{let d=n(`group-${p.id}`,"span");return d.dataset.group=p.id,d.setAttribute("role","group"),Lg(d,p.controls.map(u=>{let m=n(u.id,"button");return m.type="button",m.dataset.control=u.id,m.textContent=s(u.labelKey),m.disabled=u.disabled,u.pressed===void 0?m.removeAttribute("aria-pressed"):m.setAttribute("aria-pressed",String(u.pressed)),m.onclick=()=>t(u.id),m})),d}));}}var PV=["statusBar","inspector","notes","titleBar","quickAccessToolbar"];function Hg(e,t){let{content:o,canEdit:n,onRequest:r,fileLimits:i,onOpenLayoutGallery:s,...a}=e,l=[...a.customization?.hiddenPanels??[],...PV];return {...a,...o?{source:o}:{},editable:n===true,showToolbar:false,showThumbnails:false,showCompatibilityToasts:false,customization:{...a.customization,hiddenPanels:l},...t?{onCollaborationChange:p=>{t.onCollaborationChange(),a.onCollaborationChange?.(p);},onCollaborationStatus:p=>{t.onCollaborationChange(),a.onCollaborationStatus?.(p);}}:{}}}function Fg(e,t){let o,n={},r=()=>{let i=e();return i!==o&&(o=i,n=Hg(i,t)),n};return new Proxy({},{get:(i,s)=>Reflect.get(r(),s),has:(i,s)=>s in r(),ownKeys:()=>Reflect.ownKeys(r()),getOwnPropertyDescriptor:(i,s)=>{let a=Reflect.getOwnPropertyDescriptor(r(),s);return a?{...a,configurable:true}:void 0}})}function Vg(e,t,o){if(o.canEdit===true!=(t.canEdit===true)&&e.setEditable(o.canEdit===true),o.locale!==t.locale&&o.locale&&e.setLocale(o.locale),o.theme!==t.theme&&e.setTheme(o.theme),o.customization!==t.customization){let{customization:n}=Hg(o);n&&e.setCustomization(n);}pptx.applyBuildingBlockLiveOptions(t,o,e.liveOptionPort);}async function Bg(e,t){await(typeof t=="string"?e.loadUrl(t):e.loadFile(t));}var LV=e=>e instanceof ArrayBuffer||e instanceof Uint8Array?e:null,OV=[];function zg(e={}){let t=e,o=null,n,r,i=new Set,s=new Set,a=()=>{for(let C of [...i])C();},l=pptx.createFindBarController({slides:()=>o?.store.get().slides??[],commit:C=>o?.editor.commitElementUpdates([...C]),navigate:({slideIndex:C,elementId:E})=>{if(!o)return;let w=o.store.get();w.currentSlide!==C&&o.store.set({currentSlide:qe(C,w.slides.length)}),o.editor.selectElements(E?[E]:[]);}}),p=pptx.createControllerStore(false),d=C=>(o?.t??chunkQWQOQXPP_cjs.b(t.locale??"en",t.messages))(C),u=pptx.createPptxBuildingBlockSession(Ig({viewer:()=>o,options:()=>t,findBar:l,onCancel:()=>m(false)})),m=C=>{p.getSnapshot()!==C&&(p.set(C),u.announce({kind:"shortcuts",open:C},C));};pptx.registerBuildingBlockGroups(u,Pg({viewer:()=>o,content:()=>LV(n),shortcutsOpen:p.getSnapshot,setShortcutsOpen:m,translate:d}));let g=[u.requests.subscribe(a),l.subscribe(a),p.subscribe(a)],x=C=>(i.add(C),()=>{i.delete(C);}),f=C=>{let E=()=>{s.delete(E)&&C();};return s.add(E),E},h=Rg(()=>o,()=>t),v=()=>{let{shellState:C,collaborationState:E}=h.current();if(!o)return {shellState:C,collaborationState:E,mode:"preview",loading:!!t.content,error:null,slideIndex:-1,slideCount:0,canUndo:false,canRedo:false,dirty:false};let w=o.store.get();return {mode:Gn(w),loading:w.loading,error:w.error,slideIndex:w.slides.length?w.currentSlide:-1,slideCount:w.slides.length,canUndo:o.canUndo(),canRedo:o.canRedo(),dirty:w.dirty,shellState:C,collaborationState:E}},S=()=>({barVisible:o?.externalContentBarVisible()??false,allowed:o?.linkedContentAllowed()??false,enable:()=>o?.enableExternalContent(),close:()=>o?.closeExternalContentBar()}),y=()=>{!o||t.content===n||(n=t.content,n&&Bg(o,n).catch(()=>{}));};return {get actions(){return u.actions()},get state(){return v()},getState:v,get externalContent(){return S()},get viewer(){return o},subscribe:x,update(C){let E=t;t=C,o&&Vg(o,E,C),y(),a();},mountCanvas:C=>{r?.(),o?.destroy(),C.dataset.pptxBlock="canvas",n=t.content;let E=new Kn(C,Fg(()=>t,{onCollaborationChange:a}),P=>(P.kind==="find"?l.toggle():P.kind==="shortcuts"?m(!p.getSnapshot()):u.request(P),true));o=E;let w=()=>{let{open:P,session:M}=l.getSnapshot(),k=P?M.matches:OV,D=E.store.get();(D.findMatches!==k||D.findMatchIndex!==M.current)&&E.store.set({findMatches:k,findMatchIndex:M.current});};w();let T=E.store.subscribe(a),A=l.subscribe(w);return r=()=>{T(),A();},a(),f(()=>{r?.(),r=void 0,o?.destroy(),o=null,n=void 0,a();})},mountToolbar(C,E){C.dataset.pptxBlock="toolbar",C.classList.add("pptxv-bb-toolbar"),C.setAttribute("role","toolbar");let w=Og(C.ownerDocument,P=>pptx.runBuildingBlockToolbarControl(P,u,{undo:()=>o?.undo(),redo:()=>o?.redo(),toggleFind:()=>l.toggle(),zoomOut:()=>o?.zoomOut(),zoomIn:()=>o?.zoomIn(),zoomToFit:()=>o?.zoomToFit(),previousSlide:()=>o?.prev(),nextSlide:()=>o?.next()})),T=()=>{let P=v(),M=pptx.describeBuildingBlockToolbar({availability:u.actions().availability,canUndo:P.canUndo,canRedo:P.canRedo,findOpen:l.getSnapshot().open,slideIndex:P.slideIndex,slideCount:P.slideCount,hiddenActions:t.hiddenActions});w(C,M,d,E);},A=x(T);return T(),f(()=>{A(),C.replaceChildren();})},mountExternalContentBar(C){C.dataset.pptxBlock="external-content-bar";let E=Wt(C.ownerDocument,(A,P)=>(o?.t??chunkQWQOQXPP_cjs.b(t.locale??"en",t.messages))(A,P),()=>o?.enableExternalContent(),()=>o?.closeExternalContentBar());C.append(E.anchor);let w=()=>E.update(o?.externalContentBarVisible()??false),T=x(w);return w(),f(()=>{T(),C.replaceChildren();})},mountSlidesPane(C){return C.dataset.pptxBlock="slides-pane",f(Dg(C,()=>({viewer:o,options:t}),x))},destroy(){for(let C of [...s])C();for(let C of g)C();i.clear();}}}var export_applyStyleMap=ae.applyStyleMap;var export_createDefaultRegistry=ae.createDefaultRegistry;var export_createEl=ae.createEl;var export_createElementRendererRegistry=ae.createElementRendererRegistry;var export_createSvgEl=ae.createSvgEl;var export_disposePptxRenderStage=ae.disposePptxRenderStage;var export_renderSlideStage=ae.renderSlideStage;Object.defineProperty(exports,"createTranslator",{enumerable:true,get:function(){return chunkQWQOQXPP_cjs.b}});Object.defineProperty(exports,"exportAllSlidesToSvg",{enumerable:true,get:function(){return chunkQWQOQXPP_cjs.d}});Object.defineProperty(exports,"exportAllSlidesToSvgBlobs",{enumerable:true,get:function(){return chunkQWQOQXPP_cjs.f}});Object.defineProperty(exports,"exportSlideToSvg",{enumerable:true,get:function(){return chunkQWQOQXPP_cjs.c}});Object.defineProperty(exports,"exportSlideToSvgBlob",{enumerable:true,get:function(){return chunkQWQOQXPP_cjs.e}});Object.defineProperty(exports,"BACKSTAGE_CARD_IDS",{enumerable:true,get:function(){return pptx.BACKSTAGE_CARD_IDS}});Object.defineProperty(exports,"BACKSTAGE_PAGE_IDS",{enumerable:true,get:function(){return pptx.BACKSTAGE_PAGE_IDS}});Object.defineProperty(exports,"CANVAS_CONTEXT_MENU_COMMAND_IDS",{enumerable:true,get:function(){return pptx.CANVAS_CONTEXT_MENU_COMMAND_IDS}});Object.defineProperty(exports,"EDITOR_SHORTCUT_ACTION_IDS",{enumerable:true,get:function(){return pptx.EDITOR_SHORTCUT_ACTION_IDS}});Object.defineProperty(exports,"ELEMENT_CONTEXT_MENU_COMMAND_IDS",{enumerable:true,get:function(){return pptx.ELEMENT_CONTEXT_MENU_COMMAND_IDS}});Object.defineProperty(exports,"OPTIONS_PAGE_IDS",{enumerable:true,get:function(){return pptx.OPTIONS_PAGE_IDS}});Object.defineProperty(exports,"OPTIONS_SECTION_IDS",{enumerable:true,get:function(){return pptx.OPTIONS_SECTION_IDS}});Object.defineProperty(exports,"OPTIONS_SETTING_IDS",{enumerable:true,get:function(){return pptx.OPTIONS_SETTING_IDS}});Object.defineProperty(exports,"PPTX_OPEN_ACCEPT",{enumerable:true,get:function(){return pptx.PPTX_OPEN_ACCEPT}});Object.defineProperty(exports,"PRESENTATION_OPEN_EXTENSIONS",{enumerable:true,get:function(){return pptx.PRESENTATION_OPEN_EXTENSIONS}});Object.defineProperty(exports,"RIBBON_TAB_IDS",{enumerable:true,get:function(){return pptx.RIBBON_TAB_IDS}});Object.defineProperty(exports,"TOOLBAR_BUTTON_IDS",{enumerable:true,get:function(){return pptx.TOOLBAR_BUTTON_IDS}});Object.defineProperty(exports,"VIEWER_DIALOG_IDS",{enumerable:true,get:function(){return pptx.VIEWER_DIALOG_IDS}});Object.defineProperty(exports,"VIEWER_EXPORT_FORMAT_IDS",{enumerable:true,get:function(){return pptx.VIEWER_EXPORT_FORMAT_IDS}});Object.defineProperty(exports,"VIEWER_FEATURE_IDS",{enumerable:true,get:function(){return pptx.VIEWER_FEATURE_IDS}});Object.defineProperty(exports,"VIEWER_PANEL_IDS",{enumerable:true,get:function(){return pptx.VIEWER_PANEL_IDS}});Object.defineProperty(exports,"buildInlineTextCommitPatch",{enumerable:true,get:function(){return pptx.buildInlineTextCommitPatch}});Object.defineProperty(exports,"canInteractWithElement",{enumerable:true,get:function(){return pptx.canInteractWithElement}});Object.defineProperty(exports,"collaborationFailureMessageKey",{enumerable:true,get:function(){return pptx.collaborationFailureMessageKey}});Object.defineProperty(exports,"createImageElementFromFile",{enumerable:true,get:function(){return pptx.createImageElementFromFile}});Object.defineProperty(exports,"createSlidesPaneBulkSlideOps",{enumerable:true,get:function(){return pptx.createSlidesPaneBulkSlideOps}});Object.defineProperty(exports,"defaultCssVars",{enumerable:true,get:function(){return pptx.defaultCssVars}});Object.defineProperty(exports,"defaultRadius",{enumerable:true,get:function(){return pptx.defaultRadius}});Object.defineProperty(exports,"defaultThemeColors",{enumerable:true,get:function(){return pptx.defaultThemeColors}});Object.defineProperty(exports,"describeCollaborationShellState",{enumerable:true,get:function(){return pptx.describeCollaborationShellState}});Object.defineProperty(exports,"forgetSessionDeck",{enumerable:true,get:function(){return pptx.forgetSessionDeck}});Object.defineProperty(exports,"getSessionTabId",{enumerable:true,get:function(){return pptx.getSessionTabId}});Object.defineProperty(exports,"isLegacyBinaryPresentation",{enumerable:true,get:function(){return pptx.isLegacyBinaryPresentation}});Object.defineProperty(exports,"isSupportedPresentationFile",{enumerable:true,get:function(){return pptx.isSupportedPresentationFile}});Object.defineProperty(exports,"linkedContentView",{enumerable:true,get:function(){return pptx.linkedContentView}});Object.defineProperty(exports,"loadPresentationDeck",{enumerable:true,get:function(){return pptx.loadPresentationDeck}});Object.defineProperty(exports,"loadSessionDeck",{enumerable:true,get:function(){return pptx.loadSessionDeck}});Object.defineProperty(exports,"loadSlideThumbnail",{enumerable:true,get:function(){return pptx.loadSlideThumbnail}});Object.defineProperty(exports,"overlayInlineTextSnapshot",{enumerable:true,get:function(){return pptx.overlayInlineTextSnapshot}});Object.defineProperty(exports,"parsePresentationSessionId",{enumerable:true,get:function(){return pptx.parsePresentationSessionId}});Object.defineProperty(exports,"presentationBaseName",{enumerable:true,get:function(){return pptx.presentationBaseName}});Object.defineProperty(exports,"rememberSessionDeck",{enumerable:true,get:function(){return pptx.rememberSessionDeck}});Object.defineProperty(exports,"resolveExternalContentView",{enumerable:true,get:function(){return pptx.resolveExternalContentView}});Object.defineProperty(exports,"restoreSessionDeck",{enumerable:true,get:function(){return pptx.restoreSessionDeck}});Object.defineProperty(exports,"savedPresentationFileName",{enumerable:true,get:function(){return pptx.savedPresentationFileName}});Object.defineProperty(exports,"themeToCssVars",{enumerable:true,get:function(){return pptx.themeToCssVars}});Object.defineProperty(exports,"vermilionDarkTheme",{enumerable:true,get:function(){return pptx.vermilionDarkTheme}});Object.defineProperty(exports,"vermilionLightTheme",{enumerable:true,get:function(){return pptx.vermilionLightTheme}});Object.defineProperty(exports,"loadPresentation",{enumerable:true,get:function(){return dom.loadPresentation}});Object.defineProperty(exports,"revokeBlobUrls",{enumerable:true,get:function(){return dom.revokeBlobUrls}});Object.defineProperty(exports,"keyToLabel",{enumerable:true,get:function(){return i18n.keyToLabel}});Object.defineProperty(exports,"translationsEn",{enumerable:true,get:function(){return i18n.translationsEn}});exports.PptxViewer=ft;exports.applyStyleMap=export_applyStyleMap;exports.canInlineEditElement=to;exports.createCollaborationController=xt;exports.createCollaborationCursors=zt;exports.createCollaborationShell=Tg;exports.createDefaultRegistry=export_createDefaultRegistry;exports.createEl=export_createEl;exports.createElementRendererRegistry=export_createElementRendererRegistry;exports.createExternalContentBar=Wt;exports.createInitialViewerState=go;exports.createPptxViewer=Aa;exports.createRibbon=ao;exports.createSlidesPane=co;exports.createStore=xo;exports.createSvgEl=export_createSvgEl;exports.createViewerBuildingBlocks=zg;exports.disposePptxRenderStage=export_disposePptxRenderStage;exports.getViewerCss=wa;exports.openInlineEditor=$o;exports.renderSlideStage=export_renderSlideStage;exports.renderSlideThumbnail=Qr;exports.renderToCanvas=yt;