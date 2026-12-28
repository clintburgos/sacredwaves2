(() => {
  "use strict";

  const STORAGE_KEY = "sacredwaves_workbench_v2";
  const MAX_UPLOAD_BYTES = 50 * 1024 * 1024;
  const ALLOWED_EXTS = new Set(["wav", "m4a", "flac", "aif", "aiff", "mp3"]);

  const state = {
    mode: "single",
    extremePhysics: false,
    host: null,
    donor: null,
    presets: [],
    chimeraRecipes: [],
    defaults: null,
    chimeraDefaults: null,
    ranges: null,
    activePresetSlug: null,
    activeRecipeSlug: null,
    bypassed: { macros: false, nonlinear: false, psycho: false, chimera: false },
    solo: { tonal: false, transients: false, dust: false },
    mute: { tonal: false, transients: false, dust: false },
    abMode: "wet",
    previewBlobUrl: null,
    dryBlobUrl: null,
    previewTimer: null,
    previewAbort: null,
    sculptedHistogram: [],
    sculptedRatios: null,
    waveformEnvelope: [],
    outputTelemetry: null,
    canvasView: "spectrum",
    scaleMode: "peak",
    hoverIndex: null,
    undoStack: [],
    redoStack: [],
    snapshots: { A: null, B: null },
    lastFailedAction: null,
    audioCtx: null,
    gainNode: null,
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

    onboardingBanner: document.getElementById("onboarding-banner"),
    loadDemoCta: document.getElementById("load-demo-cta"),
    dismissOnboardingBtn: document.getElementById("dismiss-onboarding-btn"),

    errorBanner: document.getElementById("error-banner"),
    errorMsg: document.getElementById("error-msg"),
    errorRetryBtn: document.getElementById("error-retry-btn"),
    errorDismissBtn: document.getElementById("error-dismiss-btn"),

    panelHost: document.getElementById("panel-host"),
    panelDonor: document.getElementById("panel-donor"),
    hostFixture: document.getElementById("host-fixture"),
    hostMaxSec: document.getElementById("host-max-sec"),
    hostLoadBtn: document.getElementById("host-load-btn"),
    hostFile: document.getElementById("host-file"),
    hostQuickCorners: document.getElementById("host-quick-corners"),
    hostMeta: document.getElementById("host-meta"),
    hostBadge: document.getElementById("host-badge"),
    hostLineage: document.getElementById("host-lineage"),
    playHostRawBtn: document.getElementById("play-host-raw-btn"),
    swapSlotsBtn: document.getElementById("swap-slots-btn"),

    donorFixture: document.getElementById("donor-fixture"),
    donorMaxSec: document.getElementById("donor-max-sec"),
    donorLoadBtn: document.getElementById("donor-load-btn"),
    donorFile: document.getElementById("donor-file"),
    donorQuickCorners: document.getElementById("donor-quick-corners"),
    donorMeta: document.getElementById("donor-meta"),
    donorBadge: document.getElementById("donor-badge"),
    donorLineage: document.getElementById("donor-lineage"),
    playDonorRawBtn: document.getElementById("play-donor-raw-btn"),
    enableChimeraSlotBtn: document.getElementById("enable-chimera-slot-btn"),
    enableChimeraPanelBtn: document.getElementById("enable-chimera-panel-btn"),

    viewSpectrumBtn: document.getElementById("view-spectrum-btn"),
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
    mSub: document.getElementById("m-sub"),

    gsIn: document.getElementById("gs-in"),
    gsOut: document.getElementById("gs-out"),
    gsDur: document.getElementById("gs-dur"),
    gsCeiling: document.getElementById("gs-ceiling"),

    renderPreviewBtn: document.getElementById("render-preview-btn"),
    playPauseBtn: document.getElementById("play-pause-btn"),
    abToggleBtn: document.getElementById("ab-toggle-btn"),
    rmsLevelMatch: document.getElementById("rms-level-match"),
    loopToggle: document.getElementById("loop-toggle"),
    autoPreview: document.getElementById("auto-preview"),
    renderMs: document.getElementById("render-ms"),
    previewAudio: document.getElementById("preview-audio"),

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
    recipeButtons: document.getElementById("recipe-buttons"),
    mutateBtn: document.getElementById("mutate-btn"),
    undoBtn: document.getElementById("undo-btn"),
    redoBtn: document.getElementById("redo-btn"),
    snapABtn: document.getElementById("snap-a-btn"),
    snapBBtn: document.getElementById("snap-b-btn"),
    copyCliBtn: document.getElementById("copy-cli-btn"),
    exportPatchBtn: document.getElementById("export-patch-btn"),
    importPatchBtn: document.getElementById("import-patch-btn"),
    importPatchFile: document.getElementById("import-patch-file"),
    resetIdentityBtn: document.getElementById("reset-identity-btn"),

    chimeraPanel: document.getElementById("chimera-panel"),
    chimeraStatePill: document.getElementById("chimera-state-pill"),
    chimeraAlignment: document.getElementById("chimera-alignment"),
    bypassCeiling: document.getElementById("bypass-ceiling"),
  };

  function setStatus(kind, text) {
    els.statusPill.classList.toggle("is-busy", kind === "busy");
    els.statusDot.className = "dot" + (kind === "busy" ? " busy" : kind === "err" ? " err" : "");
    els.statusText.textContent = text;
  }

  function showError(message, retryFn = null) {
    state.lastFailedAction = retryFn;
    els.errorMsg.textContent = message;
    els.errorRetryBtn.hidden = typeof retryFn !== "function";
    els.errorBanner.hidden = false;
    setStatus("err", message);
  }

  function clearError() {
    els.errorBanner.hidden = true;
    state.lastFailedAction = null;
  }

  function sliderRows() {
    return Array.from(document.querySelectorAll(".slider-row"));
  }

  function rangeKeyForParam(param) {
    if (param === "sub_lock_unified") return "sub_lock";
    if (param === "clash_unified") return "blend_clash";
    return param;
  }

  function formatValue(param, val) {
    const n = Number(val);
    switch (param) {
      case "pitch_shift_erb": {
        const st = n * 3.85;
        const sign = n >= 0 ? "+" : "";
        const stSign = st >= 0 ? "+" : "";
        return `${sign}${n.toFixed(2)} ERB (~${stSign}${st.toFixed(1)} st)`;
      }
      case "dispersion_stretch":
        return `${n.toFixed(2)}x`;
      case "time_stretch":
        if (Math.abs(n - 1) < 0.005) return "1.00x";
        return n > 1 ? `${n.toFixed(2)}x slower` : `${n.toFixed(2)}x faster`;
      case "sub_clean_cutoff_hz":
        return `${Math.round(n)} Hz`;
      case "squeeze_ratio":
        return `${n.toFixed(1)}:1`;
      case "output_gain_db": {
        const sign = n >= 0 ? "+" : "";
        return `${sign}${n.toFixed(1)} dB`;
      }
      case "micro_drift_scale":
      case "hit_punch":
      case "tonal_mix":
      case "dust_mix":
      case "squeeze_amount":
      case "fracture_steps":
      case "transient_duck_tonal":
      case "tonal_excite_dust":
      case "duck_dust":
      case "tonal_nonlinear":
      case "transient_nonlinear":
      case "dust_nonlinear":
      case "sub_lock_unified":
      case "missing_fundamental":
      case "body_from_donor":
      case "drift_from_donor":
      case "transients_from_donor":
      case "dust_from_donor":
        return `${Math.round(n * 100)}%`;
      case "tone_body_tilt":
      case "warmth_asymmetry":
      case "clash_unified": {
        const sign = n > 0 ? "+" : "";
        return `${sign}${n.toFixed(2)}`;
      }
      default:
        return n.toFixed(2);
    }
  }

  function enhanceSliders() {
    for (const row of sliderRows()) {
      const input = row.querySelector('input[type="range"]');
      if (!input || input.parentElement.classList.contains("range-wrap")) continue;
      const wrap = document.createElement("div");
      wrap.className = "range-wrap";
      const tick = document.createElement("span");
      tick.className = "range-default-tick";
      tick.setAttribute("aria-hidden", "true");
      input.parentNode.insertBefore(wrap, input);
      wrap.appendChild(tick);
      wrap.appendChild(input);

      row.title = "Double-click or press R to reset · Shift+Drag for fine control";

      // Shift+Drag fine adjustment & Shift+Arrow coarse step
      let shiftDragState = null;
      input.addEventListener("pointerdown", (ev) => {
        if (ev.shiftKey) {
          shiftDragState = { startX: ev.clientX, startVal: Number(input.value) };
        }
      });
      input.addEventListener("pointermove", (ev) => {
        if (!shiftDragState || !ev.shiftKey) return;
        const min = Number(input.min);
        const max = Number(input.max);
        const step = Number(input.step) || 0.01;
        const width = Math.max(120, input.clientWidth);
        const delta = ((ev.clientX - shiftDragState.startX) / width) * (max - min) * 0.15;
        const snapped = Math.round((shiftDragState.startVal + delta) / step) * step;
        input.value = String(Math.min(max, Math.max(min, snapped)));
        updateSliderDisplay(row);
      });
      const clearShiftDrag = () => {
        if (shiftDragState) {
          shiftDragState = null;
          scheduleAutoPreview();
          saveLocalState();
        }
      };
      input.addEventListener("pointerup", clearShiftDrag);
      input.addEventListener("pointercancel", clearShiftDrag);

      input.addEventListener("keydown", (ev) => {
        if (ev.key === "r" || ev.key === "R") {
          ev.preventDefault();
          pushUndoSnapshot();
          input.value = row.dataset.default || "0";
          updateSliderDisplay(row);
          refreshPresetModifiedBadges();
          scheduleAutoPreview();
          saveLocalState();
          return;
        }
        if (ev.shiftKey && (ev.key === "ArrowRight" || ev.key === "ArrowUp" || ev.key === "ArrowLeft" || ev.key === "ArrowDown")) {
          ev.preventDefault();
          pushUndoSnapshot();
          const step = (Number(input.step) || 0.01) * 10;
          const dir = ev.key === "ArrowRight" || ev.key === "ArrowUp" ? 1 : -1;
          const min = Number(input.min);
          const max = Number(input.max);
          const next = Math.min(max, Math.max(min, Number(input.value) + dir * step));
          input.value = String(Number(next.toFixed(6)));
          updateSliderDisplay(row);
          refreshPresetModifiedBadges();
          scheduleAutoPreview();
          saveLocalState();
        }
      });

      const readout = row.querySelector(".s-val");
      if (readout) {
        readout.addEventListener("click", () => startInlineEdit(row, input, readout));
      }
    }
  }

  function startInlineEdit(row, input, readout) {
    if (input.disabled) return;
    const editor = document.createElement("input");
    editor.type = "number";
    editor.className = "s-val-input";
    editor.min = input.min;
    editor.max = input.max;
    editor.step = input.step;
    editor.value = input.value;
    readout.replaceWith(editor);
    editor.focus();
    editor.select();

    const finish = (commit) => {
      if (!editor.isConnected) return;
      if (commit) {
        const parsed = Number(editor.value);
        if (Number.isFinite(parsed)) {
          pushUndoSnapshot();
          const min = Number(input.min);
          const max = Number(input.max);
          input.value = String(Math.min(max, Math.max(min, parsed)));
          refreshPresetModifiedBadges();
          if (row.dataset.param === "sub_clean_cutoff_hz") {
            updateSubLegendLabel();
            drawHistogram();
          }
          scheduleAutoPreview();
          saveLocalState();
        }
      }
      editor.replaceWith(readout);
      updateSliderDisplay(row);
    };

    editor.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") {
        ev.preventDefault();
        finish(true);
      } else if (ev.key === "Escape") {
        ev.preventDefault();
        finish(false);
      }
    });
    editor.addEventListener("blur", () => finish(true));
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
    const pct = Math.min(100, Math.max(0, ((val - min) / span) * 100));
    const defPct = Math.min(100, Math.max(0, ((defVal - min) / span) * 100));
    const modified = Math.abs(val - defVal) > step * 0.15;

    row.classList.toggle("is-modified", modified);
    if (readout) {
      readout.textContent = formatValue(param, val);
    }
    input.setAttribute("aria-valuetext", formatValue(param, val));

    const tick = row.querySelector(".range-default-tick");
    if (tick) {
      tick.style.left = `${defPct}%`;
    }

    const lo = Math.min(pct, defPct);
    const hi = Math.max(pct, defPct);
    if (modified) {
      input.style.background = `linear-gradient(to right, #546887 0%, #546887 ${lo}%, #f59e0b ${lo}%, #f59e0b ${hi}%, #546887 ${hi}%, #546887 100%)`;
    } else {
      input.style.background = "#546887";
    }
  }

  function updateAllSliderDisplays() {
    for (const row of sliderRows()) {
      updateSliderDisplay(row);
    }
    updateSubLegendLabel();
  }

  function updateSubLegendLabel() {
    const cutoffEl = document.getElementById("s-sub_clean_cutoff_hz");
    const hz = cutoffEl ? Math.round(Number(cutoffEl.value)) : 100;
    els.legendSubLabel.textContent = `<${hz} Hz Sub-Lock Zone`;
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
      input.step = String(spec[2]);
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

    els.chimeraAlignment.disabled = !isChimera;
    for (const row of sliderRows()) {
      if (row.dataset.group === "chimera") {
        const input = row.querySelector('input[type="range"]');
        if (input) input.disabled = !isChimera;
      }
    }

    updateActionButtonsState();
    drawHistogram();
    saveLocalState();
  }

  function applySculptParams(params) {
    if (!params) return;
    setExtremePhysics(Boolean(params.extreme_physics));

    const macros = params.macros || {};
    const nonlinear = params.nonlinear || {};
    const psycho = params.psycho || {};

    const subUnified = Math.max(macros.sub_lock ?? 0, psycho.sub_clean_strength ?? 0);
    const clashUnified = (macros.blend_clash ?? 0) + (psycho.dissonance_gravity ?? 0);

    els.bypassCeiling.checked = Boolean(params.bypass_ceiling);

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
      macros: {},
      nonlinear: {},
      psycho: {},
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
        params.macros.blend_clash = val;
        params.psycho.dissonance_gravity = 0;
      } else if (params[group]) {
        params[group][param] = val;
      }
    }

    return { params, chimera };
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
    if (state.bypassed.psycho) {
      params.macros.sub_lock = 0;
      params.macros.blend_clash = 0;
    } else if (state.bypassed.macros) {
      params.macros.sub_lock = raw.params.macros.sub_lock;
      params.macros.blend_clash = raw.params.macros.blend_clash;
    }

    const chimera = state.bypassed.chimera ? { ...cDef } : { ...raw.chimera };
    return { params, chimera };
  }

  function collectPayload(extra = {}) {
    const effective = collectEffectiveState();
    return Object.assign(
      {
        mode: state.mode,
        host_id: state.host ? state.host.id : "host",
        donor_id: state.donor ? state.donor.id : "donor",
        preset: state.activePresetSlug || state.activeRecipeSlug || state.mode,
        params: effective.params,
        chimera: effective.chimera,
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

  function paramsDiffer(a, b) {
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

    for (const grp of ["macros", "nonlinear", "psycho"]) {
      const ga = a[grp] || {};
      const gb = b[grp] || {};
      for (const k of Object.keys(gb)) {
        if (["sub_lock", "sub_clean_strength", "blend_clash", "dissonance_gravity"].includes(k)) continue;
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
    for (const btn of els.presetButtons.querySelectorAll(".preset-btn")) {
      const slug = btn.dataset.slug;
      const baseName = btn.dataset.baseName || btn.textContent;
      if (slug === state.activePresetSlug) {
        const preset = state.presets.find((p) => p.slug === slug);
        const mod = preset ? paramsDiffer(raw.params, preset.params) : false;
        btn.classList.add("active");
        btn.textContent = mod ? `${baseName} (modified)` : baseName;
      } else {
        btn.classList.remove("active");
        btn.textContent = baseName;
      }
    }

    for (const btn of els.recipeButtons.querySelectorAll(".preset-btn")) {
      const slug = btn.dataset.slug;
      const baseName = btn.dataset.baseName || btn.textContent;
      if (slug === state.activeRecipeSlug) {
        const recipe = state.chimeraRecipes.find((r) => r.slug === slug);
        const mod = recipe
          ? paramsDiffer(raw.params, recipe.params) || chimeraDiffers(raw.chimera, recipe.chimera)
          : false;
        btn.classList.add("active");
        btn.textContent = mod ? `${baseName} (modified)` : baseName;
      } else {
        btn.classList.remove("active");
        btn.textContent = baseName;
      }
    }
  }

  function pushUndoSnapshot() {
    state.undoStack.push(JSON.stringify(collectRawState()));
    if (state.undoStack.length > 40) state.undoStack.shift();
    state.redoStack.length = 0;
    updateHistoryButtons();
  }

  function updateHistoryButtons() {
    els.undoBtn.disabled = state.undoStack.length === 0;
    els.redoBtn.disabled = state.redoStack.length === 0;
  }

  function undoParamEdit() {
    if (state.undoStack.length === 0) return;
    state.redoStack.push(JSON.stringify(collectRawState()));
    const prev = JSON.parse(state.undoStack.pop());
    applySculptParams(prev.params);
    applyChimeraParams(prev.chimera);
    updateHistoryButtons();
    scheduleAutoPreview();
    saveLocalState();
  }

  function redoParamEdit() {
    if (state.redoStack.length === 0) return;
    state.undoStack.push(JSON.stringify(collectRawState()));
    const next = JSON.parse(state.redoStack.pop());
    applySculptParams(next.params);
    applyChimeraParams(next.chimera);
    updateHistoryButtons();
    scheduleAutoPreview();
    saveLocalState();
  }

  function renderTelemetry(slotData) {
    if (!slotData || !slotData.profile) return;
    const p = slotData.profile;
    const r = state.sculptedRatios;

    const tonalPct = `${(p.tonal_energy_ratio * 100).toFixed(1)}%`;
    const transBase = `${p.transient_density_hz.toFixed(2)} Hz · ${((p.transient_energy_ratio ?? 0) * 100).toFixed(1)}%`;
    const dustPct = `${(p.dust_energy_ratio * 100).toFixed(1)}%`;
    const roughBase = p.roughness_index.toFixed(4);

    if (r) {
      els.mTonal.textContent = `${tonalPct} → ${(r[0] * 100).toFixed(1)}%`;
      els.mTransient.textContent = `${p.transient_density_hz.toFixed(2)} Hz · ${(r[1] * 100).toFixed(1)}%`;
      els.mDust.textContent = `${dustPct} → ${(r[2] * 100).toFixed(1)}%`;
      els.mRoughness.textContent = `${roughBase} → ${r[3].toFixed(4)}`;
    } else {
      els.mTonal.textContent = tonalPct;
      els.mTransient.textContent = transBase;
      els.mDust.textContent = dustPct;
      els.mRoughness.textContent = roughBase;
    }

    els.mCentroid.textContent = `${p.mean_erb_centroid.toFixed(2)} ERB`;
    els.mSpread.textContent = `${p.spectral_spread_erb.toFixed(2)} ERB`;
    els.mDrift.textContent = p.drift_volatility.toFixed(4);
    els.mSub.textContent = `${(p.sub_bass_ratio * 100).toFixed(1)}%`;
  }

  function updateGainStagingStrip() {
    if (state.host) {
      els.gsIn.textContent = `${state.host.peak_dbfs.toFixed(1)} / ${state.host.rms_dbfs.toFixed(1)} dBFS`;
    } else {
      els.gsIn.textContent = "-- / -- dBFS";
    }

    if (state.outputTelemetry) {
      const o = state.outputTelemetry;
      els.gsOut.textContent = `${o.peakDbfs.toFixed(1)} / ${o.rmsDbfs.toFixed(1)} dBFS`;
      els.gsDur.textContent = `${o.durationSec.toFixed(2)} s`;
      if (els.bypassCeiling.checked) {
        els.gsCeiling.textContent = "Bypassed (32-bit Float)";
        els.gsCeiling.classList.remove("is-limiting");
      } else if (o.ceilingSamples > 0) {
        els.gsCeiling.textContent = `Limiting (${o.ceilingSamples} samples)`;
        els.gsCeiling.classList.add("is-limiting");
      } else {
        els.gsCeiling.textContent = "Clean Headroom";
        els.gsCeiling.classList.remove("is-limiting");
      }
    } else {
      els.gsOut.textContent = "-- / -- dBFS";
      els.gsDur.textContent = "--";
      els.gsCeiling.textContent = "Waiting";
      els.gsCeiling.classList.remove("is-limiting");
    }
  }

  function subZoneRatio(numBands) {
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
    const erb = (hz) => 21.4 * Math.log10(0.00437 * hz + 1);
    const eMin = erb(20);
    const eMax = erb(22050);
    return Math.min(1, Math.max(0.02, (erb(cutoffHz) - eMin) / (eMax - eMin)));
  }

  function bandToDb(val, refMax) {
    if (!val || val <= 0 || !refMax || refMax <= 0) return -60;
    const ratio = val / refMax;
    if (ratio <= 1e-3) return -60;
    return Math.max(-60, Math.min(0, 20 * Math.log10(ratio)));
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

    const padL = 38;
    const padR = 12;
    const padT = 12;
    const padB = 24;
    const w = cssWidth - padL - padR;
    const h = cssHeight - padT - padB;

    // Background grid + Y-axis dB ticks
    const dbTicks = [0, -12, -24, -36, -48];
    ctx.strokeStyle = "#1f2a3d";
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

    if (state.canvasView === "waveform") {
      drawWaveformView(ctx, padL, padT, w, h, cssWidth, cssHeight);
      ctx.restore();
      return;
    }

    const hostHist = state.host?.profile?.band_energy_histogram || [];
    const sculptedHist = state.sculptedHistogram || [];
    const donorHist = state.donor?.profile?.band_energy_histogram || [];
    const numBands = Math.max(hostHist.length, sculptedHist.length, donorHist.length, 48);

    // Dynamic green Sub-Lock zone bound to Sub Cutoff (Hz)
    const subRatio = subZoneRatio(numBands);
    const subWidth = subRatio * w;
    ctx.fillStyle = "rgba(16, 185, 129, 0.11)";
    ctx.fillRect(padL, padT, subWidth, h);
    ctx.strokeStyle = "rgba(16, 185, 129, 0.55)";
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

    if (state.hoverIndex !== null && state.hoverIndex >= 0 && state.hoverIndex < numBands) {
      const step = w / numBands;
      const hx = padL + (state.hoverIndex + 0.5) * step;
      ctx.strokeStyle = "rgba(237, 242, 250, 0.45)";
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(hx, padT);
      ctx.lineTo(hx, padT + h);
      ctx.stroke();
    }

    if (hostHist.length === 0 && donorHist.length === 0) {
      ctx.fillStyle = "#9aa9c0";
      ctx.font = "12px ui-monospace, monospace";
      ctx.textAlign = "center";
      ctx.fillText("Load Host or Donor audio to inspect the 48-band ERB energy profile", padL + w / 2, padT + h / 2);
    }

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

    ctx.restore();
  }

  function drawWaveformView(ctx, padL, padT, w, h, cssWidth, cssHeight) {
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
    const shared = Math.max(maxIn, maxOut, 1e-6);
    const refIn = state.scaleMode === "shared" ? shared : maxIn;
    const refOut = state.scaleMode === "shared" ? shared : maxOut;

    const midY = padT + h * 0.5;
    const step = w / bins.length;
    const barW = Math.max(2, step - 2);

    ctx.fillStyle = "rgba(56, 189, 248, 0.55)";
    for (let i = 0; i < bins.length; i++) {
      const amp = Math.min(1, bins[i].inPeak / refIn);
      const bh = amp * (h * 0.46);
      ctx.fillRect(padL + i * step + 1, midY - bh, barW, bh * 2);
    }

    ctx.strokeStyle = "#f43f5e";
    ctx.lineWidth = 2;
    ctx.beginPath();
    for (let i = 0; i < bins.length; i++) {
      const amp = Math.min(1, bins[i].outPeak / refOut);
      const x = padL + i * step + step * 0.5;
      const y = midY - amp * (h * 0.46);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();

    if (state.hoverIndex !== null && state.hoverIndex >= 0 && state.hoverIndex < bins.length) {
      const hx = padL + (state.hoverIndex + 0.5) * step;
      ctx.strokeStyle = "rgba(237, 242, 250, 0.5)";
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(hx, padT);
      ctx.lineTo(hx, padT + h);
      ctx.stroke();
    }

    ctx.fillStyle = "#9aa9c0";
    ctx.font = "10px ui-monospace, monospace";
    ctx.textAlign = "center";
    ctx.fillText("Start", padL + 16, cssHeight - 7);
    ctx.fillText("Mid", padL + w * 0.5, cssHeight - 7);
    ctx.fillText("End", cssWidth - 20, cssHeight - 7);
  }

  function handleCanvasHover(ev) {
    const rect = els.canvas.getBoundingClientRect();
    const padL = 38;
    const padR = 12;
    const w = Math.max(1, rect.width - padL - padR);
    const relX = ev.clientX - rect.left - padL;
    if (relX < 0 || relX > w) {
      state.hoverIndex = null;
      els.canvasHoverReadout.textContent = "Hover over the spectrum or waveform to inspect exact band Hz, ERB, and Input vs Sculpted dB.";
      drawHistogram();
      return;
    }

    if (state.canvasView === "waveform") {
      const bins = state.waveformEnvelope || [];
      if (bins.length === 0) return;
      const idx = Math.min(bins.length - 1, Math.max(0, Math.floor((relX / w) * bins.length)));
      state.hoverIndex = idx;
      const b = bins[idx];
      const inDb = b.inPeak > 1e-6 ? (20 * Math.log10(b.inPeak)).toFixed(1) : "-120.0";
      const outDb = b.outPeak > 1e-6 ? (20 * Math.log10(b.outPeak)).toFixed(1) : "-120.0";
      els.canvasHoverReadout.textContent = `Bin ${idx + 1}/64 · Input Peak: ${inDb} dBFS · Sculpted Peak: ${outDb} dBFS`;
      drawHistogram();
      return;
    }

    const hostHist = state.host?.profile?.band_energy_histogram || [];
    const sculptedHist = state.sculptedHistogram || [];
    const numBands = Math.max(hostHist.length, sculptedHist.length, 48);
    const idx = Math.min(numBands - 1, Math.max(0, Math.floor((relX / w) * numBands)));
    state.hoverIndex = idx;

    const hz = state.host?.band_center_hz?.[idx];
    const erb = state.host?.band_center_erb?.[idx];
    const maxHost = hostHist.reduce((m, v) => Math.max(m, v), 1e-9);
    const maxSculpted = sculptedHist.reduce((m, v) => Math.max(m, v), 1e-9);
    const inDb = hostHist.length > idx ? bandToDb(hostHist[idx], maxHost).toFixed(1) : "--";
    const outDb = sculptedHist.length > idx ? bandToDb(sculptedHist[idx], maxSculpted).toFixed(1) : "--";
    const hzTxt = typeof hz === "number" ? `${hz.toFixed(0)} Hz` : `Band ${idx + 1}`;
    const erbTxt = typeof erb === "number" ? `${erb.toFixed(2)} ERB` : "-- ERB";
    els.canvasHoverReadout.textContent = `${hzTxt} (${erbTxt}) · Input: ${inDb} dB · Sculpted: ${outDb} dB`;
    drawHistogram();
  }

  function updateActionButtonsState() {
    const hasHost = Boolean(state.host);
    const readyToRender = hasHost && (state.mode === "single" || Boolean(state.donor));

    els.playHostRawBtn.disabled = !hasHost;
    els.playDonorRawBtn.disabled = !Boolean(state.donor);
    els.swapSlotsBtn.disabled = !(hasHost || Boolean(state.donor));

    els.renderPreviewBtn.disabled = !readyToRender;
    els.playPauseBtn.disabled = !readyToRender && !els.previewAudio.src;
    els.abToggleBtn.disabled = !hasHost || !state.previewBlobUrl;
    els.exportStemsBtn.disabled = !readyToRender;
    els.bounceHostBtn.disabled = !readyToRender;
    els.bounceDonorBtn.disabled = !readyToRender;
    els.export16Btn.disabled = !readyToRender;
    els.export24Btn.disabled = !readyToRender;
    els.export32Btn.disabled = !readyToRender;
    els.undoBounceBtn.disabled = !(state.host?.can_undo || state.donor?.can_undo);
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
        ? "No host analyzed yet."
        : "Optional in Single mode; required for Chimera Layer Blend.";
      if (slot === "host") {
        state.dryBlobUrl = null;
        state.sculptedHistogram = [];
        state.sculptedRatios = null;
        state.waveformEnvelope = [];
        state.outputTelemetry = null;
      }
      updateActionButtonsState();
      updateGainStagingStrip();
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

    if (slot === "host" || !state.host) {
      if (slot === "host") {
        state.dryBlobUrl = `/api/original?slot=host&t=${Date.now()}`;
        state.sculptedHistogram = [];
        state.sculptedRatios = null;
        state.waveformEnvelope = [];
        state.outputTelemetry = null;
      }
      renderTelemetry(data);
    }
    updateGainStagingStrip();
    updateActionButtonsState();
    drawHistogram();
  }

  async function analyzeFixture(slot, pathOverride = null, recMaxSec = null) {
    clearError();
    const selectEl = slot === "host" ? els.hostFixture : els.donorFixture;
    const maxSecEl = slot === "host" ? els.hostMaxSec : els.donorMaxSec;
    const path = pathOverride || selectEl.value;
    if (!path) return;

    if (recMaxSec !== null && Number.isFinite(recMaxSec)) {
      maxSecEl.value = String(recMaxSec);
    }
    const maxSeconds = Number(maxSecEl.value) || 0;

    setStatus("busy", `Analyzing ${slot}...`);
    try {
      const res = await fetch("/api/analyze", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ path, slot, max_seconds: maxSeconds }),
      });
      const json = await res.json();
      if (!res.ok) throw new Error(json.error || `HTTP ${res.status}`);

      updateSlotUi(slot, json);
      setStatus("ok", `${slot.toUpperCase()} analyzed`);
      if (els.autoPreview.checked && state.host && (state.mode === "single" || state.donor)) {
        await renderPreview();
      }
    } catch (err) {
      showError(`Analyze failed: ${err.message}`, () => analyzeFixture(slot, pathOverride, recMaxSec));
    }
  }

  async function uploadSlotFile(slot, file) {
    if (!file) return;
    clearError();
    const ext = (file.name.split(".").pop() || "").toLowerCase();
    if (!ALLOWED_EXTS.has(ext)) {
      showError(`Unsupported file type '.${ext}'. Supported: .wav, .m4a, .flac, .aif, .aiff, .mp3`);
      return;
    }
    if (file.size > MAX_UPLOAD_BYTES) {
      showError(`File '${file.name}' exceeds the 50 MB Workbench upload limit.`);
      return;
    }

    const maxSecEl = slot === "host" ? els.hostMaxSec : els.donorMaxSec;
    const maxSeconds = Number(maxSecEl.value) || 0;

    setStatus("busy", `Uploading ${file.name}...`);
    try {
      const bytes = await file.arrayBuffer();
      const url = `/api/upload?slot=${encodeURIComponent(slot)}&name=${encodeURIComponent(file.name)}&max_seconds=${encodeURIComponent(maxSeconds)}`;
      const res = await fetch(url, {
        method: "POST",
        headers: { "Content-Type": "application/octet-stream" },
        body: bytes,
      });
      const json = await res.json();
      if (!res.ok) throw new Error(json.error || `HTTP ${res.status}`);

      updateSlotUi(slot, json);
      setStatus("ok", `${slot.toUpperCase()} uploaded`);
      if (els.autoPreview.checked && state.host && (state.mode === "single" || state.donor)) {
        await renderPreview();
      }
    } catch (err) {
      showError(`Upload failed: ${err.message}`, () => uploadSlotFile(slot, file));
    }
  }

  async function swapSlots() {
    clearError();
    setStatus("busy", "Swapping Host ↔ Donor...");
    try {
      const res = await fetch("/api/swap", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ slot_a: "host", slot_b: "donor" }),
      });
      const json = await res.json();
      if (!res.ok) throw new Error(json.error || `HTTP ${res.status}`);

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

  function ensureGainNode() {
    if (state.gainNode) return;
    const AudioContextCtor = window.AudioContext || window.webkitAudioContext;
    if (!AudioContextCtor) return;
    try {
      state.audioCtx = new AudioContextCtor();
      const src = state.audioCtx.createMediaElementSource(els.previewAudio);
      state.gainNode = state.audioCtx.createGain();
      src.connect(state.gainNode);
      state.gainNode.connect(state.audioCtx.destination);
    } catch {
      state.audioCtx = null;
      state.gainNode = null;
    }
  }

  function applyPlaybackGainMatch() {
    let gain = 1.0;
    if (els.rmsLevelMatch.checked && state.host && state.outputTelemetry) {
      const diffDb = state.abMode === "dry"
        ? state.outputTelemetry.rmsDbfs - state.host.rms_dbfs
        : 0;
      gain = Math.min(3.5, Math.max(0.15, Math.pow(10, diffDb / 20)));
    }
    if (state.gainNode && state.audioCtx) {
      state.gainNode.gain.setTargetAtTime(gain, state.audioCtx.currentTime, 0.015);
    } else {
      els.previewAudio.volume = Math.min(1.0, gain);
    }
  }

  function setAudioSourcePreservingPlayhead(url, shouldAutoResume) {
    if (!url) return;
    const prevTime = els.previewAudio.currentTime || 0;
    const wasPlaying = !els.previewAudio.paused || shouldAutoResume;
    els.previewAudio.loop = els.loopToggle.checked;
    els.previewAudio.src = url;
    els.previewAudio.addEventListener(
      "loadedmetadata",
      () => {
        if (Number.isFinite(els.previewAudio.duration) && els.previewAudio.duration > 0) {
          els.previewAudio.currentTime = Math.min(prevTime, Math.max(0, els.previewAudio.duration - 0.02));
        }
        applyPlaybackGainMatch();
        if (wasPlaying) {
          if (state.audioCtx && state.audioCtx.state === "suspended") {
            state.audioCtx.resume().catch(() => {});
          }
          els.previewAudio.play().catch(() => {});
        }
      },
      { once: true }
    );
  }

  function setAbMode(nextMode) {
    state.abMode = nextMode === "dry" ? "dry" : "wet";
    const isDry = state.abMode === "dry";
    els.abToggleBtn.setAttribute("aria-pressed", String(isDry));
    els.abToggleBtn.textContent = isDry ? "Dry (Original)" : "Wet (Sculpted)";
    const targetUrl = isDry ? state.dryBlobUrl : state.previewBlobUrl;
    if (targetUrl) {
      setAudioSourcePreservingPlayhead(targetUrl, !els.previewAudio.paused);
    }
  }

  function scheduleAutoPreview() {
    if (!els.autoPreview.checked) return;
    if (!state.host) return;
    if (state.mode === "chimera" && !state.donor) return;

    clearTimeout(state.previewTimer);
    state.previewTimer = setTimeout(() => {
      renderPreview();
    }, 180);
  }

  async function renderPreview() {
    if (!state.host) {
      showError("Load Host audio first");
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
    state.previewAbort = new AbortController();

    setStatus("busy", "Rendering preview...");
    try {
      const res = await fetch("/api/preview", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(collectPayload()),
        signal: state.previewAbort.signal,
      });

      if (res.status === 499) {
        return;
      }
      if (!res.ok) {
        const errJson = await res.json().catch(() => ({}));
        throw new Error(errJson.error || `HTTP ${res.status}`);
      }

      const ms = res.headers.get("X-Render-Ms") || "--";
      const durSec = Number(res.headers.get("X-Output-Duration-Sec") || "0");
      const peakDbfs = Number(res.headers.get("X-Output-Peak-Dbfs") || "-300");
      const rmsDbfs = Number(res.headers.get("X-Output-Rms-Dbfs") || "-300");
      const ceilingSamples = Number(res.headers.get("X-Ceiling-Samples") || "0");

      const histRaw = res.headers.get("X-Sculpted-Histogram") || "";
      state.sculptedHistogram = histRaw
        ? histRaw.split(",").map((s) => Number(s) || 0)
        : [];

      const ratiosRaw = res.headers.get("X-Sculpted-Ratios") || "";
      state.sculptedRatios = ratiosRaw
        ? ratiosRaw.split(",").map((s) => Number(s) || 0)
        : null;

      const wfRaw = res.headers.get("X-Waveform-Envelope") || "";
      state.waveformEnvelope = wfRaw
        ? wfRaw.split(",").map((pair) => {
            const [a, b] = pair.split(":");
            return { inPeak: Number(a) || 0, outPeak: Number(b) || 0 };
          })
        : [];

      state.outputTelemetry = { durationSec: durSec, peakDbfs, rmsDbfs, ceilingSamples };

      const wavBlob = await res.blob();
      if (state.previewBlobUrl) {
        URL.revokeObjectURL(state.previewBlobUrl);
      }
      state.previewBlobUrl = URL.createObjectURL(wavBlob);

      if (state.abMode === "wet") {
        setAudioSourcePreservingPlayhead(state.previewBlobUrl, !els.previewAudio.paused);
      }

      els.renderMs.textContent = `Render: ${ms} ms`;
      renderTelemetry(state.host);
      updateGainStagingStrip();
      updateActionButtonsState();
      drawHistogram();
      setStatus("ok", "Preview ready");
    } catch (err) {
      if (err.name === "AbortError") return;
      showError(`Preview failed: ${err.message}`, renderPreview);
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
      showError("Load Host audio first");
      return;
    }
    if (state.mode === "chimera" && !state.donor) {
      showError("Load Donor audio for Chimera mode");
      return;
    }

    clearError();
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
      if (!res.ok) throw new Error(json.error || `HTTP ${res.status}`);

      if (json.download_url) {
        triggerBrowserDownload(json.download_url, json.filename);
      }

      els.exportStatus.innerHTML = "";
      const summary = document.createElement("span");
      summary.textContent = `Exported (${json.bit_depth}-bit, ${(json.bytes / 1024).toFixed(1)} KB, ${json.duration_sec.toFixed(2)}s, ${json.peak_dbfs.toFixed(1)} dBFS):`;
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
      await loadFixtures();
    } catch (err) {
      showError(`Export failed: ${err.message}`, () => exportWav(bitDepth));
    }
  }

  async function exportThreeStems() {
    if (!state.host) return;
    clearError();
    setStatus("busy", "Exporting 3 stems (Body, Hits, Dust)...");
    els.exportStatus.textContent = "";
    try {
      const payload = collectPayload({
        bit_depth: 24,
        base_name: els.exportFilename.value.trim(),
      });
      const res = await fetch("/api/export-stems", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      });
      const json = await res.json();
      if (!res.ok) throw new Error(json.error || `HTTP ${res.status}`);

      const stems = json.stems || [];
      stems.forEach((stem, idx) => {
        if (stem.download_url) {
          setTimeout(() => triggerBrowserDownload(stem.download_url, stem.filename), idx * 260);
        }
      });

      els.exportStatus.innerHTML = "";
      const lbl = document.createElement("span");
      lbl.textContent = "Exported 3 stems:";
      els.exportStatus.appendChild(lbl);
      for (const stem of stems) {
        const link = document.createElement("a");
        link.href = stem.download_url;
        link.download = stem.filename;
        link.textContent = `${stem.layer.toUpperCase()} (${(stem.bytes / 1024).toFixed(0)} KB)`;
        els.exportStatus.appendChild(link);
      }
      setStatus("ok", "Exported 3 stems");
      await loadFixtures();
    } catch (err) {
      showError(`Stem export failed: ${err.message}`, exportThreeStems);
    }
  }

  async function bounceToSlot(targetSlot) {
    if (!state.host) return;
    clearError();
    setStatus("busy", `Bouncing into ${targetSlot}...`);
    try {
      const label = state.activePresetSlug || state.activeRecipeSlug || `Bounce (${state.mode})`;
      const payload = collectPayload({ target_slot: targetSlot, label });
      const res = await fetch("/api/bounce", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      });
      const json = await res.json();
      if (!res.ok) throw new Error(json.error || `HTTP ${res.status}`);

      updateSlotUi(targetSlot, json);
      if (els.resetAfterBounce.checked) {
        resetAllParameters(false);
      }
      setStatus("ok", `Bounced to ${targetSlot.toUpperCase()}`);
      if (els.autoPreview.checked && state.host && (state.mode === "single" || state.donor)) {
        await renderPreview();
      }
    } catch (err) {
      showError(`Bounce failed: ${err.message}`, () => bounceToSlot(targetSlot));
    }
  }

  async function undoBounce() {
    const slot = state.host?.can_undo ? "host" : state.donor?.can_undo ? "donor" : null;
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
      if (!res.ok) throw new Error(json.error || `HTTP ${res.status}`);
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
    pushUndoSnapshot();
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
    if (chamber === "output") els.bypassCeiling.checked = false;
    updateAllSliderDisplays();
    refreshPresetModifiedBadges();
    scheduleAutoPreview();
    saveLocalState();
  }

  function resetAllParameters(recordUndo = true) {
    if (recordUndo) pushUndoSnapshot();
    state.activePresetSlug = null;
    state.activeRecipeSlug = null;
    if (state.defaults) applySculptParams(state.defaults);
    resetChimeraDefaults();
    refreshPresetModifiedBadges();
    if (recordUndo) scheduleAutoPreview();
    saveLocalState();
  }

  function mutateParameters() {
    pushUndoSnapshot();
    for (const row of sliderRows()) {
      if (row.dataset.group === "chimera" && state.mode !== "chimera") continue;
      if (row.dataset.param === "output_gain_db") continue;
      const input = row.querySelector('input[type="range"]');
      if (!input || input.disabled) continue;
      const min = Number(input.min);
      const max = Number(input.max);
      const step = Number(input.step) || 0.01;
      const cur = Number(input.value);
      const jitter = (Math.random() * 2 - 1) * 0.1 * (max - min);
      const next = Math.min(max, Math.max(min, Math.round((cur + jitter) / step) * step));
      input.value = String(Number(next.toFixed(4)));
    }
    updateAllSliderDisplays();
    refreshPresetModifiedBadges();
    scheduleAutoPreview();
    saveLocalState();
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
    // Shift+click overwrites snapshot; regular click recalls it.
    pushUndoSnapshot();
    const parsed = JSON.parse(existing);
    applySculptParams(parsed.params);
    applyChimeraParams(parsed.chimera);
    scheduleAutoPreview();
    saveLocalState();
    setStatus("ok", `Recalled Snapshot ${slotKey}`);
  }

  function buildCliCommand() {
    const eff = collectEffectiveState();
    const p = eff.params;
    const c = eff.chimera;
    const m = p.macros;
    const n = p.nonlinear;
    const y = p.psycho;

    const hostPath = state.host?.path || "demo:corner1_percussive";
    const donorPath = state.donor?.path || "demo:corner2_polyphonic";
    const parts = ["sacredwaves"];
    if (state.mode === "chimera") {
      parts.push("chimera", JSON.stringify(hostPath), JSON.stringify(donorPath));
      parts.push("--align", c.alignment || "loop");
      if (c.body_from_donor) parts.push("--body", c.body_from_donor.toFixed(3));
      if (c.drift_from_donor) parts.push("--drift", c.drift_from_donor.toFixed(3));
      if (c.transients_from_donor) parts.push("--transients", c.transients_from_donor.toFixed(3));
      if (c.dust_from_donor) parts.push("--dust", c.dust_from_donor.toFixed(3));
    } else {
      parts.push("sculpt", JSON.stringify(hostPath));
      if (Math.abs(m.micro_drift_scale - 1) > 1e-4) parts.push("--drift", m.micro_drift_scale.toFixed(3));
    }
    parts.push("-o", "out.wav");
    if (Math.abs(m.pitch_shift_erb) > 1e-4) parts.push("--pitch-erb", m.pitch_shift_erb.toFixed(3));
    if (Math.abs(m.dispersion_stretch - 1) > 1e-4) parts.push("--dispersion", m.dispersion_stretch.toFixed(3));
    if (Math.abs(m.time_stretch - 1) > 1e-4) parts.push("--time-stretch", m.time_stretch.toFixed(3));
    if (Math.abs(m.tone_body_tilt) > 1e-4) parts.push("--tone-tilt", m.tone_body_tilt.toFixed(3));
    if (Math.abs(m.hit_punch - 1) > 1e-4) parts.push("--punch", m.hit_punch.toFixed(3));
    if (Math.abs(m.tonal_mix - 1) > 1e-4) parts.push("--tonal-mix", m.tonal_mix.toFixed(3));
    if (Math.abs(m.dust_mix - 1) > 1e-4) parts.push("--dust-mix", m.dust_mix.toFixed(3));
    if (m.sub_lock > 1e-4) parts.push("--sub-lock", m.sub_lock.toFixed(3), "--sub-clean-cutoff", String(Math.round(y.sub_clean_cutoff_hz)));
    if (Math.abs(m.blend_clash) > 1e-4) parts.push("--blend-clash", m.blend_clash.toFixed(3));
    if (n.squeeze_amount > 1e-4) parts.push("--squeeze", n.squeeze_amount.toFixed(3), "--squeeze-ratio", n.squeeze_ratio.toFixed(2));
    if (n.warmth_drive > 1e-4) parts.push("--warmth", n.warmth_drive.toFixed(3), "--asymmetry", n.warmth_asymmetry.toFixed(3));
    if (n.fracture_steps > 1e-4) parts.push("--fracture", n.fracture_steps.toFixed(3));
    if (n.transient_duck_tonal > 1e-4) parts.push("--duck", n.transient_duck_tonal.toFixed(3));
    if (n.tonal_excite_dust > 1e-4) parts.push("--shimmer", n.tonal_excite_dust.toFixed(3));
    if (Math.abs(n.tonal_nonlinear - 1) > 1e-4) parts.push("--tonal-nl", n.tonal_nonlinear.toFixed(3));
    if (Math.abs(n.transient_nonlinear - 1) > 1e-4) parts.push("--transient-nl", n.transient_nonlinear.toFixed(3));
    if (Math.abs(n.dust_nonlinear - 1) > 1e-4) parts.push("--dust-nl", n.dust_nonlinear.toFixed(3));
    if (n.duck_dust > 1e-4) parts.push("--duck-dust", n.duck_dust.toFixed(3));
    if (y.roughness_boost > 1e-4) parts.push("--roughness", y.roughness_boost.toFixed(3));
    if (y.missing_fundamental > 1e-4) parts.push("--missing-fund", y.missing_fundamental.toFixed(3));
    if (Math.abs(p.output_gain_db) > 1e-4) parts.push("--output-gain-db", p.output_gain_db.toFixed(2));
    if (p.bypass_ceiling) parts.push("--bypass-ceiling");
    if (p.extreme_physics) parts.push("--extreme");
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

  function exportJsonPatch() {
    const raw = collectRawState();
    const patch = { schema_version: 1, mode: state.mode, params: raw.params, chimera: raw.chimera };
    const blob = new Blob([JSON.stringify(patch, null, 2)], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    triggerBrowserDownload(url, "sacredwaves_patch.json");
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  async function importJsonPatchFile(file) {
    if (!file) return;
    try {
      const txt = await file.text();
      const parsed = JSON.parse(txt);
      pushUndoSnapshot();
      const params = parsed.params || parsed;
      applySculptParams(params);
      if (parsed.chimera) {
        applyChimeraParams(parsed.chimera);
        if (state.mode !== "chimera") setMode("chimera");
      }
      scheduleAutoPreview();
      saveLocalState();
      setStatus("ok", `Imported ${file.name}`);
    } catch (err) {
      showError(`Invalid JSON patch: ${err.message}`);
    }
  }

  function saveLocalState() {
    try {
      const raw = collectRawState();
      const payload = {
        mode: state.mode,
        params: raw.params,
        chimera: raw.chimera,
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
      if (typeof saved.autoPreview === "boolean") els.autoPreview.checked = saved.autoPreview;
      if (typeof saved.rmsMatch === "boolean") els.rmsLevelMatch.checked = saved.rmsMatch;
      if (typeof saved.loop === "boolean") els.loopToggle.checked = saved.loop;
      if (saved.canvasView === "waveform" || saved.canvasView === "spectrum") {
        setCanvasView(saved.canvasView, false);
      }
      if (saved.scaleMode === "shared" || saved.scaleMode === "peak") {
        setScaleMode(saved.scaleMode, false);
      }
      if (saved.params) applySculptParams(saved.params);
      if (saved.chimera) applyChimeraParams(saved.chimera);
      if (saved.mode) setMode(saved.mode);
    } catch {
      // Ignore malformed stored state.
    }
  }

  function setCanvasView(view, persist = true) {
    state.canvasView = view === "waveform" ? "waveform" : "spectrum";
    const isSpec = state.canvasView === "spectrum";
    els.viewSpectrumBtn.classList.toggle("active", isSpec);
    els.viewSpectrumBtn.setAttribute("aria-pressed", String(isSpec));
    els.viewWaveformBtn.classList.toggle("active", !isSpec);
    els.viewWaveformBtn.setAttribute("aria-pressed", String(!isSpec));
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

  async function loadBuiltInDemo() {
    await analyzeFixture("host", "demo:corner1_percussive", 0);
    await analyzeFixture("donor", "demo:corner2_polyphonic", 0);
    els.onboardingBanner.hidden = true;
    saveLocalState();
  }

  async function loadPresets() {
    const res = await fetch("/api/presets");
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
      btn.addEventListener("click", () => {
        pushUndoSnapshot();
        state.activePresetSlug = preset.slug;
        state.activeRecipeSlug = null;
        applySculptParams(preset.params);
        scheduleAutoPreview();
        saveLocalState();
      });
      els.presetButtons.appendChild(btn);
    }

    els.recipeButtons.innerHTML = "";
    for (const recipe of state.chimeraRecipes) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "preset-btn";
      btn.textContent = recipe.name;
      btn.dataset.baseName = recipe.name;
      btn.title = recipe.description;
      btn.dataset.slug = recipe.slug;
      btn.addEventListener("click", async () => {
        pushUndoSnapshot();
        state.activeRecipeSlug = recipe.slug;
        state.activePresetSlug = null;
        if (state.mode !== "chimera") setMode("chimera");
        applySculptParams(recipe.params);
        applyChimeraParams(recipe.chimera);
        if (!state.host) await analyzeFixture("host", "demo:corner2_polyphonic", 0);
        if (!state.donor) await analyzeFixture("donor", "demo:corner1_percussive", 0);
        scheduleAutoPreview();
        saveLocalState();
      });
      els.recipeButtons.appendChild(btn);
    }
  }

  async function loadFixtures() {
    const res = await fetch("/api/fixtures");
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
            analyzeFixture(slot, f.path, f.recommended_max_seconds);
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

  function setupDropZone(panel, slot) {
    panel.addEventListener("dragenter", (ev) => {
      ev.preventDefault();
      panel.classList.add("is-dragover");
    });
    panel.addEventListener("dragover", (ev) => {
      ev.preventDefault();
      panel.classList.add("is-dragover");
    });
    panel.addEventListener("dragleave", (ev) => {
      if (!panel.contains(ev.relatedTarget)) {
        panel.classList.remove("is-dragover");
      }
    });
    panel.addEventListener("drop", (ev) => {
      ev.preventDefault();
      panel.classList.remove("is-dragover");
      const file = ev.dataTransfer?.files?.[0];
      if (file) uploadSlotFile(slot, file);
    });
  }

  function togglePlayPause() {
    ensureGainNode();
    if (state.audioCtx && state.audioCtx.state === "suspended") {
      state.audioCtx.resume().catch(() => {});
    }
    if (!els.previewAudio.src) {
      renderPreview().then(() => {
        if (els.previewAudio.src) els.previewAudio.play().catch(() => {});
      });
      return;
    }
    if (els.previewAudio.paused) {
      els.previewAudio.play().catch(() => {});
    } else {
      els.previewAudio.pause();
    }
  }

  function updateSoloMuteUi() {
    for (const btn of document.querySelectorAll(".solo-btn")) {
      const layer = btn.dataset.layer;
      btn.setAttribute("aria-pressed", String(Boolean(state.solo[layer])));
    }
    for (const btn of document.querySelectorAll(".mute-btn")) {
      const layer = btn.dataset.layer;
      btn.setAttribute("aria-pressed", String(Boolean(state.mute[layer])));
    }
  }

  function toggleSolo(layer) {
    state.solo[layer] = !state.solo[layer];
    updateSoloMuteUi();
    scheduleAutoPreview();
  }

  function toggleMute(layer) {
    state.mute[layer] = !state.mute[layer];
    updateSoloMuteUi();
    scheduleAutoPreview();
  }

  function bindEvents() {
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

    els.extremeCheck.addEventListener("change", () => {
      pushUndoSnapshot();
      setExtremePhysics(els.extremeCheck.checked);
      refreshPresetModifiedBadges();
      scheduleAutoPreview();
      saveLocalState();
    });

    els.loadDemoCta.addEventListener("click", loadBuiltInDemo);
    els.dismissOnboardingBtn.addEventListener("click", () => {
      els.onboardingBanner.hidden = true;
      saveLocalState();
    });

    els.errorDismissBtn.addEventListener("click", clearError);
    els.errorRetryBtn.addEventListener("click", () => {
      if (typeof state.lastFailedAction === "function") state.lastFailedAction();
    });

    els.hostLoadBtn.addEventListener("click", () => analyzeFixture("host"));
    els.donorLoadBtn.addEventListener("click", () => analyzeFixture("donor"));
    els.swapSlotsBtn.addEventListener("click", swapSlots);

    els.playHostRawBtn.addEventListener("click", () => {
      ensureGainNode();
      setAudioSourcePreservingPlayhead(`/api/original?slot=host&t=${Date.now()}`, true);
    });
    els.playDonorRawBtn.addEventListener("click", () => {
      ensureGainNode();
      setAudioSourcePreservingPlayhead(`/api/original?slot=donor&t=${Date.now()}`, true);
    });

    els.hostFile.addEventListener("change", (e) => {
      const f = e.target.files?.[0];
      if (f) uploadSlotFile("host", f);
      e.target.value = "";
    });
    els.donorFile.addEventListener("change", (e) => {
      const f = e.target.files?.[0];
      if (f) uploadSlotFile("donor", f);
      e.target.value = "";
    });
    setupDropZone(els.panelHost, "host");
    setupDropZone(els.panelDonor, "donor");

    els.viewSpectrumBtn.addEventListener("click", () => setCanvasView("spectrum"));
    els.viewWaveformBtn.addEventListener("click", () => setCanvasView("waveform"));
    els.scalePeakBtn.addEventListener("click", () => setScaleMode("peak"));
    els.scaleSharedBtn.addEventListener("click", () => setScaleMode("shared"));
    els.canvas.addEventListener("mousemove", handleCanvasHover);
    els.canvas.addEventListener("mouseleave", () => {
      state.hoverIndex = null;
      els.canvasHoverReadout.textContent = "Hover over the spectrum or waveform to inspect exact band Hz, ERB, and Input vs Sculpted dB.";
      drawHistogram();
    });

    els.renderPreviewBtn.addEventListener("click", renderPreview);
    els.playPauseBtn.addEventListener("click", togglePlayPause);
    els.abToggleBtn.addEventListener("click", () => setAbMode(state.abMode === "wet" ? "dry" : "wet"));
    els.rmsLevelMatch.addEventListener("change", () => {
      applyPlaybackGainMatch();
      saveLocalState();
    });
    els.loopToggle.addEventListener("change", () => {
      els.previewAudio.loop = els.loopToggle.checked;
      saveLocalState();
    });
    els.autoPreview.addEventListener("change", saveLocalState);

    els.previewAudio.addEventListener("play", () => {
      els.playPauseBtn.textContent = "Pause";
    });
    els.previewAudio.addEventListener("pause", () => {
      els.playPauseBtn.textContent = "Play";
    });

    for (const btn of document.querySelectorAll(".solo-btn")) {
      btn.addEventListener("click", () => toggleSolo(btn.dataset.layer));
    }
    for (const btn of document.querySelectorAll(".mute-btn")) {
      btn.addEventListener("click", () => toggleMute(btn.dataset.layer));
    }

    els.exportStemsBtn.addEventListener("click", exportThreeStems);
    els.bounceHostBtn.addEventListener("click", () => bounceToSlot("host"));
    els.bounceDonorBtn.addEventListener("click", () => bounceToSlot("donor"));
    els.undoBounceBtn.addEventListener("click", undoBounce);

    els.export16Btn.addEventListener("click", () => exportWav(16));
    els.export24Btn.addEventListener("click", () => exportWav(24));
    els.export32Btn.addEventListener("click", () => exportWav(32));

    els.mutateBtn.addEventListener("click", mutateParameters);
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
        state.bypassed[ch] = !state.bypassed[ch];
        btn.setAttribute("aria-pressed", String(state.bypassed[ch]));
        btn.closest(".chamber-panel")?.classList.toggle("is-bypassed", state.bypassed[ch]);
        scheduleAutoPreview();
      });
    }
    for (const btn of document.querySelectorAll(".chamber-reset")) {
      btn.addEventListener("click", () => resetChamber(btn.dataset.chamber));
    }

    els.bypassCeiling.addEventListener("change", () => {
      pushUndoSnapshot();
      refreshPresetModifiedBadges();
      updateGainStagingStrip();
      scheduleAutoPreview();
      saveLocalState();
    });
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
      input.addEventListener("pointerdown", () => {
        beforeDrag = JSON.stringify(collectRawState());
      });
      input.addEventListener("change", () => {
        if (beforeDrag) {
          state.undoStack.push(beforeDrag);
          if (state.undoStack.length > 40) state.undoStack.shift();
          state.redoStack.length = 0;
          updateHistoryButtons();
          beforeDrag = null;
        }
      });

      input.addEventListener("input", () => {
        updateSliderDisplay(row);
        if (row.dataset.param === "sub_clean_cutoff_hz") {
          updateSubLegendLabel();
          drawHistogram();
        }
        refreshPresetModifiedBadges();
        scheduleAutoPreview();
        saveLocalState();
      });

      row.addEventListener("dblclick", () => {
        pushUndoSnapshot();
        input.value = row.dataset.default || "0";
        updateSliderDisplay(row);
        refreshPresetModifiedBadges();
        scheduleAutoPreview();
        saveLocalState();
      });
    }

    els.shortcutsBtn.addEventListener("click", () => els.shortcutsModal.showModal());
    els.closeShortcutsBtn.addEventListener("click", () => els.shortcutsModal.close());

    document.addEventListener("keydown", (ev) => {
      const tag = document.activeElement?.tagName;
      if (tag === "INPUT" && document.activeElement.type !== "range" && document.activeElement.type !== "checkbox") {
        return;
      }
      if (tag === "SELECT" || tag === "TEXTAREA") return;

      if ((ev.metaKey || ev.ctrlKey) && ev.key.toLowerCase() === "z") {
        ev.preventDefault();
        if (ev.shiftKey) redoParamEdit();
        else undoParamEdit();
        return;
      }
      if (ev.key === " ") {
        ev.preventDefault();
        togglePlayPause();
      } else if (ev.key === "a" || ev.key === "A") {
        if (state.host && state.previewBlobUrl) setAbMode("dry");
      } else if (ev.key === "b" || ev.key === "B") {
        if (state.host && state.previewBlobUrl) setAbMode("wet");
      } else if (ev.key === "l" || ev.key === "L") {
        els.loopToggle.checked = !els.loopToggle.checked;
        els.previewAudio.loop = els.loopToggle.checked;
        saveLocalState();
      } else if (ev.key === "1") {
        toggleSolo("tonal");
      } else if (ev.key === "2") {
        toggleSolo("transients");
      } else if (ev.key === "3") {
        toggleSolo("dust");
      } else if (ev.key === "m" || ev.key === "M") {
        mutateParameters();
      } else if (ev.shiftKey && (ev.key === "r" || ev.key === "R")) {
        ev.preventDefault();
        resetAllParameters(true);
      } else if (ev.key === "?") {
        if (els.shortcutsModal.open) els.shortcutsModal.close();
        else els.shortcutsModal.showModal();
      }
    });

    window.addEventListener("resize", drawHistogram);
  }

  async function init() {
    enhanceSliders();
    setMode("single");
    bindEvents();
    updateAllSliderDisplays();
    updateActionButtonsState();
    updateGainStagingStrip();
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
