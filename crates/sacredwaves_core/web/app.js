(() => {
  "use strict";

  const STORAGE_KEY = "sacredwaves_workbench_v3";
  const USER_PRESETS_KEY = "sacredwaves_user_presets_v1";
  const MAX_UPLOAD_BYTES = 50 * 1024 * 1024;
  const ALLOWED_EXTS = new Set(["wav", "m4a", "flac", "aif", "aiff", "mp3"]);
  const PCT_PARAMS = new Set([
    "micro_drift_scale",
    "hit_punch",
    "tonal_mix",
    "dust_mix",
    "squeeze_amount",
    "fracture_steps",
    "transient_duck_tonal",
    "tonal_excite_dust",
    "duck_dust",
    "tonal_nonlinear",
    "transient_nonlinear",
    "dust_nonlinear",
    "sub_lock_unified",
    "missing_fundamental",
    "body_from_donor",
    "drift_from_donor",
    "transients_from_donor",
    "dust_from_donor",
  ]);
  const LAYER_SOLO_PRESETS = {
    "05_body_only": "tonal",
    "06_dust_only": "dust",
    "06b_hits_only": "transients",
  };

  function erbFromHz(hz) {
    return 21.4 * Math.log10(0.00437 * Math.max(0, hz) + 1);
  }
  function hzFromErb(erb) {
    return (Math.pow(10, Math.max(0, erb) / 21.4) - 1) / 0.00437;
  }
  const ERB_1KHZ = erbFromHz(1000);
  function erbDeltaToSemitonesAt1k(deltaErb) {
    const targetErb = ERB_1KHZ + deltaErb;
    if (targetErb > 0.2) {
      const hz = hzFromErb(targetErb);
      return 12 * Math.log2(Math.max(1e-6, hz) / 1000);
    }
    return deltaErb * 2.26;
  }
  function semitonesToErbDeltaAt1k(st) {
    const hz = 1000 * Math.pow(2, st / 12);
    return erbFromHz(hz) - ERB_1KHZ;
  }
  function cleanZero(n, eps = 1e-6) {
    return Math.abs(n) < eps ? 0 : n;
  }

  const state = {
    mode: "single",
    extremePhysics: false,
    pitchUnit: "st",
    monitorHpf: false,
    host: null,
    donor: null,
    cachedFiles: { host: null, donor: null },
    presets: [],
    chimeraRecipes: [],
    userPresets: [],
    defaults: null,
    chimeraDefaults: null,
    ranges: null,
    activePresetSlug: null,
    activeRecipeSlug: null,
    bypassed: { macros: false, nonlinear: false, psycho: false, chimera: false },
    solo: { tonal: false, transients: false, dust: false },
    mute: { tonal: false, transients: false, dust: false },
    locks: {
      pitch_shift_erb: true,
      time_stretch: true,
      sub_lock_unified: true,
      sub_clean_cutoff_hz: true,
    },
    lastMutateSeed: null,
    abMode: "wet",
    previewBlobUrl: null,
    dryPlayUrl: null,
    dryBufferUrl: null,
    dryBufferPromise: null,
    previewTimer: null,
    previewAbort: null,
    activePreviewReqId: 0,
    sculptedHistogram: [],
    sculptedRatios: null,
    sculptedProfile: null,
    waveformEnvelope: [],
    outputTelemetry: null,
    renderElapsedTimer: null,
    renderStartTimeMs: 0,
    canvasView: "spectrum",
    scaleMode: "peak",
    hoverIndex: null,
    undoStack: [],
    redoStack: [],
    lastTrackUndoTime: 0,
    lastTrackUndoParam: null,
    gestureUndoBaseLen: 0,
    gestureStartSnap: null,
    snapshots: { A: null, B: null },
    lastFailedAction: null,
    audioCtx: null,
    wetAudioBuffer: null,
    dryAudioBuffer: null,
    donorAudioBuffer: null,
    wetSource: null,
    drySource: null,
    rawSource: null,
    wetGainNode: null,
    dryGainNode: null,
    sumGainNode: null,
    hpfNodes: null,
    masterGainNode: null,
    isPlaying: false,
    playingRawSlot: null,
    playbackStartCtxTime: 0,
    playbackOffsetSec: 0,
    playheadRaf: null,
    gainNodeFallback: null,
  };

  const els = {
    modeSingle: document.getElementById("mode-single"),
    modeChimera: document.getElementById("mode-chimera"),
    extremeCheck: document.getElementById("extreme-physics"),
    extremeLabel: document.querySelector(".extreme-toggle"),
    shortcutsBtn: document.getElementById("shortcuts-btn"),
    shortcutsModal: document.getElementById("shortcuts-modal"),
    closeShortcutsBtn: document.getElementById("close-shortcuts-btn"),
    statusPill: document.getElementById("status-pill"),
    statusDot: document.getElementById("status-dot"),
    statusText: document.getElementById("status-text"),
    stickyPlayBtn: document.getElementById("sticky-play-btn"),
    stickyAbBtn: document.getElementById("sticky-ab-btn"),
    auditioningDryPill: document.getElementById("auditioning-dry-pill"),
    cancelPreviewBtn: document.getElementById("cancel-preview-btn"),

    onboardingBanner: document.getElementById("onboarding-banner"),
    loadDemoCta: document.getElementById("load-demo-cta"),
    dismissOnboardingBtn: document.getElementById("dismiss-onboarding-btn"),

    errorBanner: document.getElementById("error-banner"),
    errorMsg: document.getElementById("error-msg"),
    errorLoadDemoBtn: document.getElementById("error-load-demo-btn"),
    errorRetryBtn: document.getElementById("error-retry-btn"),
    errorDismissBtn: document.getElementById("error-dismiss-btn"),

    panelHost: document.getElementById("panel-host"),
    panelDonor: document.getElementById("panel-donor"),
    hostFixture: document.getElementById("host-fixture"),
    hostFftSize: document.getElementById("host-fft-size"),
    hostMaxSec: document.getElementById("host-max-sec"),
    hostLoadBtn: document.getElementById("host-load-btn"),
    hostDropZone: document.getElementById("host-drop-zone"),
    hostFile: document.getElementById("host-file"),
    hostQuickCorners: document.getElementById("host-quick-corners"),
    hostMeta: document.getElementById("host-meta"),
    hostReanalyzeFullBtn: document.getElementById("host-reanalyze-full-btn"),
    hostBadge: document.getElementById("host-badge"),
    hostLineage: document.getElementById("host-lineage"),
    playHostRawBtn: document.getElementById("play-host-raw-btn"),
    hostUndoBounceBtn: document.getElementById("host-undo-bounce-btn"),
    swapSlotsBtn: document.getElementById("swap-slots-btn"),

    donorFixture: document.getElementById("donor-fixture"),
    donorFftSize: document.getElementById("donor-fft-size"),
    donorMaxSec: document.getElementById("donor-max-sec"),
    donorLoadBtn: document.getElementById("donor-load-btn"),
    donorDropZone: document.getElementById("donor-drop-zone"),
    donorFile: document.getElementById("donor-file"),
    donorQuickCorners: document.getElementById("donor-quick-corners"),
    donorMeta: document.getElementById("donor-meta"),
    donorReanalyzeFullBtn: document.getElementById("donor-reanalyze-full-btn"),
    donorTelemetrySummary: document.getElementById("donor-telemetry-summary"),
    donorBadge: document.getElementById("donor-badge"),
    donorLineage: document.getElementById("donor-lineage"),
    playDonorRawBtn: document.getElementById("play-donor-raw-btn"),
    donorUndoBounceBtn: document.getElementById("donor-undo-bounce-btn"),
    enableChimeraSlotBtn: document.getElementById("enable-chimera-slot-btn"),
    enableChimeraPanelBtn: document.getElementById("enable-chimera-panel-btn"),
    chimeraSwapBtn: document.getElementById("chimera-swap-btn"),

    viewSpectrumBtn: document.getElementById("view-spectrum-btn"),
    viewDeltaBtn: document.getElementById("view-delta-btn"),
    viewWaveformBtn: document.getElementById("view-waveform-btn"),
    scalePeakBtn: document.getElementById("scale-peak-btn"),
    scaleSharedBtn: document.getElementById("scale-shared-btn"),
    legendSubLabel: document.getElementById("legend-sub-label"),
    canvas: document.getElementById("erb-canvas"),
    canvasHoverReadout: document.getElementById("canvas-hover-readout"),

    mTonal: document.getElementById("m-tonal"),
    mDust: document.getElementById("m-dust"),
    mTransient: document.getElementById("m-transient"),
    mCentroid: document.getElementById("m-centroid"),
    mSpread: document.getElementById("m-spread"),
    mDrift: document.getElementById("m-drift"),
    mRoughness: document.getElementById("m-roughness"),
    mSubLabel: document.getElementById("m-sub-label"),
    mSub: document.getElementById("m-sub"),
    mIdentityNull: document.getElementById("m-identity-null"),

    gsIn: document.getElementById("gs-in"),
    gsOut: document.getElementById("gs-out"),
    gsCrestLr: document.getElementById("gs-crest-lr"),
    gsDur: document.getElementById("gs-dur"),
    gsCeiling: document.getElementById("gs-ceiling"),

    transportPanel: document.getElementById("transport-panel"),
    transportEmptyHint: document.getElementById("transport-empty-hint"),
    renderPreviewBtn: document.getElementById("render-preview-btn"),
    playPauseBtn: document.getElementById("play-pause-btn"),
    abToggleBtn: document.getElementById("ab-toggle-btn"),
    rmsLevelMatch: document.getElementById("rms-level-match"),
    loopToggle: document.getElementById("loop-toggle"),
    autoPreview: document.getElementById("auto-preview"),
    monitorHpfBtn: document.getElementById("monitor-hpf-btn"),
    renderMs: document.getElementById("render-ms"),
    previewAudio: document.getElementById("preview-audio"),

    clearSmBtn: document.getElementById("clear-sm-btn"),
    stemBitDepth: document.getElementById("stem-bit-depth"),
    exportStemsBtn: document.getElementById("export-stems-btn"),
    bounceHostBtn: document.getElementById("bounce-host-btn"),
    bounceDonorBtn: document.getElementById("bounce-donor-btn"),
    resetAfterBounce: document.getElementById("reset-after-bounce"),
    undoBounceBtn: document.getElementById("undo-bounce-btn"),

    exportFilename: document.getElementById("export-filename"),
    export16Btn: document.getElementById("export-16-btn"),
    export24Btn: document.getElementById("export-24-btn"),
    export32Btn: document.getElementById("export-32-btn"),
    exportStatus: document.getElementById("export-status"),

    presetButtons: document.getElementById("preset-buttons"),
    presetSummary: document.getElementById("preset-summary"),
    recipeButtons: document.getElementById("recipe-buttons"),
    userPresetButtons: document.getElementById("user-preset-buttons"),
    saveUserPresetBtn: document.getElementById("save-user-preset-btn"),

    mutateBtn: document.getElementById("mutate-btn"),
    mutateSeedReadout: document.getElementById("mutate-seed-readout"),
    undoBtn: document.getElementById("undo-btn"),
    redoBtn: document.getElementById("redo-btn"),
    snapABtn: document.getElementById("snap-a-btn"),
    snapBBtn: document.getElementById("snap-b-btn"),
    copyCliBtn: document.getElementById("copy-cli-btn"),
    copyJsonPatchBtn: document.getElementById("copy-json-patch-btn"),
    exportPatchBtn: document.getElementById("export-patch-btn"),
    importPatchBtn: document.getElementById("import-patch-btn"),
    importPatchFile: document.getElementById("import-patch-file"),
    resetIdentityBtn: document.getElementById("reset-identity-btn"),

    pitchUnitToggle: document.getElementById("pitch-unit-toggle"),
    pitchUnitLabel: document.getElementById("pitch-unit-label"),
    subMonoFold: document.getElementById("sub-mono-fold"),
    preserveTransientCrest: document.getElementById("preserve-transient-crest"),
    chimeraPanel: document.getElementById("chimera-panel"),
    chimeraControlsBody: document.getElementById("chimera-controls-body"),
    chimeraStatePill: document.getElementById("chimera-state-pill"),
    chimeraAlignment: document.getElementById("chimera-alignment"),
    bypassCeiling: document.getElementById("bypass-ceiling"),
  };

  function setStatus(kind, text) {
    els.statusPill.classList.toggle("is-busy", kind === "busy");
    els.statusDot.className = "dot" + (kind === "busy" ? " busy" : kind === "err" ? " err" : "");
    els.statusText.textContent = text;
    if (els.cancelPreviewBtn) {
      els.cancelPreviewBtn.hidden = kind !== "busy" || !state.previewAbort;
    }
  }

  function showError(message, retryFn = null, options = {}) {
    state.lastFailedAction = typeof retryFn === "function" ? retryFn : null;
    els.errorMsg.textContent = message;
    els.errorRetryBtn.hidden = typeof retryFn !== "function";
    if (els.errorLoadDemoBtn) {
      els.errorLoadDemoBtn.hidden = !options.offerDemo;
    }
    els.errorBanner.hidden = false;
    // Keep #status-pill concise so screen readers don't hear double full-alert speech.
    setStatus("err", "Error — see banner");
  }

  function clearError() {
    els.errorBanner.hidden = true;
    if (els.errorLoadDemoBtn) els.errorLoadDemoBtn.hidden = true;
    state.lastFailedAction = null;
    if (els.statusDot.classList.contains("err")) {
      setStatus("ok", "Ready");
    }
  }

  function sliderRows() {
    return Array.from(document.querySelectorAll(".slider-row"));
  }

  function rangeKeyForParam(param) {
    if (param === "sub_lock_unified") return "sub_clean_strength";
    if (param === "clash_unified") return "dissonance_gravity";
    return param;
  }

  function formatValue(param, val) {
    const rawN = Number(val);
    const n = cleanZero(rawN);
    switch (param) {
      case "pitch_shift_erb": {
        const st = cleanZero(erbDeltaToSemitonesAt1k(n), 0.005);
        const erbSign = n > 0 ? "+" : "";
        const stSign = st > 0 ? "+" : "";
        if (state.pitchUnit === "st") {
          return `${stSign}${st.toFixed(2)} st (${erbSign}${n.toFixed(2)} ERB)`;
        }
        return `${erbSign}${n.toFixed(2)} ERB (~${stSign}${st.toFixed(1)} st)`;
      }
      case "dispersion_stretch":
        return `${n.toFixed(2)}x`;
      case "time_stretch":
        if (Math.abs(n - 1) < 0.005) return "1.00x";
        return n > 1 ? `${n.toFixed(2)}x slower` : `${n.toFixed(2)}x faster`;
      case "sub_clean_cutoff_hz":
        return `${Math.round(n)} Hz`;
      case "duck_release_ms":
        return `${Math.round(n)} ms`;
      case "squeeze_ratio":
        return `${n.toFixed(1)}:1`;
      case "output_gain_db": {
        const g = cleanZero(n, 0.05);
        const sign = g > 0 ? "+" : "";
        return `${sign}${g.toFixed(1)} dB`;
      }
      case "warmth_drive":
        return `${n.toFixed(2)}x Drive`;
      case "roughness_boost":
        return `${n.toFixed(2)}x Rough`;
      case "tone_body_tilt": {
        const t = cleanZero(n, 0.005);
        if (t === 0) return "0.00 Flat";
        return t > 0 ? `+${t.toFixed(2)} Air` : `${t.toFixed(2)} Warm`;
      }
      case "warmth_asymmetry": {
        const a = cleanZero(n, 0.005);
        if (a === 0) return "0.00 Balanced";
        return a > 0 ? `+${a.toFixed(2)} Tube` : `${a.toFixed(2)} Tape`;
      }
      case "clash_unified": {
        const c = cleanZero(n, 0.005);
        if (c === 0) return "0.00 Neutral";
        return c > 0 ? `+${c.toFixed(2)} Clash` : `${c.toFixed(2)} Smooth`;
      }
      default:
        if (PCT_PARAMS.has(param)) {
          return `${Math.round(n * 100)}%`;
        }
        return n.toFixed(2);
    }
  }

  function updateAuditioningDryIndicator(editingInDry = false) {
    if (!els.auditioningDryPill) return;
    const isDry = state.abMode === "dry" && Boolean(state.host);
    els.auditioningDryPill.hidden = !isDry;
    if (isDry) {
      els.auditioningDryPill.textContent = editingInDry
        ? "Auditioning Dry (switch to Wet to hear edits)"
        : "Auditioning Dry (Original)";
    }
  }

  function updateGatedSliderStates() {
    const squeezeEl = document.getElementById("s-squeeze_amount");
    const warmthEl = document.getElementById("s-warmth_drive");
    const fractureEl = document.getElementById("s-fracture_steps");
    const duckTonalEl = document.getElementById("s-transient_duck_tonal");
    const duckDustEl = document.getElementById("s-duck_dust");
    const subLockEl = document.getElementById("s-sub_lock_unified");

    const squeezeAmt = squeezeEl ? Number(squeezeEl.value) : 0;
    const warmthAmt = warmthEl ? Number(warmthEl.value) : 0;
    const fractureAmt = fractureEl ? Number(fractureEl.value) : 0;
    const duckAny = (duckTonalEl ? Number(duckTonalEl.value) : 0) > 0 || (duckDustEl ? Number(duckDustEl.value) : 0) > 0;
    const subAny = (subLockEl ? Number(subLockEl.value) : 0) > 0;
    const anyNonlinear = squeezeAmt > 0 || warmthAmt > 0 || fractureAmt > 0;

    const gated = {
      squeeze_ratio: squeezeAmt <= 0,
      warmth_asymmetry: warmthAmt <= 0,
      duck_release_ms: !duckAny,
      tonal_nonlinear: !anyNonlinear,
      transient_nonlinear: !anyNonlinear,
      dust_nonlinear: !anyNonlinear,
      sub_clean_cutoff_hz: !subAny && !els.subMonoFold?.checked,
    };

    for (const row of sliderRows()) {
      const p = row.dataset.param;
      row.classList.toggle("is-gated", Boolean(gated[p]));
    }
  }

  function updateSliderDisplay(row) {
    const param = row.dataset.param;
    const defVal = Number(row.dataset.default || "0");
    const input = row.querySelector('input[type="range"]');
    const readout = row.querySelector(".s-val");
    if (!input) return;

    const min = Number(input.min);
    const max = Number(input.max);
    const step = Number(input.step) || 0.01;
    const val = Number(input.value);
    const span = Math.max(1e-9, max - min);
    const ratio = Math.min(1, Math.max(0, (val - min) / span));
    const defRatio = Math.min(1, Math.max(0, (defVal - min) / span));
    const modified = Math.abs(val - defVal) > step * 0.15;

    row.classList.toggle("is-modified", modified);
    const formatted = formatValue(param, val);
    if (readout) {
      readout.textContent = formatted;
    }
    input.setAttribute("aria-valuetext", formatted);

    const tick = row.querySelector(".range-default-tick");
    if (tick) {
      tick.style.left = `calc(7.5px + (100% - 15px) * ${defRatio.toFixed(6)})`;
    }

    const loRatio = Math.min(ratio, defRatio);
    const hiRatio = Math.max(ratio, defRatio);
    if (modified) {
      const loStop = `calc(7.5px + (100% - 15px) * ${loRatio.toFixed(6)})`;
      const hiStop = `calc(7.5px + (100% - 15px) * ${hiRatio.toFixed(6)})`;
      input.style.background = `linear-gradient(to right, #54698a 0%, #54698a ${loStop}, #f59e0b ${loStop}, #f59e0b ${hiStop}, #54698a ${hiStop}, #54698a 100%)`;
    } else {
      input.style.background = "#54698a";
    }
  }

  function syncSliderChange(row, opts = {}) {
    const { triggerRender = true, persist = true, editingInDry = true } = opts;
    updateSliderDisplay(row);
    updateGatedSliderStates();
    if (row.dataset.param === "sub_clean_cutoff_hz" || row.dataset.param === "sub_lock_unified") {
      updateSubLegendLabel();
      updateSubTelemetryLabel();
      drawHistogram();
    }
    if (editingInDry && state.abMode === "dry") {
      updateAuditioningDryIndicator(true);
    }
    refreshPresetModifiedBadges();
    if (triggerRender) scheduleAutoPreview();
    if (persist) saveLocalState();
  }

  function updateAllSliderDisplays() {
    for (const row of sliderRows()) {
      updateSliderDisplay(row);
    }
    updateGatedSliderStates();
    updateSubLegendLabel();
    updateSubTelemetryLabel();
  }

  function updateSubLegendLabel() {
    const cutoffEl = document.getElementById("s-sub_clean_cutoff_hz");
    const hz = cutoffEl ? Math.round(Number(cutoffEl.value)) : 100;
    els.legendSubLabel.textContent = `<${hz} Hz Sub-Lock Zone`;
  }

  function updateSubTelemetryLabel() {
    if (!els.mSubLabel) return;
    const cutoffEl = document.getElementById("s-sub_clean_cutoff_hz");
    const hz = cutoffEl ? Math.round(Number(cutoffEl.value)) : 100;
    els.mSubLabel.textContent = `Sub-Bass (<${hz} Hz)`;
  }

  function enhanceSliders() {
    for (const row of sliderRows()) {
      const input = row.querySelector('input[type="range"]');
      if (!input || input.parentElement.classList.contains("range-wrap")) continue;
      const param = row.dataset.param;

      const wrap = document.createElement("div");
      wrap.className = "range-wrap";
      const tick = document.createElement("span");
      tick.className = "range-default-tick";
      tick.setAttribute("aria-hidden", "true");
      input.parentNode.insertBefore(wrap, input);
      wrap.appendChild(tick);
      wrap.appendChild(input);

      // Shift+Drag fine control (with preventDefault + setPointerCapture + step/10 precision)
      let shiftDragState = null;
      input.addEventListener("pointerdown", (ev) => {
        if (input.disabled) return;
        if (ev.shiftKey) {
          ev.preventDefault();
          try {
            input.setPointerCapture(ev.pointerId);
          } catch {
            // Ignore capture errors in synthetic test environments.
          }
          shiftDragState = {
            pointerId: ev.pointerId,
            startX: ev.clientX,
            startVal: Number(input.value),
            beforeSnap: JSON.stringify(collectRawState()),
          };
        }
      });

      input.addEventListener("pointermove", (ev) => {
        if (!shiftDragState) return;
        const min = Number(input.min);
        const max = Number(input.max);
        const fineStep = (Number(input.step) || 0.01) / 10;
        const width = Math.max(120, input.clientWidth);
        const delta = ((ev.clientX - shiftDragState.startX) / width) * (max - min) * 0.15;
        const snapped = Math.round((shiftDragState.startVal + delta) / fineStep) * fineStep;
        const clamped = Math.min(max, Math.max(min, snapped));
        input.value = String(Number(clamped.toFixed(6)));
        syncSliderChange(row, { triggerRender: false, persist: false, editingInDry: true });
      });

      const finishShiftDrag = () => {
        if (!shiftDragState) return;
        const prev = shiftDragState.beforeSnap;
        try {
          input.releasePointerCapture(shiftDragState.pointerId);
        } catch {
          // Ignore.
        }
        shiftDragState = null;
        if (prev && prev !== JSON.stringify(collectRawState())) {
          pushUndoSnapshot(prev);
        }
        syncSliderChange(row, { triggerRender: true, persist: true, editingInDry: true });
      };
      input.addEventListener("pointerup", finishShiftDrag);
      input.addEventListener("pointercancel", finishShiftDrag);

      // Keyboard Arrow/Page/Home/End undo gesture + unmodified single-slider R reset
      let kbSnapBefore = null;
      let kbUndoTimer = null;
      const flushKbUndo = () => {
        if (kbUndoTimer) {
          clearTimeout(kbUndoTimer);
          kbUndoTimer = null;
        }
        if (kbSnapBefore) {
          if (kbSnapBefore !== JSON.stringify(collectRawState())) {
            pushUndoSnapshot(kbSnapBefore);
          }
          kbSnapBefore = null;
        }
      };

      input.addEventListener("focus", () => {
        kbSnapBefore = JSON.stringify(collectRawState());
      });
      input.addEventListener("blur", flushKbUndo);

      input.addEventListener("keydown", (ev) => {
        if ((ev.key === "r" || ev.key === "R") && !ev.shiftKey && !ev.metaKey && !ev.ctrlKey && !ev.altKey) {
          ev.preventDefault();
          ev.stopPropagation();
          const defStr = row.dataset.default || "0";
          const before = JSON.stringify(collectRawState());
          input.value = defStr;
          const after = JSON.stringify(collectRawState());
          if (before !== after) {
            pushUndoSnapshot(before);
          }
          kbSnapBefore = after;
          syncSliderChange(row, { triggerRender: true, persist: true, editingInDry: true });
          const labelTxt = row.querySelector("label")?.textContent?.trim() || param;
          setStatus("ok", `Reset ${labelTxt}`);
          return;
        }

        if (["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End", "PageUp", "PageDown"].includes(ev.key)) {
          if (!kbSnapBefore) {
            kbSnapBefore = JSON.stringify(collectRawState());
          }
          if (ev.shiftKey) {
            ev.preventDefault();
            const step = (Number(input.step) || 0.01) * 10;
            const dir = ev.key === "ArrowRight" || ev.key === "ArrowUp" || ev.key === "PageUp" ? 1 : -1;
            const min = Number(input.min);
            const max = Number(input.max);
            const next = ev.key === "Home" ? min : ev.key === "End" ? max : Math.min(max, Math.max(min, Number(input.value) + dir * step));
            input.value = String(Number(next.toFixed(6)));
            syncSliderChange(row, { triggerRender: true, persist: true, editingInDry: true });
          }
          clearTimeout(kbUndoTimer);
          kbUndoTimer = setTimeout(flushKbUndo, 550);
        }
      });

      // Double-click bound ONLY on .range-wrap (never .slider-row, avoiding .s-val-input / .s-help)
      wrap.addEventListener("dblclick", (ev) => {
        if (input.disabled) return;
        ev.preventDefault();
        ev.stopPropagation();
        const defStr = row.dataset.default || "0";
        const isSameRecentGesture =
          state.lastTrackUndoParam === param &&
          Date.now() - state.lastTrackUndoTime < 500 &&
          state.gestureStartSnap !== null;

        if (isSameRecentGesture) {
          state.undoStack.length = Math.min(state.undoStack.length, state.gestureUndoBaseLen);
          input.value = defStr;
          const after = JSON.stringify(collectRawState());
          if (state.gestureStartSnap !== after) {
            pushUndoSnapshot(state.gestureStartSnap);
          } else {
            updateHistoryButtons();
          }
          state.gestureStartSnap = null;
        } else {
          const before = JSON.stringify(collectRawState());
          input.value = defStr;
          const after = JSON.stringify(collectRawState());
          if (before !== after) {
            pushUndoSnapshot(before);
          }
        }
        syncSliderChange(row, { triggerRender: true, persist: true, editingInDry: true });
      });

      const readout = row.querySelector(".s-val");
      if (readout) {
        readout.addEventListener("click", () => startInlineEdit(row, input, readout));
      }
    }
  }

  function startInlineEdit(row, input, readout) {
    if (input.disabled) return;
    const param = row.dataset.param;
    const isPct = PCT_PARAMS.has(param);
    const isPitchSt = param === "pitch_shift_erb" && state.pitchUnit === "st";
    const min = Number(input.min);
    const max = Number(input.max);

    const wrap = document.createElement("span");
    wrap.className = "s-val-edit-wrap";

    const editor = document.createElement("input");
    editor.type = "number";
    editor.className = "s-val-input";
    editor.step = "any";
    const labelTxt = row.querySelector("label")?.textContent?.trim() || param;
    editor.setAttribute("aria-label", `Numeric value for ${labelTxt}`);

    let unitSuffix = "";
    if (isPct) {
      editor.min = String(Number((min * 100).toFixed(4)));
      editor.max = String(Number((max * 100).toFixed(4)));
      editor.value = String(Number((Number(input.value) * 100).toFixed(2)));
      unitSuffix = "%";
    } else if (isPitchSt) {
      const minSt = erbDeltaToSemitonesAt1k(min);
      const maxSt = erbDeltaToSemitonesAt1k(max);
      editor.min = String(Number(minSt.toFixed(2)));
      editor.max = String(Number(maxSt.toFixed(2)));
      editor.value = String(Number(erbDeltaToSemitonesAt1k(Number(input.value)).toFixed(2)));
      unitSuffix = "st";
    } else {
      editor.min = input.min;
      editor.max = input.max;
      editor.value = String(Number(Number(input.value).toFixed(4)));
      if (param === "sub_clean_cutoff_hz") unitSuffix = "Hz";
      else if (param === "duck_release_ms") unitSuffix = "ms";
      else if (param === "output_gain_db") unitSuffix = "dB";
      else if (param === "pitch_shift_erb") unitSuffix = "ERB";
    }

    wrap.appendChild(editor);
    if (unitSuffix) {
      const unitEl = document.createElement("span");
      unitEl.className = "s-val-unit";
      unitEl.textContent = unitSuffix;
      wrap.appendChild(unitEl);
    }

    wrap.addEventListener("dblclick", (ev) => ev.stopPropagation());

    readout.replaceWith(wrap);
    editor.focus();
    editor.select();

    const finish = (commit, restoreFocus = false) => {
      if (!wrap.isConnected) return;
      if (commit) {
        const parsed = Number(editor.value);
        if (Number.isFinite(parsed)) {
          let rawVal = parsed;
          if (isPct) rawVal = parsed / 100;
          else if (isPitchSt) rawVal = semitonesToErbDeltaAt1k(parsed);

          const clamped = Math.min(max, Math.max(min, rawVal));
          const wasClamped = Math.abs(clamped - rawVal) > 1e-4;
          const before = JSON.stringify(collectRawState());
          input.value = String(Number(clamped.toFixed(6)));
          const after = JSON.stringify(collectRawState());
          if (before !== after) {
            pushUndoSnapshot(before);
          }
          syncSliderChange(row, { triggerRender: true, persist: true, editingInDry: true });
          if (wasClamped && !state.extremePhysics) {
            const extSpec = state.ranges?.extreme?.[rangeKeyForParam(param)];
            const extHint = extSpec
              ? ` (enable Extreme Physics for up to ${extSpec[1]})`
              : " (enable Extreme Physics for extended limits)";
            setStatus("ok", `Clamped ${labelTxt} to ${formatValue(param, clamped)}${extHint}`);
          }
        }
      }
      wrap.replaceWith(readout);
      updateSliderDisplay(row);
      if (restoreFocus) {
        readout.focus();
      }
    };

    editor.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") {
        ev.preventDefault();
        ev.stopPropagation();
        finish(true, true);
      } else if (ev.key === "Escape") {
        ev.preventDefault();
        ev.stopPropagation();
        finish(false, true);
      }
    });
    editor.addEventListener("blur", () => finish(true, false));
  }

  function applySliderRanges(extreme) {
    if (!state.ranges) return;
    const specMap = extreme ? state.ranges.extreme : state.ranges.normal;
    if (!specMap) return;

    for (const row of sliderRows()) {
      const param = row.dataset.param;
      const spec = specMap[rangeKeyForParam(param)];
      if (!spec) continue;
      const input = row.querySelector('input[type="range"]');
      if (!input) continue;
      input.min = String(spec[0]);
      input.max = String(spec[1]);
      // Keep pitch_shift_erb at fine 0.01 ERB step for accurate musical tuning.
      input.step = param === "pitch_shift_erb" ? "0.01" : String(spec[2]);
      const cur = Number(input.value);
      if (cur < spec[0]) input.value = String(spec[0]);
      if (cur > spec[1]) input.value = String(spec[1]);
      updateSliderDisplay(row);
    }
  }

  function setExtremePhysics(enabled) {
    state.extremePhysics = Boolean(enabled);
    els.extremeCheck.checked = state.extremePhysics;
    els.extremeLabel.classList.toggle("is-extreme", state.extremePhysics);
    applySliderRanges(state.extremePhysics);
  }

  function setMode(mode) {
    state.mode = mode === "chimera" ? "chimera" : "single";
    const isChimera = state.mode === "chimera";

    els.modeSingle.classList.toggle("active", !isChimera);
    els.modeSingle.setAttribute("aria-pressed", String(!isChimera));
    els.modeChimera.classList.toggle("active", isChimera);
    els.modeChimera.setAttribute("aria-pressed", String(isChimera));

    els.panelDonor.classList.toggle("is-collapsed", !isChimera);
    els.enableChimeraSlotBtn.hidden = isChimera;
    els.enableChimeraPanelBtn.hidden = isChimera;

    els.chimeraPanel.classList.toggle("is-active", isChimera);
    els.chimeraPanel.classList.toggle("is-inactive", !isChimera);
    els.chimeraStatePill.textContent = isChimera ? "Active (Host + Donor)" : "Standby (Single Mode)";

    if (els.chimeraControlsBody) {
      els.chimeraControlsBody.inert = !isChimera;
    }
    els.chimeraAlignment.disabled = !isChimera;
    const chimeraBypassBtn = els.chimeraPanel.querySelector(".chamber-bypass");
    const chimeraResetBtn = els.chimeraPanel.querySelector(".chamber-reset");
    const chimeraMutateBtn = els.chimeraPanel.querySelector(".chamber-mutate");
    if (chimeraBypassBtn) chimeraBypassBtn.disabled = !isChimera;
    if (chimeraResetBtn) chimeraResetBtn.disabled = !isChimera;
    if (chimeraMutateBtn) chimeraMutateBtn.disabled = !isChimera;
    if (els.chimeraSwapBtn) els.chimeraSwapBtn.disabled = !isChimera || !(state.host || state.donor);

    for (const row of sliderRows()) {
      if (row.dataset.group === "chimera") {
        const input = row.querySelector('input[type="range"]');
        const readout = row.querySelector(".s-val");
        const lockPin = row.querySelector(".lock-pin");
        if (input) input.disabled = !isChimera;
        if (readout) readout.disabled = !isChimera;
        if (lockPin) lockPin.disabled = !isChimera;
      }
    }

    updateActionButtonsState();
    drawHistogram();
    saveLocalState();
  }

  function applyChamberBypassUi(chamber, bypassed) {
    state.bypassed[chamber] = Boolean(bypassed);
    const btn = document.querySelector(`.chamber-bypass[data-chamber="${chamber}"]`);
    if (btn) {
      btn.setAttribute("aria-pressed", String(state.bypassed[chamber]));
      btn.textContent = state.bypassed[chamber] ? "Bypassed" : "Bypass";
      btn.closest(".chamber-panel")?.classList.toggle("is-bypassed", state.bypassed[chamber]);
    }
  }

  function applyAllBypassUi(map) {
    for (const ch of ["macros", "nonlinear", "psycho", "chimera"]) {
      applyChamberBypassUi(ch, Boolean(map && map[ch]));
    }
  }

  function syncStemDepthWithCeiling() {
    if (!els.stemBitDepth) return;
    if (els.bypassCeiling.checked) {
      els.stemBitDepth.value = "32";
    }
  }

  function applySculptParams(params, opts = {}) {
    if (!params) return;
    const { stickyExtreme = false } = opts;
    const nextExtreme = stickyExtreme
      ? state.extremePhysics || Boolean(params.extreme_physics)
      : Boolean(params.extreme_physics);
    setExtremePhysics(nextExtreme);

    const macros = params.macros || {};
    const nonlinear = params.nonlinear || {};
    const psycho = params.psycho || {};

    const subUnified = Math.max(macros.sub_lock ?? 0, psycho.sub_clean_strength ?? 0);
    const clashUnified =
      typeof psycho.dissonance_gravity === "number" &&
      (psycho.dissonance_gravity !== 0 || (macros.blend_clash ?? 0) === 0)
        ? psycho.dissonance_gravity
        : macros.blend_clash ?? 0;

    els.bypassCeiling.checked = Boolean(params.bypass_ceiling);
    syncStemDepthWithCeiling();

    if (els.preserveTransientCrest) {
      els.preserveTransientCrest.checked = Boolean(nonlinear.preserve_transient_crest);
    }
    if (els.subMonoFold) {
      els.subMonoFold.checked = Boolean(psycho.sub_mono_fold);
    }

    for (const row of sliderRows()) {
      const group = row.dataset.group;
      const param = row.dataset.param;
      if (group === "chimera") continue;
      const input = row.querySelector('input[type="range"]');
      if (!input) continue;

      let val = null;
      if (param === "sub_lock_unified") {
        val = subUnified;
      } else if (param === "clash_unified") {
        val = clashUnified;
      } else if (param === "output_gain_db") {
        val = typeof params.output_gain_db === "number" ? params.output_gain_db : 0;
      } else if (group === "macros" && typeof macros[param] === "number") {
        val = macros[param];
      } else if (group === "nonlinear" && typeof nonlinear[param] === "number") {
        val = nonlinear[param];
      } else if (group === "psycho" && typeof psycho[param] === "number") {
        val = psycho[param];
      }

      if (val !== null) {
        const min = Number(input.min);
        const max = Number(input.max);
        input.value = String(Math.min(max, Math.max(min, val)));
      }
    }
    updateAllSliderDisplays();
    refreshPresetModifiedBadges();
  }

  function applyChimeraParams(chimera) {
    if (!chimera) return;
    els.chimeraAlignment.value = chimera.alignment || "loop";
    for (const row of sliderRows()) {
      if (row.dataset.group !== "chimera") continue;
      const param = row.dataset.param;
      const input = row.querySelector('input[type="range"]');
      if (!input || typeof chimera[param] !== "number") continue;
      input.value = String(chimera[param]);
    }
    updateAllSliderDisplays();
    refreshPresetModifiedBadges();
  }

  function resetChimeraDefaults() {
    els.chimeraAlignment.value = "loop";
    for (const row of sliderRows()) {
      if (row.dataset.group !== "chimera") continue;
      const input = row.querySelector('input[type="range"]');
      if (!input) continue;
      input.value = row.dataset.default || "0";
    }
    updateAllSliderDisplays();
  }

  function collectRawState() {
    const params = {
      extreme_physics: state.extremePhysics,
      output_gain_db: 0,
      bypass_ceiling: els.bypassCeiling.checked,
      macros: {
        sub_lock: 0,
        blend_clash: 0,
      },
      nonlinear: {
        preserve_transient_crest: Boolean(els.preserveTransientCrest?.checked),
      },
      psycho: {
        sub_mono_fold: Boolean(els.subMonoFold?.checked),
      },
    };
    const chimera = {
      alignment: els.chimeraAlignment.value || "loop",
      extreme_physics: state.extremePhysics,
    };

    for (const row of sliderRows()) {
      const group = row.dataset.group;
      const param = row.dataset.param;
      const input = row.querySelector('input[type="range"]');
      if (!input) continue;
      const val = Number(input.value);

      if (group === "chimera") {
        chimera[param] = val;
      } else if (param === "output_gain_db") {
        params.output_gain_db = val;
      } else if (param === "sub_lock_unified") {
        params.macros.sub_lock = val;
        params.psycho.sub_clean_strength = val;
      } else if (param === "clash_unified") {
        params.psycho.dissonance_gravity = val;
        params.macros.blend_clash = 0;
      } else if (params[group]) {
        params[group][param] = val;
      }
    }

    return {
      params,
      chimera,
      bypassed: { ...state.bypassed },
      solo: { ...state.solo },
      mute: { ...state.mute },
    };
  }

  function collectEffectiveState() {
    const raw = collectRawState();
    const def = state.defaults || {};
    const cDef = state.chimeraDefaults || {
      alignment: "loop",
      body_from_donor: 0,
      drift_from_donor: 0,
      transients_from_donor: 0,
      dust_from_donor: 0,
      extreme_physics: state.extremePhysics,
    };

    const params = {
      extreme_physics: state.extremePhysics,
      output_gain_db: raw.params.output_gain_db,
      bypass_ceiling: raw.params.bypass_ceiling,
      macros: state.bypassed.macros && def.macros ? { ...def.macros } : { ...raw.params.macros },
      nonlinear:
        state.bypassed.nonlinear && def.nonlinear ? { ...def.nonlinear } : { ...raw.params.nonlinear },
      psycho: state.bypassed.psycho && def.psycho ? { ...def.psycho } : { ...raw.params.psycho },
    };

    // Keep cross-phase Sub-Bass Lock active across Stages 2-4 even when Stage 3 is bypassed.
    params.macros.sub_lock = raw.params.macros.sub_lock;
    params.psycho.sub_clean_strength = raw.params.psycho.sub_clean_strength;
    params.psycho.sub_clean_cutoff_hz = raw.params.psycho.sub_clean_cutoff_hz;
    params.psycho.sub_mono_fold = raw.params.psycho.sub_mono_fold;

    if (state.bypassed.psycho) {
      params.psycho.dissonance_gravity = 0;
      params.psycho.roughness_boost = 0;
      params.psycho.missing_fundamental = 0;
      params.macros.blend_clash = 0;
    } else if (state.bypassed.macros) {
      params.macros.blend_clash = 0;
    }

    const chimera = state.bypassed.chimera ? { ...cDef } : { ...raw.chimera };
    return { params, chimera };
  }

  function currentLayerMask() {
    const anySolo = state.solo.tonal || state.solo.transients || state.solo.dust;
    return {
      tonal: anySolo ? state.solo.tonal && !state.mute.tonal : !state.mute.tonal,
      transients: anySolo ? state.solo.transients && !state.mute.transients : !state.mute.transients,
      dust: anySolo ? state.solo.dust && !state.mute.dust : !state.mute.dust,
    };
  }

  function collectPayload(extra = {}) {
    const effective = collectEffectiveState();
    return Object.assign(
      {
        mode: state.mode,
        host_id: state.host ? state.host.id : "host",
        donor_id: state.donor ? state.donor.id : "donor",
        preset: state.activePresetSlug || state.activeRecipeSlug || null,
        params: effective.params,
        chimera: state.mode === "chimera" ? effective.chimera : null,
        bypassed: { ...state.bypassed },
        solo_tonal: state.solo.tonal,
        solo_transients: state.solo.transients,
        solo_dust: state.solo.dust,
        mute_tonal: state.mute.tonal,
        mute_transients: state.mute.transients,
        mute_dust: state.mute.dust,
      },
      extra
    );
  }

  function paramsDiffer(a, b, opts = {}) {
    const { ignoreLayerMix = false } = opts;
    if (!a || !b) return false;
    if (Boolean(a.extreme_physics) !== Boolean(b.extreme_physics)) return true;
    if (Math.abs((a.output_gain_db ?? 0) - (b.output_gain_db ?? 0)) > 0.05) return true;
    if (Boolean(a.bypass_ceiling) !== Boolean(b.bypass_ceiling)) return true;

    const subA = Math.max(a.macros?.sub_lock ?? 0, a.psycho?.sub_clean_strength ?? 0);
    const subB = Math.max(b.macros?.sub_lock ?? 0, b.psycho?.sub_clean_strength ?? 0);
    if (Math.abs(subA - subB) > 0.015) return true;

    const clashA = (a.macros?.blend_clash ?? 0) + (a.psycho?.dissonance_gravity ?? 0);
    const clashB = (b.macros?.blend_clash ?? 0) + (b.psycho?.dissonance_gravity ?? 0);
    if (Math.abs(clashA - clashB) > 0.015) return true;

    if (Boolean(a.nonlinear?.preserve_transient_crest) !== Boolean(b.nonlinear?.preserve_transient_crest)) {
      return true;
    }
    if (Boolean(a.psycho?.sub_mono_fold) !== Boolean(b.psycho?.sub_mono_fold)) {
      return true;
    }

    for (const grp of ["macros", "nonlinear", "psycho"]) {
      const ga = a[grp] || {};
      const gb = b[grp] || {};
      for (const k of Object.keys(gb)) {
        if (["sub_lock", "sub_clean_strength", "blend_clash", "dissonance_gravity", "preserve_transient_crest", "sub_mono_fold"].includes(k)) {
          continue;
        }
        if (ignoreLayerMix && grp === "macros" && ["tonal_mix", "hit_punch", "dust_mix"].includes(k)) {
          continue;
        }
        if (Math.abs((ga[k] ?? 0) - (gb[k] ?? 0)) > 0.02) return true;
      }
    }
    return false;
  }

  function chimeraDiffers(a, b) {
    if (!a || !b) return false;
    if ((a.alignment || "loop") !== (b.alignment || "loop")) return true;
    for (const k of ["body_from_donor", "drift_from_donor", "transients_from_donor", "dust_from_donor"]) {
      if (Math.abs((a[k] ?? 0) - (b[k] ?? 0)) > 0.02) return true;
    }
    return false;
  }

  function refreshPresetModifiedBadges() {
    const raw = collectRawState();
    let activeDesc = null;

    for (const btn of els.presetButtons.querySelectorAll(".preset-btn")) {
      const slug = btn.dataset.slug;
      const baseName = btn.dataset.baseName || btn.textContent;
      const isActive = slug === state.activePresetSlug;
      btn.setAttribute("aria-pressed", String(isActive));
      if (isActive) {
        const preset = state.presets.find((p) => p.slug === slug);
        const soloLayer = LAYER_SOLO_PRESETS[slug];
        let mod = false;
        if (preset) {
          if (soloLayer) {
            const soloMatches =
              state.solo[soloLayer] === true &&
              Object.keys(state.solo).every((k) => k === soloLayer || !state.solo[k]) &&
              !state.mute.tonal &&
              !state.mute.transients &&
              !state.mute.dust;
            mod =
              !soloMatches ||
              paramsDiffer(raw.params, preset.params, { ignoreLayerMix: true }) ||
              state.bypassed.macros ||
              state.bypassed.nonlinear ||
              state.bypassed.psycho;
          } else {
            mod =
              paramsDiffer(raw.params, preset.params) ||
              state.bypassed.macros ||
              state.bypassed.nonlinear ||
              state.bypassed.psycho;
          }
        }
        btn.classList.add("active");
        btn.textContent = mod ? `${baseName} (modified)` : baseName;
        if (preset) activeDesc = `${preset.name}: ${preset.description}`;
      } else {
        btn.classList.remove("active");
        btn.textContent = baseName;
      }
    }

    for (const btn of els.recipeButtons.querySelectorAll(".preset-btn")) {
      const slug = btn.dataset.slug;
      const baseName = btn.dataset.baseName || btn.textContent;
      const isActive = slug === state.activeRecipeSlug;
      btn.setAttribute("aria-pressed", String(isActive));
      const labelSpan = btn.querySelector(".recipe-name-txt");
      if (isActive) {
        const recipe = state.chimeraRecipes.find((r) => r.slug === slug);
        const mod = recipe
          ? paramsDiffer(raw.params, recipe.params) || chimeraDiffers(raw.chimera, recipe.chimera) || state.bypassed.chimera
          : false;
        btn.classList.add("active");
        if (labelSpan) labelSpan.textContent = mod ? `${baseName} (modified)` : baseName;
        if (recipe && !activeDesc) activeDesc = `${recipe.name}: ${recipe.description}`;
      } else {
        btn.classList.remove("active");
        if (labelSpan) labelSpan.textContent = baseName;
      }
    }

    if (els.presetSummary) {
      if (activeDesc) {
        els.presetSummary.textContent = activeDesc;
        els.presetSummary.hidden = false;
      } else {
        els.presetSummary.hidden = true;
      }
    }
  }

  function pushUndoSnapshot(explicitJson = null) {
    const snap = explicitJson || JSON.stringify(collectRawState());
    if (state.undoStack.length > 0 && state.undoStack[state.undoStack.length - 1] === snap) {
      return;
    }
    state.undoStack.push(snap);
    if (state.undoStack.length > 40) state.undoStack.shift();
    state.redoStack.length = 0;
    updateHistoryButtons();
  }

  function updateHistoryButtons() {
    els.undoBtn.disabled = state.undoStack.length === 0;
    els.redoBtn.disabled = state.redoStack.length === 0;
  }

  function restoreFullSnapshotObj(obj) {
    if (!obj) return;
    if (obj.params) applySculptParams(obj.params);
    if (obj.chimera) applyChimeraParams(obj.chimera);
    if (obj.bypassed) applyAllBypassUi(obj.bypassed);
    if (obj.solo) state.solo = { ...obj.solo };
    if (obj.mute) state.mute = { ...obj.mute };
    updateSoloMuteUi();
    updateAllSliderDisplays();
    refreshPresetModifiedBadges();
  }

  function undoParamEdit() {
    if (state.undoStack.length === 0) return;
    state.redoStack.push(JSON.stringify(collectRawState()));
    const prev = JSON.parse(state.undoStack.pop());
    restoreFullSnapshotObj(prev);
    updateHistoryButtons();
    scheduleAutoPreview();
    saveLocalState();
    setStatus("ok", "Undid parameter edit");
  }

  function redoParamEdit() {
    if (state.redoStack.length === 0) return;
    state.undoStack.push(JSON.stringify(collectRawState()));
    const next = JSON.parse(state.redoStack.pop());
    restoreFullSnapshotObj(next);
    updateHistoryButtons();
    scheduleAutoPreview();
    saveLocalState();
    setStatus("ok", "Redid parameter edit");
  }

  function computeSubRatioFromHist(hist) {
    if (!Array.isArray(hist) || hist.length === 0) return null;
    const cutoffEl = document.getElementById("s-sub_clean_cutoff_hz");
    const cutoffHz = cutoffEl ? Number(cutoffEl.value) : 100;
    const hzArr = state.host?.band_center_hz;
    let total = 0;
    let sub = 0;
    for (let i = 0; i < hist.length; i++) {
      const e = Math.max(0, Number(hist[i]) || 0);
      total += e;
      const hz = Array.isArray(hzArr) && typeof hzArr[i] === "number"
        ? hzArr[i]
        : hzFromErb(erbFromHz(20) + (i / Math.max(1, hist.length - 1)) * (erbFromHz(22050) - erbFromHz(20)));
      if (hz < cutoffHz) sub += e;
    }
    return total > 1e-18 ? sub / total : 0;
  }

  function renderTelemetry(slotData) {
    if (!slotData || !slotData.profile) return;
    const p = slotData.profile;
    const r = state.sculptedRatios;
    const sp = state.sculptedProfile;

    const tonalPct = `${(p.tonal_energy_ratio * 100).toFixed(1)}%`;
    const transPct = `${((p.transient_energy_ratio ?? 0) * 100).toFixed(1)}%`;
    const transBase = `${p.transient_density_hz.toFixed(2)} hits/s · ${transPct}`;
    const dustPct = `${(p.dust_energy_ratio * 100).toFixed(1)}%`;
    const roughBase = p.roughness_index.toFixed(4);
    const centroidHz = hzFromErb(p.mean_erb_centroid);
    const centroidBase = `~${Math.round(centroidHz)} Hz (${p.mean_erb_centroid.toFixed(2)} ERB)`;
    const spreadBase = `${p.spectral_spread_erb.toFixed(2)} ERB`;
    const driftBase = `${p.drift_volatility.toFixed(4)} ERB`;
    const inSubDynamic = computeSubRatioFromHist(p.band_energy_histogram) ?? p.sub_bass_ratio;
    const subBase = `${(inSubDynamic * 100).toFixed(1)}%`;

    if (r) {
      els.mTonal.textContent = `${tonalPct} → ${(r[0] * 100).toFixed(1)}%`;
      const outDens = sp ? sp.transientDensityHz : p.transient_density_hz;
      els.mTransient.textContent = `${outDens.toFixed(2)} hits/s · ${transPct} → ${(r[1] * 100).toFixed(1)}%`;
      els.mDust.textContent = `${dustPct} → ${(r[2] * 100).toFixed(1)}%`;
      els.mRoughness.textContent = `${roughBase} → ${r[3].toFixed(4)}`;
    } else {
      els.mTonal.textContent = tonalPct;
      els.mTransient.textContent = transBase;
      els.mDust.textContent = dustPct;
      els.mRoughness.textContent = roughBase;
    }

    if (sp) {
      const outCentroidHz = hzFromErb(sp.centroidErb);
      els.mCentroid.textContent = `${Math.round(centroidHz)}→${Math.round(outCentroidHz)} Hz (${sp.centroidErb.toFixed(2)} ERB)`;
      els.mSpread.textContent = `${p.spectral_spread_erb.toFixed(2)} → ${sp.spreadErb.toFixed(2)} ERB`;
      els.mDrift.textContent = `${p.drift_volatility.toFixed(4)} → ${sp.driftVolatility.toFixed(4)} ERB`;
    } else {
      els.mCentroid.textContent = centroidBase;
      els.mSpread.textContent = spreadBase;
      els.mDrift.textContent = driftBase;
    }

    const outSub = computeSubRatioFromHist(state.sculptedHistogram);
    if (outSub !== null && state.sculptedHistogram.length > 0) {
      els.mSub.textContent = `${subBase} → ${(outSub * 100).toFixed(1)}%`;
    } else {
      els.mSub.textContent = subBase;
    }

    if (els.mIdentityNull) {
      const nullDb = typeof slotData.identity_null_db === "number"
        ? `${slotData.identity_null_db.toFixed(1)} dB`
        : "<-50 dB";
      const sigPartials = typeof slotData.significant_partial_count === "number"
        ? `${slotData.significant_partial_count} sig / ${slotData.tonal_tracks}`
        : `${slotData.tonal_tracks} tracks`;
      els.mIdentityNull.textContent = `${nullDb} · ${sigPartials}`;
    }
  }

  function updateGainStagingStrip(pending = false) {
    if (state.host) {
      els.gsIn.textContent = `${state.host.peak_dbfs.toFixed(1)} / ${state.host.rms_dbfs.toFixed(1)} dBFS`;
    } else {
      els.gsIn.textContent = "-- / -- dBFS";
    }

    if (pending) {
      els.gsCeiling.textContent = "Rendering...";
      els.gsCeiling.className = "gs-badge is-pending";
      return;
    }

    if (state.outputTelemetry) {
      const o = state.outputTelemetry;
      els.gsOut.textContent = `${o.peakDbfs.toFixed(1)} / ${o.rmsDbfs.toFixed(1)} dBFS`;
      els.gsDur.textContent = `${o.durationSec.toFixed(2)} s`;

      if (els.gsCrestLr) {
        const crestTxt = typeof o.crestDb === "number" && Number.isFinite(o.crestDb)
          ? `${o.crestDb.toFixed(1)} dB`
          : `${Math.max(0, o.peakDbfs - o.rmsDbfs).toFixed(1)} dB`;
        const lrTxt = o.channelPeaks && o.channelPeaks.length >= 2
          ? `L ${o.channelPeaks[0]} / R ${o.channelPeaks[1]}`
          : o.channelPeaks && o.channelPeaks.length === 1
          ? `Mono ${o.channelPeaks[0]}`
          : `${o.peakDbfs.toFixed(1)} dBFS`;
        els.gsCrestLr.textContent = `${crestTxt} · ${lrTxt}`;
      }

      if (els.bypassCeiling.checked) {
        if (o.peakDbfs > 0.0 || o.over0dbfsSamples > 0) {
          const overs = o.over0dbfsSamples || o.ceilingSamples || 0;
          els.gsCeiling.textContent = `OVER 0 dBFS (+${Math.max(0, o.peakDbfs).toFixed(1)} dB · ${overs} overs — use 32-bit Float)`;
          els.gsCeiling.className = "gs-badge is-clipping";
        } else {
          els.gsCeiling.textContent = "Bypassed (32-bit Float · Clean <0 dBFS)";
          els.gsCeiling.className = "gs-badge";
        }
      } else {
        const limCount = o.limitedSamples || o.ceilingSamples || 0;
        if (limCount > 0) {
          const prePeak = typeof o.preCeilingPeakDbfs === "number" ? o.preCeilingPeakDbfs : o.peakDbfs;
          const grDb = Math.max(0, prePeak - o.peakDbfs);
          els.gsCeiling.textContent = `Soft-Limited (${limCount} peaks · -${grDb.toFixed(1)} dB GR)`;
          els.gsCeiling.className = "gs-badge is-limiting";
        } else {
          els.gsCeiling.textContent = "Clean Headroom";
          els.gsCeiling.className = "gs-badge";
        }
      }
    } else {
      els.gsOut.textContent = "-- / -- dBFS";
      if (els.gsCrestLr) els.gsCrestLr.textContent = "-- dB · --";
      els.gsDur.textContent = "--";
      els.gsCeiling.textContent = "Waiting";
      els.gsCeiling.className = "gs-badge";
    }
  }

  function subZoneRatio() {
    const cutoffEl = document.getElementById("s-sub_clean_cutoff_hz");
    const cutoffHz = cutoffEl ? Number(cutoffEl.value) : 100;
    const hzArr = state.host?.band_center_hz;
    if (Array.isArray(hzArr) && hzArr.length > 0) {
      let count = 0;
      for (const hz of hzArr) {
        if (hz <= cutoffHz) count += 1;
      }
      return Math.min(1, Math.max(0.02, count / hzArr.length));
    }
    const eMin = erbFromHz(20);
    const eMax = erbFromHz(22050);
    return Math.min(1, Math.max(0.02, (erbFromHz(cutoffHz) - eMin) / (eMax - eMin)));
  }

  function bandToDb(val, refMax) {
    if (!val || val <= 0 || !refMax || refMax <= 0) return -60;
    const ratio = val / refMax;
    if (ratio <= 1e-6) return -60;
    // Energy (power) spectrum uses 10 * log10(E / E_ref).
    return Math.max(-60, Math.min(0, 10 * Math.log10(ratio)));
  }

  function updateCanvasAriaLabel() {
    if (!els.canvas) return;
    if (!state.host && !state.donor) {
      els.canvas.setAttribute(
        "aria-label",
        "48-band ERB perceptual spectrum. No audio loaded yet. Load Host or Donor audio to inspect."
      );
      return;
    }
    const viewName =
      state.canvasView === "waveform"
        ? "Waveform envelope"
        : state.canvasView === "delta"
        ? "Delta dB spectrum difference"
        : "48-band ERB perceptual spectrum";
    const hostDesc = state.host
      ? `Host ${state.host.path}, ${state.host.duration_sec.toFixed(2)}s`
      : "Host unloaded";
    const donorDesc = state.donor && state.mode === "chimera"
      ? `, Donor ${state.donor.path}`
      : "";
    els.canvas.setAttribute(
      "aria-label",
      `${viewName}. ${hostDesc}${donorDesc}. Use Left and Right arrow keys to inspect bands.`
    );
  }

  function drawHistogram() {
    const canvas = els.canvas;
    const ctx = canvas.getContext("2d");
    const dpr = window.devicePixelRatio || 1;
    const cssWidth = canvas.clientWidth || 840;
    const cssHeight = canvas.clientHeight || 205;
    if (canvas.width !== Math.round(cssWidth * dpr) || canvas.height !== Math.round(cssHeight * dpr)) {
      canvas.width = Math.round(cssWidth * dpr);
      canvas.height = Math.round(cssHeight * dpr);
    }

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.clearRect(0, 0, cssWidth, cssHeight);

    const padL = 42;
    const padR = 12;
    const padT = 16;
    const padB = 24;
    const w = cssWidth - padL - padR;
    const h = cssHeight - padT - padB;

    if (state.canvasView === "waveform") {
      drawWaveformView(ctx, padL, padT, w, h, cssWidth, cssHeight);
      ctx.restore();
      updateCanvasAriaLabel();
      return;
    }

    if (state.canvasView === "delta") {
      drawDeltaSpectrumView(ctx, padL, padT, w, h, cssWidth, cssHeight);
      ctx.restore();
      updateCanvasAriaLabel();
      return;
    }

    // Background grid + Y-axis dB ticks (WCAG >=3.0:1 contrast #4f6384 on #090c12)
    const dbTicks = [0, -12, -24, -36, -48];
    ctx.strokeStyle = "#4f6384";
    ctx.fillStyle = "#9aa9c0";
    ctx.font = "10px ui-monospace, monospace";
    ctx.textAlign = "right";
    ctx.lineWidth = 1;
    for (let i = 0; i <= 4; i++) {
      const y = padT + (h * i) / 4;
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + w, y);
      ctx.stroke();
      ctx.fillText(`${dbTicks[i]}dB`, padL - 5, y + 3);
    }

    const hostHist = state.host?.profile?.band_energy_histogram || [];
    const sculptedHist = state.sculptedHistogram || [];
    const donorHist = state.donor?.profile?.band_energy_histogram || [];
    const numBands = Math.max(hostHist.length, sculptedHist.length, donorHist.length, 48);

    const subRatio = subZoneRatio();
    const subWidth = subRatio * w;
    ctx.fillStyle = "rgba(16, 185, 129, 0.12)";
    ctx.fillRect(padL, padT, subWidth, h);
    ctx.strokeStyle = "rgba(16, 185, 129, 0.65)";
    ctx.beginPath();
    ctx.moveTo(padL + subWidth, padT);
    ctx.lineTo(padL + subWidth, padT + h);
    ctx.stroke();

    const maxHost = hostHist.reduce((m, v) => Math.max(m, v), 1e-9);
    const maxSculpted = sculptedHist.reduce((m, v) => Math.max(m, v), 1e-9);
    const maxDonor = donorHist.reduce((m, v) => Math.max(m, v), 1e-9);
    const sharedMax = Math.max(maxHost, maxSculpted, maxDonor, 1e-9);

    const refHost = state.scaleMode === "shared" ? sharedMax : maxHost;
    const refSculpted = state.scaleMode === "shared" ? sharedMax : maxSculpted;
    const refDonor = state.scaleMode === "shared" ? sharedMax : maxDonor;

    if (hostHist.length > 0) {
      const step = w / numBands;
      const barW = Math.max(2, step - 2);
      const grad = ctx.createLinearGradient(0, padT, 0, padT + h);
      grad.addColorStop(0, "rgba(56, 189, 248, 0.85)");
      grad.addColorStop(1, "rgba(3, 105, 161, 0.35)");
      ctx.fillStyle = grad;

      for (let i = 0; i < hostHist.length; i++) {
        const db = bandToDb(hostHist[i], refHost);
        const norm = Math.max(0, Math.min(1, (db + 48) / 48));
        const bh = norm * h;
        const x = padL + i * step + 1;
        ctx.fillRect(x, padT + h - bh, barW, bh);
      }
    }

    if (sculptedHist.length > 0) {
      const step = w / numBands;
      ctx.strokeStyle = "#f43f5e";
      ctx.lineWidth = 2.2;
      ctx.beginPath();
      for (let i = 0; i < sculptedHist.length; i++) {
        const db = bandToDb(sculptedHist[i], refSculpted);
        const norm = Math.max(0, Math.min(1, (db + 48) / 48));
        const x = padL + i * step + step * 0.5;
        const y = padT + h - norm * h;
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();
    }

    if (donorHist.length > 0 && (state.mode === "chimera" || hostHist.length === 0)) {
      const step = w / numBands;
      ctx.strokeStyle = "#f59e0b";
      ctx.lineWidth = 1.8;
      ctx.setLineDash([4, 3]);
      ctx.beginPath();
      for (let i = 0; i < donorHist.length; i++) {
        const db = bandToDb(donorHist[i], refDonor);
        const norm = Math.max(0, Math.min(1, (db + 48) / 48));
        const x = padL + i * step + step * 0.5;
        const y = padT + h - norm * h;
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();
      ctx.setLineDash([]);
    }

    drawCanvasBadgesAndHover(ctx, padL, padT, w, h, cssWidth, numBands);
    drawFreqTicks(ctx, padL, w, cssWidth, cssHeight, numBands);

    if (hostHist.length === 0 && donorHist.length === 0) {
      ctx.fillStyle = "#9aa9c0";
      ctx.font = "12px ui-monospace, monospace";
      ctx.textAlign = "center";
      ctx.fillText("Load Host or Donor audio to inspect the 48-band ERB energy profile", padL + w / 2, padT + h / 2);
    }

    ctx.restore();
    updateCanvasAriaLabel();
  }

  function drawDeltaSpectrumView(ctx, padL, padT, w, h, cssWidth, cssHeight) {
    const ticks = ["+24dB", "+12dB", "0dB", "-12dB", "-24dB"];
    ctx.strokeStyle = "#4f6384";
    ctx.fillStyle = "#9aa9c0";
    ctx.font = "10px ui-monospace, monospace";
    ctx.textAlign = "right";
    ctx.lineWidth = 1;
    for (let i = 0; i <= 4; i++) {
      const y = padT + (h * i) / 4;
      ctx.strokeStyle = i === 2 ? "#6b83a8" : "#4f6384";
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + w, y);
      ctx.stroke();
      ctx.fillText(ticks[i], padL - 5, y + 3);
    }

    const hostHist = state.host?.profile?.band_energy_histogram || [];
    const sculptedHist = state.sculptedHistogram || [];
    const numBands = Math.max(hostHist.length, sculptedHist.length, 48);

    const subWidth = subZoneRatio() * w;
    ctx.fillStyle = "rgba(16, 185, 129, 0.11)";
    ctx.fillRect(padL, padT, subWidth, h);

    if (hostHist.length > 0 && sculptedHist.length > 0) {
      const maxHost = hostHist.reduce((m, v) => Math.max(m, v), 1e-9);
      const maxSculpted = sculptedHist.reduce((m, v) => Math.max(m, v), 1e-9);
      const sharedMax = Math.max(maxHost, maxSculpted, 1e-9);
      const refHost = state.scaleMode === "shared" ? sharedMax : maxHost;
      const refSculpted = state.scaleMode === "shared" ? sharedMax : maxSculpted;

      const midY = padT + h * 0.5;
      const step = w / numBands;
      const barW = Math.max(2, step - 2);
      for (let i = 0; i < Math.min(hostHist.length, sculptedHist.length); i++) {
        const dbIn = bandToDb(hostHist[i], refHost);
        const dbOut = bandToDb(sculptedHist[i], refSculpted);
        const delta = Math.max(-24, Math.min(24, dbOut - dbIn));
        const bh = (Math.abs(delta) / 24) * (h * 0.5);
        ctx.fillStyle = delta >= 0 ? "rgba(244, 63, 94, 0.85)" : "rgba(56, 189, 248, 0.85)";
        const x = padL + i * step + 1;
        if (delta >= 0) ctx.fillRect(x, midY - bh, barW, bh);
        else ctx.fillRect(x, midY, barW, bh);
      }
    } else {
      ctx.fillStyle = "#9aa9c0";
      ctx.font = "12px ui-monospace, monospace";
      ctx.textAlign = "center";
      ctx.fillText("Render a preview to inspect Sculpted − Input Delta dB per ERB band", padL + w / 2, padT + h / 2);
    }

    drawCanvasBadgesAndHover(ctx, padL, padT, w, h, cssWidth, numBands);
    drawFreqTicks(ctx, padL, w, cssWidth, cssHeight, numBands);
  }

  function drawCanvasBadgesAndHover(ctx, padL, padT, w, h, cssWidth, count) {
    if (state.hoverIndex !== null && state.hoverIndex >= 0 && state.hoverIndex < count) {
      const step = w / count;
      const hx = padL + (state.hoverIndex + 0.5) * step;
      ctx.strokeStyle = "rgba(237, 242, 250, 0.55)";
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(hx, padT);
      ctx.lineTo(hx, padT + h);
      ctx.stroke();
    }

    // Active scale & layer-mask canvas badges
    const mask = currentLayerMask();
    const activeLayers = [];
    if (mask.tonal) activeLayers.push("Body");
    if (mask.transients) activeLayers.push("Hits");
    if (mask.dust) activeLayers.push("Dust");
    const layerTag = activeLayers.length === 3 ? "" : `Layers: ${activeLayers.join("+") || "None (Muted)"}`;
    const scaleTag = state.scaleMode === "shared" ? "Shared-Scale" : "Peak-Norm (0dB = curve peak)";

    ctx.fillStyle = "#cbd5e1";
    ctx.font = "10px ui-monospace, monospace";
    ctx.textAlign = "right";
    ctx.fillText(layerTag ? `${layerTag} · ${scaleTag}` : scaleTag, cssWidth - 12, 11);
  }

  function drawFreqTicks(ctx, padL, w, cssWidth, cssHeight, numBands) {
    const ticks = [
      { band: 0, label: "20Hz" },
      { band: 4, label: "100Hz" },
      { band: 13, label: "400Hz" },
      { band: 22, label: "1.2kHz" },
      { band: 33, label: "4.0kHz" },
      { band: 45, label: "14kHz" },
    ];
    ctx.fillStyle = "#9aa9c0";
    ctx.font = "10px ui-monospace, monospace";
    ctx.textAlign = "center";
    for (const t of ticks) {
      const x = padL + ((t.band + 0.5) / numBands) * w;
      ctx.fillText(t.label, Math.min(cssWidth - 18, Math.max(padL + 16, x)), cssHeight - 7);
    }
  }

  function drawWaveformView(ctx, padL, padT, w, h, cssWidth, cssHeight) {
    // Linear +-1.0 / 0.0 Y-axis ticks for waveform view
    const yTicks = [
      { norm: 0, label: "+1.0" },
      { norm: 0.25, label: "+0.5" },
      { norm: 0.5, label: "0.0" },
      { norm: 0.75, label: "-0.5" },
      { norm: 1, label: "-1.0" },
    ];
    ctx.fillStyle = "#9aa9c0";
    ctx.font = "10px ui-monospace, monospace";
    ctx.textAlign = "right";
    ctx.lineWidth = 1;
    for (const t of yTicks) {
      const y = padT + h * t.norm;
      ctx.strokeStyle = t.norm === 0.5 ? "#6b83a8" : "#4f6384";
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + w, y);
      ctx.stroke();
      ctx.fillText(t.label, padL - 5, y + 3);
    }

    const bins = state.waveformEnvelope || [];
    if (bins.length === 0) {
      ctx.fillStyle = "#9aa9c0";
      ctx.font = "12px ui-monospace, monospace";
      ctx.textAlign = "center";
      ctx.fillText("Render a preview to inspect the 64-bin Input vs Sculpted waveform envelope", padL + w / 2, padT + h / 2);
      return;
    }

    const maxIn = bins.reduce((m, b) => Math.max(m, b.inPeak), 1e-6);
    const maxOut = bins.reduce((m, b) => Math.max(m, b.outPeak), 1e-6);
    const shared = Math.max(maxIn, maxOut, 1.0);
    const refIn = state.scaleMode === "shared" ? shared : maxIn;
    const refOut = state.scaleMode === "shared" ? shared : maxOut;

    const midY = padT + h * 0.5;
    const step = w / bins.length;
    const barW = Math.max(2, step - 2);

    // Input Host symmetric bars
    ctx.fillStyle = "rgba(56, 189, 248, 0.45)";
    for (let i = 0; i < bins.length; i++) {
      const amp = Math.min(1, bins[i].inPeak / refIn);
      const bh = amp * (h * 0.48);
      ctx.fillRect(padL + i * step + 1, midY - bh, barW, bh * 2);
    }

    // Donor dashed amber overlay in Chimera mode when waveform buffer exists
    if (state.mode === "chimera" && state.donorAudioBuffer) {
      const ch0 = state.donorAudioBuffer.getChannelData(0);
      ctx.strokeStyle = "#f59e0b";
      ctx.lineWidth = 1.4;
      ctx.setLineDash([4, 3]);
      ctx.beginPath();
      for (let i = 0; i < bins.length; i++) {
        const s0 = Math.floor((i * ch0.length) / bins.length);
        const s1 = Math.max(s0 + 1, Math.floor(((i + 1) * ch0.length) / bins.length));
        let dp = 0;
        for (let k = s0; k < s1; k += Math.max(1, Math.floor((s1 - s0) / 64))) {
          dp = Math.max(dp, Math.abs(ch0[k]));
        }
        const amp = Math.min(1, dp / refIn);
        const x = padL + i * step + step * 0.5;
        const y = midY - amp * (h * 0.48);
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();
      ctx.setLineDash([]);
    }

    // Symmetric Sculpted envelope (+ and -)
    ctx.strokeStyle = "#f43f5e";
    ctx.lineWidth = 2;
    ctx.beginPath();
    for (let i = 0; i < bins.length; i++) {
      const amp = Math.min(1, bins[i].outPeak / refOut);
      const x = padL + i * step + step * 0.5;
      const y = midY - amp * (h * 0.48);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();

    ctx.beginPath();
    for (let i = 0; i < bins.length; i++) {
      const amp = Math.min(1, bins[i].outPeak / refOut);
      const x = padL + i * step + step * 0.5;
      const y = midY + amp * (h * 0.48);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();

    // Red ceiling markers on bins >= 0.9999
    ctx.fillStyle = "#fb7185";
    for (let i = 0; i < bins.length; i++) {
      if (bins[i].outPeak >= 0.9999) {
        ctx.fillRect(padL + i * step + 1, padT, barW, 4);
      }
    }

    // Live playhead cursor
    const dur = getActiveDurationSec();
    if (dur > 0 && (state.isPlaying || !els.previewAudio.paused || state.playbackOffsetSec > 0)) {
      const pos = getPlayheadSec();
      const frac = Math.min(1, Math.max(0, pos / dur));
      const px = padL + frac * w;
      ctx.strokeStyle = "#6ee7b7";
      ctx.lineWidth = 1.6;
      ctx.beginPath();
      ctx.moveTo(px, padT);
      ctx.lineTo(px, padT + h);
      ctx.stroke();
    }

    drawCanvasBadgesAndHover(ctx, padL, padT, w, h, cssWidth, bins.length);

    // Seconds X-axis
    const totalSec = state.outputTelemetry?.durationSec || state.host?.duration_sec || 0;
    ctx.fillStyle = "#9aa9c0";
    ctx.font = "10px ui-monospace, monospace";
    ctx.textAlign = "center";
    ctx.fillText("0.00s", padL + 16, cssHeight - 7);
    ctx.fillText(`${(totalSec * 0.5).toFixed(2)}s`, padL + w * 0.5, cssHeight - 7);
    ctx.fillText(`${totalSec.toFixed(2)}s`, cssWidth - 22, cssHeight - 7);
  }

  function updateReadoutForIndex(idx) {
    if (state.canvasView === "waveform") {
      const bins = state.waveformEnvelope || [];
      if (bins.length === 0) return;
      const b = bins[idx];
      const dur = state.outputTelemetry?.durationSec || state.host?.duration_sec || 0;
      const tSec = ((idx + 0.5) / bins.length) * dur;
      const inDb = b.inPeak > 1e-6 ? (20 * Math.log10(b.inPeak)).toFixed(1) : "-120.0";
      const outDb = b.outPeak > 1e-6 ? (20 * Math.log10(b.outPeak)).toFixed(1) : "-120.0";
      const ceilMark = b.outPeak >= 0.9999 ? " [CEILING]" : "";
      els.canvasHoverReadout.textContent = `Bin ${idx + 1}/64 (${tSec.toFixed(2)}s) · Input Peak: ${inDb} dBFS · Sculpted Peak: ${outDb} dBFS${ceilMark}`;
      return;
    }

    const hostHist = state.host?.profile?.band_energy_histogram || [];
    const sculptedHist = state.sculptedHistogram || [];
    const donorHist = state.donor?.profile?.band_energy_histogram || [];
    const hz = state.host?.band_center_hz?.[idx];
    const erb = state.host?.band_center_erb?.[idx];

    const maxHost = hostHist.reduce((m, v) => Math.max(m, v), 1e-9);
    const maxSculpted = sculptedHist.reduce((m, v) => Math.max(m, v), 1e-9);
    const maxDonor = donorHist.reduce((m, v) => Math.max(m, v), 1e-9);
    const sharedMax = Math.max(maxHost, maxSculpted, maxDonor, 1e-9);
    const refHost = state.scaleMode === "shared" ? sharedMax : maxHost;
    const refSculpted = state.scaleMode === "shared" ? sharedMax : maxSculpted;
    const refDonor = state.scaleMode === "shared" ? sharedMax : maxDonor;

    const inDb = hostHist.length > idx ? bandToDb(hostHist[idx], refHost).toFixed(1) : "--";
    const outDb = sculptedHist.length > idx ? bandToDb(sculptedHist[idx], refSculpted).toFixed(1) : "--";
    const donorDb = donorHist.length > idx ? bandToDb(donorHist[idx], refDonor).toFixed(1) : null;
    const hzTxt = typeof hz === "number" ? `${hz.toFixed(0)} Hz` : `Band ${idx + 1}`;
    const erbTxt = typeof erb === "number" ? `${erb.toFixed(2)} ERB` : "-- ERB";
    const deltaTxt = inDb !== "--" && outDb !== "--" ? ` · Δ ${(Number(outDb) - Number(inDb)).toFixed(1)} dB` : "";
    const donorTxt = donorDb !== null && state.mode === "chimera" ? ` · Donor: ${donorDb} dB` : "";
    els.canvasHoverReadout.textContent = `${hzTxt} (${erbTxt}) · Input: ${inDb} dB · Sculpted: ${outDb} dB${deltaTxt}${donorTxt}`;
  }

  function handleCanvasHover(ev) {
    const rect = els.canvas.getBoundingClientRect();
    const padL = 42;
    const padR = 12;
    const w = Math.max(1, rect.width - padL - padR);
    const relX = ev.clientX - rect.left - padL;
    if (relX < 0 || relX > w) {
      state.hoverIndex = null;
      els.canvasHoverReadout.textContent = "Hover or focus canvas (ArrowLeft/ArrowRight) to inspect band Hz, ERB, and Input vs Sculpted dB.";
      drawHistogram();
      return;
    }

    const count =
      state.canvasView === "waveform"
        ? (state.waveformEnvelope || []).length || 64
        : Math.max(
            state.host?.profile?.band_energy_histogram?.length || 0,
            state.sculptedHistogram?.length || 0,
            48
          );
    const idx = Math.min(count - 1, Math.max(0, Math.floor((relX / w) * count)));
    state.hoverIndex = idx;
    updateReadoutForIndex(idx);
    drawHistogram();
  }

  function updateActionButtonsState() {
    const hasHost = Boolean(state.host);
    const readyToRender = hasHost && (state.mode === "single" || Boolean(state.donor));

    if (els.transportPanel) {
      els.transportPanel.classList.toggle("is-unloaded", !hasHost);
    }
    if (els.transportEmptyHint) {
      els.transportEmptyHint.hidden = readyToRender;
      if (hasHost && state.mode === "chimera" && !state.donor) {
        els.transportEmptyHint.textContent = "Load a Donor sound in Slot B (or click a Chimera Recipe) to render Chimera Graft.";
      } else {
        els.transportEmptyHint.textContent = "Load a built-in demo or drop audio into Slot A to unlock playback, layer solo/mute, bouncing, and WAV export.";
      }
    }

    els.playHostRawBtn.disabled = !hasHost;
    els.playDonorRawBtn.disabled = !Boolean(state.donor);
    els.swapSlotsBtn.disabled = !(hasHost || Boolean(state.donor));
    if (els.chimeraSwapBtn) {
      els.chimeraSwapBtn.disabled = state.mode !== "chimera" || !(hasHost || Boolean(state.donor));
    }

    els.renderPreviewBtn.disabled = !readyToRender;
    const hasPlayableAudio = Boolean(state.wetAudioBuffer || state.dryAudioBuffer || els.previewAudio.src);
    els.playPauseBtn.disabled = !readyToRender && !hasPlayableAudio;
    els.abToggleBtn.disabled = !hasHost || (!state.wetAudioBuffer && !state.previewBlobUrl);
    if (els.stickyPlayBtn) els.stickyPlayBtn.disabled = els.playPauseBtn.disabled;
    if (els.stickyAbBtn) els.stickyAbBtn.disabled = els.abToggleBtn.disabled;
    els.exportStemsBtn.disabled = !readyToRender;
    els.bounceHostBtn.disabled = !readyToRender;
    els.bounceDonorBtn.disabled = !readyToRender;
    els.export16Btn.disabled = !readyToRender;
    els.export24Btn.disabled = !readyToRender;
    els.export32Btn.disabled = !readyToRender;

    const hostDepth = state.host?.undo_depth ?? (state.host?.can_undo ? 1 : 0);
    const donorDepth = state.donor?.undo_depth ?? (state.donor?.can_undo ? 1 : 0);
    els.undoBounceBtn.disabled = !(hostDepth > 0 || donorDepth > 0);
    els.undoBounceBtn.textContent = hostDepth > 0
      ? `Undo Host (${hostDepth}/3)`
      : donorDepth > 0
      ? `Undo Donor (${donorDepth}/3)`
      : "Undo Bounce";

    if (els.hostUndoBounceBtn) {
      els.hostUndoBounceBtn.hidden = hostDepth === 0;
      els.hostUndoBounceBtn.disabled = hostDepth === 0;
      els.hostUndoBounceBtn.textContent = `Undo A (${hostDepth}/3)`;
    }
    if (els.donorUndoBounceBtn) {
      els.donorUndoBounceBtn.hidden = donorDepth === 0;
      els.donorUndoBounceBtn.disabled = donorDepth === 0;
      els.donorUndoBounceBtn.textContent = `Undo B (${donorDepth}/3)`;
    }

    if (els.hostReanalyzeFullBtn) {
      els.hostReanalyzeFullBtn.hidden = !(state.host?.was_trimmed && (state.cachedFiles.host || state.host?.path));
    }
    if (els.donorReanalyzeFullBtn) {
      els.donorReanalyzeFullBtn.hidden = !(state.donor?.was_trimmed && (state.cachedFiles.donor || state.donor?.path));
    }
  }

  function updateSlotUi(slot, data) {
    if (!data) {
      state[slot] = null;
      const badge = slot === "host" ? els.hostBadge : els.donorBadge;
      const meta = slot === "host" ? els.hostMeta : els.donorMeta;
      const lineage = slot === "host" ? els.hostLineage : els.donorLineage;
      badge.textContent = "Unloaded";
      badge.classList.remove("loaded");
      lineage.hidden = true;
      meta.classList.remove("is-trimmed");
      meta.textContent = slot === "host"
        ? 'No host analyzed yet. Click "Load & Play Built-in Demo", choose a demo corner, or drop a file.'
        : "Optional in Single mode; required for Chimera Layer Blend.";
      if (slot === "host") {
        stopPlayback();
        state.dryPlayUrl = null;
        state.dryBufferUrl = null;
        state.dryBufferPromise = null;
        state.dryAudioBuffer = null;
        state.wetAudioBuffer = null;
        state.sculptedHistogram = [];
        state.sculptedRatios = null;
        state.sculptedProfile = null;
        state.waveformEnvelope = [];
        state.outputTelemetry = null;
      } else {
        state.donorAudioBuffer = null;
        if (els.donorTelemetrySummary) els.donorTelemetrySummary.hidden = true;
      }
      updateActionButtonsState();
      updateGainStagingStrip();
      updateAuditioningDryIndicator(false);
      drawHistogram();
      return;
    }

    state[slot] = data;
    const badge = slot === "host" ? els.hostBadge : els.donorBadge;
    const meta = slot === "host" ? els.hostMeta : els.donorMeta;
    const lineage = slot === "host" ? els.hostLineage : els.donorLineage;

    badge.textContent = `${data.duration_sec.toFixed(2)}s · ${data.sample_rate}Hz · ${data.channels}ch`;
    badge.classList.add("loaded");

    if (data.lineage) {
      lineage.textContent = data.lineage;
      lineage.hidden = false;
    } else {
      lineage.hidden = true;
    }

    if (data.was_trimmed) {
      meta.classList.add("is-trimmed");
      meta.textContent = `Trimmed to ${data.duration_sec.toFixed(1)}s of ${data.original_duration_sec.toFixed(1)}s (set Max Sec = 0 for full clip) · ${data.tonal_tracks} partials, ${data.transient_events} hits`;
    } else {
      meta.classList.remove("is-trimmed");
      meta.textContent = `${data.path} — ${data.tonal_tracks} tonal tracks, ${data.transient_events} hits`;
    }

    if (slot === "donor" && els.donorTelemetrySummary && data.profile) {
      const dp = data.profile;
      els.donorTelemetrySummary.textContent =
        `Donor Profile — Body ${(dp.tonal_energy_ratio * 100).toFixed(0)}% · Hits ${((dp.transient_energy_ratio ?? 0) * 100).toFixed(0)}% (${dp.transient_density_hz.toFixed(1)} hits/s) · Dust ${(dp.dust_energy_ratio * 100).toFixed(0)}% · Drift ${dp.drift_volatility.toFixed(4)} ERB`;
      els.donorTelemetrySummary.hidden = false;
    }

    if (slot === "host") {
      const needs32f = typeof data.peak_dbfs === "number" && data.peak_dbfs > 0;
      const stamp = Date.now();
      // Keep dryPlayUrl strictly Pcm16 for fallback <audio>; dryBufferUrl may use 32f for WebAudio decode.
      state.dryPlayUrl = `/api/original?slot=host&t=${stamp}`;
      state.dryBufferUrl = `/api/original?slot=host${needs32f ? "&bit_depth=32" : ""}&t=${stamp}`;
      state.dryAudioBuffer = null;
      state.sculptedHistogram = [];
      state.sculptedRatios = null;
      state.sculptedProfile = null;
      state.waveformEnvelope = [];
      state.outputTelemetry = null;
      state.dryBufferPromise = fetchDryAudioBuffer(state.dryBufferUrl);
      if (state.abMode === "dry" && state.isPlaying) {
        // Reload dry playback when Host changes (e.g. bounce -> host) while in Dry mode
        Promise.resolve(state.dryBufferPromise).then(() => {
          if (state.abMode === "dry" && state.dryAudioBuffer) {
            startWebAudioPlayback(0);
          }
        });
      }
      renderTelemetry(data);
    } else if (!state.host) {
      renderTelemetry(data);
    }
    updateGainStagingStrip();
    updateActionButtonsState();
    drawHistogram();
  }

  async function fetchDryAudioBuffer(url) {
    try {
      const res = await fetch(url);
      if (!res.ok) return null;
      const buf = await res.arrayBuffer();
      const ctx = ensureAudioContext();
      if (ctx) {
        const decoded = await ctx.decodeAudioData(buf.slice(0));
        if (state.dryBufferUrl === url) {
          state.dryAudioBuffer = decoded;
        }
        return decoded;
      }
    } catch {
      // Non-fatal; fallback or next play will retry.
    }
    return null;
  }

  async function analyzeFixture(slot, pathOverride = null, recMaxSec = null, opts = {}) {
    const { skipAutoPreview = false, autoPlay = false } = opts;
    clearError();
    const selectEl = slot === "host" ? els.hostFixture : els.donorFixture;
    const maxSecEl = slot === "host" ? els.hostMaxSec : els.donorMaxSec;
    const fftEl = slot === "host" ? els.hostFftSize : els.donorFftSize;
    const loadBtn = slot === "host" ? els.hostLoadBtn : els.donorLoadBtn;

    const path = pathOverride || selectEl.value;
    if (!path) return;
    if (pathOverride && Array.from(selectEl.options).some((o) => o.value === pathOverride)) {
      selectEl.value = pathOverride;
    }

    if (recMaxSec !== null && Number.isFinite(recMaxSec)) {
      maxSecEl.value = String(recMaxSec);
    }
    const isDemo = path.startsWith("demo:");
    const maxSeconds = isDemo ? 0 : Number(maxSecEl.value) || 0;
    const fftSize = Number(fftEl?.value) || 2048;

    state.cachedFiles[slot] = null;
    loadBtn.classList.add("is-busy-btn");
    setStatus("busy", `Analyzing ${slot}...`);
    try {
      const res = await fetch("/api/analyze", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ path, slot, max_seconds: maxSeconds, fft_size: fftSize }),
      });
      const json = await res.json();
      if (!res.ok) {
        const retry = res.status >= 500 ? () => analyzeFixture(slot, pathOverride, recMaxSec, opts) : null;
        showError(`Analyze failed: ${json.error || `HTTP ${res.status}`}`, retry);
        return;
      }

      updateSlotUi(slot, json);
      setStatus("ok", `${slot.toUpperCase()} analyzed`);
      const shouldRender =
        !skipAutoPreview &&
        els.autoPreview.checked &&
        state.host &&
        (state.mode === "single" || state.donor) &&
        !(slot === "donor" && state.mode === "single");
      if (shouldRender || autoPlay) {
        await renderPreview({ autoPlay });
      }
    } catch (err) {
      showError(`Analyze failed: ${err.message}`, () => analyzeFixture(slot, pathOverride, recMaxSec, opts));
    } finally {
      loadBtn.classList.remove("is-busy-btn");
    }
  }

  async function uploadSlotFile(slot, file, overrideMaxSec = null) {
    if (!file) return;
    clearError();
    const parts = file.name.split(".");
    const ext = parts.length > 1 ? parts.pop().toLowerCase() : "";
    // Allow extensionless audio files; backend sniffs/decodes bytes.
    if (ext && !ALLOWED_EXTS.has(ext)) {
      showError(`Unsupported file type '.${ext}'. Supported: .wav, .m4a, .flac, .aif, .aiff, .mp3`);
      return;
    }
    if (file.size > MAX_UPLOAD_BYTES) {
      showError(`File '${file.name}' exceeds the 50 MB Workbench upload limit.`);
      return;
    }

    state.cachedFiles[slot] = file;
    const maxSecEl = slot === "host" ? els.hostMaxSec : els.donorMaxSec;
    const fftEl = slot === "host" ? els.hostFftSize : els.donorFftSize;
    if (overrideMaxSec !== null) {
      maxSecEl.value = String(overrideMaxSec);
    }
    const maxSeconds = Number(maxSecEl.value) || 0;
    const fftSize = Number(fftEl?.value) || 2048;

    setStatus("busy", `Uploading ${file.name}...`);
    try {
      const bytes = await file.arrayBuffer();
      const url = `/api/upload?slot=${encodeURIComponent(slot)}&name=${encodeURIComponent(file.name)}&max_seconds=${encodeURIComponent(maxSeconds)}&fft_size=${encodeURIComponent(fftSize)}`;
      const res = await fetch(url, {
        method: "POST",
        headers: { "Content-Type": "application/octet-stream" },
        body: bytes,
      });
      const json = await res.json();
      if (!res.ok) {
        const retry = res.status >= 500 ? () => uploadSlotFile(slot, file, overrideMaxSec) : null;
        showError(`Upload failed: ${json.error || `HTTP ${res.status}`}`, retry);
        return;
      }

      if (slot === "donor" && state.mode !== "chimera") {
        setMode("chimera");
      }
      updateSlotUi(slot, json);
      setStatus("ok", `${slot.toUpperCase()} uploaded`);
      if (els.autoPreview.checked && state.host && (state.mode === "single" || state.donor)) {
        await renderPreview();
      }
    } catch (err) {
      showError(`Upload failed: ${err.message}`, () => uploadSlotFile(slot, file, overrideMaxSec));
    }
  }

  async function reanalyzeFullClip(slot) {
    const cached = state.cachedFiles[slot];
    const maxSecEl = slot === "host" ? els.hostMaxSec : els.donorMaxSec;
    if (maxSecEl) maxSecEl.value = "0";
    if (cached) {
      await uploadSlotFile(slot, cached, 0);
    } else if (state[slot]?.path) {
      await analyzeFixture(slot, state[slot].path, 0);
    }
  }

  async function swapSlots() {
    if (!state.host && !state.donor) return;
    clearError();
    setStatus("busy", "Swapping Host ↔ Donor...");
    try {
      const res = await fetch("/api/swap", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ slot_a: "host", slot_b: "donor" }),
      });
      const json = await res.json();
      if (!res.ok) {
        const retry = res.status >= 500 ? swapSlots : null;
        showError(`Swap failed: ${json.error || `HTTP ${res.status}`}`, retry);
        return;
      }

      const tmpFile = state.cachedFiles.host;
      state.cachedFiles.host = state.cachedFiles.donor;
      state.cachedFiles.donor = tmpFile;

      updateSlotUi("host", json.host || null);
      updateSlotUi("donor", json.donor || null);
      setStatus("ok", "Swapped Host ↔ Donor");
      if (els.autoPreview.checked && state.host && (state.mode === "single" || state.donor)) {
        await renderPreview();
      }
    } catch (err) {
      showError(`Swap failed: ${err.message}`, swapSlots);
    }
  }

  function ensureAudioContext() {
    if (state.audioCtx) return state.audioCtx;
    const AudioContextCtor = window.AudioContext || window.webkitAudioContext;
    if (!AudioContextCtor) return null;
    try {
      const ctx = new AudioContextCtor();
      state.audioCtx = ctx;
      state.wetGainNode = ctx.createGain();
      state.dryGainNode = ctx.createGain();
      state.sumGainNode = ctx.createGain();
      state.masterGainNode = ctx.createGain();

      const hpf1 = ctx.createBiquadFilter();
      hpf1.type = "highpass";
      hpf1.frequency.value = 110;
      hpf1.Q.value = 0.707;
      const hpf2 = ctx.createBiquadFilter();
      hpf2.type = "highpass";
      hpf2.frequency.value = 110;
      hpf2.Q.value = 0.707;
      state.hpfNodes = [hpf1, hpf2];

      state.wetGainNode.connect(state.sumGainNode);
      state.dryGainNode.connect(state.sumGainNode);
      updateAudioMonitorRouting();
      state.masterGainNode.connect(ctx.destination);
      return ctx;
    } catch {
      state.audioCtx = null;
      return null;
    }
  }

  function updateAudioMonitorRouting() {
    if (!state.audioCtx || !state.sumGainNode || !state.masterGainNode) return;
    try {
      state.sumGainNode.disconnect();
      if (state.hpfNodes) {
        state.hpfNodes[0].disconnect();
        state.hpfNodes[1].disconnect();
      }
    } catch {
      // Ignore disconnect on unconnected nodes.
    }
    if (state.monitorHpf && state.hpfNodes) {
      state.sumGainNode.connect(state.hpfNodes[0]);
      state.hpfNodes[0].connect(state.hpfNodes[1]);
      state.hpfNodes[1].connect(state.masterGainNode);
    } else {
      state.sumGainNode.connect(state.masterGainNode);
    }
  }

  function computeAttenuatingGains() {
    const prePeakDbfs =
      state.outputTelemetry?.preCeilingPeakDbfs ??
      state.outputTelemetry?.peakDbfs ??
      0;
    const preCeilingPeak = prePeakDbfs > -299 ? Math.pow(10, prePeakDbfs / 20) : 0;
    // Attenuate >0 dBFS 32f audio so WebAudio never clips OS DAC.
    const wetHeadroomGain = els.bypassCeiling.checked ? 1.0 / Math.max(1.0, preCeilingPeak) : 1.0;
    const dryPeakDbfs = state.host?.peak_dbfs ?? 0;
    const dryPeak = dryPeakDbfs > -299 ? Math.pow(10, dryPeakDbfs / 20) : 0;
    const dryHeadroomGain = 1.0 / Math.max(1.0, dryPeak);

    let wetMatch = 1.0;
    let dryMatch = 1.0;
    if (els.rmsLevelMatch.checked && state.host && state.outputTelemetry) {
      const dryEffDb = state.host.rms_dbfs + 20 * Math.log10(Math.max(1e-6, dryHeadroomGain));
      const wetEffDb = state.outputTelemetry.rmsDbfs + 20 * Math.log10(Math.max(1e-6, wetHeadroomGain));
      if (dryEffDb > -250 && wetEffDb > -250) {
        if (dryEffDb > wetEffDb) {
          dryMatch = Math.max(0.05, Math.min(1.0, Math.pow(10, (wetEffDb - dryEffDb) / 20)));
        } else if (wetEffDb > dryEffDb) {
          wetMatch = Math.max(0.05, Math.min(1.0, Math.pow(10, (dryEffDb - wetEffDb) / 20)));
        }
      }
    }

    return {
      wetGain: Math.min(1.0, wetHeadroomGain * wetMatch),
      dryGain: Math.min(1.0, dryHeadroomGain * dryMatch),
    };
  }

  function applyPlaybackGainMatch() {
    const gains = computeAttenuatingGains();
    const isDry = state.abMode === "dry";
    if (state.audioCtx && state.wetGainNode && state.dryGainNode) {
      const now = state.audioCtx.currentTime;
      state.wetGainNode.gain.setTargetAtTime(isDry ? 0.0 : gains.wetGain, now, 0.008);
      state.dryGainNode.gain.setTargetAtTime(isDry ? gains.dryGain : 0.0, now, 0.008);
      state.masterGainNode.gain.setTargetAtTime(1.0, now, 0.008);
    } else if (!els.bypassCeiling.checked) {
      // Fallback <audio> ONLY for Pcm16: never boost > 1.0, attenuate louder side only.
      els.previewAudio.volume = Math.min(1.0, isDry ? gains.dryGain : gains.wetGain);
    }
  }

  function getActiveDurationSec() {
    if (state.playingRawSlot === "donor" && state.donorAudioBuffer) {
      return state.donorAudioBuffer.duration || 0;
    }
    const buf = state.abMode === "dry"
      ? state.dryAudioBuffer || state.wetAudioBuffer
      : state.wetAudioBuffer || state.dryAudioBuffer;
    if (buf) return buf.duration || 0;
    return Number.isFinite(els.previewAudio.duration) ? els.previewAudio.duration : state.outputTelemetry?.durationSec || state.host?.duration_sec || 0;
  }

  function getPlayheadSec() {
    if (state.audioCtx && state.isPlaying) {
      const dur = Math.max(1e-6, getActiveDurationSec());
      const elapsed = state.audioCtx.currentTime - state.playbackStartCtxTime;
      const pos = state.playbackOffsetSec + Math.max(0, elapsed);
      return els.loopToggle.checked ? pos % dur : Math.min(dur, pos);
    }
    if (!els.previewAudio.paused && els.previewAudio.src) {
      return els.previewAudio.currentTime || 0;
    }
    return state.playbackOffsetSec || 0;
  }

  function stopSourcesOnly() {
    for (const key of ["wetSource", "drySource", "rawSource"]) {
      const src = state[key];
      if (src) {
        try {
          src.onended = null;
          src.stop();
          src.disconnect();
        } catch {
          // Ignore.
        }
        state[key] = null;
      }
    }
  }

  function syncPlayButtonLabels(playing) {
    const label = playing ? "Pause" : "Play";
    els.playPauseBtn.textContent = label;
    if (els.stickyPlayBtn) els.stickyPlayBtn.textContent = label;
  }

  function stopPlayback(resetOffset = true) {
    if (state.isPlaying && state.audioCtx) {
      state.playbackOffsetSec = resetOffset ? 0 : getPlayheadSec();
    } else if (resetOffset) {
      state.playbackOffsetSec = 0;
    }
    stopSourcesOnly();
    state.isPlaying = false;
    state.playingRawSlot = null;
    if (!els.previewAudio.paused) {
      els.previewAudio.pause();
    }
    if (resetOffset && els.previewAudio.src) {
      try {
        els.previewAudio.currentTime = 0;
      } catch {
        // Ignore.
      }
    }
    if (state.playheadRaf) {
      cancelAnimationFrame(state.playheadRaf);
      state.playheadRaf = null;
    }
    syncPlayButtonLabels(false);
    if (state.canvasView === "waveform") drawHistogram();
  }

  function schedulePlayheadAnimation() {
    if (state.playheadRaf) cancelAnimationFrame(state.playheadRaf);
    const tick = () => {
      if (!state.isPlaying && els.previewAudio.paused) {
        state.playheadRaf = null;
        return;
      }
      if (state.canvasView === "waveform") {
        drawHistogram();
      }
      state.playheadRaf = requestAnimationFrame(tick);
    };
    state.playheadRaf = requestAnimationFrame(tick);
  }

  async function startWebAudioPlayback(offsetSec = 0, rawDonorBuffer = null) {
    const ctx = ensureAudioContext();
    if (!ctx) return false;
    if (ctx.state === "suspended") {
      try {
        await ctx.resume();
      } catch (err) {
        showError(`Audio playback blocked by browser: ${err.message}`);
        return false;
      }
    }

    stopSourcesOnly();
    if (!els.previewAudio.paused) els.previewAudio.pause();

    const loop = els.loopToggle.checked;
    const now = ctx.currentTime + 0.01;

    if (rawDonorBuffer) {
      state.playingRawSlot = "donor";
      const src = ctx.createBufferSource();
      src.buffer = rawDonorBuffer;
      src.loop = loop;
      const rawPeak = Math.pow(10, (state.donor?.peak_dbfs ?? 0) / 20);
      state.dryGainNode.gain.setValueAtTime(1.0 / Math.max(1.0, rawPeak), ctx.currentTime);
      state.wetGainNode.gain.setValueAtTime(0.0, ctx.currentTime);
      src.connect(state.dryGainNode);
      const dur = Math.max(0.01, rawDonorBuffer.duration);
      const startOff = loop ? offsetSec % dur : Math.min(offsetSec, Math.max(0, dur - 0.01));
      src.start(now, startOff);
      state.rawSource = src;
      state.isPlaying = true;
      state.playbackStartCtxTime = now;
      state.playbackOffsetSec = startOff;
      src.onended = () => {
        if (!loop && state.rawSource === src) {
          stopPlayback(true);
        }
      };
      syncPlayButtonLabels(true);
      schedulePlayheadAnimation();
      return true;
    }

    state.playingRawSlot = null;
    if (!state.dryAudioBuffer && state.dryBufferPromise) {
      await state.dryBufferPromise;
    }
    if (!state.dryAudioBuffer && state.dryBufferUrl) {
      await fetchDryAudioBuffer(state.dryBufferUrl);
    }
    const wetBuf = state.wetAudioBuffer;
    const dryBuf = state.dryAudioBuffer;
    if (!wetBuf && !dryBuf) return false;

    const refDur = Math.max(0.01, (state.abMode === "dry" ? dryBuf || wetBuf : wetBuf || dryBuf).duration);
    const startOff = loop ? offsetSec % refDur : Math.min(offsetSec, Math.max(0, refDur - 0.01));
    applyPlaybackGainMatch();

    if (wetBuf) {
      const ws = ctx.createBufferSource();
      ws.buffer = wetBuf;
      ws.loop = loop;
      ws.connect(state.wetGainNode);
      ws.start(now, Math.min(startOff, Math.max(0, wetBuf.duration - 0.005)));
      state.wetSource = ws;
      ws.onended = () => {
        if (!loop && state.abMode === "wet" && state.wetSource === ws) {
          stopPlayback(true);
        }
      };
    }

    if (dryBuf) {
      const ds = ctx.createBufferSource();
      ds.buffer = dryBuf;
      ds.loop = loop;
      ds.connect(state.dryGainNode);
      ds.start(now, Math.min(startOff, Math.max(0, dryBuf.duration - 0.005)));
      state.drySource = ds;
      ds.onended = () => {
        if (!loop && state.abMode === "dry" && state.drySource === ds) {
          stopPlayback(true);
        }
      };
    }

    state.isPlaying = true;
    state.playbackStartCtxTime = now;
    state.playbackOffsetSec = startOff;
    syncPlayButtonLabels(true);
    schedulePlayheadAnimation();
    return true;
  }

  function syncFallbackAudioElement(url) {
    // CRITICAL: Never feed a 32-bit Float WAV blob URL to <audio> (Safari/WebKit rejects/distorts Float32).
    if (!url || els.bypassCeiling.checked || url.includes("bit_depth=32")) {
      els.previewAudio.removeAttribute("src");
      els.previewAudio.load();
      return;
    }
    els.previewAudio.loop = els.loopToggle.checked;
    els.previewAudio.src = url;
  }

  function setAbMode(nextMode) {
    state.abMode = nextMode === "dry" ? "dry" : "wet";
    const isDry = state.abMode === "dry";
    const label = isDry ? "Dry (Original)" : "Wet (Sculpted)";
    els.abToggleBtn.setAttribute("aria-pressed", String(isDry));
    els.abToggleBtn.textContent = label;
    if (els.stickyAbBtn) {
      els.stickyAbBtn.setAttribute("aria-pressed", String(isDry));
      els.stickyAbBtn.textContent = label;
    }
    updateAuditioningDryIndicator(false);

    if (state.audioCtx && (state.wetAudioBuffer || state.dryAudioBuffer)) {
      applyPlaybackGainMatch();
      if (state.playingRawSlot === "donor" && state.host) {
        startWebAudioPlayback(0);
      }
      return;
    }

    // Fallback Pcm16 <audio> path if WebAudio is unavailable (strictly never pass 32f URL)
    const targetUrl = isDry ? state.dryPlayUrl : state.previewBlobUrl;
    if (targetUrl && !els.bypassCeiling.checked && !targetUrl.includes("bit_depth=32") && !targetUrl.startsWith("webaudio:")) {
      const wasPlaying = !els.previewAudio.paused;
      const prevTime = els.previewAudio.currentTime || 0;
      els.previewAudio.src = targetUrl;
      els.previewAudio.addEventListener(
        "loadedmetadata",
        () => {
          if (Number.isFinite(els.previewAudio.duration) && els.previewAudio.duration > 0) {
            els.previewAudio.currentTime = Math.min(prevTime, Math.max(0, els.previewAudio.duration - 0.02));
          }
          applyPlaybackGainMatch();
          if (wasPlaying) els.previewAudio.play().catch((err) => showError(`Playback failed: ${err.message}`));
        },
        { once: true }
      );
    }
  }

  function scheduleAutoPreview() {
    if (!els.autoPreview.checked) return;
    if (!state.host) return;
    if (state.mode === "chimera" && !state.donor) return;

    clearTimeout(state.previewTimer);
    els.renderMs.textContent = "Render: Queued...";
    state.previewTimer = setTimeout(() => {
      renderPreview();
    }, 180);
  }

  async function renderPreview(opts = {}) {
    const { autoPlay = false } = opts;
    if (!state.host) {
      showError("Load Host audio first", null, { offerDemo: true });
      return;
    }
    if (state.mode === "chimera" && !state.donor) {
      showError("Load Donor audio for Chimera Layer Blend mode");
      return;
    }

    clearError();
    if (state.previewAbort) {
      state.previewAbort.abort();
    }
    const controller = new AbortController();
    state.previewAbort = controller;
    const reqId = ++state.activePreviewReqId;

    state.renderStartTimeMs = performance.now();
    clearInterval(state.renderElapsedTimer);
    els.renderMs.textContent = "Rendering (0.0s)...";
    state.renderElapsedTimer = setInterval(() => {
      const sec = ((performance.now() - state.renderStartTimeMs) / 1000).toFixed(1);
      els.renderMs.textContent = `Rendering (${sec}s)...`;
    }, 150);

    els.renderPreviewBtn.classList.add("is-busy-btn");
    updateGainStagingStrip(true);
    setStatus("busy", "Rendering preview...");

    try {
      const bitDepth = els.bypassCeiling.checked ? 32 : 16;
      const res = await fetch("/api/preview", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(collectPayload({ bit_depth: bitDepth })),
        signal: controller.signal,
      });

      if (res.status === 499) {
        if (reqId === state.activePreviewReqId) {
          state.previewAbort = null;
          clearInterval(state.renderElapsedTimer);
          els.renderPreviewBtn.classList.remove("is-busy-btn");
          updateGainStagingStrip(false);
          setStatus("ok", "Preview cancelled");
        }
        return;
      }
      if (!res.ok) {
        const errJson = await res.json().catch(() => ({}));
        const retry = res.status >= 500 ? () => renderPreview(opts) : null;
        throw Object.assign(new Error(errJson.error || `HTTP ${res.status}`), { retry });
      }

      const ms = res.headers.get("X-Render-Ms") || "--";
      const durSec = Number(res.headers.get("X-Output-Duration-Sec") || "0");
      const peakDbfs = Number(res.headers.get("X-Output-Peak-Dbfs") || "-300");
      const rmsDbfs = Number(res.headers.get("X-Output-Rms-Dbfs") || "-300");
      const preCeilingPeakDbfs = Number(res.headers.get("X-Pre-Ceiling-Peak-Dbfs") || String(peakDbfs));
      const crestHeader = res.headers.get("X-Output-Crest-Db");
      const crestDb = crestHeader !== null ? Number(crestHeader) : null;
      const channelPeaksRaw = res.headers.get("X-Output-Channel-Peaks") || "";
      const channelPeaks = channelPeaksRaw ? channelPeaksRaw.split(",").map((s) => s.trim()) : null;
      const ceilingSamples = Number(res.headers.get("X-Ceiling-Samples") || "0");
      const limitedSamples = Number(res.headers.get("X-Limited-Samples") || String(ceilingSamples));
      const over0dbfsSamples = Number(res.headers.get("X-Over-0dbfs-Samples") || "0");

      const histRaw = res.headers.get("X-Sculpted-Histogram") || "";
      state.sculptedHistogram = histRaw ? histRaw.split(",").map((s) => Number(s) || 0) : [];

      const ratiosRaw = res.headers.get("X-Sculpted-Ratios") || "";
      state.sculptedRatios = ratiosRaw ? ratiosRaw.split(",").map((s) => Number(s) || 0) : null;

      const profRaw = res.headers.get("X-Sculpted-Profile") || "";
      if (profRaw) {
        const parts = profRaw.split(",").map((s) => Number(s) || 0);
        state.sculptedProfile = parts.length >= 5
          ? {
              centroidErb: parts[0],
              spreadErb: parts[1],
              driftVolatility: parts[2],
              subBassRatio: parts[3],
              transientDensityHz: parts[4],
            }
          : null;
      } else {
        state.sculptedProfile = null;
      }

      const wfRaw = res.headers.get("X-Waveform-Envelope") || "";
      state.waveformEnvelope = wfRaw
        ? wfRaw.split(",").map((pair) => {
            const [a, b] = pair.split(":");
            return { inPeak: Number(a) || 0, outPeak: Number(b) || 0 };
          })
        : [];

      state.outputTelemetry = {
        durationSec: durSec,
        peakDbfs,
        rmsDbfs,
        preCeilingPeakDbfs,
        crestDb,
        channelPeaks,
        ceilingSamples,
        limitedSamples,
        over0dbfsSamples,
      };

      const wavBytes = await res.arrayBuffer();
      if (state.previewBlobUrl) {
        URL.revokeObjectURL(state.previewBlobUrl);
      }
      if (bitDepth === 16) {
        state.previewBlobUrl = URL.createObjectURL(new Blob([wavBytes], { type: "audio/wav" }));
        syncFallbackAudioElement(state.previewBlobUrl);
      } else {
        state.previewBlobUrl = "webaudio:32f";
        syncFallbackAudioElement(null);
      }

      const ctx = ensureAudioContext();
      if (ctx) {
        state.wetAudioBuffer = await ctx.decodeAudioData(wavBytes.slice(0));
      }

      const wasPlaying = state.isPlaying || !els.previewAudio.paused;
      const resumeOffset = getPlayheadSec();

      if (autoPlay || wasPlaying) {
        if (ctx) {
          await startWebAudioPlayback(autoPlay ? 0 : resumeOffset);
        } else if (bitDepth === 16 && els.previewAudio.src) {
          els.previewAudio.currentTime = autoPlay ? 0 : Math.min(resumeOffset, durSec);
          els.previewAudio.play().catch((err) => showError(`Playback failed: ${err.message}`));
        }
      } else {
        applyPlaybackGainMatch();
      }

      els.renderMs.textContent = `Render: ${ms} ms`;
      renderTelemetry(state.host);
      updateGainStagingStrip(false);
      updateActionButtonsState();
      drawHistogram();
      setStatus("ok", "Preview ready");
    } catch (err) {
      if (err.name === "AbortError") return;
      updateGainStagingStrip(false);
      showError(`Preview failed: ${err.message}`, err.retry || null);
    } finally {
      if (reqId === state.activePreviewReqId) {
        state.previewAbort = null;
        clearInterval(state.renderElapsedTimer);
        els.renderPreviewBtn.classList.remove("is-busy-btn");
        if (els.cancelPreviewBtn) els.cancelPreviewBtn.hidden = true;
      }
    }
  }

  function triggerBrowserDownload(url, filename) {
    const a = document.createElement("a");
    a.href = url;
    a.download = filename || "";
    a.style.display = "none";
    document.body.appendChild(a);
    a.click();
    a.remove();
  }

  async function exportWav(bitDepth) {
    if (!state.host) {
      showError("Load Host audio first", null, { offerDemo: true });
      return;
    }
    if (state.mode === "chimera" && !state.donor) {
      showError("Load Donor audio for Chimera mode");
      return;
    }

    clearError();
    const btns = [els.export16Btn, els.export24Btn, els.export32Btn];
    btns.forEach((b) => {
      b.disabled = true;
      b.classList.add("is-busy-btn");
    });
    setStatus("busy", `Exporting ${bitDepth}-bit WAV...`);
    els.exportStatus.textContent = "";
    try {
      const payload = collectPayload({
        bit_depth: bitDepth,
        filename: els.exportFilename.value.trim(),
      });
      const res = await fetch("/api/export", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      });
      const json = await res.json();
      if (!res.ok) {
        const retry = res.status >= 500 ? () => exportWav(bitDepth) : null;
        showError(`Export failed: ${json.error || `HTTP ${res.status}`}`, retry);
        return;
      }

      if (json.download_url) {
        triggerBrowserDownload(json.download_url, json.filename);
      }

      els.exportStatus.innerHTML = "";
      const summary = document.createElement("span");
      const rmsTxt = typeof json.rms_dbfs === "number" ? `, ${json.rms_dbfs.toFixed(1)} dBFS RMS` : "";
      const ceilTxt = typeof json.limited_samples === "number" && json.limited_samples > 0
        ? `, ${json.limited_samples} limited`
        : "";
      summary.textContent = `Exported (${json.bit_depth}-bit, ${(json.bytes / 1024).toFixed(1)} KB, ${json.duration_sec.toFixed(2)}s, ${json.peak_dbfs.toFixed(1)} dBFS peak${rmsTxt}${ceilTxt}):`;
      els.exportStatus.appendChild(summary);

      if (json.download_url) {
        const wavLink = document.createElement("a");
        wavLink.href = json.download_url;
        wavLink.download = json.filename;
        wavLink.textContent = json.filename;
        els.exportStatus.appendChild(wavLink);
      }
      if (json.sidecar_download_url) {
        const jsonLink = document.createElement("a");
        jsonLink.href = json.sidecar_download_url;
        jsonLink.download = json.filename.replace(/\.wav$/i, ".json");
        jsonLink.textContent = "Patch JSON";
        els.exportStatus.appendChild(jsonLink);
      }

      setStatus("ok", `Exported ${json.filename}`);
      loadFixtures().catch(() => {});
    } catch (err) {
      showError(`Export failed: ${err.message}`, () => exportWav(bitDepth));
    } finally {
      btns.forEach((b) => b.classList.remove("is-busy-btn"));
      updateActionButtonsState();
    }
  }

  async function exportThreeStems() {
    if (!state.host) return;
    clearError();
    const depth = Number(els.stemBitDepth?.value) || (els.bypassCeiling.checked ? 32 : 24);
    els.exportStemsBtn.disabled = true;
    els.exportStemsBtn.classList.add("is-busy-btn");
    setStatus("busy", `Exporting 3 ${depth}-bit stems (Body, Hits, Dust)...`);
    els.exportStatus.textContent = "";
    try {
      const payload = collectPayload({
        bit_depth: depth,
        base_name: els.exportFilename.value.trim(),
      });
      const res = await fetch("/api/export-stems", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      });
      const json = await res.json();
      if (!res.ok) {
        const retry = res.status >= 500 ? exportThreeStems : null;
        showError(`Stem export failed: ${json.error || `HTTP ${res.status}`}`, retry);
        return;
      }

      const stems = json.stems || [];
      // Render clickable per-stem links directly in #export-status (avoids popup blockers from staggered timers).
      els.exportStatus.innerHTML = "";
      const lbl = document.createElement("span");
      lbl.textContent = `Exported 3 stems (${depth === 32 ? "32-bit Float" : `${depth}-bit`}) — click to download:`;
      els.exportStatus.appendChild(lbl);
      for (const stem of stems) {
        const link = document.createElement("a");
        link.href = stem.download_url;
        link.download = stem.filename;
        const pk = typeof stem.peak_dbfs === "number" ? ` · ${stem.peak_dbfs.toFixed(1)} dBFS` : "";
        link.textContent = `${stem.layer.toUpperCase()} (${(stem.bytes / 1024).toFixed(0)} KB${pk})`;
        els.exportStatus.appendChild(link);
      }
      setStatus("ok", "Exported 3 stems (links ready below)");
      loadFixtures().catch(() => {});
    } catch (err) {
      showError(`Stem export failed: ${err.message}`, exportThreeStems);
    } finally {
      els.exportStemsBtn.classList.remove("is-busy-btn");
      updateActionButtonsState();
    }
  }

  async function bounceToSlot(targetSlot) {
    if (!state.host) return;
    if (state.mode === "chimera" && !state.donor) return;
    clearError();
    setStatus("busy", `Bouncing into ${targetSlot}...`);
    try {
      const baseLabel = state.activePresetSlug || state.activeRecipeSlug || (state.mode === "chimera" ? "Chimera" : "Sculpt");
      const label = `${baseLabel}`;
      const payload = collectPayload({ target_slot: targetSlot, label });
      const res = await fetch("/api/bounce", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      });
      const json = await res.json();
      if (!res.ok) {
        const retry = res.status >= 500 ? () => bounceToSlot(targetSlot) : null;
        showError(`Bounce failed: ${json.error || `HTTP ${res.status}`}`, retry);
        return;
      }

      state.cachedFiles[targetSlot] = null;
      if (targetSlot === "donor" && state.mode !== "chimera") {
        setMode("chimera");
      }
      updateSlotUi(targetSlot, json);
      // Only reset sliders when bouncing to Host (or in Chimera mode), preserving Host sliders if bouncing to Donor from Single mode.
      if (els.resetAfterBounce.checked && (targetSlot === "host" || state.mode === "chimera")) {
        pushUndoSnapshot();
        resetAllParameters(false, { keepExtreme: true, keepMask: false });
      }
      setStatus("ok", `Bounced to ${targetSlot.toUpperCase()}`);
      if (els.autoPreview.checked && state.host && (state.mode === "single" || state.donor)) {
        await renderPreview();
      }
    } catch (err) {
      showError(`Bounce failed: ${err.message}`, () => bounceToSlot(targetSlot));
    }
  }

  async function undoBounce(preferredSlot = null) {
    const slot = preferredSlot || (state.host?.can_undo ? "host" : state.donor?.can_undo ? "donor" : null);
    if (!slot) return;
    clearError();
    setStatus("busy", `Undoing bounce on ${slot}...`);
    try {
      const res = await fetch("/api/undo-bounce", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ slot }),
      });
      const json = await res.json();
      if (!res.ok) {
        showError(`Undo bounce failed: ${json.error || `HTTP ${res.status}`}`);
        return;
      }
      updateSlotUi(slot, json);
      setStatus("ok", `Restored previous ${slot.toUpperCase()}`);
      if (els.autoPreview.checked && state.host && (state.mode === "single" || state.donor)) {
        await renderPreview();
      }
    } catch (err) {
      showError(`Undo bounce failed: ${err.message}`);
    }
  }

  function resetChamber(chamber) {
    const before = JSON.stringify(collectRawState());
    const def = state.defaults || {};
    for (const row of sliderRows()) {
      const grp = row.dataset.group;
      const param = row.dataset.param;
      if (chamber === "macros" && grp !== "macros") continue;
      if (chamber === "nonlinear" && grp !== "nonlinear") continue;
      if (chamber === "psycho" && grp !== "psycho") continue;
      if (chamber === "chimera" && grp !== "chimera") continue;
      if (chamber === "output" && grp !== "output") continue;
      const input = row.querySelector('input[type="range"]');
      if (!input) continue;
      input.value = row.dataset.default || "0";
      if (chamber === "macros" && def.macros && typeof def.macros[param] === "number") {
        input.value = String(def.macros[param]);
      }
    }
    if (chamber === "chimera") els.chimeraAlignment.value = "loop";
    if (chamber === "nonlinear" && els.preserveTransientCrest) els.preserveTransientCrest.checked = false;
    if (chamber === "psycho" && els.subMonoFold) els.subMonoFold.checked = false;
    if (chamber === "output") {
      els.bypassCeiling.checked = false;
      syncStemDepthWithCeiling();
    }
    applyChamberBypassUi(chamber, false);

    const after = JSON.stringify(collectRawState());
    if (before !== after) {
      pushUndoSnapshot(before);
    }
    updateAllSliderDisplays();
    refreshPresetModifiedBadges();
    drawHistogram();
    scheduleAutoPreview();
    saveLocalState();
  }

  function resetAllParameters(recordUndo = true, opts = {}) {
    const { keepExtreme = true, keepMask = false } = opts;
    const before = JSON.stringify(collectRawState());
    const prevExtreme = state.extremePhysics;
    state.activePresetSlug = null;
    state.activeRecipeSlug = null;
    if (state.defaults) {
      applySculptParams(state.defaults, { stickyExtreme: keepExtreme });
    }
    if (keepExtreme && prevExtreme) setExtremePhysics(true);
    resetChimeraDefaults();
    applyAllBypassUi({ macros: false, nonlinear: false, psycho: false, chimera: false });
    if (!keepMask) {
      state.solo = { tonal: false, transients: false, dust: false };
      state.mute = { tonal: false, transients: false, dust: false };
      updateSoloMuteUi();
    }
    const after = JSON.stringify(collectRawState());
    if (recordUndo && before !== after) {
      pushUndoSnapshot(before);
    }
    refreshPresetModifiedBadges();
    drawHistogram();
    if (recordUndo) scheduleAutoPreview();
    saveLocalState();
  }

  function seededRandom(seed) {
    let x = BigInt(seed) & 0xffffffffffffffffn;
    return () => {
      x ^= x >> 12n;
      x ^= x << 25n;
      x ^= x >> 27n;
      const out = (x * 0x2545f4914f6cdd1dn) & 0xffffffffffffffffn;
      return Number(out & 0xffffffffn) / 4294967296;
    };
  }

  function mutateParameters(chamberScope = null) {
    const seed = (Date.now() ^ Math.floor(Math.random() * 0xffffffff)) >>> 0;
    const rng = seededRandom(seed);
    state.lastMutateSeed = seed;
    if (els.mutateSeedReadout) {
      els.mutateSeedReadout.textContent = `Seed: ${seed}`;
    }

    const before = JSON.stringify(collectRawState());
    for (const row of sliderRows()) {
      const grp = row.dataset.group;
      const param = row.dataset.param;
      if (chamberScope && grp !== chamberScope) continue;
      if (grp === "chimera" && state.mode !== "chimera") continue;
      if (param === "output_gain_db") continue;
      if (state.locks[param]) continue;
      const input = row.querySelector('input[type="range"]');
      if (!input || input.disabled) continue;
      const min = Number(input.min);
      const max = Number(input.max);
      const step = Number(input.step) || 0.01;
      const cur = Number(input.value);
      const jitter = (rng() * 2 - 1) * 0.1 * (max - min);
      const next = Math.min(max, Math.max(min, Math.round((cur + jitter) / step) * step));
      input.value = String(Number(next.toFixed(4)));
    }
    const after = JSON.stringify(collectRawState());
    if (before !== after) {
      pushUndoSnapshot(before);
    }
    updateAllSliderDisplays();
    refreshPresetModifiedBadges();
    drawHistogram();
    scheduleAutoPreview();
    saveLocalState();
    setStatus("ok", `Mutated ±10% (seed ${seed}) · Cmd/Ctrl+Z to undo`);
  }

  function handleSnapshot(slotKey, btn) {
    const existing = state.snapshots[slotKey];
    if (!existing) {
      state.snapshots[slotKey] = JSON.stringify(collectRawState());
      btn.setAttribute("aria-pressed", "true");
      btn.textContent = `Snap ${slotKey} ✓`;
      setStatus("ok", `Saved Snapshot ${slotKey}`);
      return;
    }
    pushUndoSnapshot();
    const parsed = JSON.parse(existing);
    restoreFullSnapshotObj(parsed);
    scheduleAutoPreview();
    saveLocalState();
    setStatus("ok", `Recalled Snapshot ${slotKey}`);
  }

  function shellQuote(arg) {
    const s = String(arg);
    if (/^[A-Za-z0-9_./:-]+$/.test(s)) return s;
    return `'${s.replace(/'/g, "'\\''")}'`;
  }

  function buildCliCommand() {
    const eff = collectEffectiveState();
    const p = eff.params;
    const c = eff.chimera;
    const m = p.macros;
    const n = p.nonlinear;
    const y = p.psycho;

    const hostPath = state.host?.cli_path || state.host?.path || "demo:corner1_percussive";
    const donorPath = state.donor?.cli_path || state.donor?.path || "demo:corner2_polyphonic";
    const parts = ["sacredwaves"];
    if (state.mode === "chimera") {
      parts.push("chimera", shellQuote(hostPath), shellQuote(donorPath));
      parts.push("--align", c.alignment || "loop");
      if (c.body_from_donor) parts.push("--body", String(Number(c.body_from_donor.toFixed(6))));
      if (c.drift_from_donor) parts.push("--drift", String(Number(c.drift_from_donor.toFixed(6))));
      if (c.transients_from_donor) parts.push("--transients", String(Number(c.transients_from_donor.toFixed(6))));
      if (c.dust_from_donor) parts.push("--dust", String(Number(c.dust_from_donor.toFixed(6))));
    } else {
      parts.push("sculpt", shellQuote(hostPath));
    }

    if (Math.abs(m.micro_drift_scale - 1) > 1e-4) {
      parts.push("--micro-drift", String(Number(m.micro_drift_scale.toFixed(6))));
    }

    const outName = els.exportFilename.value.trim()
      ? `${els.exportFilename.value.trim().replace(/\.wav$/i, "")}.wav`
      : "out.wav";
    parts.push("-o", shellQuote(outName));

    if (Math.abs(m.pitch_shift_erb) > 1e-4) parts.push("--pitch-erb", String(Number(m.pitch_shift_erb.toFixed(6))));
    if (Math.abs(m.dispersion_stretch - 1) > 1e-4) parts.push("--dispersion", String(Number(m.dispersion_stretch.toFixed(6))));
    if (Math.abs(m.time_stretch - 1) > 1e-4) parts.push("--time-stretch", String(Number(m.time_stretch.toFixed(6))));
    if (Math.abs(m.tone_body_tilt) > 1e-4) parts.push("--tone-tilt", String(Number(m.tone_body_tilt.toFixed(6))));
    if (Math.abs(m.hit_punch - 1) > 1e-4) parts.push("--punch", String(Number(m.hit_punch.toFixed(6))));
    if (Math.abs(m.tonal_mix - 1) > 1e-4) parts.push("--tonal-mix", String(Number(m.tonal_mix.toFixed(6))));
    if (Math.abs(m.dust_mix - 1) > 1e-4) parts.push("--dust-mix", String(Number(m.dust_mix.toFixed(6))));

    const subStr = Math.max(m.sub_lock ?? 0, y.sub_clean_strength ?? 0);
    if (subStr > 1e-4) {
      parts.push("--sub-clean", String(Number(subStr.toFixed(6))), "--sub-clean-cutoff", String(Number(y.sub_clean_cutoff_hz.toFixed(3))));
    }
    if (y.sub_mono_fold) parts.push("--sub-mono");
    if (Math.abs(y.dissonance_gravity) > 1e-4) parts.push("--dissonance", String(Number(y.dissonance_gravity.toFixed(6))));

    if (n.squeeze_amount > 1e-4) parts.push("--squeeze", String(Number(n.squeeze_amount.toFixed(6))), "--squeeze-ratio", String(Number(n.squeeze_ratio.toFixed(4))));
    if (n.warmth_drive > 1e-4) parts.push("--warmth", String(Number(n.warmth_drive.toFixed(6))), "--asymmetry", String(Number(n.warmth_asymmetry.toFixed(6))));
    if (n.fracture_steps > 1e-4) parts.push("--fracture", String(Number(n.fracture_steps.toFixed(6))));
    if (n.transient_duck_tonal > 1e-4) parts.push("--duck", String(Number(n.transient_duck_tonal.toFixed(6))));
    if (n.tonal_excite_dust > 1e-4) parts.push("--shimmer", String(Number(n.tonal_excite_dust.toFixed(6))));
    if (Math.abs(n.tonal_nonlinear - 1) > 1e-4) parts.push("--tonal-nl", String(Number(n.tonal_nonlinear.toFixed(6))));
    if (Math.abs(n.transient_nonlinear - 1) > 1e-4) parts.push("--transient-nl", String(Number(n.transient_nonlinear.toFixed(6))));
    if (Math.abs(n.dust_nonlinear - 1) > 1e-4) parts.push("--dust-nl", String(Number(n.dust_nonlinear.toFixed(6))));
    if (n.duck_dust > 1e-4) parts.push("--duck-dust", String(Number(n.duck_dust.toFixed(6))));
    if (Math.abs((n.duck_release_ms ?? 120) - 120) > 0.1) parts.push("--duck-release-ms", String(Number(n.duck_release_ms.toFixed(2))));
    if (n.preserve_transient_crest) parts.push("--preserve-transient-crest");

    if (y.roughness_boost > 1e-4) parts.push("--roughness", String(Number(y.roughness_boost.toFixed(6))));
    if (y.missing_fundamental > 1e-4) parts.push("--missing-fund", String(Number(y.missing_fundamental.toFixed(6))));
    if (Math.abs(p.output_gain_db) > 1e-4) parts.push("--output-gain-db", String(Number(p.output_gain_db.toFixed(4))));
    if (p.bypass_ceiling) parts.push("--bypass-ceiling");
    if (p.extreme_physics) parts.push("--extreme");

    if (state.solo.tonal) parts.push("--solo", "body");
    if (state.solo.transients) parts.push("--solo", "hits");
    if (state.solo.dust) parts.push("--solo", "dust");
    if (state.mute.tonal) parts.push("--mute", "body");
    if (state.mute.transients) parts.push("--mute", "hits");
    if (state.mute.dust) parts.push("--mute", "dust");

    const fftSize = Number(els.hostFftSize?.value) || 2048;
    if (fftSize === 4096) parts.push("--fft-size", "4096");
    if (state.host?.was_trimmed) {
      parts.push("--max-seconds", String(Number(state.host.duration_sec.toFixed(3))));
    }
    if (p.bypass_ceiling) parts.push("--bit-depth", "32f");

    return parts.join(" ");
  }

  async function copyCliCommand() {
    const cmd = buildCliCommand();
    try {
      await navigator.clipboard.writeText(cmd);
      setStatus("ok", "Copied CLI command");
      els.exportStatus.textContent = `Copied: ${cmd}`;
    } catch {
      els.exportStatus.textContent = cmd;
      setStatus("ok", "CLI command shown below");
    }
  }

  function buildJsonPatchObject() {
    const raw = collectRawState();
    return {
      schema_version: 1,
      mode: state.mode,
      preset: state.activePresetSlug || state.activeRecipeSlug || null,
      bypassed: raw.bypassed,
      layer_mask: currentLayerMask(),
      params: raw.params,
      chimera: state.mode === "chimera" ? raw.chimera : null,
    };
  }

  function exportJsonPatch() {
    const patch = buildJsonPatchObject();
    const rawName = els.exportFilename.value.trim().replace(/\.wav$/i, "");
    const fname = rawName ? `${rawName}_patch.json` : "sacredwaves_patch.json";
    const blob = new Blob([JSON.stringify(patch, null, 2)], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    triggerBrowserDownload(url, fname);
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    setStatus("ok", `Exported ${fname}`);
  }

  async function copyJsonPatch() {
    const txt = JSON.stringify(buildJsonPatchObject(), null, 2);
    try {
      await navigator.clipboard.writeText(txt);
      setStatus("ok", "Copied JSON patch");
    } catch {
      els.exportStatus.textContent = txt;
      setStatus("ok", "JSON patch shown below");
    }
  }

  async function importJsonPatchFile(file) {
    if (!file) return;
    clearError();
    try {
      const txt = await file.text();
      const parsed = JSON.parse(txt);
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
        throw new Error("Patch must be a JSON object");
      }
      const recognizedKeys = [
        "params",
        "macros",
        "nonlinear",
        "psycho",
        "chimera",
        "mode",
        "bypassed",
        "layer_mask",
        "output_gain_db",
        "extreme_physics",
        "bypass_ceiling",
      ];
      if (!recognizedKeys.some((k) => Object.prototype.hasOwnProperty.call(parsed, k))) {
        throw new Error("Unrecognized JSON patch: missing 'params', 'macros', 'nonlinear', 'psycho', or 'chimera'");
      }

      pushUndoSnapshot();
      resetAllParameters(false, { keepExtreme: false, keepMask: false });

      const params = parsed.params || parsed;
      applySculptParams(params);
      if (parsed.bypassed && typeof parsed.bypassed === "object") {
        applyAllBypassUi(parsed.bypassed);
      }
      if (parsed.layer_mask && typeof parsed.layer_mask === "object") {
        state.solo = { tonal: false, transients: false, dust: false };
        state.mute = {
          tonal: parsed.layer_mask.tonal === false,
          transients: parsed.layer_mask.transients === false,
          dust: parsed.layer_mask.dust === false,
        };
        updateSoloMuteUi();
      }
      if (parsed.chimera && typeof parsed.chimera === "object") {
        applyChimeraParams(parsed.chimera);
      }
      setMode(parsed.mode === "chimera" ? "chimera" : "single");
      refreshPresetModifiedBadges();
      scheduleAutoPreview();
      saveLocalState();
      setStatus("ok", `Imported ${file.name}`);
    } catch (err) {
      showError(`Invalid JSON patch: ${err.message}`);
    }
  }

  function loadUserPresets() {
    try {
      const raw = localStorage.getItem(USER_PRESETS_KEY);
      state.userPresets = raw ? JSON.parse(raw) : [];
      if (!Array.isArray(state.userPresets)) state.userPresets = [];
    } catch {
      state.userPresets = [];
    }
    renderUserPresets();
  }

  function saveUserPreset() {
    const defaultName = els.exportFilename.value.trim() || `User Patch ${state.userPresets.length + 1}`;
    const name = window.prompt("Name for User Preset:", defaultName);
    if (!name || !name.trim()) return;
    const cleanName = name.trim();
    const patch = buildJsonPatchObject();
    const idx = state.userPresets.findIndex((p) => p.name.toLowerCase() === cleanName.toLowerCase());
    const entry = { name: cleanName, patch };
    if (idx >= 0) state.userPresets[idx] = entry;
    else state.userPresets.push(entry);
    try {
      localStorage.setItem(USER_PRESETS_KEY, JSON.stringify(state.userPresets));
    } catch {
      // Ignore quota errors.
    }
    renderUserPresets();
    setStatus("ok", `Saved user preset '${cleanName}'`);
  }

  function renderUserPresets() {
    if (!els.userPresetButtons) return;
    els.userPresetButtons.innerHTML = "";
    if (state.userPresets.length === 0) {
      const empty = document.createElement("span");
      empty.className = "muted";
      empty.textContent = "No saved user presets yet.";
      els.userPresetButtons.appendChild(empty);
      return;
    }
    state.userPresets.forEach((entry, idx) => {
      const wrap = document.createElement("span");
      wrap.className = "user-preset-wrap";
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "preset-btn";
      btn.textContent = entry.name;
      btn.addEventListener("click", () => {
        pushUndoSnapshot();
        state.activePresetSlug = null;
        state.activeRecipeSlug = null;
        const p = entry.patch;
        if (p.params) applySculptParams(p.params, { stickyExtreme: true });
        if (p.bypassed) applyAllBypassUi(p.bypassed);
        if (p.chimera) applyChimeraParams(p.chimera);
        setMode(p.mode === "chimera" ? "chimera" : "single");
        scheduleAutoPreview();
        saveLocalState();
        setStatus("ok", `Loaded user preset '${entry.name}'`);
      });
      const del = document.createElement("button");
      del.type = "button";
      del.className = "btn btn-ghost btn-compact";
      del.textContent = "×";
      del.setAttribute("aria-label", `Delete user preset ${entry.name}`);
      del.addEventListener("click", () => {
        state.userPresets.splice(idx, 1);
        try {
          localStorage.setItem(USER_PRESETS_KEY, JSON.stringify(state.userPresets));
        } catch {
          // Ignore.
        }
        renderUserPresets();
      });
      wrap.appendChild(btn);
      wrap.appendChild(del);
      els.userPresetButtons.appendChild(wrap);
    });
  }

  function saveLocalState() {
    try {
      const raw = collectRawState();
      const payload = {
        mode: state.mode,
        pitchUnit: state.pitchUnit,
        monitorHpf: state.monitorHpf,
        locks: state.locks,
        params: raw.params,
        chimera: raw.chimera,
        bypassed: raw.bypassed,
        solo: raw.solo,
        mute: raw.mute,
        autoPreview: els.autoPreview.checked,
        rmsMatch: els.rmsLevelMatch.checked,
        loop: els.loopToggle.checked,
        canvasView: state.canvasView,
        scaleMode: state.scaleMode,
        onboardingDismissed: els.onboardingBanner.hidden,
      };
      localStorage.setItem(STORAGE_KEY, JSON.stringify(payload));
    } catch {
      // Ignore storage quota errors cleanly.
    }
  }

  function restoreLocalState() {
    try {
      const raw = localStorage.getItem(STORAGE_KEY);
      if (!raw) return;
      const saved = JSON.parse(raw);
      if (saved.onboardingDismissed) els.onboardingBanner.hidden = true;
      if (saved.pitchUnit === "erb" || saved.pitchUnit === "st") {
        setPitchUnit(saved.pitchUnit, false);
      }
      if (typeof saved.monitorHpf === "boolean") {
        setMonitorHpf(saved.monitorHpf, false);
      }
      if (saved.locks && typeof saved.locks === "object") {
        state.locks = { ...saved.locks };
        syncLockPinsUi();
      }
      if (typeof saved.autoPreview === "boolean") els.autoPreview.checked = saved.autoPreview;
      if (typeof saved.rmsMatch === "boolean") els.rmsLevelMatch.checked = saved.rmsMatch;
      if (typeof saved.loop === "boolean") els.loopToggle.checked = saved.loop;
      if (["waveform", "spectrum", "delta"].includes(saved.canvasView)) {
        setCanvasView(saved.canvasView, false);
      }
      if (saved.scaleMode === "shared" || saved.scaleMode === "peak") {
        setScaleMode(saved.scaleMode, false);
      }
      if (saved.params) applySculptParams(saved.params);
      if (saved.chimera) applyChimeraParams(saved.chimera);
      if (saved.bypassed) applyAllBypassUi(saved.bypassed);
      if (saved.solo) state.solo = { ...saved.solo };
      if (saved.mute) state.mute = { ...saved.mute };
      updateSoloMuteUi();
      if (saved.mode) setMode(saved.mode);
    } catch {
      // Ignore malformed stored state.
    }
  }

  function setCanvasView(view, persist = true) {
    state.canvasView = ["waveform", "delta", "spectrum"].includes(view) ? view : "spectrum";
    const isSpec = state.canvasView === "spectrum";
    const isDelta = state.canvasView === "delta";
    const isWave = state.canvasView === "waveform";
    els.viewSpectrumBtn.classList.toggle("active", isSpec);
    els.viewSpectrumBtn.setAttribute("aria-pressed", String(isSpec));
    if (els.viewDeltaBtn) {
      els.viewDeltaBtn.classList.toggle("active", isDelta);
      els.viewDeltaBtn.setAttribute("aria-pressed", String(isDelta));
    }
    els.viewWaveformBtn.classList.toggle("active", isWave);
    els.viewWaveformBtn.setAttribute("aria-pressed", String(isWave));
    state.hoverIndex = null;
    drawHistogram();
    if (persist) saveLocalState();
  }

  function setScaleMode(mode, persist = true) {
    state.scaleMode = mode === "shared" ? "shared" : "peak";
    const isPeak = state.scaleMode === "peak";
    els.scalePeakBtn.classList.toggle("active", isPeak);
    els.scalePeakBtn.setAttribute("aria-pressed", String(isPeak));
    els.scaleSharedBtn.classList.toggle("active", !isPeak);
    els.scaleSharedBtn.setAttribute("aria-pressed", String(!isPeak));
    drawHistogram();
    if (persist) saveLocalState();
  }

  function setPitchUnit(unit, persist = true) {
    state.pitchUnit = unit === "erb" ? "erb" : "st";
    const isSt = state.pitchUnit === "st";
    if (els.pitchUnitToggle) {
      els.pitchUnitToggle.setAttribute("aria-pressed", String(isSt));
      els.pitchUnitToggle.textContent = isSt ? "st / ERB" : "ERB / st";
    }
    if (els.pitchUnitLabel) {
      els.pitchUnitLabel.textContent = isSt ? "(Semitones)" : "(ERB)";
    }
    const pitchRow = document.querySelector('.slider-row[data-param="pitch_shift_erb"]');
    if (pitchRow) updateSliderDisplay(pitchRow);
    if (persist) saveLocalState();
  }

  function setMonitorHpf(enabled, persist = true) {
    state.monitorHpf = Boolean(enabled);
    if (els.monitorHpfBtn) {
      els.monitorHpfBtn.setAttribute("aria-pressed", String(state.monitorHpf));
    }
    updateAudioMonitorRouting();
    if (persist) saveLocalState();
  }

  function syncLockPinsUi() {
    for (const btn of document.querySelectorAll(".lock-pin")) {
      const p = btn.dataset.lockParam;
      const locked = Boolean(state.locks[p]);
      btn.setAttribute("aria-pressed", String(locked));
      btn.textContent = locked ? "Locked" : "Lock";
    }
  }

  async function loadBuiltInDemo() {
    // Load & play demo:corner1_percussive in Single mode immediately without redundant Donor render or wiping #host-max-sec.
    if (state.mode !== "single") setMode("single");
    await analyzeFixture("host", "demo:corner1_percussive", null, { autoPlay: true });
    saveLocalState();
  }

  async function loadPresets() {
    const res = await fetch("/api/presets");
    if (!res.ok) throw new Error(`HTTP ${res.status} from /api/presets`);
    const data = await res.json();
    state.presets = data.presets || [];
    state.chimeraRecipes = data.chimera_recipes || [];
    state.defaults = data.defaults || null;
    state.chimeraDefaults = data.chimera_defaults || null;
    state.ranges = data.ranges || null;

    applySliderRanges(state.extremePhysics);

    els.presetButtons.innerHTML = "";
    for (const preset of state.presets) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "preset-btn";
      btn.textContent = preset.name;
      btn.dataset.baseName = preset.name;
      btn.title = preset.description;
      btn.dataset.slug = preset.slug;
      btn.setAttribute("aria-pressed", "false");
      btn.addEventListener("click", async () => {
        pushUndoSnapshot();
        state.activePresetSlug = preset.slug;
        state.activeRecipeSlug = null;

        const soloLayer = LAYER_SOLO_PRESETS[preset.slug];
        if (soloLayer) {
          // Non-destructive layer isolation without wiping time_stretch / nonlinear knobs
          state.solo = { tonal: soloLayer === "tonal", transients: soloLayer === "transients", dust: soloLayer === "dust" };
          state.mute = { tonal: false, transients: false, dust: false };
          updateSoloMuteUi();
        } else {
          applySculptParams(preset.params, { stickyExtreme: true });
        }

        if (!state.host) {
          await analyzeFixture("host", "demo:corner1_percussive", null, { autoPlay: false });
        } else {
          scheduleAutoPreview();
        }
        refreshPresetModifiedBadges();
        saveLocalState();
      });
      els.presetButtons.appendChild(btn);
    }

    els.recipeButtons.innerHTML = "";
    for (const recipe of state.chimeraRecipes) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "preset-btn";
      btn.dataset.baseName = recipe.name;
      btn.title = recipe.description;
      btn.dataset.slug = recipe.slug;
      btn.setAttribute("aria-pressed", "false");

      const nameSpan = document.createElement("span");
      nameSpan.className = "recipe-name-txt";
      nameSpan.textContent = recipe.name;
      const tag = document.createElement("span");
      tag.className = "recipe-meta-tag";
      tag.textContent = recipe.chimera?.alignment || "loop";
      btn.appendChild(nameSpan);
      btn.appendChild(tag);

      btn.addEventListener("click", async () => {
        pushUndoSnapshot();
        state.activeRecipeSlug = recipe.slug;
        state.activePresetSlug = null;
        if (state.mode !== "chimera") setMode("chimera");
        applySculptParams(recipe.params, { stickyExtreme: true });
        applyChimeraParams(recipe.chimera);

        const recHost = recipe.recommended_host_demo || "demo:corner2_polyphonic";
        let recDonor = recipe.recommended_donor_demo || "demo:corner3_microtexture";
        if (recDonor === (state.host?.path || recHost)) {
          recDonor = recHost === "demo:corner1_percussive" ? "demo:corner2_polyphonic" : "demo:corner1_percussive";
        }

        let loadedAny = false;
        if (!state.host) {
          await analyzeFixture("host", recHost, null, { skipAutoPreview: true });
          loadedAny = true;
        }
        if (!state.donor) {
          await analyzeFixture("donor", recDonor, null, { skipAutoPreview: true });
          loadedAny = true;
        }
        refreshPresetModifiedBadges();
        if (loadedAny) {
          if (els.autoPreview.checked) await renderPreview();
        } else {
          scheduleAutoPreview();
        }
        saveLocalState();
      });
      els.recipeButtons.appendChild(btn);
    }
  }

  async function loadFixtures() {
    const res = await fetch("/api/fixtures");
    if (!res.ok) throw new Error(`HTTP ${res.status} from /api/fixtures`);
    const data = await res.json();
    const fixtures = data.fixtures || [];
    const exportsList = data.exports || [];

    const populateSelect = (selectEl, quickEl, slot) => {
      const prevVal = selectEl.value;
      selectEl.innerHTML = "";
      quickEl.innerHTML = "";

      const builtinGroup = document.createElement("optgroup");
      builtinGroup.label = "Built-in 4-Corner Demos";
      const extraGroup = document.createElement("optgroup");
      extraGroup.label = "Fixtures Directory";

      for (const f of fixtures) {
        const opt = document.createElement("option");
        opt.value = f.path;
        opt.textContent = f.label;
        if (f.builtin) {
          builtinGroup.appendChild(opt);
          const chip = document.createElement("button");
          chip.type = "button";
          chip.className = "corner-chip";
          chip.textContent = f.label;
          chip.title = f.description || f.label;
          chip.addEventListener("click", () => {
            selectEl.value = f.path;
            analyzeFixture(slot, f.path, null);
          });
          quickEl.appendChild(chip);
        } else {
          extraGroup.appendChild(opt);
        }
      }
      selectEl.appendChild(builtinGroup);
      if (extraGroup.children.length > 0) selectEl.appendChild(extraGroup);

      if (exportsList.length > 0) {
        const groups = new Map();
        for (const ex of exportsList) {
          const gName = ex.group || "top-level";
          if (!groups.has(gName)) groups.set(gName, []);
          groups.get(gName).push(ex);
        }
        for (const [gName, items] of groups.entries()) {
          const og = document.createElement("optgroup");
          og.label = gName === "top-level" ? "Exports (Newest First)" : `Exports / ${gName}`;
          for (const ex of items) {
            const opt = document.createElement("option");
            opt.value = ex.path;
            opt.textContent = `${ex.label} (${(ex.bytes / 1024).toFixed(0)} KB)`;
            og.appendChild(opt);
          }
          selectEl.appendChild(og);
        }
      }

      if (prevVal && Array.from(selectEl.options).some((o) => o.value === prevVal)) {
        selectEl.value = prevVal;
      } else if (fixtures.length > 0) {
        selectEl.value = fixtures[0].path;
      }
    };

    populateSelect(els.hostFixture, els.hostQuickCorners, "host");
    populateSelect(els.donorFixture, els.donorQuickCorners, "donor");
  }

  function setupDropZone(panel, dropEl, slot) {
    const setDrag = (active) => {
      panel.classList.toggle("is-dragover", active);
      if (dropEl) dropEl.classList.toggle("is-dragover", active);
    };
    panel.addEventListener("dragenter", (ev) => {
      ev.preventDefault();
      if (ev.dataTransfer) ev.dataTransfer.dropEffect = "copy";
      setDrag(true);
    });
    panel.addEventListener("dragover", (ev) => {
      ev.preventDefault();
      if (ev.dataTransfer) ev.dataTransfer.dropEffect = "copy";
      setDrag(true);
    });
    panel.addEventListener("dragleave", (ev) => {
      if (!panel.contains(ev.relatedTarget)) {
        setDrag(false);
      }
    });
    panel.addEventListener("drop", (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      setDrag(false);
      const file = ev.dataTransfer?.files?.[0];
      if (!file) return;
      if (file.name.toLowerCase().endsWith(".json")) {
        importJsonPatchFile(file);
        return;
      }
      uploadSlotFile(slot, file);
    });
  }

  async function togglePlayPause() {
    const ctx = ensureAudioContext();
    if (state.isPlaying || !els.previewAudio.paused) {
      stopPlayback(false);
      return;
    }

    if (!state.wetAudioBuffer && !els.previewAudio.src) {
      if (!state.host) {
        showError("Load Host audio first", null, { offerDemo: true });
        return;
      }
      await renderPreview({ autoPlay: true });
      return;
    }

    if (ctx && (state.wetAudioBuffer || state.dryAudioBuffer)) {
      await startWebAudioPlayback(state.playbackOffsetSec);
    } else if (!els.bypassCeiling.checked && els.previewAudio.src) {
      applyPlaybackGainMatch();
      els.previewAudio.play().catch((err) => showError(`Playback failed: ${err.message}`));
    }
  }

  function updateSoloMuteUi() {
    const mask = currentLayerMask();
    for (const btn of document.querySelectorAll(".solo-btn")) {
      const layer = btn.dataset.layer;
      btn.setAttribute("aria-pressed", String(Boolean(state.solo[layer])));
    }
    for (const btn of document.querySelectorAll(".mute-btn")) {
      const layer = btn.dataset.layer;
      btn.setAttribute("aria-pressed", String(Boolean(state.mute[layer])));
    }
    for (const chip of document.querySelectorAll(".layer-chip")) {
      const layer = chip.dataset.layerChip;
      if (layer) chip.classList.toggle("is-silenced", !mask[layer]);
    }
    drawHistogram();
  }

  function toggleSolo(layer) {
    state.solo[layer] = !state.solo[layer];
    updateSoloMuteUi();
    saveLocalState();
    scheduleAutoPreview();
    setStatus("ok", `${layer} Solo ${state.solo[layer] ? "On" : "Off"}`);
  }

  function toggleMute(layer) {
    state.mute[layer] = !state.mute[layer];
    updateSoloMuteUi();
    saveLocalState();
    scheduleAutoPreview();
    setStatus("ok", `${layer} Mute ${state.mute[layer] ? "On" : "Off"}`);
  }

  function clearSoloMute() {
    state.solo = { tonal: false, transients: false, dust: false };
    state.mute = { tonal: false, transients: false, dust: false };
    updateSoloMuteUi();
    saveLocalState();
    scheduleAutoPreview();
    setStatus("ok", "All layers active");
  }

  function bindEvents() {
    // Window-level dragover/drop guard preventing accidental navigation
    window.addEventListener("dragover", (ev) => {
      ev.preventDefault();
      if (ev.dataTransfer) ev.dataTransfer.dropEffect = "copy";
    });
    window.addEventListener("drop", (ev) => {
      ev.preventDefault();
      const file = ev.dataTransfer?.files?.[0];
      if (!file) return;
      if (file.name.toLowerCase().endsWith(".json")) {
        importJsonPatchFile(file);
      } else {
        setStatus("ok", `Drop '${file.name}' onto Slot A (Host) or Slot B (Donor) to analyze`);
      }
    });

    els.modeSingle.addEventListener("click", () => {
      setMode("single");
      scheduleAutoPreview();
    });
    els.modeChimera.addEventListener("click", () => {
      setMode("chimera");
      scheduleAutoPreview();
    });
    els.enableChimeraSlotBtn.addEventListener("click", () => {
      setMode("chimera");
      scheduleAutoPreview();
    });
    els.enableChimeraPanelBtn.addEventListener("click", () => {
      setMode("chimera");
      scheduleAutoPreview();
    });
    if (els.chimeraSwapBtn) {
      els.chimeraSwapBtn.addEventListener("click", swapSlots);
    }

    els.extremeCheck.addEventListener("change", () => {
      pushUndoSnapshot();
      setExtremePhysics(els.extremeCheck.checked);
      refreshPresetModifiedBadges();
      scheduleAutoPreview();
      saveLocalState();
    });

    els.loadDemoCta.addEventListener("click", loadBuiltInDemo);
    if (els.errorLoadDemoBtn) {
      els.errorLoadDemoBtn.addEventListener("click", loadBuiltInDemo);
    }
    els.dismissOnboardingBtn.addEventListener("click", () => {
      els.onboardingBanner.hidden = true;
      saveLocalState();
    });

    els.errorDismissBtn.addEventListener("click", clearError);
    els.errorRetryBtn.addEventListener("click", () => {
      if (typeof state.lastFailedAction === "function") state.lastFailedAction();
    });
    if (els.cancelPreviewBtn) {
      els.cancelPreviewBtn.addEventListener("click", () => {
        if (state.previewAbort) {
          state.previewAbort.abort();
          state.previewAbort = null;
          clearInterval(state.renderElapsedTimer);
          els.renderPreviewBtn.classList.remove("is-busy-btn");
          updateGainStagingStrip(false);
          setStatus("ok", "Render cancelled");
        }
      });
    }

    els.hostLoadBtn.addEventListener("click", () => analyzeFixture("host"));
    els.donorLoadBtn.addEventListener("click", () => analyzeFixture("donor"));
    els.swapSlotsBtn.addEventListener("click", swapSlots);

    if (els.hostReanalyzeFullBtn) {
      els.hostReanalyzeFullBtn.addEventListener("click", () => reanalyzeFullClip("host"));
    }
    if (els.donorReanalyzeFullBtn) {
      els.donorReanalyzeFullBtn.addEventListener("click", () => reanalyzeFullClip("donor"));
    }

    els.playHostRawBtn.addEventListener("click", async () => {
      if (!state.host) return;
      ensureAudioContext();
      setAbMode("dry");
      if (!state.dryAudioBuffer && state.dryBufferPromise) {
        await state.dryBufferPromise;
      }
      if (!state.dryAudioBuffer && state.dryBufferUrl) {
        await fetchDryAudioBuffer(state.dryBufferUrl);
      }
      if (state.dryAudioBuffer) {
        await startWebAudioPlayback(0);
      } else if (!els.bypassCeiling.checked && state.dryPlayUrl) {
        syncFallbackAudioElement(state.dryPlayUrl);
        els.previewAudio.play().catch((err) => showError(`Playback failed: ${err.message}`));
      }
      setStatus("ok", "Auditioning Dry Host");
    });

    els.playDonorRawBtn.addEventListener("click", async () => {
      if (!state.donor) return;
      const ctx = ensureAudioContext();
      const needs32f = typeof state.donor.peak_dbfs === "number" && state.donor.peak_dbfs > 0;
      const url = `/api/original?slot=donor${needs32f ? "&bit_depth=32" : ""}&t=${Date.now()}`;
      try {
        const res = await fetch(url);
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        const buf = await res.arrayBuffer();
        if (ctx) {
          state.donorAudioBuffer = await ctx.decodeAudioData(buf.slice(0));
          await startWebAudioPlayback(0, state.donorAudioBuffer);
          setStatus("ok", "Auditioning Raw Donor");
        }
      } catch (err) {
        showError(`Play Donor failed: ${err.message}`);
      }
    });

    els.hostFile.addEventListener("change", (e) => {
      const f = e.target.files?.[0];
      if (f) {
        if (f.name.toLowerCase().endsWith(".json")) importJsonPatchFile(f);
        else uploadSlotFile("host", f);
      }
      e.target.value = "";
    });
    els.donorFile.addEventListener("change", (e) => {
      const f = e.target.files?.[0];
      if (f) {
        if (f.name.toLowerCase().endsWith(".json")) importJsonPatchFile(f);
        else uploadSlotFile("donor", f);
      }
      e.target.value = "";
    });
    setupDropZone(els.panelHost, els.hostDropZone, "host");
    setupDropZone(els.panelDonor, els.donorDropZone, "donor");

    els.viewSpectrumBtn.addEventListener("click", () => setCanvasView("spectrum"));
    if (els.viewDeltaBtn) {
      els.viewDeltaBtn.addEventListener("click", () => setCanvasView("delta"));
    }
    els.viewWaveformBtn.addEventListener("click", () => setCanvasView("waveform"));
    els.scalePeakBtn.addEventListener("click", () => setScaleMode("peak"));
    els.scaleSharedBtn.addEventListener("click", () => setScaleMode("shared"));

    els.canvas.addEventListener("mousemove", handleCanvasHover);
    els.canvas.addEventListener("mouseleave", () => {
      state.hoverIndex = null;
      els.canvasHoverReadout.textContent = "Hover or focus canvas (ArrowLeft/ArrowRight) to inspect band Hz, ERB, and Input vs Sculpted dB.";
      drawHistogram();
    });
    els.canvas.addEventListener("keydown", (ev) => {
      if (ev.key !== "ArrowLeft" && ev.key !== "ArrowRight") return;
      ev.preventDefault();
      const count =
        state.canvasView === "waveform"
          ? (state.waveformEnvelope || []).length || 64
          : Math.max(
              state.host?.profile?.band_energy_histogram?.length || 0,
              state.sculptedHistogram?.length || 0,
              48
            );
      if (count <= 0) return;
      const cur = state.hoverIndex === null ? 0 : state.hoverIndex;
      const dir = ev.key === "ArrowRight" ? 1 : -1;
      state.hoverIndex = (cur + dir + count) % count;
      updateReadoutForIndex(state.hoverIndex);
      drawHistogram();
    });

    els.renderPreviewBtn.addEventListener("click", () => renderPreview());
    els.playPauseBtn.addEventListener("click", togglePlayPause);
    if (els.stickyPlayBtn) {
      els.stickyPlayBtn.addEventListener("click", togglePlayPause);
    }
    const handleAbClick = () => {
      const next = state.abMode === "wet" ? "dry" : "wet";
      setAbMode(next);
      setStatus("ok", `Audition: ${next === "dry" ? "Dry (Original)" : "Wet (Sculpted)"}`);
    };
    els.abToggleBtn.addEventListener("click", handleAbClick);
    if (els.stickyAbBtn) {
      els.stickyAbBtn.addEventListener("click", handleAbClick);
    }
    els.rmsLevelMatch.addEventListener("change", () => {
      applyPlaybackGainMatch();
      saveLocalState();
    });
    els.loopToggle.addEventListener("change", () => {
      const loop = els.loopToggle.checked;
      els.previewAudio.loop = loop;
      if (state.wetSource) state.wetSource.loop = loop;
      if (state.drySource) state.drySource.loop = loop;
      if (state.rawSource) state.rawSource.loop = loop;
      saveLocalState();
    });
    els.autoPreview.addEventListener("change", saveLocalState);
    if (els.monitorHpfBtn) {
      els.monitorHpfBtn.addEventListener("click", () => {
        setMonitorHpf(!state.monitorHpf);
        setStatus("ok", `110 Hz Monitor HPF ${state.monitorHpf ? "On" : "Off"}`);
      });
    }

    els.previewAudio.addEventListener("play", () => {
      syncPlayButtonLabels(true);
    });
    els.previewAudio.addEventListener("pause", () => {
      if (!state.isPlaying) syncPlayButtonLabels(false);
    });
    els.previewAudio.addEventListener("error", () => {
      if (els.previewAudio.getAttribute("src")) {
        showError("Audio element failed to decode preview stream.");
      }
    });

    for (const btn of document.querySelectorAll(".solo-btn")) {
      btn.addEventListener("click", () => toggleSolo(btn.dataset.layer));
    }
    for (const btn of document.querySelectorAll(".mute-btn")) {
      btn.addEventListener("click", () => toggleMute(btn.dataset.layer));
    }
    if (els.clearSmBtn) {
      els.clearSmBtn.addEventListener("click", clearSoloMute);
    }

    els.exportStemsBtn.addEventListener("click", exportThreeStems);
    els.bounceHostBtn.addEventListener("click", () => bounceToSlot("host"));
    els.bounceDonorBtn.addEventListener("click", () => bounceToSlot("donor"));
    els.undoBounceBtn.addEventListener("click", () => undoBounce());
    if (els.hostUndoBounceBtn) {
      els.hostUndoBounceBtn.addEventListener("click", () => undoBounce("host"));
    }
    if (els.donorUndoBounceBtn) {
      els.donorUndoBounceBtn.addEventListener("click", () => undoBounce("donor"));
    }

    els.export16Btn.addEventListener("click", () => exportWav(16));
    els.export24Btn.addEventListener("click", () => exportWav(24));
    els.export32Btn.addEventListener("click", () => exportWav(32));

    els.mutateBtn.addEventListener("click", () => mutateParameters(null));
    for (const btn of document.querySelectorAll(".chamber-mutate")) {
      btn.addEventListener("click", () => mutateParameters(btn.dataset.chamber));
    }
    if (els.pitchUnitToggle) {
      els.pitchUnitToggle.addEventListener("click", () => {
        setPitchUnit(state.pitchUnit === "st" ? "erb" : "st");
      });
    }
    for (const btn of document.querySelectorAll(".lock-pin")) {
      btn.addEventListener("click", () => {
        const p = btn.dataset.lockParam;
        state.locks[p] = !state.locks[p];
        syncLockPinsUi();
        saveLocalState();
      });
    }
    if (els.saveUserPresetBtn) {
      els.saveUserPresetBtn.addEventListener("click", saveUserPreset);
    }

    els.undoBtn.addEventListener("click", undoParamEdit);
    els.redoBtn.addEventListener("click", redoParamEdit);
    els.snapABtn.addEventListener("click", (ev) => {
      if (ev.shiftKey) state.snapshots.A = null;
      handleSnapshot("A", els.snapABtn);
    });
    els.snapBBtn.addEventListener("click", (ev) => {
      if (ev.shiftKey) state.snapshots.B = null;
      handleSnapshot("B", els.snapBBtn);
    });
    els.copyCliBtn.addEventListener("click", copyCliCommand);
    if (els.copyJsonPatchBtn) {
      els.copyJsonPatchBtn.addEventListener("click", copyJsonPatch);
    }
    els.exportPatchBtn.addEventListener("click", exportJsonPatch);
    els.importPatchBtn.addEventListener("click", () => els.importPatchFile.click());
    els.importPatchFile.addEventListener("change", (ev) => {
      const f = ev.target.files?.[0];
      if (f) importJsonPatchFile(f);
      ev.target.value = "";
    });
    els.resetIdentityBtn.addEventListener("click", () => resetAllParameters(true));

    for (const btn of document.querySelectorAll(".chamber-bypass")) {
      btn.addEventListener("click", () => {
        const ch = btn.dataset.chamber;
        pushUndoSnapshot();
        applyChamberBypassUi(ch, !state.bypassed[ch]);
        refreshPresetModifiedBadges();
        scheduleAutoPreview();
        saveLocalState();
        setStatus("ok", `${ch} ${state.bypassed[ch] ? "Bypassed" : "Active"}`);
      });
    }
    for (const btn of document.querySelectorAll(".chamber-reset")) {
      btn.addEventListener("click", () => resetChamber(btn.dataset.chamber));
    }

    els.bypassCeiling.addEventListener("change", () => {
      pushUndoSnapshot();
      syncStemDepthWithCeiling();
      refreshPresetModifiedBadges();
      updateGainStagingStrip(false);
      scheduleAutoPreview();
      saveLocalState();
    });
    if (els.subMonoFold) {
      els.subMonoFold.addEventListener("change", () => {
        pushUndoSnapshot();
        updateGatedSliderStates();
        refreshPresetModifiedBadges();
        scheduleAutoPreview();
        saveLocalState();
      });
    }
    if (els.preserveTransientCrest) {
      els.preserveTransientCrest.addEventListener("change", () => {
        pushUndoSnapshot();
        refreshPresetModifiedBadges();
        scheduleAutoPreview();
        saveLocalState();
      });
    }
    els.chimeraAlignment.addEventListener("change", () => {
      pushUndoSnapshot();
      refreshPresetModifiedBadges();
      scheduleAutoPreview();
      saveLocalState();
    });

    for (const row of sliderRows()) {
      const input = row.querySelector('input[type="range"]');
      if (!input) continue;

      let beforeDrag = null;
      input.addEventListener("pointerdown", (ev) => {
        if (!ev.shiftKey) {
          const now = Date.now();
          if (state.lastTrackUndoParam !== row.dataset.param || now - state.lastTrackUndoTime > 500) {
            state.gestureUndoBaseLen = state.undoStack.length;
            state.gestureStartSnap = JSON.stringify(collectRawState());
            state.lastTrackUndoParam = row.dataset.param;
          }
          state.lastTrackUndoTime = now;
          beforeDrag = JSON.stringify(collectRawState());
        }
      });
      input.addEventListener("change", () => {
        if (beforeDrag) {
          const after = JSON.stringify(collectRawState());
          if (beforeDrag !== after) {
            pushUndoSnapshot(beforeDrag);
            state.lastTrackUndoTime = Date.now();
            state.lastTrackUndoParam = row.dataset.param;
          }
          beforeDrag = null;
        }
      });

      input.addEventListener("input", () => {
        syncSliderChange(row, { triggerRender: true, persist: true, editingInDry: true });
      });
    }

    els.shortcutsBtn.addEventListener("click", () => els.shortcutsModal.showModal());
    els.closeShortcutsBtn.addEventListener("click", () => els.shortcutsModal.close());

    document.addEventListener("keydown", (ev) => {
      if (els.shortcutsModal.open) {
        if (ev.key === "?") {
          ev.preventDefault();
          els.shortcutsModal.close();
        }
        return;
      }

      const active = document.activeElement;
      const tag = active?.tagName;
      if (tag === "SELECT" || tag === "TEXTAREA") return;
      if (tag === "INPUT" && active.type !== "range" && active.type !== "checkbox" && active.type !== "radio" && active.type !== "file") {
        return;
      }

      if ((ev.metaKey || ev.ctrlKey) && ev.key.toLowerCase() === "z") {
        ev.preventDefault();
        if (ev.shiftKey) redoParamEdit();
        else undoParamEdit();
        return;
      }

      // Guard single-key shortcuts against Ctrl / Meta / Alt modifiers
      if (ev.metaKey || ev.ctrlKey || ev.altKey) return;

      if (ev.key === " ") {
        const allowSpace =
          !active ||
          active === document.body ||
          active === document.documentElement ||
          tag === "CANVAS" ||
          (tag === "INPUT" && active.type === "range");
        if (!allowSpace) return;
        ev.preventDefault();
        togglePlayPause();
        return;
      }

      // When focused inside a text-like input or checkbox, let remaining keys work normally except Escape/etc.
      if (tag === "INPUT" && active.type !== "range" && active.type !== "checkbox") return;

      if (!ev.shiftKey && (ev.key === "a" || ev.key === "A")) {
        if (state.host && (state.wetAudioBuffer || state.previewBlobUrl)) {
          setAbMode("dry");
          setStatus("ok", "Audition: Dry (Original)");
        }
      } else if (!ev.shiftKey && (ev.key === "b" || ev.key === "B")) {
        if (state.host && (state.wetAudioBuffer || state.previewBlobUrl)) {
          setAbMode("wet");
          setStatus("ok", "Audition: Wet (Sculpted)");
        }
      } else if (ev.shiftKey && (ev.key === "b" || ev.key === "B")) {
        ev.preventDefault();
        bounceToSlot("host");
      } else if (ev.shiftKey && (ev.key === "s" || ev.key === "S")) {
        ev.preventDefault();
        swapSlots();
      } else if (!ev.shiftKey && (ev.key === "l" || ev.key === "L")) {
        els.loopToggle.checked = !els.loopToggle.checked;
        els.previewAudio.loop = els.loopToggle.checked;
        if (state.wetSource) state.wetSource.loop = els.loopToggle.checked;
        if (state.drySource) state.drySource.loop = els.loopToggle.checked;
        saveLocalState();
        setStatus("ok", `Loop ${els.loopToggle.checked ? "On" : "Off"}`);
      } else if (!ev.shiftKey && ev.key === "1") {
        toggleSolo("tonal");
      } else if (!ev.shiftKey && ev.key === "2") {
        toggleSolo("transients");
      } else if (!ev.shiftKey && ev.key === "3") {
        toggleSolo("dust");
      } else if (ev.shiftKey && (ev.code === "Digit1" || ev.key === "1" || ev.key === "!")) {
        ev.preventDefault();
        toggleMute("tonal");
      } else if (ev.shiftKey && (ev.code === "Digit2" || ev.key === "2" || ev.key === "@")) {
        ev.preventDefault();
        toggleMute("transients");
      } else if (ev.shiftKey && (ev.code === "Digit3" || ev.key === "3" || ev.key === "#")) {
        ev.preventDefault();
        toggleMute("dust");
      } else if (ev.shiftKey && (ev.key === "m" || ev.key === "M")) {
        ev.preventDefault();
        mutateParameters(null);
      } else if (ev.shiftKey && (ev.key === "r" || ev.key === "R")) {
        ev.preventDefault();
        resetAllParameters(true);
        setStatus("ok", "Reset all sliders to identity");
      } else if (ev.key === "?") {
        ev.preventDefault();
        els.shortcutsModal.showModal();
      }
    });

    window.addEventListener("resize", drawHistogram);
  }

  async function init() {
    enhanceSliders();
    setPitchUnit(state.pitchUnit, false);
    setMonitorHpf(state.monitorHpf, false);
    syncLockPinsUi();
    setMode("single");
    bindEvents();
    updateAllSliderDisplays();
    updateActionButtonsState();
    updateGainStagingStrip(false);
    loadUserPresets();
    drawHistogram();
    try {
      await Promise.all([loadPresets(), loadFixtures()]);
      restoreLocalState();
      updateAllSliderDisplays();
      refreshPresetModifiedBadges();
      setStatus("ok", "Ready");
    } catch (err) {
      showError(`Init failed: ${err.message}`, init);
    }
  }

  init();
})();
