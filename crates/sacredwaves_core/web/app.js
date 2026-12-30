(() => {
  "use strict";

  const STORAGE_KEY = "sacredwaves_workbench_v3";
  const USER_PRESETS_KEY = "sacredwaves_user_presets_v1";
  const MAX_UPLOAD_BYTES = 50 * 1024 * 1024;
  const ALLOWED_EXTS = new Set([
    "wav",
    "m4a",
    "flac",
    "aif",
    "aiff",
    "mp3",
    "caf",
    "aac",
    "ogg",
    "opus",
    "mp4",
  ]);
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
    "body_squeeze",
    "hits_squeeze",
    "dust_squeeze",
    "sub_lock_unified",
    "missing_fundamental",
    "body_from_donor",
    "drift_from_donor",
    "transients_from_donor",
    "dust_from_donor",
  ]);
  const CURVED_PARAMS = {
    warmth_drive: { type: "linquad", linear: 0.25, uiStep: 0.01 },
    body_warmth: { type: "linquad", linear: 0.25, uiStep: 0.01 },
    hits_warmth: { type: "linquad", linear: 0.25, uiStep: 0.01 },
    dust_warmth: { type: "linquad", linear: 0.25, uiStep: 0.01 },
    time_stretch: { type: "log", uiStep: 0.0005, anchor: 1.0 },
    dispersion_stretch: { type: "log", uiStep: 0.0005, anchor: 1.0 },
    squeeze_ratio: { type: "log" },
  };
  const STAGE_LABELS = {
    chimera: "Stage 1",
    macros: "Stage 2",
    psycho: "Stage 3",
    nonlinear: "Stage 4",
    output: "Stage 5",
  };
  const INLINE_UNITS = {
    pitch_shift_erb: () => (state.pitchUnit === "st" ? "st" : "ERB"),
    dispersion_stretch: () => "x",
    time_stretch: () => "x",
    tone_body_tilt: (val = 0) => (val < -0.0004 ? "Dark" : val > 0.0004 ? "Bright" : "Dark/Bright"),
    squeeze_ratio: () => ":1",
    warmth_drive: () => "x Drive",
    body_warmth: () => "x Drive",
    hits_warmth: () => "x Drive",
    dust_warmth: () => "x Drive",
    warmth_asymmetry: (val = 0) => (val <= -0.0005 ? "Dusty Lo-Fi" : val >= 0.0005 ? "Tube Bite" : "Pure Tape"),
    duck_release_ms: () => "ms",
    sub_clean_cutoff_hz: () => "Hz",
    clash_unified: (val = 0) => (val < -0.0004 ? "Smooth" : val > 0.0004 ? "Clash" : "Smooth/Clash"),
    roughness_boost: () => "x Buzz",
    output_gain_db: () => "dB",
  };
  const LAYER_SOLO_PRESETS = {
    "05_body_only": "tonal",
    "06_dust_only": "dust",
    "06b_hits_only": "transients",
  };
  const CHAMBER_NAMES = {
    chimera: "Stage 1 (Source Blend)",
    macros: "Stage 2 (Pitch, Time & 3-Layer Mix)",
    psycho: "Stage 3 (Bass & Chord Polish)",
    nonlinear: "Stage 4 (Squeeze, Warmth & Lo-Fi Grit)",
    output: "Stage 5 (Output Trim & Ceiling)",
  };
  const PRESET_VIBE_GROUPS = [
    { label: "Reference", slugs: ["01_unedited_rebuild"] },
    {
      label: "Lo-Fi & Tape",
      slugs: [
        "09_dusty_lofi_cassette",
        "12_sp404_vinyl_glue",
        "13_vhs_wobble_pad",
        "15_mpc12_crunch",
      ],
    },
    {
      label: "Drums & Bass",
      slugs: [
        "03_per_layer_squeeze_warmth",
        "10_clean_sub_phone_bass",
        "16_industrial_techno_punch",
      ],
    },
    {
      label: "Ambient & Bells",
      slugs: [
        "02_inharmonic_glass_bell",
        "11_shimmer_chord_polish",
        "14_glacial_ambient_drone",
      ],
    },
    {
      label: "Glitch & Extreme",
      slugs: [
        "04_digital_fracture",
        "07_psycho_dissonance_sublock",
        "08_extreme_glass_fracture",
      ],
    },
  ];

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
  function driftCents(cErb, dErb) {
    if (!Number.isFinite(cErb) || !Number.isFinite(dErb) || cErb <= 0) return 0;
    const baseHz = hzFromErb(cErb);
    if (!Number.isFinite(baseHz) || baseHz <= 0) return 0;
    return Math.round(1200 * Math.log2(hzFromErb(cErb + dErb) / baseHz));
  }
  function formatClock(sec) {
    const s = Math.max(0, Number.isFinite(sec) ? sec : 0);
    const mins = Math.floor(s / 60);
    const rem = s - mins * 60;
    return `${mins}:${rem < 10 ? "0" : ""}${rem.toFixed(1)}`;
  }

  const state = {
    mode: "single",
    demoLoading: false,
    extremePhysics: false,
    showCliHints: false,
    pendingClampNotice: null,
    pitchUnit: "st",
    pitchSecondaryVal: 0,
    pitchHasBoth: false,
    monitorHpf: false,
    host: null,
    donor: null,
    cachedFiles: { host: null, donor: null },
    presets: [],
    chimeraRecipes: [],
    userPresets: [],
    lastDeletedUserPreset: null,
    defaults: null,
    chimeraDefaults: null,
    ranges: null,
    activePresetSlug: null,
    activeRecipeSlug: null,
    stashedChimeraRecipeSlug: null,
    presetBaselineExtreme: false,
    stashedChimeraBaselineExtreme: false,
    activePresetSummaryText: "",
    bypassed: { macros: false, nonlinear: false, psycho: false, chimera: false, output: false },
    solo: { tonal: false, transients: false, dust: false },
    mute: { tonal: false, transients: false, dust: false },
    preSoloMix: { tonal_mix: 1, hit_punch: 1, dust_mix: 1 },
    autoRaisedSoloMix: { tonal_mix: false, hit_punch: false, dust_mix: false },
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
    pendingAnalyses: 0,
    instantDemoToken: 0,
    userPausedDuringLoad: false,
    pendingAutoPlay: false,
    autoPromotedStemDepth: false,
    stemDepthBeforeBypass: "24",
    wetDownloadBlobUrl: null,
    lastExportedWav: null,
    activePatchVersion: 0,
    pendingPatchSync: false,
    patchSyncTimer: null,
    postRenderNullDb: null,
    lastExportBitDepth: null,
    serverSculptWarnings: [],
    sculptedHistogram: [],
    hostLayerHistograms: null,
    sculptedLayerHistograms: null,
    sculptedRatios: null,
    sculptedProfile: null,
    waveformEnvelope: [],
    outputTelemetry: null,
    gainStripStale: false,
    renderElapsedTimer: null,
    renderStartTimeMs: 0,
    canvasView: "spectrum",
    scaleMode: "shared",
    hoverIndex: null,
    undoStack: [],
    redoStack: [],
    bounceUndoHistory: { host: new Array(), donor: new Array() },
    bounceOrderStack: new Array(),
    lastTrackUndoTime: 0,
    lastTrackUndoParam: null,
    gestureUndoBaseLen: 0,
    gestureStartSnap: null,
    snapshots: { A: null, B: null },
    slotMutationBusy: false,
    lastFailedAction: null,
    pendingClipExportAction: null,
    isScrubbingPlayhead: false,
    audioCtx: null,
    wetAudioBuffer: null,
    dryAudioBuffer: null,
    donorAudioBuffer: null,
    instantDemoBuffer: null,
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
  };

  const els = {
    modeSingle: document.getElementById("mode-single"),
    modeChimera: document.getElementById("mode-chimera"),
    extremeCheck: document.getElementById("extreme-physics"),
    extremeLabel: document.querySelector(".extreme-toggle"),
    shortcutsBtn: document.getElementById("shortcuts-btn"),
    shortcutsModal: document.getElementById("shortcuts-modal"),
    closeShortcutsBtn: document.getElementById("close-shortcuts-btn"),
    tabShortcutsBtn: document.getElementById("tab-shortcuts-btn"),
    tabConceptsBtn: document.getElementById("tab-concepts-btn"),
    panelShortcutsTab: document.getElementById("panel-shortcuts-tab"),
    panelConceptsTab: document.getElementById("panel-concepts-tab"),

    userPresetDialog: document.getElementById("user-preset-dialog"),
    userPresetForm: document.getElementById("user-preset-form"),
    userPresetNameInput: document.getElementById("user-preset-name-input"),
    userPresetCancel: document.getElementById("user-preset-cancel"),

    clipWarnDialog: document.getElementById("clip-warn-dialog"),
    clipWarnMsg: document.getElementById("clip-warn-msg"),
    clipWarn32fBtn: document.getElementById("clip-warn-32f-btn"),
    clipWarnProceedBtn: document.getElementById("clip-warn-proceed-btn"),
    clipWarnCancelBtn: document.getElementById("clip-warn-cancel-btn"),

    pastePatchBtn: document.getElementById("paste-patch-btn"),
    pastePatchDialog: document.getElementById("paste-patch-dialog"),
    pastePatchError: document.getElementById("paste-patch-error"),
    pastePatchTextarea: document.getElementById("paste-patch-textarea"),
    pastePatchLoadBtn: document.getElementById("paste-patch-load-btn"),
    pastePatchCancelBtn: document.getElementById("paste-patch-cancel-btn"),

    statusPill: document.getElementById("status-pill"),
    statusDot: document.getElementById("status-dot"),
    statusText: document.getElementById("status-text"),
    stickyPlayBtn: document.getElementById("sticky-play-btn"),
    stickyAbDryBtn: document.getElementById("sticky-ab-dry-btn"),
    stickyAbWetBtn: document.getElementById("sticky-ab-wet-btn"),
    stickyAbNullBtn: document.getElementById("sticky-ab-null-btn"),
    stickyBounceBadge: document.getElementById("sticky-bounce-badge"),
    stickyUndoBtn: document.getElementById("sticky-undo-btn"),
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
    downloadHostSlotBtn: document.getElementById("download-host-slot-btn"),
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
    downloadDonorSlotBtn: document.getElementById("download-donor-slot-btn"),
    donorUndoBounceBtn: document.getElementById("donor-undo-bounce-btn"),
    enableChimeraSlotBtn: document.getElementById("enable-chimera-slot-btn"),
    enableChimeraPanelBtn: document.getElementById("enable-chimera-panel-btn"),
    chimeraSwapBtn: document.getElementById("chimera-swap-btn"),

    viewSpectrumBtn: document.getElementById("view-spectrum-btn"),
    viewLayersBtn: document.getElementById("view-layers-btn"),
    viewDeltaBtn: document.getElementById("view-delta-btn"),
    viewWaveformBtn: document.getElementById("view-waveform-btn"),
    scalePeakBtn: document.getElementById("scale-peak-btn"),
    scaleSharedBtn: document.getElementById("scale-shared-btn"),
    legendSubLabel: document.getElementById("legend-sub-label"),
    legendHostLabel: document.getElementById("legend-host-label"),
    legendSculptedLabel: document.getElementById("legend-sculpted-label"),
    legendLayers: document.querySelector(".leg-layers"),
    legendDelta: document.querySelector(".leg-delta"),
    legendHost: document.querySelector(".telemetry-legend .swatch-host")?.parentElement,
    legendSculpted: document.querySelector(".telemetry-legend .swatch-sculpted")?.parentElement,
    legendDonor: document.querySelector(".telemetry-legend .swatch-donor")?.parentElement,
    legendSub: document.querySelector(".telemetry-legend .swatch-sub")?.parentElement,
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
    mSubCorrLabel: document.getElementById("m-sub-corr-label"),
    mSubCorr: document.getElementById("m-sub-corr"),
    helpSubCutoffLabel: document.getElementById("help-sub-cutoff-label"),
    mIdentityNull: document.getElementById("m-identity-null"),
    mTtCapture: document.getElementById("m-tt-capture"),
    mPostNull: document.getElementById("m-post-null"),
    mErbCoords: document.getElementById("m-erb-coords"),

    gainStrip: document.getElementById("gain-strip"),
    gsIn: document.getElementById("gs-in"),
    gsOut: document.getElementById("gs-out"),
    gsCrestLr: document.getElementById("gs-crest-lr"),
    gsDur: document.getElementById("gs-dur"),
    gsCeiling: document.getElementById("gs-ceiling"),

    transportPanel: document.getElementById("transport-panel"),
    transportEmptyHint: document.getElementById("transport-empty-hint"),
    renderPreviewBtn: document.getElementById("render-preview-btn"),
    playPauseBtn: document.getElementById("play-pause-btn"),
    abDryBtn: document.getElementById("ab-dry-btn"),
    abWetBtn: document.getElementById("ab-wet-btn"),
    abNullBtn: document.getElementById("ab-null-btn"),
    monitorTrimReadout: document.getElementById("monitor-trim-readout"),
    rmsLevelMatch: document.getElementById("rms-level-match"),
    loopToggle: document.getElementById("loop-toggle"),
    autoPreview: document.getElementById("auto-preview"),
    monitorHpfBtn: document.getElementById("monitor-hpf-btn"),
    playheadWrap: document.getElementById("playhead-wrap"),
    playheadScrub: document.getElementById("playhead-scrub"),
    playheadReadout: document.getElementById("playhead-readout"),
    renderMs: document.getElementById("render-ms"),
    previewAudio: document.getElementById("preview-audio"),

    clearSmBtn: document.getElementById("clear-sm-btn"),
    soloPresetButtons: document.getElementById("solo-preset-buttons"),
    stemBitDepth: document.getElementById("stem-bit-depth"),
    exportStemsBtn: document.getElementById("export-stems-btn"),
    exportStemsZipBtn: document.getElementById("export-stems-zip-btn"),
    bounceHostBtn: document.getElementById("bounce-host-btn"),
    bounceDonorBtn: document.getElementById("bounce-donor-btn"),
    resetAfterBounce: document.getElementById("reset-after-bounce"),
    undoBounceBtn: document.getElementById("undo-bounce-btn"),

    exportFilename: document.getElementById("export-filename"),
    export16Btn: document.getElementById("export-16-btn"),
    export24Btn: document.getElementById("export-24-btn"),
    export32Btn: document.getElementById("export-32-btn"),
    exportStatus: document.getElementById("export-status"),
    dragWetDawBtn: document.getElementById("drag-wet-daw-btn"),
    cliToolsStatus: document.getElementById("cli-tools-status"),

    presetButtons: document.getElementById("preset-buttons"),
    presetSummary: document.getElementById("preset-summary"),
    recipeButtons: document.getElementById("recipe-buttons"),
    presetGuideList: document.getElementById("preset-guide-list"),
    userPresetButtons: document.getElementById("user-preset-buttons"),
    saveUserPresetBtn: document.getElementById("save-user-preset-btn"),

    mutateBtn: document.getElementById("mutate-btn"),
    mutateIntensity: document.getElementById("mutate-intensity"),
    mutateSeedInput: document.getElementById("mutate-seed-input"),
    lastSeedBadge: document.getElementById("last-seed-badge"),
    lockAllBtn: document.getElementById("lock-all-btn"),
    undoBtn: document.getElementById("undo-btn"),
    redoBtn: document.getElementById("redo-btn"),
    snapABtn: document.getElementById("snap-a-btn"),
    saveSnapABtn: document.getElementById("save-snap-a-btn"),
    snapBBtn: document.getElementById("snap-b-btn"),
    saveSnapBBtn: document.getElementById("save-snap-b-btn"),
    cliToolsDrawer: document.getElementById("cli-tools-drawer"),
    copyCliBtn: document.getElementById("copy-cli-btn"),
    copyJsonPatchBtn: document.getElementById("copy-json-patch-btn"),
    exportPatchBtn: document.getElementById("export-patch-btn"),
    importPatchBtn: document.getElementById("import-patch-btn"),
    importPatchFile: document.getElementById("import-patch-file"),
    pullPatchBtn: document.getElementById("pull-patch-btn"),
    toggleCliHintsBtn: document.getElementById("toggle-cli-hints-btn"),
    resetIdentityBtn: document.getElementById("reset-identity-btn"),

    chambersGrid: document.getElementById("chambers-grid"),
    pitchUnitToggle: document.getElementById("pitch-unit-toggle"),
    pitchUnitLabel: document.getElementById("pitch-unit-label"),
    inlineExtremeTimeBtn: document.getElementById("inline-extreme-time-btn"),
    subMonoFold: document.getElementById("sub-mono-fold"),
    subBypassExemptBadge: document.getElementById("sub-bypass-exempt-badge"),
    preserveTransientCrest: document.getElementById("preserve-transient-crest"),
    perLayerNlDetails: document.getElementById("per-layer-nl-details"),
    perLayerNlBadge: document.getElementById("per-layer-nl-badge"),
    hitsSqueezeWarn: document.getElementById("hits-squeeze-warn"),
    uncheckKeepDrumSnapBtn: document.getElementById("uncheck-keep-drum-snap-btn"),
    squeezeRatioWarn: document.getElementById("squeeze-ratio-warn"),
    sculptOverrideWarn: document.getElementById("sculpt-override-warn"),
    chimeraPanel: document.getElementById("chimera-panel"),
    chimeraControlsBody: document.getElementById("chimera-controls-body"),
    chimeraStatePill: document.getElementById("chimera-state-pill"),
    chimeraAlignment: document.getElementById("chimera-alignment"),
    bypassCeiling: document.getElementById("bypass-ceiling"),
  };

  function setStatus(kind, text) {
    const stillBusy =
      kind === "ok" && (Boolean(state.previewAbort) || state.pendingAnalyses > 0);
    const effectiveBusy = kind === "busy" || stillBusy;
    els.statusPill.classList.toggle("is-busy", effectiveBusy);
    els.statusDot.className = "dot" + (effectiveBusy ? " busy" : kind === "err" ? " err" : "");
    els.statusText.textContent = text;
    els.statusText.title = text;
    els.statusPill.title = text;
    if (els.cancelPreviewBtn) {
      els.cancelPreviewBtn.hidden = !effectiveBusy || !state.previewAbort;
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
    setStatus("err", "Error — see banner");
  }

  function clearError() {
    const wasInsideError =
      els.errorBanner &&
      !els.errorBanner.hidden &&
      els.errorBanner.contains(document.activeElement);
    els.errorBanner.hidden = true;
    if (els.errorLoadDemoBtn) els.errorLoadDemoBtn.hidden = true;
    state.lastFailedAction = null;
    if (els.statusDot.classList.contains("err")) {
      setStatus("ok", "Ready");
    }
    if (wasInsideError) {
      const target =
        els.stickyPlayBtn && !els.stickyPlayBtn.disabled
          ? els.stickyPlayBtn
          : document.getElementById("sculpt-controls");
      target?.focus();
    }
  }

  function sliderRows() {
    return Array.from(document.querySelectorAll(".slider-row"));
  }

  function isCeilingEffectivelyBypassed() {
    return !state.bypassed.output && Boolean(els.bypassCeiling?.checked);
  }

  function resolveSyncedPair(baseLegacy, baseCanon, inLegacy, inCanon) {
    const hasL = typeof inLegacy === "number" && Number.isFinite(inLegacy);
    const hasC = typeof inCanon === "number" && Number.isFinite(inCanon);
    if (hasL && hasC) {
      const lChanged = Math.abs(inLegacy - baseLegacy) > 1e-12;
      const cChanged = Math.abs(inCanon - baseCanon) > 1e-12;
      if (lChanged && !cChanged) return inLegacy;
      if (cChanged && !lChanged) return inCanon;
      return inCanon;
    }
    if (hasL) return inLegacy;
    if (hasC) return inCanon;
    return baseCanon;
  }

  function isOffGridValue(row, val) {
    const param = row.dataset.param;
    const curve = CURVED_PARAMS[param];
    if (curve) {
      const { min, max } = getModelBounds(row);
      const ui = modelToUi(param, val, min, max);
      const uiSteps = ui / (curve.uiStep || 0.001);
      return Math.abs(uiSteps - Math.round(uiSteps)) > 1e-3;
    }
    const { min, step } = getModelBounds(row);
    if (!Number.isFinite(step) || step <= 0) return false;
    const steps = (val - min) / step;
    return Math.abs(steps - Math.round(steps)) > 1e-4;
  }

  function rangeKeyForParam(param) {
    if (param === "pitch_shift_erb") {
      return state.pitchUnit === "st" ? "pitch_shift_semitones" : "pitch_shift_erb";
    }
    if (param === "sub_lock_unified") return "sub_clean_strength";
    if (param === "clash_unified") return "dissonance_gravity";
    return param;
  }

  function getPitchRangeSpec(extreme, unit) {
    const key = unit === "st" ? "pitch_shift_semitones" : "pitch_shift_erb";
    const map = extreme ? state.ranges?.extreme : state.ranges?.normal;
    if (map && Array.isArray(map[key])) return map[key];
    if (unit === "st") return extreme ? [-48, 48, 0.1] : [-24, 24, 0.1];
    return extreme ? [-24, 24, 0.01] : [-12, 12, 0.01];
  }

  function isOptionalRow(row) {
    return row?.dataset?.optional === "true";
  }

  function isOptionalActive(row) {
    return isOptionalRow(row) && row.dataset.overrideActive === "true";
  }

  function updatePerLayerNlBadge() {
    if (!els.perLayerNlDetails || !els.perLayerNlBadge) return;
    const activeCount = Array.from(els.perLayerNlDetails.querySelectorAll('.slider-row[data-optional="true"]'))
      .filter((r) => isOptionalActive(r))
      .length;
    els.perLayerNlBadge.textContent = `Active (${activeCount})`;
    els.perLayerNlBadge.hidden = activeCount === 0;
  }

  function getModelBounds(row) {
    const input = row.querySelector('input[type="range"]');
    const min = row.dataset.modelMin !== undefined ? Number(row.dataset.modelMin) : Number(input?.min || 0);
    const max = row.dataset.modelMax !== undefined ? Number(row.dataset.modelMax) : Number(input?.max || 1);
    const step = row.dataset.modelStep !== undefined ? Number(row.dataset.modelStep) : Number(input?.step || 0.01) || 0.01;
    const def = Number(row.dataset.default || "0");
    return { min, max, step, def };
  }

  function modelToUi(param, modelVal, min, max) {
    const curve = CURVED_PARAMS[param];
    if (!curve) return modelVal;
    const clamped = Math.min(max, Math.max(min, modelVal));
    if (curve.type === "log") {
      const safeMin = Math.max(1e-6, min);
      if (typeof curve.anchor === "number" && safeMin < curve.anchor && curve.anchor < max) {
        if (Math.abs(clamped - curve.anchor) < 1e-12) return 0.5;
        if (clamped < curve.anchor) {
          return Math.min(
            0.5,
            Math.max(0, 0.5 * (Math.log(Math.max(safeMin, clamped) / safeMin) / Math.log(curve.anchor / safeMin)))
          );
        }
        return Math.min(
          1,
          Math.max(0.5, 0.5 + 0.5 * (Math.log(clamped / curve.anchor) / Math.log(max / curve.anchor)))
        );
      }
      const ratio = Math.max(1e-6, max / safeMin);
      return Math.min(1, Math.max(0, Math.log(Math.max(safeMin, clamped) / safeMin) / Math.log(ratio)));
    }
    if (curve.type === "linquad") {
      const a = curve.linear ?? 0.25;
      const norm = Math.min(1, Math.max(0, (clamped - min) / Math.max(1e-9, max - min)));
      if (Math.abs(1 - a) < 1e-9) return norm;
      return Math.min(1, Math.max(0, (-a + Math.sqrt(a * a + 4 * (1 - a) * norm)) / (2 * (1 - a))));
    }
    if (curve.type === "pow") {
      const norm = Math.min(1, Math.max(0, (clamped - min) / Math.max(1e-9, max - min)));
      return Math.pow(norm, 1 / curve.exp);
    }
    return clamped;
  }

  function uiToModel(param, uiVal, min, max) {
    const curve = CURVED_PARAMS[param];
    if (!curve) return Math.min(max, Math.max(min, uiVal));
    const u = Math.min(1, Math.max(0, uiVal));
    if (curve.type === "log") {
      const safeMin = Math.max(1e-6, min);
      if (typeof curve.anchor === "number" && safeMin < curve.anchor && curve.anchor < max) {
        if (Math.abs(u - 0.5) < 1e-12) return curve.anchor;
        if (u < 0.5) {
          return safeMin * Math.pow(curve.anchor / safeMin, u * 2);
        }
        return curve.anchor * Math.pow(max / curve.anchor, (u - 0.5) * 2);
      }
      return safeMin * Math.pow(Math.max(1e-6, max / safeMin), u);
    }
    if (curve.type === "linquad") {
      const a = curve.linear ?? 0.25;
      return min + (max - min) * (a * u + (1 - a) * u * u);
    }
    if (curve.type === "pow") {
      return min + (max - min) * Math.pow(u, curve.exp);
    }
    return uiVal;
  }

  function getSliderModelValue(row) {
    const param = row.dataset.param;
    const input = row.querySelector('input[type="range"]');
    if (!input) return 0;
    if (row.dataset.exactModelVal !== undefined && row.dataset.exactModelVal !== "") {
      return Number(row.dataset.exactModelVal);
    }
    const { min, max } = getModelBounds(row);
    return uiToModel(param, Number(input.value), min, max);
  }

  function setSliderModelValue(row, modelVal, finePrecision = false) {
    const param = row.dataset.param;
    const input = row.querySelector('input[type="range"]');
    if (!input) return;
    const { min, max, step } = getModelBounds(row);
    const clamped = Math.min(max, Math.max(min, modelVal));
    const exactRounded = Number(clamped.toFixed(CURVED_PARAMS[param] ? 8 : 6));
    const offGrid = isOffGridValue(row, exactRounded);
    if (CURVED_PARAMS[param]) {
      input.min = "0";
      input.max = "1";
      input.step = finePrecision || offGrid ? "any" : String(CURVED_PARAMS[param].uiStep || 0.001);
      input.value = String(Number(modelToUi(param, exactRounded, min, max).toFixed(6)));
      row.dataset.exactModelVal = String(exactRounded);
    } else {
      input.min = String(min);
      input.max = String(max);
      input.step = finePrecision || offGrid ? "any" : String(step);
      input.value = String(exactRounded);
      row.dataset.exactModelVal = String(exactRounded);
    }
  }

  function defaultValueForParam(param) {
    const def = state.defaults;
    if (param === "output_gain_db") return def?.output_gain_db ?? 0;
    if (param === "sub_lock_unified") return def?.psycho?.sub_clean_strength ?? 0;
    if (param === "clash_unified") return def?.psycho?.dissonance_gravity ?? 0;
    if (def?.macros && typeof def.macros[param] === "number") return def.macros[param];
    if (def?.nonlinear && typeof def.nonlinear[param] === "number") return def.nonlinear[param];
    if (def?.psycho && typeof def.psycho[param] === "number") return def.psycho[param];
    if (
      param === "dispersion_stretch" ||
      param === "time_stretch" ||
      param === "tonal_mix" ||
      param === "hit_punch" ||
      param === "dust_mix" ||
      param === "tonal_nonlinear" ||
      param === "transient_nonlinear" ||
      param === "dust_nonlinear" ||
      param === "micro_drift_scale"
    ) {
      return 1;
    }
    if (param === "squeeze_ratio") return 2.5;
    if (param === "sub_clean_cutoff_hz") return 100;
    if (param === "duck_release_ms") return 120;
    return 0;
  }

  const STRETCH_TOL = 0.0004 - 1e-9;

  function isOnboardingDismissed() {
    return Boolean(els.onboardingBanner?.hidden);
  }

  function unloadedHostMetaText() {
    return isOnboardingDismissed()
      ? "No host analyzed yet. Click Play or Render Preview, choose Demo 1–4, or drop a file."
      : 'No host analyzed yet. Click "Load & Play Built-in Demo", Play, or Demo 1–4, or drop a file.';
  }

  function refreshUnloadedHostMeta() {
    if (!state.host && els.hostMeta) {
      els.hostMeta.textContent = unloadedHostMetaText();
    }
  }

  function unloadedStatusHintSuffix() {
    return isOnboardingDismissed()
      ? " — click Play, choose Demo 1–4, or drop a file to hear it"
      : " — click Load & Play Built-in Demo or drop a file to hear it";
  }

  function unloadedQueuedStatusText() {
    return isOnboardingDismissed()
      ? "Setting queued — click Play, choose Demo 1–4, or drop a file to hear it"
      : "Setting queued — click Load & Play Built-in Demo, drop a file, or press Render Preview to hear it";
  }

  function hasBufferDurationMismatch(
    wetBuf = state.wetAudioBuffer,
    dryBuf = state.dryAudioBuffer
  ) {
    return Boolean(
      wetBuf &&
        dryBuf &&
        (Math.abs(wetBuf.duration - dryBuf.duration) > 0.02 ||
          (typeof wetBuf.length === "number" &&
            typeof dryBuf.length === "number" &&
            Math.abs(wetBuf.length - dryBuf.length) >
              Math.max(2, Math.round(0.001 * (wetBuf.sampleRate || 44100)))))
    );
  }

  function isNullAuditionStretchMismatched() {
    const tsRow = document.querySelector('.slider-row[data-param="time_stretch"]');
    const tsVal = tsRow ? getSliderModelValue(tsRow) : 1;
    return Math.abs(tsVal - 1.0) >= STRETCH_TOL || hasBufferDurationMismatch();
  }

  function formatValue(param, val, defVal) {
    const resolvedDef = defVal !== undefined ? Number(defVal) : defaultValueForParam(param);
    const rawN = Number(val);
    const n = cleanZero(rawN);
    const hasSubCentPrecision = (v, d = resolvedDef) =>
      Math.abs(v * 100 - Math.round(v * 100)) > 0.05 ||
      (Math.abs(v - d) > 1e-7 && Math.abs(v - d) < 0.005);
    const fmtFixed = (v, d = resolvedDef) => v.toFixed(hasSubCentPrecision(v, d) ? 3 : 2);
    const fmtStretchRatio = (v, d = resolvedDef) => {
      const diff = Math.abs(v - 1.0);
      if (diff >= STRETCH_TOL && (diff < 0.001 - 1e-6 || v.toFixed(3) === "1.000")) {
        return v.toFixed(4);
      }
      return fmtFixed(v, d);
    };
    switch (param) {
      case "pitch_shift_erb": {
        if (state.pitchUnit === "st") {
          const st = cleanZero(rawN, 0.003);
          if (st === 0) return "0.0 st";
          const stSign = st > 0 ? "+" : "";
          const decimals = Math.abs(st * 10 - Math.round(st * 10)) > 0.02 ? 2 : 1;
          const erbApprox = cleanZero(semitonesToErbDeltaAt1k(st), 0.005);
          if (Math.abs(erbApprox) < 0.01) {
            return `${stSign}${st.toFixed(decimals)} st`;
          }
          const erbSign = erbApprox > 0 ? "+" : "";
          return `${stSign}${st.toFixed(decimals)} st (~${erbSign}${erbApprox.toFixed(2)} ear-bands)`;
        }
        const erb = cleanZero(rawN, 0.0004);
        const stApprox = cleanZero(erbDeltaToSemitonesAt1k(erb), 0.05);
        const erbSign = erb > 0 ? "+" : "";
        const stSign = stApprox > 0 ? "+" : "";
        return `${erbSign}${fmtFixed(erb, resolvedDef)} ERB (~${stSign}${stApprox.toFixed(1)} st)`;
      }
      case "dispersion_stretch": {
        const d = cleanZero(rawN, 0.0004);
        if (Math.abs(d - 1) < STRETCH_TOL) return "1.00x";
        return `${fmtStretchRatio(d, resolvedDef)}x`;
      }
      case "time_stretch": {
        const t = cleanZero(rawN, 0.0004);
        if (Math.abs(t - 1) < STRETCH_TOL) return "1.00x";
        return t > 1 ? `${fmtStretchRatio(t, resolvedDef)}x slower` : `${fmtStretchRatio(t, resolvedDef)}x faster`;
      }
      case "sub_clean_cutoff_hz":
        return `${Math.abs(n - Math.round(n)) > 0.04 ? n.toFixed(1) : Math.round(n)} Hz`;
      case "duck_release_ms":
        return `${Math.abs(n - Math.round(n)) > 0.04 ? n.toFixed(1) : Math.round(n)} ms`;
      case "squeeze_ratio": {
        const v = cleanZero(rawN, 0.0004);
        const dec =
          Math.abs(v * 100 - Math.round(v * 100)) > 0.05 ||
          (Math.abs(v - resolvedDef) >= STRETCH_TOL && Math.abs(v - resolvedDef) < 0.005)
            ? 3
            : Math.abs(v * 10 - Math.round(v * 10)) > 0.005
            ? 2
            : 1;
        return `${v.toFixed(dec)}:1`;
      }
      case "output_gain_db": {
        const v = cleanZero(rawN, 0.0004);
        const sign = v > 0 ? "+" : "";
        const dec =
          Math.abs(v * 100 - Math.round(v * 100)) > 0.05 ||
          (Math.abs(v - resolvedDef) >= STRETCH_TOL && Math.abs(v - resolvedDef) < 0.005)
            ? 3
            : Math.abs(v * 10 - Math.round(v * 10)) > 0.005
            ? 2
            : 1;
        return `${sign}${v.toFixed(dec)} dB`;
      }
      case "warmth_drive":
      case "body_warmth":
      case "hits_warmth":
      case "dust_warmth":
        return `${fmtFixed(cleanZero(rawN, 0.0004), resolvedDef)}x Drive`;
      case "roughness_boost":
        return `${fmtFixed(cleanZero(rawN, 0.0004), resolvedDef)}x Buzz`;
      case "tone_body_tilt": {
        const t = cleanZero(rawN, 0.0004);
        const tiltDb = cleanZero(Math.min(4, Math.max(-4, t)) * ((20 * Math.LN2) / Math.LN10), 0.04);
        if (t === 0) return "0.00 Flat (0.0 dB)";
        return t > 0
          ? `+${fmtFixed(t, resolvedDef)} Bright (+${tiltDb.toFixed(1)} dB)`
          : `${fmtFixed(t, resolvedDef)} Dark (${tiltDb.toFixed(1)} dB)`;
      }
      case "warmth_asymmetry": {
        const a = cleanZero(rawN, 0.0005);
        if (a === 0) return "0.00 Pure Tape";
        return a > 0 ? `+${fmtFixed(a, resolvedDef)} Tube Bite` : `${fmtFixed(a, resolvedDef)} Dusty Lo-Fi`;
      }
      case "clash_unified": {
        const c = cleanZero(rawN, 0.0004);
        if (c === 0) return "0.00 Neutral";
        const erbDrive = Math.min(state.extremePhysics ? 4.0 : 1.5, 0.30 * Math.abs(c));
        const centsApprox = Math.max(
          1,
          Math.round(Math.abs(erbDeltaToSemitonesAt1k(erbDrive)) * 100)
        );
        return c > 0
          ? `+${fmtFixed(c, resolvedDef)} Clash (~${centsApprox}¢)`
          : `${fmtFixed(c, resolvedDef)} Smooth (~${centsApprox}¢)`;
      }
      default:
        if (PCT_PARAMS.has(param)) {
          const pct = n * 100;
          if (Math.abs(pct - Math.round(pct)) >= 0.05) {
            return `${pct.toFixed(1)}%`;
          }
          return `${Math.round(pct)}%`;
        }
        return fmtFixed(cleanZero(rawN, 0.0004), resolvedDef);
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
    const getVal = (id) => {
      const el = document.getElementById(id);
      const row = el?.closest(".slider-row");
      return row ? getSliderModelValue(row) : el ? Number(el.value) : 0;
    };
    const getOptVal = (id) => {
      const el = document.getElementById(id);
      const row = el?.closest(".slider-row");
      return row && isOptionalActive(row) ? getSliderModelValue(row) : 0;
    };

    const squeezeAmt = getVal("s-squeeze_amount");
    const squeezeRatio = getVal("s-squeeze_ratio");
    const warmthAmt = getVal("s-warmth_drive");
    const fractureAmt = getVal("s-fracture_steps");
    const anySqOverride =
      getOptVal("s-body_squeeze") > 0 ||
      getOptVal("s-hits_squeeze") > 0 ||
      getOptVal("s-dust_squeeze") > 0;
    const anyWarmOverride =
      getOptVal("s-body_warmth") > 0 ||
      getOptVal("s-hits_warmth") > 0 ||
      getOptVal("s-dust_warmth") > 0;
    const duckAny = getVal("s-transient_duck_tonal") > 0 || getVal("s-duck_dust") > 0;
    const subAny = getVal("s-sub_lock_unified") > 1e-4;
    const psychoCutoffUsed =
      subAny ||
      Boolean(els.subMonoFold?.checked) ||
      Math.abs(getVal("s-clash_unified")) > 1e-4 ||
      getVal("s-roughness_boost") > 1e-4;
    const anyNonlinear = squeezeAmt > 0 || warmthAmt > 0 || fractureAmt > 0 || anySqOverride || anyWarmOverride;

    const gated = {
      squeeze_ratio: squeezeAmt <= 0 && !anySqOverride,
      warmth_asymmetry: warmthAmt <= 0 && !anyWarmOverride,
      duck_release_ms: !duckAny,
      tonal_nonlinear: !anyNonlinear,
      transient_nonlinear: !anyNonlinear,
      dust_nonlinear: !anyNonlinear,
      sub_clean_cutoff_hz: !psychoCutoffUsed,
      hits_squeeze: Boolean(els.preserveTransientCrest?.checked),
    };

    for (const row of sliderRows()) {
      const p = row.dataset.param;
      row.classList.toggle("is-gated", Boolean(gated[p]));
    }

    const hitsSqRow = document.getElementById("s-hits_squeeze")?.closest(".slider-row");
    const hitsSqActive = Boolean(hitsSqRow && isOptionalActive(hitsSqRow) && getSliderModelValue(hitsSqRow) > 0);
    const keepDrumSnap = Boolean(els.preserveTransientCrest?.checked);
    if (els.hitsSqueezeWarn) {
      els.hitsSqueezeWarn.hidden = !(keepDrumSnap && hitsSqActive);
    }

    if (els.squeezeRatioWarn) {
      els.squeezeRatioWarn.hidden = !((squeezeAmt > 0 || anySqOverride) && squeezeRatio <= 1.0);
    }

    const notices = [];
    if (!state.bypassed.nonlinear) {
      const tonalNl = getVal("s-tonal_nonlinear");
      const transNl = getVal("s-transient_nonlinear");
      const dustNl = getVal("s-dust_nonlinear");
      const bodyWarmth = getOptVal("s-body_warmth");
      const bodySqueeze = getOptVal("s-body_squeeze");
      const hitsWarmth = getOptVal("s-hits_warmth");
      const hitsSqueeze = getOptVal("s-hits_squeeze");
      const dustWarmth = getOptVal("s-dust_warmth");
      const dustSqueeze = getOptVal("s-dust_squeeze");

      if (tonalNl === 0 && bodyWarmth > 0) {
        notices.push(
          "Body Warmth Override > 0 overrides Body FX Mix = 0%; clear Body Warmth Override for dry Body"
        );
      }
      if (tonalNl === 0 && bodySqueeze > 0 && squeezeRatio > 1.0) {
        notices.push(
          "Body Squeeze Override > 0 overrides Body FX Mix = 0%; clear Body Squeeze Override for dry Body"
        );
      }
      if (transNl === 0 && hitsWarmth > 0) {
        notices.push(
          "Hits Warmth Override > 0 overrides Hits FX Mix = 0%; clear Hits Warmth Override for dry Hits"
        );
      }
      if (!keepDrumSnap && transNl === 0 && hitsSqueeze > 0 && squeezeRatio > 1.0) {
        notices.push(
          "Hits Squeeze Override > 0 overrides Hits FX Mix = 0%; clear Hits Squeeze Override or check Keep Drum Snap for dry Hits"
        );
      }
      if (dustNl === 0 && dustWarmth > 0) {
        notices.push(
          "Dust Warmth Override > 0 overrides Dust FX Mix = 0%; clear Dust Warmth Override for dry Dust"
        );
      }
      if (dustNl === 0 && dustSqueeze > 0 && squeezeRatio > 1.0) {
        notices.push(
          "Dust Squeeze Override > 0 overrides Dust FX Mix = 0%; clear Dust Squeeze Override for dry Dust"
        );
      }
    }

    const overrideTopics = [
      "Body Warmth Override",
      "Body Squeeze Override",
      "Hits Warmth Override",
      "Hits Squeeze Override",
      "Dust Warmth Override",
      "Dust Squeeze Override",
    ];
    for (const w of state.serverSculptWarnings || []) {
      if (!w) continue;
      if (!els.squeezeRatioWarn?.hidden && w.includes("Squeeze Ratio is 1.0:1")) continue;
      if (!els.hitsSqueezeWarn?.hidden && w.includes("is bypassed while Keep Drum Snap")) continue;
      const topic = overrideTopics.find((t) => w.includes(t));
      if (topic && notices.some((n) => n.includes(topic))) continue;
      if (!notices.includes(w)) {
        notices.push(w);
      }
    }
    if (els.sculptOverrideWarn) {
      els.sculptOverrideWarn.hidden = notices.length === 0;
      els.sculptOverrideWarn.textContent = notices.join(" · ");
    }
  }

  function updateSliderDisplay(row) {
    const param = row.dataset.param;
    const { min, max, def } = getModelBounds(row);
    const input = row.querySelector('input[type="range"]');
    const readout = row.querySelector(".s-val");
    if (!input) return;

    const optionalUnset = isOptionalRow(row) && !isOptionalActive(row);
    const modelVal = optionalUnset ? def : getSliderModelValue(row);
    let ratio;
    let defRatio;
    if (CURVED_PARAMS[param]) {
      ratio = Math.min(1, Math.max(0, Number(input.value)));
      defRatio = modelToUi(param, def, min, max);
    } else {
      const span = Math.max(1e-9, max - min);
      ratio = Math.min(1, Math.max(0, (modelVal - min) / span));
      defRatio = Math.min(1, Math.max(0, (def - min) / span));
    }

    let tol;
    if (param === "pitch_shift_erb") tol = state.pitchUnit === "erb" ? 0.0004 : 0.004;
    else if (param === "time_stretch" || param === "dispersion_stretch") tol = STRETCH_TOL;
    else if (param === "squeeze_ratio" || param === "output_gain_db") tol = STRETCH_TOL;
    else if (param === "sub_clean_cutoff_hz" || param === "duck_release_ms") tol = 0.04;
    else if (param === "warmth_asymmetry" || PCT_PARAMS.has(param)) tol = 0.0005;
    else tol = 0.0004;

    const modified = isOptionalRow(row)
      ? isOptionalActive(row)
      : Math.abs(modelVal - def) >= tol;

    row.classList.toggle("is-modified", modified);
    const formatted = optionalUnset ? "Auto" : formatValue(param, modelVal, def);
    if (readout) {
      const textSpan = readout.querySelector(".s-val-text");
      if (textSpan) textSpan.textContent = formatted;
      else readout.textContent = formatted;
      if (param === "pitch_shift_erb") {
        if (state.pitchUnit === "st") {
          const erbApprox = cleanZero(semitonesToErbDeltaAt1k(cleanZero(modelVal, 0.003)), 0.005);
          const erbSign = erbApprox > 0 ? "+" : "";
          readout.title = `(${erbSign}${erbApprox.toFixed(2)} ERB ear-band shift) · Click to type exact value · Double-click / Alt+Click slider or press R to reset`;
        } else {
          readout.title = "Click to type exact value · Double-click / Alt+Click slider or press R to reset";
        }
      } else if (param === "clash_unified") {
        const baseReadoutTip =
          "Click to type exact value · Double-click / Alt+Click slider or press R to reset";
        const c = cleanZero(modelVal, 0.0004);
        if (c === 0) {
          readout.title = baseReadoutTip;
        } else {
          const erbDrive = Math.min(state.extremePhysics ? 4.0 : 1.5, 0.30 * Math.abs(c));
          const centsApprox = Math.max(
            1,
            Math.round(Math.abs(erbDeltaToSemitonesAt1k(erbDrive)) * 100)
          );
          readout.title = `${baseReadoutTip} · Max critical-band pitch nudge: ~${centsApprox}¢ (~${erbDrive.toFixed(2)} ERB ear-bands at 1 kHz)`;
        }
      }
    }
    input.setAttribute("aria-valuetext", formatted);

    const tick = row.querySelector(".range-default-tick");
    if (tick) {
      tick.style.left = `calc(7.5px + (100% - 15px) * ${defRatio.toFixed(6)})`;
    }

    const loRatio = Math.min(ratio, defRatio);
    const hiRatio = Math.max(ratio, defRatio);
    if (modified) {
      const isBypassedSlider =
        Boolean(row.closest(".chamber-panel.is-bypassed")) &&
        !row.classList.contains("is-bypass-exempt");
      const fillColor = isBypassedSlider ? "#d5deea" : "#fbbf24";
      const loStop = `calc(7.5px + (100% - 15px) * ${loRatio.toFixed(6)})`;
      const hiStop = `calc(7.5px + (100% - 15px) * ${hiRatio.toFixed(6)})`;
      input.style.background = `linear-gradient(to right, #586d8e 0%, #586d8e ${loStop}, ${fillColor} ${loStop}, ${fillColor} ${hiStop}, #586d8e ${hiStop}, #586d8e 100%)`;
    } else {
      input.style.background = "#586d8e";
    }
  }

  function hasPriorRenderTelemetry() {
    return Boolean(
      state.outputTelemetry ||
        state.sculptedHistogram.length > 0 ||
        state.sculptedLayerHistograms ||
        state.waveformEnvelope.length > 0
    );
  }

  function makeDawDraggableWavLink(el, filename, downloadUrl, exportedDiskPath) {
    if (!el) return;
    el.draggable = true;
    el.classList?.add("daw-drag-link");
    el.title = "Click to download WAV, or drag directly into Ableton Simpler / DAW / Finder";
    let absUrl;
    try {
      const base =
        typeof window !== "undefined" && window.location && window.location.href
          ? window.location.href
          : "http://127.0.0.1:7878/";
      absUrl = new URL(downloadUrl, base).href;
    } catch {
      absUrl = String(downloadUrl || "");
    }
    el._dawDragData = { filename, absUrl, exportedDiskPath };
    if (!el._dawDragBound) {
      el._dawDragBound = true;
      // Chromium's DownloadURL lets a drop onto Finder or a DAW materialize the WAV file itself.
      el.addEventListener("dragstart", (ev) => {
        const d = el._dawDragData;
        if (!d?.absUrl || !ev.dataTransfer) {
          ev.preventDefault();
          return;
        }
        ev.dataTransfer.effectAllowed = "copy";
        ev.dataTransfer.setData("DownloadURL", "audio/wav:" + d.filename + ":" + d.absUrl);
        ev.dataTransfer.setData("text/uri-list", d.absUrl);
        ev.dataTransfer.setData("text/plain", d.exportedDiskPath || d.absUrl);
      });
    }
  }

  function releaseWetDownloadBlob() {
    if (
      state.wetDownloadBlobUrl &&
      state.wetDownloadBlobUrl.startsWith("blob:") &&
      typeof URL?.revokeObjectURL === "function"
    ) {
      URL.revokeObjectURL(state.wetDownloadBlobUrl);
    }
    state.wetDownloadBlobUrl = null;
    state.lastExportedWav = null;
  }

  function updateDragWetDawBtn() {
    const btn = els.dragWetDawBtn;
    if (!btn) return;
    const ready = state.host && (state.mode !== "chimera" || state.donor) && !state.gainStripStale;
    let src = null;
    if (ready) {
      if (state.lastExportedWav) {
        src = state.lastExportedWav;
      } else {
        const url =
          state.wetDownloadBlobUrl ||
          (state.previewBlobUrl && state.previewBlobUrl !== "webaudio:32f" ? state.previewBlobUrl : null);
        if (url) {
          const stem =
            String(els.exportFilename?.value || "")
              .trim()
              .replace(/\.wav$/i, "")
              .replace(/[:\\/]/g, "_") || "sacredwaves_wet";
          src = { filename: `${stem}.wav`, downloadUrl: url, exportedPath: "" };
        }
      }
    }
    if (src) {
      btn.hidden = false;
      btn.href = src.downloadUrl;
      btn.download = src.filename;
      makeDawDraggableWavLink(btn, src.filename, src.downloadUrl, src.exportedPath);
    } else {
      btn.hidden = true;
      btn.href = "#";
      if (typeof btn.removeAttribute === "function") btn.removeAttribute("download");
      btn._dawDragData = null;
    }
  }

  function markGainStripStale() {
    state.gainStripStale = true;
    if (els.mPostNull && state.outputTelemetry) {
      els.mPostNull.textContent = "Stale — re-render required";
      els.mPostNull.classList.add("is-stale");
    }
    updateGainStagingStrip(false);
    if (state.host) drawHistogram();
    updateDragWetDawBtn();
  }

  function syncWrappedFlowArrows() {
    if (typeof document?.querySelector !== "function") return;
    for (const [containerSel, itemSel, arrowSel] of [
      [".signal-breadcrumb", ".bc-item", ".bc-arrow"],
      [".onboarding-steps", ".ob-step", ".ob-arrow"],
    ]) {
      const container = document.querySelector(containerSel);
      if (!container || typeof container.querySelectorAll !== "function") continue;
      const items = Array.from(container.querySelectorAll(itemSel));
      for (const item of items) {
        const arrow = item.querySelector?.(arrowSel);
        if (arrow) arrow.hidden = false;
      }
      let prevItem = null;
      for (const item of items) {
        const arrow = item.querySelector?.(arrowSel);
        if (arrow) {
          arrow.hidden = prevItem ? item.offsetTop > prevItem.offsetTop + 4 : false;
        }
        prevItem = item;
      }
    }
  }

  function updateStageBreadcrumb() {
    const groupHasMod = (grp) =>
      sliderRows().some((r) => r.dataset.group === grp && r.classList.contains("is-modified"));

    const stages = [
      {
        key: "chimera",
        bypassed: state.bypassed.chimera,
        standby: state.mode !== "chimera",
        modified:
          state.mode === "chimera" &&
          (groupHasMod("chimera") || (els.chimeraAlignment?.value || "loop") !== "loop"),
      },
      {
        key: "macros",
        bypassed: state.bypassed.macros,
        standby: false,
        modified: groupHasMod("macros"),
      },
      {
        key: "psycho",
        bypassed: state.bypassed.psycho,
        standby: false,
        modified: groupHasMod("psycho") || Boolean(els.subMonoFold?.checked),
      },
      {
        key: "nonlinear",
        bypassed: state.bypassed.nonlinear,
        standby: false,
        modified: groupHasMod("nonlinear") || Boolean(els.preserveTransientCrest?.checked),
      },
      {
        key: "output",
        bypassed: state.bypassed.output,
        standby: false,
        modified: groupHasMod("output") || Boolean(els.bypassCeiling?.checked),
      },
    ];

    for (const s of stages) {
      const stepBtn = document.querySelector(`.bc-step[data-stage-key="${s.key}"]`);
      const stateEl = document.getElementById(`bc-state-${s.key}`);
      if (!stepBtn || !stateEl) continue;
      stepBtn.classList.toggle("is-standby", s.standby || (!state.host && !s.bypassed && !s.modified));
      stepBtn.classList.toggle("is-bypassed", s.bypassed && !s.standby);
      stepBtn.classList.toggle("is-modified", s.modified && !s.bypassed && !s.standby);
      if (s.standby) stateEl.textContent = "Standby";
      else if (s.bypassed) stateEl.textContent = "Bypassed";
      else if (!state.host) stateEl.textContent = s.modified ? "Queued" : "Standby";
      else if (s.modified) stateEl.textContent = "Modified";
      else stateEl.textContent = "Active";
    }
    syncWrappedFlowArrows();
    updateChimeraStatePill();
  }

  function syncSliderChange(row, opts = {}) {
    const { triggerRender = true, persist = true, editingInDry = true } = opts;
    if (
      state.autoRaisedSoloMix &&
      Object.prototype.hasOwnProperty.call(state.autoRaisedSoloMix, row.dataset.param)
    ) {
      state.autoRaisedSoloMix[row.dataset.param] = false;
    }
    state.serverSculptWarnings = [];
    updateSliderDisplay(row);
    updatePerLayerNlBadge();
    updateGatedSliderStates();
    updateStageBreadcrumb();
    if (row.dataset.param === "sub_clean_cutoff_hz" || row.dataset.param === "sub_lock_unified") {
      if (row.dataset.param === "sub_clean_cutoff_hz" && state.sculptedProfile) {
        state.sculptedProfile.inputSubLrCorr = null;
      }
      updateSubCutoffLabels();
      if (state.host) renderTelemetry(state.host);
      drawHistogram();
    }
    if (row.dataset.param === "time_stretch") {
      updateActionButtonsState();
    }
    if (editingInDry && state.abMode === "dry") {
      updateAuditioningDryIndicator(true);
    }
    refreshPresetModifiedBadges();
    const grp = row.dataset.group;
    const isBypassedSlider = Boolean(grp && state.bypassed[grp] && !row.closest(".sub-lock-zone"));
    if (!isBypassedSlider) {
      markGainStripStale();
    }
    if (triggerRender) {
      if (isBypassedSlider) {
        const stageLabel = STAGE_LABELS[grp] || grp;
        schedulePatchSync({ forcePatchPost: true });
        setStatus("ok", `${stageLabel} is bypassed — un-bypass ${stageLabel} to hear slider changes`);
      } else {
        schedulePatchSync();
        if (!state.host) {
          setStatus("ok", unloadedQueuedStatusText());
        }
        scheduleAutoPreview();
      }
    }
    if (persist) saveLocalState();
  }

  function updateAllSliderDisplays() {
    for (const row of sliderRows()) {
      updateSliderDisplay(row);
    }
    updatePerLayerNlBadge();
    updateGatedSliderStates();
    updateSubCutoffLabels();
    updateStageBreadcrumb();
  }

  function updateSubCutoffLabels() {
    const row = document.querySelector('.slider-row[data-param="sub_clean_cutoff_hz"]');
    const hz = row ? Math.round(getSliderModelValue(row)) : 100;
    if (els.legendSubLabel) {
      els.legendSubLabel.textContent = `<${hz} Hz Sub-Lock Zone`;
    }
    if (els.mSubLabel) {
      els.mSubLabel.textContent = `Sub-Bass (<${hz} Hz)`;
    }
    if (els.mSubCorrLabel) {
      els.mSubCorrLabel.textContent = `Sub-Bass Stereo Match (<${hz} Hz)`;
    }
    if (els.helpSubCutoffLabel) {
      els.helpSubCutoffLabel.textContent = `(<${hz} Hz)`;
    }
  }

  function resetSingleSliderRow(row, labelOverride = null, explicitUndoBefore = null) {
    const input = row.querySelector('input[type="range"]');
    if (!input || input.disabled) return;
    const param = row.dataset.param;
    const defVal = Number(row.dataset.default || "0");
    const currentSnap = JSON.stringify(collectRawState());
    const before = explicitUndoBefore !== null ? explicitUndoBefore : currentSnap;
    const alreadyAtDefault = isOptionalRow(row)
      ? !isOptionalActive(row)
      : Math.abs(getSliderModelValue(row) - defVal) <= 1e-9 &&
        (param !== "pitch_shift_erb" || (!state.pitchHasBoth && Math.abs(state.pitchSecondaryVal) <= 1e-9));
    const labelTxt = labelOverride || row.querySelector("label")?.textContent?.trim() || param;
    const grp = row.dataset.group;
    const isBypassedSlider = Boolean(grp && state.bypassed[grp] && !row.closest(".sub-lock-zone"));
    if (alreadyAtDefault && (explicitUndoBefore === null || explicitUndoBefore === currentSnap)) {
      setStatus(
        "ok",
        isBypassedSlider
          ? `${labelTxt} already at default (${STAGE_LABELS[grp] || grp} is bypassed)`
          : `${labelTxt} already at default`
      );
      return;
    }
    if (param === "pitch_shift_erb") {
      state.pitchHasBoth = false;
      state.pitchSecondaryVal = 0;
    }
    if (isOptionalRow(row)) {
      row.dataset.overrideActive = "false";
    }
    setSliderModelValue(row, defVal, false);
    const after = JSON.stringify(collectRawState());
    if (before !== after) {
      pushUndoSnapshot(before);
    } else {
      updateHistoryButtons();
    }
    syncSliderChange(row, { triggerRender: true, persist: true, editingInDry: true });
    const baseMsg = isOptionalRow(row) ? `Reset ${labelTxt} to Auto` : `Reset ${labelTxt}`;
    if (isBypassedSlider) {
      const stageLabel = STAGE_LABELS[grp] || grp;
      setStatus("ok", `${baseMsg} (${stageLabel} is bypassed — un-bypass ${stageLabel} to hear changes)`);
    } else {
      setStatus("ok", baseMsg);
    }
  }

  let activeFlushKbUndo = null;
  function flushKbUndo() {
    activeFlushKbUndo?.();
  }

  function enhanceSliders() {
    for (const row of sliderRows()) {
      const input = row.querySelector('input[type="range"]');
      if (!input || input.parentElement.classList.contains("range-wrap")) continue;
      const param = row.dataset.param;
      const baseStep = input.step || "0.01";
      input.dataset.baseStep = baseStep;
      row.dataset.modelMin = input.min;
      row.dataset.modelMax = input.max;
      row.dataset.modelStep = baseStep;
      if (CURVED_PARAMS[param]) {
        setSliderModelValue(row, Number(input.value), false);
      }

      const wrap = document.createElement("div");
      wrap.className = "range-wrap";
      const tick = document.createElement("span");
      tick.className = "range-default-tick";
      tick.setAttribute("aria-hidden", "true");
      input.parentNode.insertBefore(wrap, input);
      wrap.appendChild(tick);
      wrap.appendChild(input);

      // Shift+Drag fine control (with input.step = "any" so sub-step precision is preserved)
      let shiftDragState = null;
      let handledAltPointerDown = false;
      input.addEventListener("pointerdown", (ev) => {
        if (input.disabled) return;
        if (ev.altKey) {
          ev.preventDefault();
          ev.stopPropagation();
          handledAltPointerDown = true;
          setTimeout(() => {
            handledAltPointerDown = false;
          }, 0);
          resetSingleSliderRow(row);
          return;
        }
        if (ev.shiftKey) {
          ev.preventDefault();
          const dragBounds = getModelBounds(row);
          const startUiVal = CURVED_PARAMS[param]
            ? modelToUi(param, getSliderModelValue(row), dragBounds.min, dragBounds.max)
            : Number(input.value);
          input.step = "any";
          try {
            input.setPointerCapture(ev.pointerId);
          } catch {
            // Ignore capture errors in synthetic test environments.
          }
          shiftDragState = {
            pointerId: ev.pointerId,
            startX: ev.clientX,
            startUiVal,
            beforeSnap: JSON.stringify(collectRawState()),
          };
        } else if (row.dataset.exactModelVal !== undefined) {
          input.step = "any";
        } else {
          input.step = CURVED_PARAMS[param]
            ? String(CURVED_PARAMS[param].uiStep || 0.001)
            : row.dataset.modelStep || baseStep;
        }
      });

      input.addEventListener("pointermove", (ev) => {
        if (!shiftDragState) return;
        const uiMin = Number(input.min);
        const uiMax = Number(input.max);
        const width = Math.max(120, input.clientWidth);
        const delta = ((ev.clientX - shiftDragState.startX) / width) * (uiMax - uiMin) * 0.10;
        const nextUi = Math.min(uiMax, Math.max(uiMin, shiftDragState.startUiVal + delta));
        input.step = "any";
        input.value = String(Number(nextUi.toFixed(6)));
        const modelVal = CURVED_PARAMS[param]
          ? uiToModel(param, nextUi, getModelBounds(row).min, getModelBounds(row).max)
          : nextUi;
        row.dataset.exactModelVal = String(Number(modelVal.toFixed(CURVED_PARAMS[param] ? 8 : 6)));
        if (isOptionalRow(row)) {
          row.dataset.overrideActive = "true";
        }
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
        const exactVal = row.dataset.exactModelVal !== undefined
          ? Number(row.dataset.exactModelVal)
          : getSliderModelValue(row);
        const keepAny = Number.isFinite(exactVal) && isOffGridValue(row, exactVal);
        input.step = keepAny
          ? "any"
          : CURVED_PARAMS[param]
          ? String(CURVED_PARAMS[param].uiStep || 0.001)
          : row.dataset.modelStep || baseStep;
        const changed = Boolean(prev && prev !== JSON.stringify(collectRawState()));
        if (changed) {
          pushUndoSnapshot(prev);
          syncSliderChange(row, { triggerRender: true, persist: true, editingInDry: true });
        }
      };
      input.addEventListener("pointerup", finishShiftDrag);
      input.addEventListener("pointercancel", finishShiftDrag);

      // Keyboard Arrow/Page/Home/End undo gesture + unmodified R reset
      let kbSnapBefore = null;
      let kbUndoTimer = null;
      const flushRowKbUndo = () => {
        if (activeFlushKbUndo === flushRowKbUndo) activeFlushKbUndo = null;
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
      row._clearPendingKbUndo = () => {
        if (activeFlushKbUndo === flushRowKbUndo) activeFlushKbUndo = null;
        if (kbUndoTimer) {
          clearTimeout(kbUndoTimer);
          kbUndoTimer = null;
        }
        kbSnapBefore = null;
      };

      input.addEventListener("focus", () => {
        kbSnapBefore = JSON.stringify(collectRawState());
        activeFlushKbUndo = flushRowKbUndo;
      });
      input.addEventListener("blur", () => {
        const exactVal = row.dataset.exactModelVal !== undefined ? Number(row.dataset.exactModelVal) : null;
        const keepAny = exactVal !== null && Number.isFinite(exactVal) && isOffGridValue(row, exactVal);
        input.step = keepAny
          ? "any"
          : CURVED_PARAMS[param]
          ? String(CURVED_PARAMS[param].uiStep || 0.001)
          : row.dataset.modelStep || baseStep;
        flushRowKbUndo();
      });

      input.addEventListener("keydown", (ev) => {
        if ((ev.key === "r" || ev.key === "R") && !ev.shiftKey && !ev.metaKey && !ev.ctrlKey && !ev.altKey) {
          ev.preventDefault();
          ev.stopPropagation();
          flushRowKbUndo();
          resetSingleSliderRow(row);
          kbSnapBefore = JSON.stringify(collectRawState());
          activeFlushKbUndo = flushRowKbUndo;
          return;
        }

        if (["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End", "PageUp", "PageDown"].includes(ev.key)) {
          if (!kbSnapBefore) {
            kbSnapBefore = JSON.stringify(collectRawState());
          }
          activeFlushKbUndo = flushRowKbUndo;
          if (ev.altKey || ev.shiftKey) {
            ev.preventDefault();
            const bounds = getModelBounds(row);
            const curUi = CURVED_PARAMS[param]
              ? modelToUi(param, getSliderModelValue(row), bounds.min, bounds.max)
              : Number(input.value);
            input.step = "any";
            const uiMin = Number(input.min);
            const uiMax = Number(input.max);
            const baseStepNum = CURVED_PARAMS[param]
              ? CURVED_PARAMS[param].uiStep || 0.001
              : Number(row.dataset.modelStep) || 0.01;
            const mult = ev.altKey ? 0.1 : 10;
            const step = baseStepNum * mult;
            const dir = ev.key === "ArrowRight" || ev.key === "ArrowUp" || ev.key === "PageUp" ? 1 : -1;
            const next = ev.key === "Home" ? uiMin : ev.key === "End" ? uiMax : Math.min(uiMax, Math.max(uiMin, curUi + dir * step));
            input.value = String(Number(next.toFixed(6)));
            let modelVal = CURVED_PARAMS[param]
              ? uiToModel(param, next, bounds.min, bounds.max)
              : next;
            if (
              ev.altKey &&
              !ev.shiftKey &&
              (param === "time_stretch" || param === "dispersion_stretch") &&
              ev.key !== "Home" &&
              ev.key !== "End"
            ) {
              // A 0.1x log-UI step is below the audible 0.0005 model grain; guarantee one visible notch.
              const curModel = getSliderModelValue(row);
              const rawModel = uiToModel(param, next, bounds.min, bounds.max);
              if (Math.abs(rawModel - curModel) < 0.0005) {
                modelVal = Math.min(bounds.max, Math.max(bounds.min, curModel + dir * 0.0005));
                input.value = String(Number(modelToUi(param, modelVal, bounds.min, bounds.max).toFixed(6)));
              }
            }
            row.dataset.exactModelVal = String(Number(modelVal.toFixed(CURVED_PARAMS[param] ? 8 : 6)));
            if (isOptionalRow(row)) {
              row.dataset.overrideActive = "true";
            }
            syncSliderChange(row, { triggerRender: true, persist: true, editingInDry: true });
          } else {
            delete row.dataset.exactModelVal;
            input.step = CURVED_PARAMS[param]
              ? String(CURVED_PARAMS[param].uiStep || 0.001)
              : row.dataset.modelStep || baseStep;
          }
          clearTimeout(kbUndoTimer);
          kbUndoTimer = setTimeout(flushRowKbUndo, 550);
        }
      });

      // Alt+Click reset on .range-wrap (for synthetic clicks; pointer Alt+Click is handled in pointerdown)
      wrap.addEventListener("click", (ev) => {
        if (handledAltPointerDown) {
          handledAltPointerDown = false;
          ev.preventDefault();
          ev.stopPropagation();
          return;
        }
        if (input.disabled || !ev.altKey) return;
        ev.preventDefault();
        ev.stopPropagation();
        resetSingleSliderRow(row);
      });

      // Double-click reset bound ONLY on .range-wrap
      wrap.addEventListener("dblclick", (ev) => {
        if (input.disabled) return;
        ev.preventDefault();
        ev.stopPropagation();
        row._clearPendingRangeDrag?.();
        row._clearPendingKbUndo?.();
        const isSameRecentGesture =
          state.lastTrackUndoParam === param &&
          Date.now() - state.lastTrackUndoTime < 500 &&
          state.gestureStartSnap !== null;

        if (isSameRecentGesture) {
          state.undoStack.length = Math.min(state.undoStack.length, state.gestureUndoBaseLen);
          const snap = state.gestureStartSnap;
          state.gestureStartSnap = null;
          state.lastTrackUndoTime = 0;
          resetSingleSliderRow(row, null, snap);
        } else {
          resetSingleSliderRow(row);
        }
      });

      // Bind R on .s-val and .slider-row (skipping inline numeric editor)
      const handleRowResetKey = (ev) => {
        if (ev.target?.classList?.contains("s-val-input")) return;
        if ((ev.key === "r" || ev.key === "R") && !ev.shiftKey && !ev.metaKey && !ev.ctrlKey && !ev.altKey) {
          ev.preventDefault();
          ev.stopPropagation();
          flushKbUndo();
          resetSingleSliderRow(row);
        }
      };
      row.addEventListener("keydown", handleRowResetKey);

      const readout = row.querySelector(".s-val");
      if (readout) {
        readout.addEventListener("keydown", handleRowResetKey);
        readout.addEventListener("click", (ev) => {
          const until = Number(readout.dataset.suppressClickUntil || "0");
          if (until && Date.now() < until) {
            delete readout.dataset.suppressClickUntil;
            ev?.preventDefault?.();
            ev?.stopPropagation?.();
            return;
          }
          startInlineEdit(row, input, readout);
        });
      }
    }
  }

  function startInlineEdit(row, input, readout) {
    if (input.disabled) return;
    delete readout.dataset.suppressClickUntil;
    const param = row.dataset.param;
    const isPct = PCT_PARAMS.has(param);
    const isOpt = isOptionalRow(row);
    const { min, max, def } = getModelBounds(row);
    const curModelVal = getSliderModelValue(row);

    const wrap = document.createElement("span");
    wrap.className = "s-val-edit-wrap";

    const editor = document.createElement("input");
    if (isOpt) {
      editor.type = "text";
      editor.inputMode = "decimal";
      editor.placeholder = "Auto";
    } else {
      editor.type = "number";
      editor.step = "any";
    }
    editor.className = "s-val-input";
    const labelTxt = row.querySelector("label")?.textContent?.trim() || param;
    editor.setAttribute("aria-label", `Numeric value for ${labelTxt}`);

    let dirty = false;
    let unitEl = null;
    const syncUnitVisibility = () => {
      if (!unitEl) return;
      const txt = editor.value.trim().toLowerCase();
      const hideUnit =
        isOpt && (txt === "" || txt === "auto" || !/^[+-]?(\d+\.?\d*|\.\d+)$/.test(txt));
      unitEl.hidden = hideUnit;
    };
    editor.addEventListener("input", () => {
      dirty = true;
      syncUnitVisibility();
      if (unitEl && typeof INLINE_UNITS[param] === "function") {
        const trimmed = editor.value.trim();
        if (trimmed !== "" && trimmed.toLowerCase() !== "auto") {
          const parsed = Number(trimmed);
          if (Number.isFinite(parsed)) {
            const modelVal = isPct ? parsed / 100 : parsed;
            unitEl.textContent = INLINE_UNITS[param](modelVal);
          }
        }
      }
    });

    let unitSuffix = "";
    if (isPct) {
      if (!isOpt) {
        editor.min = String(Number((min * 100).toFixed(4)));
        editor.max = String(Number((max * 100).toFixed(4)));
      }
      editor.value = isOpt && !isOptionalActive(row)
        ? "Auto"
        : String(Number((curModelVal * 100).toFixed(2)));
      unitSuffix = "%";
    } else {
      if (!isOpt) {
        editor.min = String(min);
        editor.max = String(max);
      }
      editor.value = isOpt && !isOptionalActive(row)
        ? "Auto"
        : String(Number(curModelVal.toFixed(4)));
      const unitGetter = INLINE_UNITS[param];
      unitSuffix = typeof unitGetter === "function" ? unitGetter(curModelVal) : "";
    }

    wrap.appendChild(editor);
    if (unitSuffix) {
      unitEl = document.createElement("span");
      unitEl.className = "s-val-unit";
      unitEl.textContent = unitSuffix;
      wrap.appendChild(unitEl);
      syncUnitVisibility();
    }

    wrap.addEventListener("dblclick", (ev) => ev.stopPropagation());

    readout.replaceWith(wrap);
    editor.focus();
    editor.select();

    let finished = false;
    const finish = (commit, restoreFocus = false) => {
      if (finished || !wrap.isConnected) return;
      finished = true;
      if (commit) {
        const trimmed = editor.value.trim();
        if (isOpt && !isOptionalActive(row) && !dirty) {
          // Unmodified inactive optional override stays Auto.
        } else if (isOpt && (trimmed === "" || trimmed.toLowerCase() === "auto")) {
          if (isOptionalActive(row)) {
            const before = JSON.stringify(collectRawState());
            row.dataset.overrideActive = "false";
            setSliderModelValue(row, def, false);
            const after = JSON.stringify(collectRawState());
            if (before !== after) pushUndoSnapshot(before);
            syncSliderChange(row, { triggerRender: true, persist: true, editingInDry: true });
          }
        } else if (trimmed !== "") {
          const parsed = Number(trimmed);
          if (Number.isFinite(parsed)) {
            const rawVal = isPct ? parsed / 100 : parsed;
            const clamped = Math.min(max, Math.max(min, rawVal));
            const wasClamped = Math.abs(clamped - rawVal) > 1e-4;
            const before = JSON.stringify(collectRawState());
            if (isOpt) {
              row.dataset.overrideActive = "true";
            }
            setSliderModelValue(row, clamped, true);
            const after = JSON.stringify(collectRawState());
            if (before !== after) {
              pushUndoSnapshot(before);
            }
            syncSliderChange(row, { triggerRender: true, persist: true, editingInDry: true });
            if (wasClamped && !state.extremePhysics) {
              const rk = rangeKeyForParam(param);
              const normSpec = state.ranges?.normal?.[rk];
              const extSpec = state.ranges?.extreme?.[rk];
              const boundIdx = rawVal > max ? 1 : 0;
              const boundExpands =
                normSpec && extSpec && Math.abs(extSpec[boundIdx] - normSpec[boundIdx]) > 1e-6;
              const extHint = boundExpands
                ? ` (enable Extreme Physics for ${formatValue(param, extSpec[boundIdx])})`
                : "";
              setStatus("ok", `Clamped ${labelTxt} to ${formatValue(param, clamped)}${extHint}`);
            }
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
        readout.dataset.suppressClickUntil = String(Date.now() + 200);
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
    const specMap = extreme ? state.ranges?.extreme : state.ranges?.normal;
    const clampedLabels = [];

    for (const row of sliderRows()) {
      const param = row.dataset.param;
      const spec =
        param === "pitch_shift_erb"
          ? getPitchRangeSpec(extreme, state.pitchUnit)
          : specMap?.[rangeKeyForParam(param)];
      if (!spec) continue;
      const input = row.querySelector('input[type="range"]');
      if (!input) continue;

      const optionalInactive = isOptionalRow(row) && !isOptionalActive(row);
      const curModelVal = getSliderModelValue(row);
      row.dataset.modelMin = String(spec[0]);
      row.dataset.modelMax = String(spec[1]);
      row.dataset.modelStep = String(spec[2]);
      input.dataset.baseStep = String(spec[2]);
      const clamped = Math.min(spec[1], Math.max(spec[0], curModelVal));
      if (!extreme && !optionalInactive && Math.abs(clamped - curModelVal) > 1e-6) {
        const lbl = row.querySelector("label")?.textContent?.replace(/\s+/g, " ").trim() || param;
        clampedLabels.push(lbl);
      }
      setSliderModelValue(row, clamped, false);
      updateSliderDisplay(row);
    }
    return clampedLabels;
  }

  function setExtremePhysics(enabled, { notifyClamp = true } = {}) {
    state.extremePhysics = Boolean(enabled);
    els.extremeCheck.checked = state.extremePhysics;
    els.extremeLabel.classList.toggle("is-extreme", state.extremePhysics);
    if (els.inlineExtremeTimeBtn) {
      els.inlineExtremeTimeBtn.hidden = state.extremePhysics;
    }
    state.serverSculptWarnings = [];
    const clampedLabels = applySliderRanges(state.extremePhysics);
    updateGatedSliderStates();
    if (!state.extremePhysics && notifyClamp && clampedLabels.length > 0) {
      const clampMsg = `Extreme Physics off — clamped to standard limits: ${clampedLabels.join(", ")}`;
      state.pendingClampNotice = clampMsg;
      setStatus("ok", clampMsg);
    } else {
      state.pendingClampNotice = null;
    }
    return clampedLabels;
  }

  function updateChimeraStatePill() {
    if (!els.chimeraStatePill) return;
    let text;
    if (state.mode !== "chimera") {
      text = "Standby (Single Mode)";
    } else if (state.bypassed.chimera) {
      text = "Bypassed (Host Only)";
    } else if (!state.host && !state.donor) {
      text = "Awaiting Host + Donor (Slots A & B)";
    } else if (!state.host) {
      text = "Awaiting Host (Load Slot A)";
    } else if (!state.donor) {
      text = "Awaiting Donor (Load Slot B)";
    } else {
      text = "Active (Host + Donor)";
    }
    els.chimeraStatePill.textContent = text;
  }

  function setMode(mode, opts = {}) {
    const prevMode = state.mode;
    state.mode = mode === "chimera" ? "chimera" : "single";
    const isChimera = state.mode === "chimera";
    if (!isChimera && !opts.skipRecipeClear) {
      if (state.activeRecipeSlug) {
        state.stashedChimeraRecipeSlug = state.activeRecipeSlug;
        state.stashedChimeraBaselineExtreme = Boolean(state.presetBaselineExtreme);
      }
      state.activeRecipeSlug = null;
      if (!state.activePresetSlug) {
        state.presetBaselineExtreme = false;
      }
    } else if (isChimera && !opts.skipRecipeClear && prevMode !== "chimera") {
      if (!state.activeRecipeSlug && !state.activePresetSlug && state.stashedChimeraRecipeSlug) {
        state.activeRecipeSlug = state.stashedChimeraRecipeSlug;
        state.presetBaselineExtreme = Boolean(state.stashedChimeraBaselineExtreme);
      }
    }

    els.modeSingle.classList.toggle("active", !isChimera);
    els.modeSingle.setAttribute("aria-pressed", String(!isChimera));
    els.modeChimera.classList.toggle("active", isChimera);
    els.modeChimera.setAttribute("aria-pressed", String(isChimera));

    els.panelDonor.classList.toggle("is-collapsed", !isChimera);
    els.enableChimeraSlotBtn.hidden = isChimera;
    els.enableChimeraPanelBtn.hidden = isChimera;

    els.chimeraPanel.classList.toggle("is-active", isChimera);
    els.chimeraPanel.classList.toggle("is-inactive", !isChimera);
    updateChimeraStatePill();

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

    state.serverSculptWarnings = [];
    updateGatedSliderStates();
    updateActionButtonsState();
    updateStageBreadcrumb();
    refreshPresetModifiedBadges();
    updateLegendVisibility();
    drawHistogram();
    updateDragWetDawBtn();
    if (opts.persist !== false) saveLocalState();
  }

  function applyChamberBypassUi(chamber, bypassed, opts = {}) {
    state.bypassed[chamber] = Boolean(bypassed);
    state.serverSculptWarnings = [];
    const btn = document.querySelector(`.chamber-bypass[data-chamber="${chamber}"]`);
    if (btn) {
      btn.setAttribute("aria-pressed", String(state.bypassed[chamber]));
      btn.textContent = state.bypassed[chamber] ? "Bypassed" : "Bypass";
      btn.closest(".chamber-panel")?.classList.toggle("is-bypassed", state.bypassed[chamber]);
    }
    if (chamber === "psycho") {
      const subZone = document.getElementById("sub-lock-zone");
      if (subZone) {
        for (const r of subZone.querySelectorAll(".slider-row")) {
          r.classList.toggle("is-bypass-exempt", state.bypassed.psycho);
        }
      }
      if (els.subBypassExemptBadge) {
        els.subBypassExemptBadge.hidden = !state.bypassed.psycho;
      }
    }
    if (!opts.skipDisplayUpdate) {
      updateAllSliderDisplays();
    } else {
      updateStageBreadcrumb();
    }
    updateChimeraStatePill();
  }

  function applyAllBypassUi(map) {
    for (const ch of ["macros", "nonlinear", "psycho", "chimera", "output"]) {
      applyChamberBypassUi(ch, Boolean(map && map[ch]), { skipDisplayUpdate: true });
    }
    updateAllSliderDisplays();
  }

  function syncStemDepthWithCeiling() {
    if (!els.stemBitDepth) return;
    if (isCeilingEffectivelyBypassed()) {
      if (els.stemBitDepth.value !== "32") {
        state.stemDepthBeforeBypass = els.stemBitDepth.value || "24";
        state.autoPromotedStemDepth = true;
        els.stemBitDepth.value = "32";
      }
    } else if (state.autoPromotedStemDepth) {
      els.stemBitDepth.value = state.stemDepthBeforeBypass || "24";
      state.autoPromotedStemDepth = false;
    }
  }

  function applySculptParams(params, opts = {}) {
    if (!params) return;
    state.pendingClampNotice = null;
    state.serverSculptWarnings = [];
    state.autoRaisedSoloMix = { tonal_mix: false, hit_punch: false, dust_mix: false };
    const { stickyExtreme = false } = opts;
    const nextExtreme = stickyExtreme
      ? state.extremePhysics || Boolean(params.extreme_physics)
      : Boolean(params.extreme_physics);
    setExtremePhysics(nextExtreme, { notifyClamp: false });

    const macros = params.macros || {};
    const nonlinear = params.nonlinear || {};
    const psycho = params.psycho || {};

    const stVal = typeof macros.pitch_shift_semitones === "number" ? macros.pitch_shift_semitones : 0;
    const erbVal = typeof macros.pitch_shift_erb === "number" ? macros.pitch_shift_erb : 0;
    const hasErb = Math.abs(erbVal) > 1e-6;
    const hasSt = Math.abs(stVal) > 1e-6;
    const useErb = opts.preferredPitchUnit && hasErb === hasSt
      ? opts.preferredPitchUnit === "erb"
      : hasErb && !hasSt;
    setPitchUnit(useErb ? "erb" : "st", false);
    state.pitchHasBoth = Math.abs(erbVal) > 1e-6 && Math.abs(stVal) > 1e-6;
    state.pitchSecondaryVal = useErb ? stVal : erbVal;

    const defSubL = state.defaults?.macros?.sub_lock ?? 0;
    const defSubC = state.defaults?.psycho?.sub_clean_strength ?? 0;
    const subUnified = resolveSyncedPair(defSubL, defSubC, macros.sub_lock, psycho.sub_clean_strength);
    const defClashL = state.defaults?.macros?.blend_clash ?? 0;
    const defClashC = state.defaults?.psycho?.dissonance_gravity ?? 0;
    const clashUnified = resolveSyncedPair(defClashL, defClashC, macros.blend_clash, psycho.dissonance_gravity);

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
      if (isOptionalRow(row)) {
        const optVal = nonlinear[param];
        if (typeof optVal === "number" && Number.isFinite(optVal)) {
          row.dataset.overrideActive = "true";
          setSliderModelValue(row, optVal, false);
        } else {
          row.dataset.overrideActive = "false";
          setSliderModelValue(row, Number(row.dataset.default || "0"), false);
        }
        continue;
      } else if (param === "pitch_shift_erb") {
        val = state.pitchUnit === "st" ? stVal : erbVal;
      } else if (param === "sub_lock_unified") {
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
        setSliderModelValue(row, val, false);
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
      if (typeof chimera[param] !== "number") continue;
      setSliderModelValue(row, chimera[param], false);
    }
    updateAllSliderDisplays();
    refreshPresetModifiedBadges();
  }

  function resetChimeraDefaults() {
    els.chimeraAlignment.value = "loop";
    for (const row of sliderRows()) {
      if (row.dataset.group !== "chimera") continue;
      setSliderModelValue(row, Number(row.dataset.default || "0"), false);
    }
    updateAllSliderDisplays();
  }

  function collectRawState() {
    const params = {
      extreme_physics: state.extremePhysics,
      output_gain_db: 0,
      bypass_ceiling: els.bypassCeiling.checked,
      macros: {
        pitch_shift_erb: 0,
        pitch_shift_semitones: 0,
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
      const val = getSliderModelValue(row);

      if (group === "chimera") {
        chimera[param] = val;
      } else if (isOptionalRow(row)) {
        if (params[group]) {
          params[group][param] = isOptionalActive(row) ? val : null;
        }
      } else if (param === "pitch_shift_erb") {
        if (state.pitchUnit === "st") {
          params.macros.pitch_shift_semitones = val;
          params.macros.pitch_shift_erb = state.pitchHasBoth ? state.pitchSecondaryVal : 0;
        } else {
          params.macros.pitch_shift_erb = val;
          params.macros.pitch_shift_semitones = state.pitchHasBoth ? state.pitchSecondaryVal : 0;
        }
      } else if (param === "output_gain_db") {
        params.output_gain_db = val;
      } else if (param === "sub_lock_unified") {
        params.macros.sub_lock = val;
        params.psycho.sub_clean_strength = val;
      } else if (param === "clash_unified") {
        params.psycho.dissonance_gravity = val;
        params.macros.blend_clash = val;
      } else if (params[group]) {
        params[group][param] = val;
      }
    }

    return {
      mode: state.mode,
      activePresetSlug: state.activePresetSlug,
      activeRecipeSlug: state.activeRecipeSlug,
      stashedChimeraRecipeSlug: state.stashedChimeraRecipeSlug,
      presetBaselineExtreme: Boolean(state.presetBaselineExtreme),
      stashedChimeraBaselineExtreme: Boolean(state.stashedChimeraBaselineExtreme),
      pitchUnit: state.pitchUnit,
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
      output_gain_db: state.bypassed.output ? 0 : raw.params.output_gain_db,
      bypass_ceiling: isCeilingEffectivelyBypassed(),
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
    } else {
      params.macros.blend_clash = params.psycho.dissonance_gravity;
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
        preset: state.activePresetSlug || (state.mode === "chimera" ? state.activeRecipeSlug : null) || null,
        recipe: state.mode === "chimera" ? state.activeRecipeSlug || null : null,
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
    const { ignoreLayerMix = false, baselineExtreme } = opts;
    if (!a || !b) return false;
    const expectedExtreme =
      baselineExtreme === undefined
        ? Boolean(b.extreme_physics)
        : Boolean(b.extreme_physics) || Boolean(baselineExtreme);
    if (Boolean(a.extreme_physics) !== expectedExtreme) return true;
    if (Math.abs((a.output_gain_db ?? 0) - (b.output_gain_db ?? 0)) > 0.05) return true;
    if (Boolean(a.bypass_ceiling) !== Boolean(b.bypass_ceiling)) return true;

    const subA = resolveSyncedPair(0, 0, a.macros?.sub_lock, a.psycho?.sub_clean_strength);
    const subB = resolveSyncedPair(0, 0, b.macros?.sub_lock, b.psycho?.sub_clean_strength);
    if (Math.abs(subA - subB) > 0.015) return true;

    const clashA = resolveSyncedPair(0, 0, a.macros?.blend_clash, a.psycho?.dissonance_gravity);
    const clashB = resolveSyncedPair(0, 0, b.macros?.blend_clash, b.psycho?.dissonance_gravity);
    if (Math.abs(clashA - clashB) > 0.015) return true;

    if (Boolean(a.nonlinear?.preserve_transient_crest) !== Boolean(b.nonlinear?.preserve_transient_crest)) {
      return true;
    }
    if (Boolean(a.psycho?.sub_mono_fold) !== Boolean(b.psycho?.sub_mono_fold)) {
      return true;
    }

    for (const optKey of [
      "body_squeeze",
      "hits_squeeze",
      "dust_squeeze",
      "body_warmth",
      "hits_warmth",
      "dust_warmth",
    ]) {
      const va = typeof a.nonlinear?.[optKey] === "number" ? a.nonlinear[optKey] : null;
      const vb = typeof b.nonlinear?.[optKey] === "number" ? b.nonlinear[optKey] : null;
      if ((va === null) !== (vb === null)) return true;
      if (va !== null && vb !== null && Math.abs(va - vb) > 0.02) return true;
    }

    for (const grp of ["macros", "nonlinear", "psycho"]) {
      const ga = a[grp] || {};
      const gb = b[grp] || {};
      for (const k of Object.keys(gb)) {
        if (
          [
            "sub_lock",
            "sub_clean_strength",
            "blend_clash",
            "dissonance_gravity",
            "preserve_transient_crest",
            "sub_mono_fold",
            "body_squeeze",
            "hits_squeeze",
            "dust_squeeze",
            "body_warmth",
            "hits_warmth",
            "dust_warmth",
          ].includes(k)
        ) {
          continue;
        }
        if (ignoreLayerMix && grp === "macros" && ["tonal_mix", "hit_punch", "dust_mix"].includes(k)) {
          continue;
        }
        if (typeof gb[k] !== "number") continue;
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

  function updateLayerButtonStates() {
    if (!els.soloPresetButtons) return;
    const mask = currentLayerMask();
    for (const btn of els.soloPresetButtons.querySelectorAll(".preset-btn")) {
      const slug = btn.dataset.slug;
      const soloLayer = LAYER_SOLO_PRESETS[slug];
      const baseName = btn.dataset.baseName || btn.textContent;
      const isSoloed =
        Boolean(soloLayer) &&
        Boolean(mask[soloLayer]) &&
        Object.keys(mask).every((k) => k === soloLayer || !mask[k]);
      btn.classList.toggle("active", isSoloed);
      btn.setAttribute("aria-pressed", String(isSoloed));
      btn.textContent = baseName;
    }
  }

  const DEFAULT_PRESET_SUMMARY =
    "Hover, focus, or select a preset or recipe to read its plain-English description.";

  function stripCliPresetTip(desc) {
    return String(desc || "")
      .replace(/\s*Tip:\s*on the CLI,\s*pass\s+--only-[^.]*\.?/i, "")
      .trim();
  }

  function previewPresetSummary(item) {
    if (!els.presetSummary || !item) return;
    els.presetSummary.textContent = `Preview — ${item.name}: ${stripCliPresetTip(item.description)}`;
    els.presetSummary.hidden = false;
  }

  function restorePresetSummary() {
    if (!els.presetSummary) return;
    els.presetSummary.textContent = state.activePresetSummaryText || DEFAULT_PRESET_SUMMARY;
    els.presetSummary.hidden = false;
  }

  function refreshPresetModifiedBadges() {
    const raw = collectRawState();
    let activeDesc = null;

    const allPresetBtns = els.presetButtons
      ? Array.from(els.presetButtons.querySelectorAll(".preset-btn"))
      : [];

    for (const btn of allPresetBtns) {
      const slug = btn.dataset.slug;
      const baseName = btn.dataset.baseName || btn.textContent;
      const isActive = slug === state.activePresetSlug;
      btn.setAttribute("aria-pressed", String(isActive));
      if (isActive) {
        const preset = state.presets.find((p) => p.slug === slug);
        const mod = preset
          ? paramsDiffer(raw.params, preset.params, {
              baselineExtreme: state.presetBaselineExtreme,
            }) ||
            state.bypassed.macros ||
            state.bypassed.nonlinear ||
            state.bypassed.psycho ||
            state.bypassed.output
          : false;
        btn.classList.add("active");
        btn.textContent = mod ? `${baseName} (modified)` : baseName;
        if (preset) activeDesc = `${preset.name}: ${stripCliPresetTip(preset.description)}`;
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
          ? paramsDiffer(raw.params, recipe.params, {
              baselineExtreme: state.presetBaselineExtreme,
            }) ||
            chimeraDiffers(raw.chimera, recipe.chimera) ||
            state.bypassed.chimera ||
            state.bypassed.macros ||
            state.bypassed.nonlinear ||
            state.bypassed.psycho ||
            state.bypassed.output
          : false;
        btn.classList.add("active");
        if (labelSpan) labelSpan.textContent = mod ? `${baseName} (modified)` : baseName;
        if (recipe && !activeDesc) activeDesc = `${recipe.name}: ${stripCliPresetTip(recipe.description)}`;
      } else {
        btn.classList.remove("active");
        if (labelSpan) labelSpan.textContent = baseName;
      }
    }

    if (!activeDesc && state.activePresetSlug && LAYER_SOLO_PRESETS[state.activePresetSlug]) {
      const soloPreset = state.presets.find((p) => p.slug === state.activePresetSlug);
      if (soloPreset) {
        activeDesc = `${soloPreset.name}: ${stripCliPresetTip(soloPreset.description)}`;
      }
    }
    if (!activeDesc && els.soloPresetButtons) {
      const activeSoloBtn = Array.from(els.soloPresetButtons.querySelectorAll(".preset-btn")).find(
        (b) => b.classList.contains("active")
      );
      if (activeSoloBtn) {
        const soloPreset = state.presets.find((p) => p.slug === activeSoloBtn.dataset.slug);
        if (soloPreset) {
          activeDesc = `${soloPreset.name}: ${stripCliPresetTip(soloPreset.description)}`;
        }
      }
    }

    state.activePresetSummaryText = activeDesc || "";
    restorePresetSummary();
  }

  function pushUndoSnapshot(explicitJson = null) {
    const hadDeletedPreset = Boolean(state.lastDeletedUserPreset);
    state.lastDeletedUserPreset = null;
    const snap = explicitJson || JSON.stringify(collectRawState());
    if (state.undoStack.length > 0 && state.undoStack[state.undoStack.length - 1] === snap) {
      if (hadDeletedPreset) updateHistoryButtons();
      return;
    }
    state.undoStack.push(snap);
    if (state.undoStack.length > 40) state.undoStack.shift();
    state.redoStack.length = 0;
    updateHistoryButtons();
  }

  function updateHistoryButtons() {
    const canUndo = state.undoStack.length > 0 || Boolean(state.lastDeletedUserPreset);
    els.undoBtn.disabled = !canUndo;
    els.redoBtn.disabled = state.redoStack.length === 0;
    if (els.stickyUndoBtn) {
      els.stickyUndoBtn.hidden = !canUndo;
      els.stickyUndoBtn.disabled = !canUndo;
    }
  }

  function restoreFullSnapshotObj(obj) {
    if (!obj) return;
    state.serverSculptWarnings = [];
    state.autoRaisedSoloMix = { tonal_mix: false, hit_punch: false, dust_mix: false };
    if (obj.mode === "chimera" || obj.mode === "single") {
      setMode(obj.mode, { skipRecipeClear: true });
    }
    if ("activePresetSlug" in obj && obj.activePresetSlug !== undefined) {
      state.activePresetSlug = obj.activePresetSlug;
    }
    if ("activeRecipeSlug" in obj && obj.activeRecipeSlug !== undefined) {
      state.activeRecipeSlug = obj.activeRecipeSlug;
    }
    if ("stashedChimeraRecipeSlug" in obj) {
      state.stashedChimeraRecipeSlug = obj.stashedChimeraRecipeSlug ?? null;
    }
    if ("presetBaselineExtreme" in obj) {
      state.presetBaselineExtreme = Boolean(obj.presetBaselineExtreme);
    }
    if ("stashedChimeraBaselineExtreme" in obj) {
      state.stashedChimeraBaselineExtreme = Boolean(obj.stashedChimeraBaselineExtreme);
    }
    const preferredPitchUnit = obj.pitchUnit === "erb" || obj.pitchUnit === "st" ? obj.pitchUnit : undefined;
    if (obj.params) applySculptParams(obj.params, { preferredPitchUnit });
    else if (preferredPitchUnit) setPitchUnit(preferredPitchUnit, false);
    if (obj.chimera) applyChimeraParams(obj.chimera);
    if (obj.bypassed) applyAllBypassUi(obj.bypassed);
    if (obj.solo) state.solo = { ...obj.solo };
    if (obj.mute) state.mute = { ...obj.mute };
    updateSoloMuteUi();
    updateLayerButtonStates();
    updateAllSliderDisplays();
    refreshPresetModifiedBadges();
  }

  function undoParamEdit() {
    const wasStickyUndoFocused = document.activeElement === els.stickyUndoBtn;
    const wasToolbarUndoFocused = document.activeElement === els.undoBtn;
    if (state.lastDeletedUserPreset) {
      const { entry, index } = state.lastDeletedUserPreset;
      state.lastDeletedUserPreset = null;
      const existingIdx = state.userPresets.findIndex(
        (p) => p.name.toLowerCase() === entry.name.toLowerCase()
      );
      if (existingIdx >= 0) {
        state.userPresets[existingIdx] = cloneDeep(entry);
      } else {
        const insertAt = Math.min(Math.max(0, index), state.userPresets.length);
        state.userPresets.splice(insertAt, 0, cloneDeep(entry));
      }
      try {
        localStorage.setItem(USER_PRESETS_KEY, JSON.stringify(state.userPresets));
      } catch {
        // Ignore.
      }
      renderUserPresets();
      updateHistoryButtons();
      if (state.undoStack.length === 0 && (wasStickyUndoFocused || wasToolbarUndoFocused)) {
        const target = wasStickyUndoFocused
          ? (els.stickyPlayBtn && !els.stickyPlayBtn.disabled ? els.stickyPlayBtn : els.resetIdentityBtn)
          : (els.saveUserPresetBtn || els.resetIdentityBtn);
        target?.focus();
      }
      setStatus("ok", `Restored user preset '${entry.name}'`);
      return;
    }
    if (state.undoStack.length === 0) return;
    state.redoStack.push(JSON.stringify(collectRawState()));
    const prev = JSON.parse(state.undoStack.pop());
    restoreFullSnapshotObj(prev);
    updateHistoryButtons();
    if (state.undoStack.length === 0 && (wasStickyUndoFocused || wasToolbarUndoFocused)) {
      const target = wasStickyUndoFocused
        ? (els.stickyPlayBtn && !els.stickyPlayBtn.disabled ? els.stickyPlayBtn : els.resetIdentityBtn)
        : els.resetIdentityBtn;
      target?.focus();
    }
    markGainStripStale();
    schedulePatchSync();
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
    markGainStripStale();
    schedulePatchSync();
    scheduleAutoPreview();
    saveLocalState();
    setStatus("ok", "Redid parameter edit");
  }

  function computeSubRatioFromHist(hist) {
    if (!Array.isArray(hist) || hist.length === 0) return null;
    const cutoffRow = document.querySelector('.slider-row[data-param="sub_clean_cutoff_hz"]');
    const cutoffHz = cutoffRow ? getSliderModelValue(cutoffRow) : 100;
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

  function computeInputSubLrCorrFromSlot(slotData) {
    const p = slotData?.profile;
    if (!p) return null;
    const corrArr = slotData.band_lr_correlation;
    const weightArr = slotData.band_lr_energy_weights;
    const hzArr = slotData.band_center_hz;
    if (
      Array.isArray(corrArr) &&
      Array.isArray(weightArr) &&
      Array.isArray(hzArr) &&
      corrArr.length > 0 &&
      corrArr.length === weightArr.length &&
      corrArr.length === hzArr.length
    ) {
      const cutoffRow = document.querySelector('.slider-row[data-param="sub_clean_cutoff_hz"]');
      const cutoffHz = cutoffRow ? getSliderModelValue(cutoffRow) : 100;
      let weightedSum = 0;
      let weightSum = 0;
      for (let i = 0; i < corrArr.length; i++) {
        if (hzArr[i] < cutoffHz) {
          const w = Math.max(0, Number(weightArr[i]) || 0);
          const c = Number(corrArr[i]);
          if (Number.isFinite(c)) {
            weightedSum += w * c;
            weightSum += w;
          }
        }
      }
      return weightSum > 1e-18 ? Math.max(-1, Math.min(1, weightedSum / weightSum)) : 1.0;
    }
    return typeof p.sub_lr_correlation === "number" ? p.sub_lr_correlation : null;
  }

  function approxOctaves(centroidErb, spreadErb) {
    if (centroidErb > 0.5) {
      const lo = Math.max(20, hzFromErb(Math.max(0, centroidErb - 0.5 * spreadErb)));
      const hi = hzFromErb(centroidErb + 0.5 * spreadErb);
      return Math.max(0, Math.log2(hi / lo));
    }
    return Math.max(0, spreadErb / 3.5);
  }

  function escapeHtml(s) {
    return String(s)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }

  function renderTelemetry(slotData) {
    if (!slotData || !slotData.profile) return;
    const p = slotData.profile;
    const r = state.sculptedRatios;
    const sp = state.sculptedProfile;

    const spreadTag = (v) => (v < 2.5 ? "Focused" : v < 6.0 ? "Balanced" : "Wide");
    const centroidTag = (hz) =>
      hz < 200 ? "Warm Low" : hz < 600 ? "Low-Mid" : hz < 2000 ? "Mid" : hz < 5000 ? "Presence" : "Air / Bright";
    const roughTag = (v) => (v < 0.05 ? "Smooth" : v < 0.15 ? "Mild" : v < 0.30 ? "Gritty" : "Harsh");

    const metricTip = (el, fallback) =>
      el?.closest?.(".metric")?.getAttribute?.("title") || fallback;
    const centroidTipPrefix = metricTip(
      els.mCentroid,
      "Perceptual brightness center (~Hz and ERB inner-ear coordinate)"
    );
    const spreadTipPrefix = metricTip(
      els.mSpread,
      "Frequency width across inner-ear ERB critical bands"
    );
    const driftTipPrefix = metricTip(
      els.mDrift,
      "Average vibrato and micro-pitch wobble across Body tones"
    );
    const roughTipPrefix = metricTip(els.mRoughness, "Audible beating / grit percentage (0% = smooth chords, higher % = grittier harmonic rub)");

    const tonalPct = `${(p.tonal_energy_ratio * 100).toFixed(1)}%`;
    const transPct = `${((p.transient_energy_ratio ?? 0) * 100).toFixed(1)}%`;
    const transBase = `${p.transient_density_hz.toFixed(2)} hits/s · ${transPct}`;
    const dustPct = `${(p.dust_energy_ratio * 100).toFixed(1)}%`;
    const inRoughPct = Math.round(p.roughness_index * 100);
    const roughBase = `${inRoughPct}% (${roughTag(p.roughness_index)})`;
    const centroidHz = hzFromErb(p.mean_erb_centroid);
    const centroidBase = `~${Math.round(centroidHz)} Hz · ${centroidTag(centroidHz)}`;
    const centroidTitleBase = `${centroidTipPrefix} (${p.mean_erb_centroid.toFixed(2)} ERB)`;
    const inOct = approxOctaves(p.mean_erb_centroid, p.spectral_spread_erb);
    const spreadBase = `~${inOct.toFixed(1)} octaves · ${spreadTag(p.spectral_spread_erb)}`;
    const spreadTitleBase = `${spreadTipPrefix} (${p.spectral_spread_erb.toFixed(2)} ERB)`;
    const inCents = driftCents(p.mean_erb_centroid, p.drift_volatility);
    const driftBase = `~${inCents}¢ wobble`;
    const driftTitleBase = `${driftTipPrefix} (${p.drift_volatility.toFixed(4)} ERB)`;
    const inSubDynamic = computeSubRatioFromHist(p.band_energy_histogram) ?? p.sub_bass_ratio;
    const subBase = `${(inSubDynamic * 100).toFixed(1)}%`;

    if (r) {
      els.mTonal.textContent = `${tonalPct} → ${(r[0] * 100).toFixed(1)}%`;
      els.mTonal.innerHTML = `${tonalPct} <span class="nowrap">→ ${(r[0] * 100).toFixed(1)}%</span>`;
      const inDens = p.transient_density_hz;
      const outDens = sp ? sp.transientDensityHz : p.transient_density_hz;
      const densChanged = Math.abs(inDens - outDens) >= 0.01;
      const densPlain = densChanged
        ? `${inDens.toFixed(2)}→${outDens.toFixed(2)} hits/s`
        : `${outDens.toFixed(2)} hits/s`;
      const densHtml = densChanged
        ? `<span class="nowrap">${inDens.toFixed(2)}→${outDens.toFixed(2)} hits/s</span>`
        : `${outDens.toFixed(2)} hits/s`;
      els.mTransient.textContent = `${densPlain} · ${transPct} → ${(r[1] * 100).toFixed(1)}%`;
      els.mTransient.innerHTML = `${densHtml} · ${transPct} <span class="nowrap">→ ${(r[1] * 100).toFixed(1)}%</span>`;
      els.mDust.textContent = `${dustPct} → ${(r[2] * 100).toFixed(1)}%`;
      els.mDust.innerHTML = `${dustPct} <span class="nowrap">→ ${(r[2] * 100).toFixed(1)}%</span>`;
      const outRoughPct = Math.round(r[3] * 100);
      els.mRoughness.textContent = `${inRoughPct}% → ${outRoughPct}% (${roughTag(r[3])})`;
      els.mRoughness.innerHTML = `${inRoughPct}% <span class="nowrap">→ ${outRoughPct}%</span> (${escapeHtml(roughTag(r[3]))})`;
      els.mRoughness.title = roughTipPrefix;
    } else {
      els.mTonal.textContent = tonalPct;
      els.mTransient.textContent = transBase;
      els.mDust.textContent = dustPct;
      els.mRoughness.textContent = roughBase;
      els.mRoughness.title = roughTipPrefix;
    }

    if (sp) {
      const outCentroidHz = hzFromErb(sp.centroidErb);
      const outOct = approxOctaves(sp.centroidErb, sp.spreadErb);
      const outCents = driftCents(sp.centroidErb, sp.driftVolatility);
      els.mCentroid.textContent = `${Math.round(centroidHz)}→${Math.round(outCentroidHz)} Hz · ${centroidTag(outCentroidHz)}`;
      els.mCentroid.innerHTML = `<span class="nowrap">${Math.round(centroidHz)}→${Math.round(outCentroidHz)} Hz</span> · ${escapeHtml(centroidTag(outCentroidHz))}`;
      els.mCentroid.title = `${centroidTipPrefix} (${p.mean_erb_centroid.toFixed(2)} → ${sp.centroidErb.toFixed(2)} ERB)`;
      els.mSpread.textContent = `~${inOct.toFixed(1)}→${outOct.toFixed(1)} octaves · ${spreadTag(sp.spreadErb)}`;
      els.mSpread.innerHTML = `<span class="nowrap">~${inOct.toFixed(1)}→${outOct.toFixed(1)} octaves</span> · ${escapeHtml(spreadTag(sp.spreadErb))}`;
      els.mSpread.title = `${spreadTipPrefix} (${p.spectral_spread_erb.toFixed(2)} → ${sp.spreadErb.toFixed(2)} ERB)`;
      els.mDrift.textContent = `~${inCents}→${outCents}¢ wobble`;
      els.mDrift.innerHTML = `<span class="nowrap">~${inCents}→${outCents}¢</span> wobble`;
      els.mDrift.title = `${driftTipPrefix} (${p.drift_volatility.toFixed(4)} → ${sp.driftVolatility.toFixed(4)} ERB)`;
      if (els.mErbCoords) {
        els.mErbCoords.textContent =
          `Brightness ${p.mean_erb_centroid.toFixed(2)}→${sp.centroidErb.toFixed(2)} ERB · Width ${p.spectral_spread_erb.toFixed(2)}→${sp.spreadErb.toFixed(2)} ERB · Drift ${p.drift_volatility.toFixed(4)}→${sp.driftVolatility.toFixed(4)} ERB`;
      }
    } else {
      els.mCentroid.textContent = centroidBase;
      els.mCentroid.title = centroidTitleBase;
      els.mSpread.textContent = spreadBase;
      els.mSpread.title = spreadTitleBase;
      els.mDrift.textContent = driftBase;
      els.mDrift.title = driftTitleBase;
      if (els.mErbCoords) {
        els.mErbCoords.textContent =
          `Brightness ${p.mean_erb_centroid.toFixed(2)} ERB · Width ${p.spectral_spread_erb.toFixed(2)} ERB · Drift ${p.drift_volatility.toFixed(4)} ERB`;
      }
    }

    const outSub = computeSubRatioFromHist(state.sculptedHistogram);
    if (outSub !== null && state.sculptedHistogram.length > 0) {
      els.mSub.textContent = `${subBase} → ${(outSub * 100).toFixed(1)}%`;
      els.mSub.innerHTML = `${escapeHtml(subBase)} <span class="nowrap">→ ${(outSub * 100).toFixed(1)}%</span>`;
    } else {
      els.mSub.textContent = subBase;
    }

    if (els.mSubCorr) {
      const signedTwo = (v) => {
        const clean = Math.abs(v) < 0.005 ? 0 : v;
        return `${clean > 0 ? "+" : ""}${clean.toFixed(2)}`;
      };
      const corrLabel = (v) => {
        if (v >= 0.995) return "100% Mono (1.00)";
        if (v >= 0.85) return `Mono (${signedTwo(v)})`;
        if (v >= 0.35) return `Centered (${signedTwo(v)})`;
        if (v >= -0.20) return `Wide Stereo (${signedTwo(v)})`;
        return `Phase Issue (${signedTwo(v)})`;
      };
      const spCorr = sp && typeof sp.inputSubLrCorr === "number" ? sp.inputSubLrCorr : null;
      const inCorr = spCorr !== null ? spCorr : computeInputSubLrCorrFromSlot(slotData);
      const outCorr = sp && typeof sp.subLrCorr === "number" ? sp.subLrCorr : null;
      if (slotData.channels === 1) {
        els.mSubCorr.textContent = "100% Mono (1.00)";
      } else if (inCorr !== null && outCorr !== null) {
        els.mSubCorr.textContent = `${corrLabel(inCorr)} → ${corrLabel(outCorr)}`;
        els.mSubCorr.innerHTML = `${escapeHtml(corrLabel(inCorr))} <span class="nowrap">→ ${escapeHtml(corrLabel(outCorr))}</span>`;
      } else if (inCorr !== null) {
        els.mSubCorr.textContent = corrLabel(inCorr);
      } else {
        els.mSubCorr.textContent = "--";
      }
    }

    if (els.mIdentityNull) {
      const nullDb = typeof slotData.identity_null_db === "number"
        ? `${slotData.identity_null_db.toFixed(1)} dB`
        : "<-50 dB";
      const sigPartials = typeof slotData.significant_partial_count === "number"
        ? `${slotData.significant_partial_count} main / ${slotData.tonal_tracks} tones`
        : `${slotData.tonal_tracks} tones`;
      els.mIdentityNull.textContent = `${nullDb} · ${sigPartials}`;
    }

    if (els.mTtCapture) {
      const capDb = slotData.tonal_plus_transient_capture_db;
      const hasCapDb = typeof capDb === "number" && Number.isFinite(capDb);
      const holdPct = hasCapDb
        ? Math.min(100, Math.max(0, 100 * (1 - Math.pow(10, capDb / 10))))
        : Math.min(100, Math.max(0, ((p.tonal_energy_ratio || 0) + (p.transient_energy_ratio || 0)) * 100));
      els.mTtCapture.textContent = hasCapDb
        ? `${holdPct.toFixed(1)}% Body+Hits (${capDb < 0 ? "−" : ""}${Math.abs(capDb).toFixed(2)} dB Dust left)`
        : `${holdPct.toFixed(1)}% Body+Hits`;
    }

    if (els.mPostNull) {
      if (state.gainStripStale && state.outputTelemetry) {
        els.mPostNull.textContent = "Stale — re-render required";
        els.mPostNull.classList.add("is-stale");
      } else {
        els.mPostNull.classList.remove("is-stale");
        if (typeof state.postRenderNullDb === "number" && Number.isFinite(state.postRenderNullDb)) {
          els.mPostNull.textContent = `${state.postRenderNullDb.toFixed(2)} dB`;
        } else if (state.outputTelemetry) {
          els.mPostNull.textContent = "N/A (time-stretched)";
        } else {
          els.mPostNull.textContent = "--";
        }
      }
    }
  }

  function syncExportPrimaryButton() {
    if (!els.export24Btn || !els.export32Btn) return;
    const o = state.outputTelemetry;
    const overCount = o ? (o.over0dbfsSamples || o.ceilingSamples || 0) : 0;
    const peakDb = o && typeof o.peakDbfs === "number" ? o.peakDbfs : -300;
    const prefer32 = Boolean(
      o && isCeilingEffectivelyBypassed() && (overCount > 0 || peakDb > 0)
    );
    els.export24Btn.classList.toggle("btn-primary", !prefer32);
    els.export24Btn.classList.toggle("btn-secondary", prefer32);
    els.export32Btn.classList.toggle("btn-primary", prefer32);
    els.export32Btn.classList.toggle("btn-secondary", !prefer32);
  }

  function updateGainStagingStrip(pending = false) {
    if (state.host) {
      els.gsIn.textContent = `${state.host.peak_dbfs.toFixed(2)} / ${state.host.rms_dbfs.toFixed(2)} dBFS`;
    } else {
      els.gsIn.textContent = "-- / -- dBFS";
    }

    if (pending) {
      if (els.gainStrip) els.gainStrip.classList.toggle("is-stale", state.gainStripStale);
      els.gsCeiling.textContent = "Rendering...";
      els.gsCeiling.className = "gs-badge is-pending";
      return;
    }

    if (els.gainStrip) {
      els.gainStrip.classList.toggle("is-stale", state.gainStripStale);
    }
    syncExportPrimaryButton();

    if (state.outputTelemetry) {
      const o = state.outputTelemetry;
      els.gsOut.textContent = `${o.peakDbfs.toFixed(2)} / ${o.rmsDbfs.toFixed(2)} dBFS`;
      els.gsDur.textContent = `${o.durationSec.toFixed(2)} s`;

      if (els.gsCrestLr) {
        const crestTxt = typeof o.crestDb === "number" && Number.isFinite(o.crestDb)
          ? `${o.crestDb.toFixed(1)} dB`
          : `${Math.max(0, o.peakDbfs - o.rmsDbfs).toFixed(1)} dB`;
        const pkTxt = o.channelPeaks && o.channelPeaks.length >= 2
          ? `L ${o.channelPeaks[0]} / R ${o.channelPeaks[1]}`
          : o.channelPeaks && o.channelPeaks.length === 1
          ? `Mono ${o.channelPeaks[0]}`
          : `${o.peakDbfs.toFixed(1)} dBFS`;
        const rmsTxt = o.channelRms && o.channelRms.length >= 2
          ? ` · RMS ${o.channelRms[0]} / ${o.channelRms[1]}`
          : o.channelRms && o.channelRms.length === 1
          ? ` · RMS ${o.channelRms[0]}`
          : "";
        els.gsCrestLr.textContent = `${crestTxt} · Pk ${pkTxt}${rmsTxt}`;
      }

      if (state.gainStripStale) {
        els.gsCeiling.textContent = "Stale — re-render required";
        els.gsCeiling.className = "gs-badge is-stale";
        return;
      }

      if (isCeilingEffectivelyBypassed()) {
        if (o.peakDbfs > 0.0 || o.over0dbfsSamples > 0) {
          const overs = o.over0dbfsSamples || o.ceilingSamples || 0;
          els.gsCeiling.textContent = `OVER 0 dBFS (+${Math.max(0, o.peakDbfs).toFixed(1)} dB · ${overs} ${overs === 1 ? "over" : "overs"} — use 32-bit Float)`;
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
          const trimTxt = grDb < 0.05 ? "<0.1 dB trimmed" : `${grDb.toFixed(1)} dB trimmed`;
          els.gsCeiling.textContent = `Soft-Limited (${limCount} ${limCount === 1 ? "sample" : "samples"} · ${trimTxt})`;
          els.gsCeiling.className = "gs-badge is-limiting";
        } else {
          els.gsCeiling.textContent = "Safety Peak Limiter (Clean <0 dBFS)";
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
    const cutoffRow = document.querySelector('.slider-row[data-param="sub_clean_cutoff_hz"]');
    const cutoffHz = cutoffRow ? getSliderModelValue(cutoffRow) : 100;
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
    return Math.max(-60, Math.min(0, 10 * Math.log10(ratio)));
  }

  function updateCanvasAriaLabel() {
    if (!els.canvas) return;
    if (!state.host && !state.donor) {
      els.canvas.setAttribute(
        "aria-label",
        "48-band inner-ear spectrum. No audio loaded yet. Load Host or Donor audio to inspect."
      );
      return;
    }
    const viewName =
      state.canvasView === "waveform"
        ? "Waveform envelope"
        : state.canvasView === "delta"
        ? "Boosts and cuts spectrum difference"
        : state.canvasView === "layers"
        ? "3-Layer split ERB spectrum"
        : "48-band inner-ear ERB spectrum";
    const hostDesc = state.host
      ? `Host ${state.host.path}, ${state.host.duration_sec.toFixed(2)}s`
      : "Host unloaded";
    const donorDesc = state.donor && state.mode === "chimera"
      ? `, Donor ${state.donor.path}`
      : "";
    const navHint =
      state.canvasView === "waveform"
        ? "Use Left and Right arrow keys to inspect waveform time slices."
        : "Use Left and Right arrow keys to inspect frequency bands.";
    els.canvas.setAttribute(
      "aria-label",
      `${viewName}. ${hostDesc}${donorDesc}. ${navHint}`
    );
  }

  function drawCenteredCanvasPlaceholder(ctx, text, padL, padT, w, h) {
    ctx.fillStyle = "#a6b7d0";
    ctx.font = "12px ui-monospace, monospace";
    ctx.textAlign = "center";
    const measure = (s) =>
      typeof ctx.measureText === "function" ? ctx.measureText(s).width : s.length * 7.2;
    const maxLineWidth = Math.max(40, w - 16);
    const cx = padL + w / 2;
    const cy = padT + h / 2;
    // Opaque pill backing keeps dim placeholder copy legible over grid lines on dark studio screens.
    const drawPill = (textW, top, height) => {
      const boxW = Math.min(maxLineWidth, textW) + 24;
      ctx.fillStyle = "rgba(11, 15, 23, 0.92)";
      if (typeof ctx.fillRect === "function") ctx.fillRect(cx - boxW / 2, top, boxW, height);
      ctx.strokeStyle = "rgba(115, 140, 179, 0.28)";
      ctx.lineWidth = 1;
      if (typeof ctx.setLineDash === "function") ctx.setLineDash([]);
      if (typeof ctx.strokeRect === "function") ctx.strokeRect(cx - boxW / 2, top, boxW, height);
      ctx.fillStyle = "#a6b7d0";
    };
    if (measure(text) <= w - 20) {
      drawPill(measure(text), cy - 15, 24);
      ctx.fillText(text, cx, cy, maxLineWidth);
      return;
    }
    const words = text.split(/\s+/).filter(Boolean);
    if (words.length < 2) {
      drawPill(measure(text), cy - 15, 24);
      ctx.fillText(text, cx, cy, maxLineWidth);
      return;
    }
    let bestIdx = 1;
    let bestMaxW = Infinity;
    for (let i = 1; i < words.length; i++) {
      const l1 = words.slice(0, i).join(" ");
      const l2 = words.slice(i).join(" ");
      const mw = Math.max(measure(l1), measure(l2));
      if (mw < bestMaxW) {
        bestMaxW = mw;
        bestIdx = i;
      }
    }
    const line1 = words.slice(0, bestIdx).join(" ");
    const line2 = words.slice(bestIdx).join(" ");
    drawPill(bestMaxW, cy - 22, 40);
    ctx.fillText(line1, cx, cy - 8, maxLineWidth);
    ctx.fillText(line2, cx, cy + 10, maxLineWidth);
  }

  function drawInputPeakReferenceLine(ctx, padL, padT, w, h, topDb) {
    const yZero = padT + (Math.min(48, topDb) / 48) * h;
    ctx.strokeStyle = "rgba(125, 211, 252, 0.85)";
    ctx.lineWidth = 1;
    ctx.setLineDash([5, 4]);
    ctx.beginPath();
    ctx.moveTo(padL, yZero);
    ctx.lineTo(padL + w, yZero);
    ctx.stroke();
    ctx.setLineDash([]);

    const label = "0 dB (Input peak)";
    const lx = padL + 8;
    ctx.font = "10px ui-monospace, monospace";
    ctx.textAlign = "left";
    ctx.textBaseline = "alphabetic";
    const textW =
      typeof ctx.measureText === "function" ? ctx.measureText(label).width : label.length * 6.2;
    const ty =
      yZero - padT < 16
        ? Math.min(padT + h - 4, Math.max(padT + 14, yZero + 11))
        : Math.max(padT + 14, yZero - 4);
    ctx.fillStyle = "rgba(15, 22, 34, 0.85)";
    ctx.fillRect(lx - 3, ty - 10, textW + 6, 13);
    ctx.fillStyle = "#bae6fd";
    ctx.fillText(label, lx, ty);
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

    const padL = 44;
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

    if (state.canvasView === "layers") {
      drawLayersSpectrumView(ctx, padL, padT, w, h, cssWidth, cssHeight);
      ctx.restore();
      updateCanvasAriaLabel();
      return;
    }

    const hostHist = state.host?.profile?.band_energy_histogram || [];
    const sculptedHist = state.sculptedHistogram || [];
    const donorHist = state.donor?.profile?.band_energy_histogram || [];
    const showDonor = donorHist.length > 0 && (state.mode === "chimera" || hostHist.length === 0);
    const numBands = Math.max(hostHist.length, sculptedHist.length, showDonor ? donorHist.length : 0, 48);

    const maxHost = hostHist.reduce((m, v) => Math.max(m, v), 1e-9);
    const maxSculpted = sculptedHist.reduce((m, v) => Math.max(m, v), 1e-9);
    const maxDonor = showDonor ? donorHist.reduce((m, v) => Math.max(m, v), 1e-9) : 0;
    const sharedMax = Math.max(maxHost, maxSculpted, maxDonor, 1e-9);

    const isSharedInputRef = state.scaleMode === "shared" && hostHist.length > 0;
    const topDb = isSharedInputRef && sharedMax > maxHost ? 10 * Math.log10(sharedMax / maxHost) : 0;
    const hasInputHeadroom = isSharedInputRef && topDb > 0.05;

    const dbTicks = [0, -12, -24, -36, -48];
    ctx.strokeStyle = "#4f6384";
    ctx.fillStyle = "#a6b7d0";
    ctx.font = "10px ui-monospace, monospace";
    ctx.textAlign = "right";
    ctx.lineWidth = 1;
    for (let i = 0; i <= 4; i++) {
      const y = padT + (h * i) / 4;
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + w, y);
      ctx.stroke();
      let label;
      if (hasInputHeadroom) {
        const v = topDb - 12 * i;
        label = v > 0.05 ? `+${v.toFixed(1)}dB` : Math.abs(v) <= 0.05 ? "0.0dB" : `${v.toFixed(1)}dB`;
      } else {
        label = `${dbTicks[i]}dB`;
      }
      ctx.fillText(label, padL - 5, y + 3);
    }

    const subRatio = subZoneRatio();
    const subWidth = subRatio * w;
    ctx.fillStyle = "rgba(16, 185, 129, 0.12)";
    ctx.fillRect(padL, padT, subWidth, h);
    ctx.strokeStyle = "rgba(16, 185, 129, 0.65)";
    ctx.beginPath();
    ctx.moveTo(padL + subWidth, padT);
    ctx.lineTo(padL + subWidth, padT + h);
    ctx.stroke();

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

    if (showDonor) {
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

    if (hasInputHeadroom && topDb < 46) {
      drawInputPeakReferenceLine(ctx, padL, padT, w, h, topDb);
    }

    drawCanvasBadgesAndHover(ctx, padL, padT, w, h, cssWidth, numBands);
    drawFreqTicks(ctx, padL, w, cssWidth, cssHeight, numBands);

    if (hostHist.length === 0 && donorHist.length === 0) {
      drawCenteredCanvasPlaceholder(
        ctx,
        "Load Host or Donor audio to inspect the 48-band inner-ear spectrum",
        padL,
        padT,
        w,
        h
      );
    }

    ctx.restore();
    updateCanvasAriaLabel();
  }

  function getActiveLayerHistograms() {
    if (state.sculptedLayerHistograms) return state.sculptedLayerHistograms;
    if (state.hostLayerHistograms) return state.hostLayerHistograms;
    if (state.host?.layer_histograms) return state.host.layer_histograms;
    return null;
  }

  function drawLayersSpectrumView(ctx, padL, padT, w, h, cssWidth, cssHeight) {
    const lh = getActiveLayerHistograms();
    const tonal = lh?.tonal || [];
    const hits = lh?.transients || lh?.hits || [];
    const dust = lh?.dust || [];
    const hasInputOverlay = Boolean(state.sculptedLayerHistograms && state.hostLayerHistograms);
    const inTonal = hasInputOverlay ? state.hostLayerHistograms.tonal || [] : [];
    const inHits = hasInputOverlay ? state.hostLayerHistograms.transients || state.hostLayerHistograms.hits || [] : [];
    const inDust = hasInputOverlay ? state.hostLayerHistograms.dust || [] : [];
    const numBands = Math.max(
      tonal.length,
      hits.length,
      dust.length,
      inTonal.length,
      inHits.length,
      inDust.length,
      48
    );

    const hasCurves = tonal.length > 0 || hits.length > 0 || dust.length > 0;
    const maxT = tonal.reduce((m, v) => Math.max(m, v), 1e-9);
    const maxH = hits.reduce((m, v) => Math.max(m, v), 1e-9);
    const maxD = dust.reduce((m, v) => Math.max(m, v), 1e-9);
    const outMax = Math.max(maxT, maxH, maxD, 1e-9);
    const inMaxT = inTonal.reduce((m, v) => Math.max(m, v), 1e-9);
    const inMaxH = inHits.reduce((m, v) => Math.max(m, v), 1e-9);
    const inMaxD = inDust.reduce((m, v) => Math.max(m, v), 1e-9);
    const inMax = Math.max(inMaxT, inMaxH, inMaxD, 1e-9);
    const sharedMax = hasInputOverlay ? Math.max(outMax, inMax, 1e-9) : outMax;

    const isShared = state.scaleMode === "shared";
    const isSharedInputRef = isShared && hasInputOverlay && hasCurves;
    const topDb = isSharedInputRef && sharedMax > inMax ? 10 * Math.log10(sharedMax / inMax) : 0;
    const hasInputHeadroom = isSharedInputRef && topDb > 0.05;

    const dbTicks = [0, -12, -24, -36, -48];
    ctx.strokeStyle = "#4f6384";
    ctx.fillStyle = "#a6b7d0";
    ctx.font = "10px ui-monospace, monospace";
    ctx.textAlign = "right";
    ctx.lineWidth = 1;
    for (let i = 0; i <= 4; i++) {
      const y = padT + (h * i) / 4;
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + w, y);
      ctx.stroke();
      let label;
      if (hasInputHeadroom) {
        const v = topDb - 12 * i;
        label = v > 0.05 ? `+${v.toFixed(1)}dB` : Math.abs(v) <= 0.05 ? "0.0dB" : `${v.toFixed(1)}dB`;
      } else {
        label = `${dbTicks[i]}dB`;
      }
      ctx.fillText(label, padL - 5, y + 3);
    }

    const subWidth = subZoneRatio() * w;
    ctx.fillStyle = "rgba(16, 185, 129, 0.10)";
    ctx.fillRect(padL, padT, subWidth, h);

    if (hasCurves) {
      const drawCurve = (arr, color, refMax, dashed = false) => {
        if (!arr || arr.length === 0) return;
        const step = w / numBands;
        ctx.strokeStyle = color;
        ctx.lineWidth = dashed ? 1.4 : 2.1;
        ctx.setLineDash(dashed ? [4, 3] : []);
        ctx.beginPath();
        for (let i = 0; i < arr.length; i++) {
          const db = bandToDb(arr[i], refMax);
          const norm = Math.max(0, Math.min(1, (db + 48) / 48));
          const x = padL + i * step + step * 0.5;
          const y = padT + h - norm * h;
          if (i === 0) ctx.moveTo(x, y);
          else ctx.lineTo(x, y);
        }
        ctx.stroke();
      };

      if (els.legendLayers) {
        els.legendLayers.innerHTML = state.sculptedLayerHistograms
          ? '<i class="swatch swatch-body-layer"></i>Body · <i class="swatch swatch-hits-layer"></i>Hits · <i class="swatch swatch-dust-layer"></i>Dust (solid = Sculpted, dashed = Input)'
          : '<i class="swatch swatch-body-layer"></i>Body · <i class="swatch swatch-hits-layer"></i>Hits · <i class="swatch swatch-dust-layer"></i>Dust (dashed = Input baseline · render preview for solid Sculpted)';
      }

      const prePreviewOnly = !state.sculptedLayerHistograms;
      if (hasInputOverlay) {
        drawCurve(inTonal, "rgba(56, 189, 248, 0.45)", isShared ? sharedMax : inMaxT, true);
        drawCurve(inHits, "rgba(251, 191, 36, 0.45)", isShared ? sharedMax : inMaxH, true);
        drawCurve(inDust, "rgba(52, 211, 153, 0.45)", isShared ? sharedMax : inMaxD, true);
      }
      drawCurve(tonal, "#38bdf8", isShared ? sharedMax : maxT, prePreviewOnly);
      drawCurve(hits, "#fbbf24", isShared ? sharedMax : maxH, prePreviewOnly);
      drawCurve(dust, "#34d399", isShared ? sharedMax : maxD, prePreviewOnly);
      ctx.setLineDash([]);

      if (hasInputHeadroom && topDb < 46) {
        drawInputPeakReferenceLine(ctx, padL, padT, w, h, topDb);
      }
    } else {
      drawCenteredCanvasPlaceholder(
        ctx,
        state.host
          ? "3-Layer Split spectrum awaiting telemetry render..."
          : "Load audio to inspect Body, Hits, and Dust frequency shapes simultaneously",
        padL,
        padT,
        w,
        h
      );
    }

    drawCanvasBadgesAndHover(ctx, padL, padT, w, h, cssWidth, numBands);
    drawFreqTicks(ctx, padL, w, cssWidth, cssHeight, numBands);
  }

  function drawDeltaSpectrumView(ctx, padL, padT, w, h, cssWidth, cssHeight) {
    const ticks = ["+24dB", "+12dB", "0dB", "-12dB", "-24dB"];
    ctx.strokeStyle = "#4f6384";
    ctx.fillStyle = "#a6b7d0";
    ctx.font = "10px ui-monospace, monospace";
    ctx.textAlign = "right";
    ctx.lineWidth = 1;
    for (let i = 0; i <= 4; i++) {
      const y = padT + (h * i) / 4;
      ctx.strokeStyle = i === 2 ? "#738cb3" : "#4f6384";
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
      drawCenteredCanvasPlaceholder(
        ctx,
        "Render a preview to inspect Sculpted − Input boosts and cuts (dB)",
        padL,
        padT,
        w,
        h
      );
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

    const mask = currentLayerMask();
    const activeLayers = [];
    if (mask.tonal) activeLayers.push("Body");
    if (mask.transients) activeLayers.push("Hits");
    if (mask.dust) activeLayers.push("Dust");
    const layerTag = activeLayers.length === 3 ? "" : `Layers: ${activeLayers.join("+") || "None (Muted)"}`;
    const scaleTag =
      state.scaleMode === "shared"
        ? "True Level Scale"
        : state.canvasView === "waveform"
        ? "Normalized Envelope Shape (100% = each clip's peak)"
        : "Matched Curve Peak (0dB = peak)";

    const hasPriorRender =
      (Array.isArray(state.sculptedHistogram) && state.sculptedHistogram.length > 0) ||
      Boolean(state.sculptedLayerHistograms) ||
      (Array.isArray(state.waveformEnvelope) && state.waveformEnvelope.length > 0);
    if (state.gainStripStale && hasPriorRender) {
      const staleText = els.renderPreviewBtn?.disabled
        ? "STALE — load Donor (Slot B) to render"
        : "STALE — click Render Preview";
      ctx.font = "10px ui-monospace, monospace";
      const textW =
        typeof ctx.measureText === "function" ? ctx.measureText(staleText).width : staleText.length * 6.2;
      const bw = Math.min(w - 12, textW + 14);
      const bh = 16;
      const bx = Math.max(padL + 6, padL + w - bw - 6);
      const by = padT + 4;
      ctx.fillStyle = "rgba(15, 23, 42, 0.92)";
      ctx.fillRect(bx, by, bw, bh);
      ctx.strokeStyle = "#fbbf24";
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(bx, by);
      ctx.lineTo(bx + bw, by);
      ctx.lineTo(bx + bw, by + bh);
      ctx.lineTo(bx, by + bh);
      ctx.lineTo(bx, by);
      ctx.stroke();
      ctx.fillStyle = "#fef3c7";
      ctx.textAlign = "left";
      ctx.fillText(staleText, bx + 7, by + 11, Math.max(40, bw - 14));
    }

    ctx.fillStyle = "#cbd5e1";
    ctx.font = "10px ui-monospace, monospace";
    ctx.textAlign = "right";
    ctx.fillText(layerTag ? `${layerTag} · ${scaleTag}` : scaleTag, cssWidth - 12, 11);
  }

  function drawFreqTicks(ctx, padL, w, cssWidth, cssHeight, numBands) {
    const hzArr = state.host?.band_center_hz;
    const targets = [
      { hz: 50, label: "50Hz" },
      { hz: 100, label: "100Hz" },
      { hz: 250, label: "250Hz" },
      { hz: 500, label: "500Hz" },
      { hz: 1000, label: "1kHz" },
      { hz: 2500, label: "2.5kHz" },
      { hz: 6000, label: "6kHz" },
      { hz: 14000, label: "14kHz" },
    ];
    let ticks;
    if (Array.isArray(hzArr) && hzArr.length > 0) {
      ticks = targets.map((t) => {
        let bestIdx = 0;
        let bestDiff = Infinity;
        for (let i = 0; i < hzArr.length; i++) {
          const d = Math.abs(hzArr[i] - t.hz);
          if (d < bestDiff) {
            bestDiff = d;
            bestIdx = i;
          }
        }
        return { band: bestIdx, label: t.label };
      });
    } else {
      const eMin = erbFromHz(20);
      const eMax = erbFromHz(22050);
      ticks = targets.map((t) => {
        const frac = (erbFromHz(t.hz) - eMin) / Math.max(1e-6, eMax - eMin);
        return { band: Math.round(frac * (numBands - 1)), label: t.label };
      });
    }

    ctx.fillStyle = "#a6b7d0";
    ctx.font = "10px ui-monospace, monospace";
    ctx.textAlign = "center";
    let lastX = -100;
    for (const t of ticks) {
      const x = Math.min(cssWidth - 20, Math.max(padL + 16, padL + ((t.band + 0.5) / numBands) * w));
      if (x - lastX >= 36) {
        ctx.fillText(t.label, x, cssHeight - 7);
        lastX = x;
      }
    }
  }

  function buildDryEnvelopeFromBuffer(audioBuffer, binCount = 128) {
    if (!audioBuffer) return [];
    const numCh = audioBuffer.numberOfChannels || 1;
    const len = audioBuffer.length || 0;
    if (len === 0) return [];
    const channels = [];
    for (let c = 0; c < numCh; c++) channels.push(audioBuffer.getChannelData(c));
    const bins = [];
    for (let b = 0; b < binCount; b++) {
      const start = Math.floor((b * len) / binCount);
      const end = Math.max(start + 1, Math.min(len, Math.floor(((b + 1) * len) / binCount)));
      let pk = 0;
      let sumSq = 0;
      let cnt = 0;
      const stride = Math.max(1, Math.floor((end - start) / 128));
      for (let c = 0; c < numCh; c++) {
        const ch = channels[c];
        for (let k = start; k < end; k += stride) {
          const s = ch[k];
          const a = Math.abs(s);
          if (a > pk) pk = a;
          sumSq += s * s;
          cnt += 1;
        }
      }
      const rms = cnt > 0 ? Math.sqrt(sumSq / cnt) : 0;
      bins.push({ inPeak: pk, outPeak: 0, inRms: rms, outRms: 0 });
    }
    return bins;
  }

  function drawWaveformView(ctx, padL, padT, w, h, cssWidth, cssHeight) {
    const bins =
      state.waveformEnvelope && state.waveformEnvelope.length > 0
        ? state.waveformEnvelope
        : buildDryEnvelopeFromBuffer(state.dryAudioBuffer, 128);

    const maxIn = bins.reduce((m, b) => Math.max(m, b.inPeak), 1e-6);
    const maxOut = bins.reduce((m, b) => Math.max(m, b.outPeak), 1e-6);
    const shared = Math.max(maxIn, maxOut, 1.0);
    const refIn = state.scaleMode === "shared" ? shared : maxIn;
    const refOut = state.scaleMode === "shared" ? shared : Math.max(maxOut, state.waveformEnvelope.length ? 1e-6 : maxIn);
    const axisRef = state.waveformEnvelope.length > 0 ? refOut : refIn;

    const isPeakScale = state.scaleMode === "peak";
    const yTicks = isPeakScale
      ? [
          { norm: 0, label: "100%" },
          { norm: 0.25, label: "50%" },
          { norm: 0.5, label: "0%" },
          { norm: 0.75, label: "-50%" },
          { norm: 1, label: "-100%" },
        ]
      : [
          { norm: 0, label: `+${axisRef.toFixed(axisRef > 1.05 ? 2 : 1)}` },
          { norm: 0.25, label: `+${(axisRef * 0.5).toFixed(2)}` },
          { norm: 0.5, label: "0.0" },
          { norm: 0.75, label: `-${(axisRef * 0.5).toFixed(2)}` },
          { norm: 1, label: `-${axisRef.toFixed(axisRef > 1.05 ? 2 : 1)}` },
        ];
    ctx.fillStyle = "#a6b7d0";
    ctx.font = "10px ui-monospace, monospace";
    ctx.textAlign = "right";
    ctx.lineWidth = 1;
    for (const t of yTicks) {
      const y = padT + h * t.norm;
      ctx.strokeStyle = t.norm === 0.5 ? "#738cb3" : "#4f6384";
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + w, y);
      ctx.stroke();
      ctx.fillText(t.label, padL - 5, y + 3);
    }

    if (bins.length === 0) {
      drawCenteredCanvasPlaceholder(
        ctx,
        "Load Host audio to inspect the Input vs Sculpted Peak & RMS waveform",
        padL,
        padT,
        w,
        h
      );
      return;
    }

    const midY = padT + h * 0.5;
    const step = w / bins.length;
    const barW = Math.max(1.5, step - 1.5);

    // 0 dBFS threshold line when shared scale and refOut > 1.0 (e.g. 32-bit Float headroom > 0 dBFS)
    if (!isPeakScale && axisRef > 1.005) {
      const thrFrac = 1.0 / axisRef;
      const yHi = midY - thrFrac * (h * 0.48);
      const yLo = midY + thrFrac * (h * 0.48);
      ctx.strokeStyle = "rgba(251, 113, 133, 0.8)";
      ctx.lineWidth = 1;
      ctx.setLineDash([5, 4]);
      ctx.beginPath();
      ctx.moveTo(padL, yHi);
      ctx.lineTo(padL + w, yHi);
      ctx.moveTo(padL, yLo);
      ctx.lineTo(padL + w, yLo);
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.fillStyle = "#fda4af";
      ctx.textAlign = "left";
      ctx.fillText("0 dBFS", padL + 4, Math.max(padT + 9, yHi - 3));
    }

    // Input Host Peak bars + inner RMS core
    ctx.fillStyle = "rgba(56, 189, 248, 0.30)";
    for (let i = 0; i < bins.length; i++) {
      const amp = Math.min(1, bins[i].inPeak / refIn);
      const bh = amp * (h * 0.48);
      ctx.fillRect(padL + i * step + 0.75, midY - bh, barW, bh * 2);
    }
    ctx.fillStyle = "rgba(56, 189, 248, 0.65)";
    for (let i = 0; i < bins.length; i++) {
      const rmsAmp = Math.min(1, (bins[i].inRms ?? bins[i].inPeak * 0.55) / refIn);
      const bh = rmsAmp * (h * 0.48);
      ctx.fillRect(padL + i * step + 0.75, midY - bh, barW, bh * 2);
    }

    // Donor dashed amber symmetric ± overlay in Chimera mode
    if (state.mode === "chimera" && state.donorAudioBuffer) {
      const dBuf = state.donorAudioBuffer;
      const numCh = dBuf.numberOfChannels || 1;
      const dLen = dBuf.length || 0;
      if (dLen > 0) {
        const channels = [];
        for (let c = 0; c < numCh; c++) channels.push(dBuf.getChannelData(c));
        const donorPeaks = new Array(bins.length);
        let maxDonor = 1e-6;
        for (let i = 0; i < bins.length; i++) {
          const s0 = Math.floor((i * dLen) / bins.length);
          const s1 = Math.max(s0 + 1, Math.min(dLen, Math.floor(((i + 1) * dLen) / bins.length)));
          const stride = Math.max(1, Math.floor((s1 - s0) / 64));
          let dp = 0;
          for (let c = 0; c < numCh; c++) {
            const ch = channels[c];
            for (let k = s0; k < s1; k += stride) {
              const a = Math.abs(ch[k]);
              if (a > dp) dp = a;
            }
          }
          donorPeaks[i] = dp;
          if (dp > maxDonor) maxDonor = dp;
        }
        const refDonor = state.scaleMode === "peak" ? maxDonor : axisRef;
        ctx.fillStyle = "rgba(245, 158, 11, 0.14)";
        for (let i = 0; i < bins.length; i++) {
          const amp = Math.min(1, donorPeaks[i] / Math.max(1e-6, refDonor));
          const bh = amp * (h * 0.48);
          ctx.fillRect(padL + i * step + 0.75, midY - bh, barW, bh * 2);
        }
        ctx.strokeStyle = "#f59e0b";
        ctx.lineWidth = 1.4;
        ctx.setLineDash([4, 3]);
        ctx.beginPath();
        for (let i = 0; i < bins.length; i++) {
          const amp = Math.min(1, donorPeaks[i] / Math.max(1e-6, refDonor));
          const x = padL + i * step + step * 0.5;
          const y = midY - amp * (h * 0.48);
          if (i === 0) ctx.moveTo(x, y);
          else ctx.lineTo(x, y);
        }
        ctx.stroke();
        ctx.beginPath();
        for (let i = 0; i < bins.length; i++) {
          const amp = Math.min(1, donorPeaks[i] / Math.max(1e-6, refDonor));
          const x = padL + i * step + step * 0.5;
          const y = midY + amp * (h * 0.48);
          if (i === 0) ctx.moveTo(x, y);
          else ctx.lineTo(x, y);
        }
        ctx.stroke();
        ctx.setLineDash([]);
      }
    }

    if (state.waveformEnvelope.length > 0) {
      // Sculpted RMS inner band
      ctx.fillStyle = "rgba(244, 63, 94, 0.28)";
      for (let i = 0; i < bins.length; i++) {
        const rmsAmp = Math.min(1, (bins[i].outRms ?? bins[i].outPeak * 0.55) / refOut);
        const bh = rmsAmp * (h * 0.48);
        ctx.fillRect(padL + i * step + 0.75, midY - bh, barW, bh * 2);
      }

      // Symmetric Sculpted Peak envelope (+ and -)
      ctx.strokeStyle = "#f43f5e";
      ctx.lineWidth = 1.8;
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
          ctx.fillRect(padL + i * step + 0.75, padT, barW, 4);
        }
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

    const inDur = state.host?.duration_sec || 0;
    const totalSec = state.outputTelemetry?.durationSec || inDur;
    const hasStretch = Boolean(state.host && state.outputTelemetry && Math.abs(inDur - totalSec) > 0.02);
    ctx.fillStyle = "#a6b7d0";
    ctx.font = "10px ui-monospace, monospace";
    ctx.textAlign = "center";
    ctx.fillText("0.00s", padL + 16, cssHeight - 7);
    ctx.fillText(
      hasStretch
        ? `Proportional Timeline: Input ${inDur.toFixed(2)}s ↔ Sculpted ${totalSec.toFixed(2)}s`
        : `${(totalSec * 0.5).toFixed(2)}s`,
      padL + w * 0.5,
      cssHeight - 7
    );
    ctx.fillText(`${totalSec.toFixed(2)}s`, cssWidth - 22, cssHeight - 7);
  }

  function updateReadoutForIndex(idx) {
    if (state.canvasView === "waveform") {
      const bins =
        state.waveformEnvelope && state.waveformEnvelope.length > 0
          ? state.waveformEnvelope
          : buildDryEnvelopeFromBuffer(state.dryAudioBuffer, 128);
      if (bins.length === 0 || idx >= bins.length) return;
      const b = bins[idx];
      const inDur = state.host?.duration_sec || 0;
      const dur = state.outputTelemetry?.durationSec || inDur;
      const hasStretch = Boolean(state.host && state.outputTelemetry && Math.abs(inDur - dur) > 0.02);
      const frac = (idx + 0.5) / bins.length;
      const outSec = frac * dur;
      const inSec = frac * inDur;
      const timeTxt = hasStretch
        ? `Input ${inSec.toFixed(2)}s / Sculpted ${outSec.toFixed(2)}s`
        : `${outSec.toFixed(2)}s`;
      const toDb = (a) => (a > 1e-6 ? (20 * Math.log10(a)).toFixed(1) : "-120.0");
      const inPeakDb = toDb(b.inPeak);
      const inRmsDb = toDb(b.inRms ?? b.inPeak * 0.55);
      const hasOut = state.waveformEnvelope.length > 0;
      const outPeakDb = hasOut ? toDb(b.outPeak) : "--";
      const outRmsDb = hasOut ? toDb(b.outRms ?? b.outPeak * 0.55) : "--";
      const ceilMark = b.outPeak >= 0.9999 ? " [>=0 dBFS]" : "";
      els.canvasHoverReadout.textContent = `Bin ${idx + 1}/${bins.length} (${timeTxt}) · In Peak ${inPeakDb} / RMS ${inRmsDb} · Out Peak ${outPeakDb} / RMS ${outRmsDb} dBFS${ceilMark}`;
      els.canvasHoverReadout.title = "";
      return;
    }

    const hz = state.host?.band_center_hz?.[idx];
    const erb = state.host?.band_center_erb?.[idx];
    const hzTxt = typeof hz === "number" ? `~${hz.toFixed(0)} Hz` : `Band ${idx + 1}`;
    const erbTxt = typeof erb === "number" ? `${erb.toFixed(2)} ERB` : "-- ERB";

    if (state.canvasView === "layers") {
      const lh = getActiveLayerHistograms();
      const tonal = lh?.tonal || [];
      const hits = lh?.transients || lh?.hits || [];
      const dust = lh?.dust || [];
      const maxT = tonal.reduce((m, v) => Math.max(m, v), 1e-9);
      const maxH = hits.reduce((m, v) => Math.max(m, v), 1e-9);
      const maxD = dust.reduce((m, v) => Math.max(m, v), 1e-9);
      let shared = Math.max(maxT, maxH, maxD, 1e-9);
      const isShared = state.scaleMode === "shared";
      const hasBothLayers = Boolean(state.sculptedLayerHistograms && state.hostLayerHistograms);
      const inT = hasBothLayers ? state.hostLayerHistograms.tonal || [] : [];
      const inH = hasBothLayers ? state.hostLayerHistograms.transients || state.hostLayerHistograms.hits || [] : [];
      const inD = hasBothLayers ? state.hostLayerHistograms.dust || [] : [];
      const inMaxT = inT.reduce((m, v) => Math.max(m, v), 1e-9);
      const inMaxH = inH.reduce((m, v) => Math.max(m, v), 1e-9);
      const inMaxD = inD.reduce((m, v) => Math.max(m, v), 1e-9);
      if (isShared && hasBothLayers) {
        shared = Math.max(shared, inMaxT, inMaxH, inMaxD);
      }
      const useInputRef = isShared && hasBothLayers;
      const inPeakRef = Math.max(inMaxT, inMaxH, inMaxD, 1e-9);
      const formatLayerDb = (val, ref) => {
        if (!useInputRef) return bandToDb(val, ref).toFixed(1);
        if (!val || val <= 0 || !ref || ref <= 0) return (-60).toFixed(1);
        const ratio = val / ref;
        const db = ratio <= 1e-6 ? -60 : Math.max(-60, 10 * Math.log10(ratio));
        if (Math.abs(db) < 0.05) return "0.0";
        return db > 0.05 ? `+${db.toFixed(1)}` : db.toFixed(1);
      };
      const tDb = tonal.length > idx ? formatLayerDb(tonal[idx], useInputRef ? inPeakRef : isShared ? shared : maxT) : "--";
      const hDb = hits.length > idx ? formatLayerDb(hits[idx], useInputRef ? inPeakRef : isShared ? shared : maxH) : "--";
      const dDb = dust.length > idx ? formatLayerDb(dust[idx], useInputRef ? inPeakRef : isShared ? shared : maxD) : "--";
      if (hasBothLayers) {
        const inTDb = inT.length > idx ? formatLayerDb(inT[idx], useInputRef ? inPeakRef : isShared ? shared : inMaxT) : "--";
        const inHDb = inH.length > idx ? formatLayerDb(inH[idx], useInputRef ? inPeakRef : isShared ? shared : inMaxH) : "--";
        const inDDb = inD.length > idx ? formatLayerDb(inD[idx], useInputRef ? inPeakRef : isShared ? shared : inMaxD) : "--";
        els.canvasHoverReadout.textContent = `${hzTxt} · Body: ${inTDb}→${tDb} dB · Hits: ${inHDb}→${hDb} dB · Dust: ${inDDb}→${dDb} dB`;
      } else {
        els.canvasHoverReadout.textContent = `${hzTxt} · Body: ${tDb} dB · Hits: ${hDb} dB · Dust: ${dDb} dB`;
      }
      els.canvasHoverReadout.title = erbTxt;
      return;
    }

    const hostHist = state.host?.profile?.band_energy_histogram || [];
    const sculptedHist = state.sculptedHistogram || [];
    const donorHist = state.donor?.profile?.band_energy_histogram || [];
    const showDonor = donorHist.length > 0 && (state.mode === "chimera" || hostHist.length === 0);

    const maxHost = hostHist.reduce((m, v) => Math.max(m, v), 1e-9);
    const maxSculpted = sculptedHist.reduce((m, v) => Math.max(m, v), 1e-9);
    const maxDonor = showDonor ? donorHist.reduce((m, v) => Math.max(m, v), 1e-9) : 0;
    const sharedMax = Math.max(maxHost, maxSculpted, maxDonor, 1e-9);
    const useInputRef = state.scaleMode === "shared" && hostHist.length > 0;
    const refHost = useInputRef ? maxHost : state.scaleMode === "shared" ? sharedMax : maxHost;
    const refSculpted = useInputRef ? maxHost : state.scaleMode === "shared" ? sharedMax : maxSculpted;
    const refDonor = useInputRef ? maxHost : state.scaleMode === "shared" ? sharedMax : maxDonor;
    const formatSpectrumDb = (val, ref) => {
      if (!useInputRef) return bandToDb(val, ref).toFixed(1);
      if (!val || val <= 0 || !ref || ref <= 0) return (-60).toFixed(1);
      const ratio = val / ref;
      const db = ratio <= 1e-6 ? -60 : Math.max(-60, 10 * Math.log10(ratio));
      if (Math.abs(db) < 0.05) return "0.0";
      return db > 0.05 ? `+${db.toFixed(1)}` : db.toFixed(1);
    };

    const inDb = hostHist.length > idx ? formatSpectrumDb(hostHist[idx], refHost) : "--";
    const outDb = sculptedHist.length > idx ? formatSpectrumDb(sculptedHist[idx], refSculpted) : "--";
    const donorDb = donorHist.length > idx ? formatSpectrumDb(donorHist[idx], refDonor) : null;
    const deltaTxt = inDb !== "--" && outDb !== "--" ? ` · Δ ${(Number(outDb) - Number(inDb)).toFixed(1)} dB` : "";
    const donorTxt = donorDb !== null && state.mode === "chimera" ? ` · Donor: ${donorDb} dB` : "";
    els.canvasHoverReadout.textContent = `${hzTxt} · Input: ${inDb} dB · Sculpted: ${outDb} dB${deltaTxt}${donorTxt}`;
    els.canvasHoverReadout.title = erbTxt;
  }

  function defaultCanvasReadoutText() {
    if (els.canvasHoverReadout) els.canvasHoverReadout.title = "";
    if (state.canvasView === "waveform") {
      return "Hover or focus canvas (← / → arrow keys) to inspect time (s) and Input vs Sculpted Peak & RMS dBFS.";
    }
    if (state.canvasView === "layers") {
      return "Hover or focus canvas (← / → arrow keys) to inspect frequency (Hz) and Body / Hits / Dust dB.";
    }
    return "Hover or focus canvas (← / → arrow keys) to inspect frequency (Hz) and Input vs Sculpted dB.";
  }

  function handleCanvasHover(ev) {
    const rect = els.canvas.getBoundingClientRect();
    const padL = 44;
    const padR = 12;
    const w = Math.max(1, rect.width - padL - padR);
    const relX = ev.clientX - rect.left - padL;
    if (relX < 0 || relX > w) {
      state.hoverIndex = null;
      els.canvasHoverReadout.textContent = defaultCanvasReadoutText();
      drawHistogram();
      return;
    }

    const wfBins =
      state.waveformEnvelope && state.waveformEnvelope.length > 0
        ? state.waveformEnvelope
        : buildDryEnvelopeFromBuffer(state.dryAudioBuffer, 128);
    const count =
      state.canvasView === "waveform"
        ? wfBins.length || 128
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

  function isFocusableVisibleElement(el) {
    return Boolean(
      el &&
        !el.hidden &&
        !el.disabled &&
        !el.closest?.("[hidden]") &&
        !(el.closest?.(".slot-body") && el.closest?.(".is-collapsed"))
    );
  }

  function focusFirstAvailable(candidates) {
    for (const el of candidates) {
      if (isFocusableVisibleElement(el)) {
        el.focus();
        return el;
      }
    }
    return null;
  }

  function undoBounceFallbackChain(btn) {
    if (btn === els.hostUndoBounceBtn) {
      return [
        els.bounceHostBtn,
        els.downloadHostSlotBtn,
        els.hostFixture,
        els.hostLoadBtn,
        els.renderPreviewBtn,
        els.stickyPlayBtn,
      ];
    }
    if (btn === els.donorUndoBounceBtn) {
      return [
        els.bounceDonorBtn,
        els.downloadDonorSlotBtn,
        els.donorFixture,
        els.donorLoadBtn,
        els.bounceHostBtn,
        els.hostFixture,
        els.stickyPlayBtn,
      ];
    }
    return [
      els.hostUndoBounceBtn,
      els.donorUndoBounceBtn,
      els.bounceHostBtn,
      els.renderPreviewBtn,
      els.stickyPlayBtn,
    ];
  }

  function updateActionButtonsState() {
    const hasHost = Boolean(state.host);
    const readyToRender = hasHost && (state.mode === "single" || Boolean(state.donor));

    if (els.transportPanel) {
      els.transportPanel.classList.toggle("is-unloaded", !hasHost);
    }
    if (els.chambersGrid) {
      els.chambersGrid.classList.toggle("is-unloaded", !hasHost);
    }
    if (els.transportEmptyHint) {
      els.transportEmptyHint.hidden = readyToRender;
      if (hasHost && state.mode === "chimera" && !state.donor) {
        els.transportEmptyHint.textContent = "Load a Donor sound in Slot B (or click a Chimera Recipe) to render Chimera Graft.";
      } else {
        els.transportEmptyHint.textContent = "Click Play / Render Preview to auto-load the built-in percussion demo, or drop your own sound into Slot A.";
      }
    }

    const slotBusy = Boolean(state.slotMutationBusy);
    els.playHostRawBtn.disabled = !hasHost;
    els.playDonorRawBtn.disabled = !Boolean(state.donor);
    if (els.downloadHostSlotBtn) {
      els.downloadHostSlotBtn.hidden = !hasHost;
      els.downloadHostSlotBtn.disabled = !hasHost;
    }
    if (els.downloadDonorSlotBtn) {
      els.downloadDonorSlotBtn.hidden = !Boolean(state.donor);
      els.downloadDonorSlotBtn.disabled = !Boolean(state.donor);
    }
    els.swapSlotsBtn.disabled = slotBusy || !(hasHost || Boolean(state.donor));
    if (els.chimeraSwapBtn) {
      els.chimeraSwapBtn.disabled = slotBusy || state.mode !== "chimera" || !(hasHost || Boolean(state.donor));
    }

    // Keep Render Preview & Play active when unloaded so clicking auto-loads demo:corner1_percussive!
    const waitingDonorOnly = hasHost && state.mode === "chimera" && !state.donor;
    els.renderPreviewBtn.disabled = waitingDonorOnly || Boolean(state.demoLoading);
    els.playPauseBtn.disabled = waitingDonorOnly;
    if (els.stickyPlayBtn) els.stickyPlayBtn.disabled = waitingDonorOnly;

    const hasWet = Boolean(state.wetAudioBuffer || state.previewBlobUrl);
    const stretchMismatch = isNullAuditionStretchMismatched();

    for (const btn of [els.abDryBtn, els.stickyAbDryBtn]) {
      if (btn) btn.disabled = !hasHost;
    }
    for (const btn of [els.abWetBtn, els.stickyAbWetBtn]) {
      if (btn) btn.disabled = !hasHost || !hasWet;
    }
    const nullTitle = stretchMismatch
      ? "What Changed (Sculpted minus Original) requires Time Stretch = 1.00x (equal Wet and Dry lengths)"
      : "What Changed — subtracts Original from Sculpted so silence (\"null\") means zero change (Key: N)";
    for (const btn of [els.abNullBtn, els.stickyAbNullBtn]) {
      if (btn) {
        btn.disabled = !hasHost || !hasWet || stretchMismatch;
        btn.title = nullTitle;
      }
    }
    if (state.abMode === "null" && stretchMismatch) {
      setAbMode("wet");
    }

    if (els.playheadScrub) {
      const canScrub = Boolean(getActiveDurationSec() > 0);
      els.playheadScrub.disabled = !canScrub;
    }

    els.exportStemsBtn.disabled = !readyToRender;
    if (els.exportStemsZipBtn) els.exportStemsZipBtn.disabled = !readyToRender;
    els.bounceHostBtn.disabled = slotBusy || !readyToRender;
    els.bounceDonorBtn.disabled = slotBusy || !readyToRender;
    els.export16Btn.disabled = !readyToRender;
    els.export24Btn.disabled = !readyToRender;
    els.export32Btn.disabled = !readyToRender;
    syncExportPrimaryButton();
    updateDragWetDawBtn();

    const hostDepth = state.host?.undo_depth ?? (state.host?.can_undo ? 1 : 0);
    const donorDepth = state.donor?.undo_depth ?? (state.donor?.can_undo ? 1 : 0);
    let topUndoSlot = null;
    for (let i = state.bounceOrderStack.length - 1; i >= 0; i--) {
      const s = state.bounceOrderStack[i];
      if ((s === "host" && hostDepth > 0) || (s === "donor" && donorDepth > 0)) {
        topUndoSlot = s;
        break;
      }
    }
    if (!topUndoSlot) {
      topUndoSlot = hostDepth > 0 ? "host" : donorDepth > 0 ? "donor" : null;
    }
    const activeUndoEl = document.activeElement;
    els.undoBounceBtn.disabled = slotBusy || !topUndoSlot;
    els.undoBounceBtn.textContent = topUndoSlot === "host"
      ? `Undo Host (${hostDepth}/3)`
      : topUndoSlot === "donor"
      ? `Undo Donor (${donorDepth}/3)`
      : "Undo Bounce";

    if (els.stickyBounceBadge) {
      const hostLin = state.host?.lineage || null;
      const donorLin = state.donor?.lineage || null;
      const hostFull = hostLin
        ? state.host.bounced_from
          ? `${hostLin} · From: ${state.host.bounced_from}`
          : hostLin
        : null;
      const donorFull = donorLin
        ? state.donor.bounced_from
          ? `${donorLin} · From: ${state.donor.bounced_from}`
          : donorLin
        : null;
      if (hostLin && donorLin) {
        els.stickyBounceBadge.hidden = false;
        els.stickyBounceBadge.textContent = `A: ${hostLin} · B: ${donorLin}`;
        els.stickyBounceBadge.title = `A: ${hostFull} | B: ${donorFull}`;
      } else if (hostLin) {
        els.stickyBounceBadge.hidden = false;
        els.stickyBounceBadge.textContent = `A: ${hostLin}`;
        els.stickyBounceBadge.title = hostFull;
      } else if (donorLin) {
        els.stickyBounceBadge.hidden = false;
        els.stickyBounceBadge.textContent = `B: ${donorLin}`;
        els.stickyBounceBadge.title = donorFull;
      } else {
        els.stickyBounceBadge.hidden = true;
        els.stickyBounceBadge.textContent = "";
        els.stickyBounceBadge.title = "Active Slot A/B bounce pass";
      }
    }

    if (els.hostUndoBounceBtn) {
      els.hostUndoBounceBtn.hidden = hostDepth === 0;
      els.hostUndoBounceBtn.disabled = slotBusy || hostDepth === 0;
      els.hostUndoBounceBtn.textContent = `Undo A (${hostDepth}/3)`;
    }
    if (els.donorUndoBounceBtn) {
      els.donorUndoBounceBtn.hidden = donorDepth === 0;
      els.donorUndoBounceBtn.disabled = slotBusy || donorDepth === 0;
      els.donorUndoBounceBtn.textContent = `Undo B (${donorDepth}/3)`;
    }

    if (
      !slotBusy &&
      (activeUndoEl === els.hostUndoBounceBtn ||
        activeUndoEl === els.donorUndoBounceBtn ||
        activeUndoEl === els.undoBounceBtn) &&
      !isFocusableVisibleElement(activeUndoEl)
    ) {
      focusFirstAvailable(undoBounceFallbackChain(activeUndoEl));
    }

    if (els.hostReanalyzeFullBtn) {
      els.hostReanalyzeFullBtn.hidden = !(state.host?.was_trimmed && (state.cachedFiles.host || state.host?.path));
    }
    if (els.donorReanalyzeFullBtn) {
      els.donorReanalyzeFullBtn.hidden = !(state.donor?.was_trimmed && (state.cachedFiles.donor || state.donor?.path));
    }
    updateHistoryButtons();
  }

  function invalidateChimeraDonorWetState() {
    let stoppedStaleWet = false;
    const hadPriorPreview = Boolean(
      state.wetAudioBuffer || state.previewBlobUrl || hasPriorRenderTelemetry()
    );
    if (state.mode === "chimera" && (!els.autoPreview.checked || hadPriorPreview)) {
      if (
        !els.autoPreview.checked &&
        state.abMode !== "dry" &&
        (state.isPlaying || !els.previewAudio.paused)
      ) {
        stopPlayback(true);
        stoppedStaleWet = true;
        setStatus(
          "ok",
          "Donor updated — playback stopped (Auto-Render off; click Play or Render Preview for Wet audio)"
        );
      }
      if (state.previewBlobUrl && state.previewBlobUrl.startsWith("blob:")) {
        URL.revokeObjectURL(state.previewBlobUrl);
      }
      state.previewBlobUrl = null;
      releaseWetDownloadBlob();
      state.wetAudioBuffer = null;
      if (state.abMode !== "dry") {
        syncFallbackAudioElement(null);
      }
      if (hadPriorPreview) {
        updateActionButtonsState();
        markGainStripStale();
      }
    }
    updateDragWetDawBtn();
    return stoppedStaleWet;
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
      lineage.textContent = "";
      lineage.title = "";
      meta.classList.remove("is-trimmed");
      meta.title = "";
      meta.textContent = slot === "host"
        ? unloadedHostMetaText()
        : "Optional in Single Sound mode; required for Stage 1 Source Blend (Chimera Graft).";
      let stoppedStaleWet = false;
      if (slot === "host") {
        state.pendingAutoPlay = false;
        stopPlayback();
        if (state.previewBlobUrl && state.previewBlobUrl.startsWith("blob:")) {
          URL.revokeObjectURL(state.previewBlobUrl);
        }
        state.previewBlobUrl = null;
        releaseWetDownloadBlob();
        state.dryPlayUrl = null;
        state.dryBufferUrl = null;
        state.dryBufferPromise = null;
        state.dryAudioBuffer = null;
        state.wetAudioBuffer = null;
        state.sculptedHistogram = [];
        state.hostLayerHistograms = null;
        state.sculptedLayerHistograms = null;
        state.sculptedRatios = null;
        state.sculptedProfile = null;
        state.waveformEnvelope = [];
        state.outputTelemetry = null;
        state.postRenderNullDb = null;
        state.gainStripStale = false;
        state.serverSculptWarnings = [];
        updateGatedSliderStates();
        if (els.mPostNull) {
          els.mPostNull.textContent = "--";
          els.mPostNull.classList.remove("is-stale");
        }
      } else {
        state.donorAudioBuffer = null;
        if (els.donorTelemetrySummary) els.donorTelemetrySummary.hidden = true;
        stoppedStaleWet = invalidateChimeraDonorWetState();
      }
      updateActionButtonsState();
      updateStageBreadcrumb();
      updateChimeraStatePill();
      updateGainStagingStrip();
      updateAuditioningDryIndicator(false);
      updatePlayheadUi();
      drawHistogram();
      updateDragWetDawBtn();
      return { stoppedStaleWet };
    }

    state[slot] = data;
    const selectEl = slot === "host" ? els.hostFixture : els.donorFixture;
    if (
      selectEl &&
      typeof data.path === "string" &&
      data.path !== "" &&
      Array.from(selectEl.options || []).some((o) => o.value === data.path)
    ) {
      selectEl.value = data.path;
    }
    const badge = slot === "host" ? els.hostBadge : els.donorBadge;
    const meta = slot === "host" ? els.hostMeta : els.donorMeta;
    const lineage = slot === "host" ? els.hostLineage : els.donorLineage;

    badge.textContent = `${data.duration_sec.toFixed(2)}s · ${data.sample_rate}Hz · ${data.channels}ch`;
    badge.classList.add("loaded");

    const fullTitle =
      data.lineage && data.bounced_from
        ? `${data.lineage} · From: ${data.bounced_from}`
        : data.lineage || data.bounced_from || "";
    if (data.lineage) {
      lineage.textContent = data.lineage;
      lineage.hidden = false;
      lineage.title = fullTitle;
    } else {
      lineage.hidden = true;
      lineage.textContent = "";
      lineage.title = data.bounced_from || "";
    }

    const DEMO_DISPLAY_NAMES = {
      "demo:corner1_percussive": "Demo 1 · Boom-Bap Drum & Sub Loop",
      "demo:corner1": "Demo 1 · Boom-Bap Drum & Sub Loop",
      "demo:corner2_polyphonic": "Demo 2 · Warm Electric-Piano Chord Progression",
      "demo:corner2": "Demo 2 · Warm Electric-Piano Chord Progression",
      "demo:corner3_microtexture": "Demo 3 · Skittering Creature Granular Foley",
      "demo:corner3": "Demo 3 · Skittering Creature Granular Foley",
      "demo:corner4_subbass": "Demo 4 · Deep Sub-Bass & Harmonic Pulse",
      "demo:corner4": "Demo 4 · Deep Sub-Bass & Harmonic Pulse",
    };
    const displayPath = DEMO_DISPLAY_NAMES[data.path] || data.path;
    const techParts = [
      data.path,
      `${data.duration_sec.toFixed(2)}s`,
      `${data.sample_rate} Hz`,
      `${data.channels}ch`,
      `${data.tonal_tracks} tracked tones`,
      `${data.transient_events} hits`,
    ];
    if (data.was_trimmed && typeof data.original_duration_sec === "number") {
      techParts.push(`trimmed from ${data.original_duration_sec.toFixed(1)}s`);
    }
    meta.title = techParts.join(" · ");

    if (data.was_trimmed) {
      meta.classList.add("is-trimmed");
      meta.textContent = `Trimmed to ${data.duration_sec.toFixed(1)}s of ${data.original_duration_sec.toFixed(1)}s (set Max Sec = 0 for full clip) · ${data.tonal_tracks} tracked tones, ${data.transient_events} hits`;
    } else {
      meta.classList.remove("is-trimmed");
      meta.textContent = `${displayPath} — ${data.tonal_tracks} tracked tones, ${data.transient_events} hits`;
    }

    if (slot === "donor" && els.donorTelemetrySummary && data.profile) {
      const dp = data.profile;
      const dCents = driftCents(dp.mean_erb_centroid, dp.drift_volatility);
      els.donorTelemetrySummary.textContent =
        `Donor Profile — Body ${(dp.tonal_energy_ratio * 100).toFixed(0)}% · Hits ${((dp.transient_energy_ratio ?? 0) * 100).toFixed(0)}% (${dp.transient_density_hz.toFixed(1)} hits/s) · Dust ${(dp.dust_energy_ratio * 100).toFixed(0)}% · Drift ~${dCents}¢ wobble`;
      els.donorTelemetrySummary.title = `Donor inner-ear pitch drift: ${dp.drift_volatility.toFixed(4)} ERB`;
      els.donorTelemetrySummary.hidden = false;
    }

    let stoppedStaleWet = false;
    if (slot === "host") {
      const wasPlayingNonDry =
        state.abMode !== "dry" && (state.isPlaying || !els.previewAudio.paused);
      if (!els.autoPreview.checked && wasPlayingNonDry) {
        stopPlayback(true);
        stoppedStaleWet = true;
        setStatus(
          "ok",
          "Host updated — playback stopped (Auto-Render off; click Play or Render Preview for Wet audio)"
        );
      }
      const stamp = Date.now();
      if (state.previewBlobUrl && state.previewBlobUrl.startsWith("blob:")) {
        URL.revokeObjectURL(state.previewBlobUrl);
      }
      state.previewBlobUrl = null;
      releaseWetDownloadBlob();
      state.wetAudioBuffer = null;
      state.dryPlayUrl = `/api/original?slot=host&t=${stamp}`;
      state.dryBufferUrl = `/api/original?slot=host&bit_depth=32&t=${stamp}`;
      state.dryAudioBuffer = null;
      state.sculptedHistogram = [];
      state.hostLayerHistograms = data.layer_histograms || null;
      state.sculptedLayerHistograms = null;
      state.sculptedRatios = null;
      state.sculptedProfile = null;
      state.waveformEnvelope = [];
      state.outputTelemetry = null;
      state.postRenderNullDb = null;
      state.gainStripStale = false;
      state.dryBufferPromise = fetchDryAudioBuffer(state.dryBufferUrl);
      Promise.resolve(state.dryBufferPromise).then((decoded) => {
        if (decoded) {
          updateActionButtonsState();
          drawHistogram();
          updatePlayheadUi();
          applyPlaybackGainMatch();
          if (state.abMode === "dry" && state.isPlaying) {
            startWebAudioPlayback(0);
          }
        }
      });
      renderTelemetry(data);
    } else {
      stoppedStaleWet = invalidateChimeraDonorWetState();
      state.donorAudioBuffer = null;
      const donorUrl = `/api/original?slot=donor&bit_depth=32&t=${Date.now()}`;
      fetch(donorUrl)
        .then((res) => (res.ok ? res.arrayBuffer() : null))
        .then((buf) => {
          const ctx = buf ? ensureAudioContext() : null;
          return ctx ? ctx.decodeAudioData(buf.slice(0)) : null;
        })
        .then((decoded) => {
          if (decoded && state.donor === data) {
            state.donorAudioBuffer = decoded;
            if (state.canvasView === "waveform") drawHistogram();
          }
        })
        .catch(() => {});
      if (!state.host) {
        renderTelemetry(data);
      }
    }
    updateGainStagingStrip();
    state.serverSculptWarnings = [];
    updateGatedSliderStates();
    updateActionButtonsState();
    updateStageBreadcrumb();
    updateChimeraStatePill();
    updatePlayheadUi();
    drawHistogram();
    updateDragWetDawBtn();
    return { stoppedStaleWet };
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
          updateActionButtonsState();
        }
        return decoded;
      }
    } catch {
      // Non-fatal; fallback or next play will retry.
    }
    return null;
  }

  async function startInstantDemoStream(demoSlug, token) {
    const ctx = ensureAudioContext();
    if (!ctx) return;
    try {
      const res = await fetch(`/api/original?demo=${encodeURIComponent(demoSlug)}`);
      if (!res.ok) return;
      const bytes = await res.arrayBuffer();
      const decoded = await ctx.decodeAudioData(bytes.slice(0));
      if (state.userPausedDuringLoad || state.instantDemoToken !== token || state.wetAudioBuffer) return;
      state.instantDemoBuffer = decoded;
      state.pendingAutoPlay = true;
      await startWebAudioBufferOnly(decoded, 0);
      if (!state.previewAbort && !els.statusPill.classList.contains("is-busy")) {
        setStatus("ok", "Playing instant demo while sculpting...");
      }
    } catch {
      // If server doesn't expose ?demo= or decode fails, /api/analyze + /api/preview completes normally.
    }
  }

  async function analyzeFixture(slot, pathOverride = null, recMaxSec = null, opts = {}) {
    const { skipAutoPreview = false, autoPlay = false, demoToken = null } = opts;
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

    let counted = true;
    state.pendingAnalyses += 1;
    const finishAnalysisCount = () => {
      if (counted) {
        counted = false;
        state.pendingAnalyses = Math.max(0, state.pendingAnalyses - 1);
      }
    };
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
        finishAnalysisCount();
        const retry = res.status >= 500 ? () => analyzeFixture(slot, pathOverride, recMaxSec, opts) : null;
        showError(`Analyze failed: ${json.error || `HTTP ${res.status}`}`, retry);
        return;
      }

      state.bounceUndoHistory[slot] = [];
      state.bounceOrderStack = state.bounceOrderStack.filter((s) => s !== slot);
      state.cachedFiles[slot] = null;
      const uiRes = updateSlotUi(slot, json);
      saveLocalState();
      finishAnalysisCount();
      const canRenderCurrentMode = Boolean(state.host && (state.mode === "single" || state.donor));
      const staleNotice = uiRes?.stoppedStaleWet ? " — playback stopped (Auto-Render off)" : "";
      if (slot === "host" && state.host && state.mode === "chimera" && !state.donor) {
        setStatus(
          "ok",
          "Host analyzed — choose Demo 1–4 or drop audio in Slot B (Donor) to render Chimera Graft"
        );
      } else {
        setStatus("ok", `${slot.toUpperCase()} analyzed${staleNotice}`);
      }
      const shouldRender =
        !skipAutoPreview &&
        els.autoPreview.checked &&
        canRenderCurrentMode &&
        !(slot === "donor" && state.mode === "single");
      if (shouldRender || (autoPlay && canRenderCurrentMode)) {
        await renderPreview({ autoPlay, demoToken });
      }
    } catch (err) {
      finishAnalysisCount();
      showError(`Analyze failed: ${err.message}`, () => analyzeFixture(slot, pathOverride, recMaxSec, opts));
    } finally {
      finishAnalysisCount();
      loadBtn.classList.remove("is-busy-btn");
    }
  }

  async function uploadSlotFile(slot, file, overrideMaxSec = null) {
    if (!file) return;
    clearError();
    if (file.size === 0) {
      showError(`File '${file.name}' is empty (0 bytes) — choose a non-empty audio file.`);
      return;
    }
    const parts = file.name.split(".");
    const ext = parts.length > 1 ? parts.pop().toLowerCase() : "";
    if (ext && !ALLOWED_EXTS.has(ext)) {
      showError(
        `Unsupported file type '.${ext}'. Supported: .wav, .m4a, .flac, .aif, .aiff, .mp3, .caf, .aac, .ogg, .opus, .mp4`
      );
      return;
    }
    if (file.size > MAX_UPLOAD_BYTES) {
      showError(`File '${file.name}' exceeds the 50 MB Workbench upload limit.`);
      return;
    }

    const maxSecEl = slot === "host" ? els.hostMaxSec : els.donorMaxSec;
    const fftEl = slot === "host" ? els.hostFftSize : els.donorFftSize;
    if (overrideMaxSec !== null) {
      maxSecEl.value = String(overrideMaxSec);
    }
    const maxSeconds = Number(maxSecEl.value) || 0;
    const fftSize = Number(fftEl?.value) || 2048;

    let counted = true;
    state.pendingAnalyses += 1;
    const finishAnalysisCount = () => {
      if (counted) {
        counted = false;
        state.pendingAnalyses = Math.max(0, state.pendingAnalyses - 1);
      }
    };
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
        finishAnalysisCount();
        const retry = res.status >= 500 ? () => uploadSlotFile(slot, file, overrideMaxSec) : null;
        showError(`Upload failed: ${json.error || `HTTP ${res.status}`}`, retry);
        return;
      }

      state.bounceUndoHistory[slot] = [];
      state.bounceOrderStack = state.bounceOrderStack.filter((s) => s !== slot);
      if (slot === "donor" && state.mode !== "chimera") {
        setMode("chimera");
      }
      state.cachedFiles[slot] = file;
      const uiRes = updateSlotUi(slot, json);
      saveLocalState();
      finishAnalysisCount();
      const staleNotice = uiRes?.stoppedStaleWet ? " — playback stopped (Auto-Render off)" : "";
      if (slot === "host" && state.host && state.mode === "chimera" && !state.donor) {
        setStatus(
          "ok",
          "Host uploaded — choose Demo 1–4 or drop audio in Slot B (Donor) to render Chimera Graft"
        );
      } else {
        setStatus("ok", `${slot.toUpperCase()} uploaded${staleNotice}`);
      }
      if (els.autoPreview.checked && state.host && (state.mode === "single" || state.donor)) {
        await renderPreview();
      }
    } catch (err) {
      finishAnalysisCount();
      showError(`Upload failed: ${err.message}`, () => uploadSlotFile(slot, file, overrideMaxSec));
    } finally {
      finishAnalysisCount();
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
    if (state.slotMutationBusy || (!state.host && !state.donor)) return;
    clearError();
    state.slotMutationBusy = true;
    updateActionButtonsState();
    const swapBtns = [els.swapSlotsBtn, els.chimeraSwapBtn].filter(Boolean);
    swapBtns.forEach((b) => b.classList.add("is-busy-btn"));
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

      const tmpBounce = state.bounceUndoHistory.host;
      state.bounceUndoHistory.host = state.bounceUndoHistory.donor;
      state.bounceUndoHistory.donor = tmpBounce;
      state.bounceOrderStack = state.bounceOrderStack.map((s) =>
        s === "host" ? "donor" : s === "donor" ? "host" : s
      );

      const hostUiRes = updateSlotUi("host", json.host || null);
      const donorUiRes = updateSlotUi("donor", json.donor || null);
      saveLocalState();
      if (state.mode === "single" && state.donor) {
        setMode("chimera");
      }
      const stoppedStaleWet = Boolean(hostUiRes?.stoppedStaleWet || donorUiRes?.stoppedStaleWet);
      const staleNotice = stoppedStaleWet ? " — playback stopped (Auto-Render off)" : "";
      setStatus("ok", `Swapped Host ↔ Donor${staleNotice}`);
      if (els.autoPreview.checked && state.host && (state.mode === "single" || state.donor)) {
        await renderPreview();
      }
    } catch (err) {
      showError(`Swap failed: ${err.message}`, swapSlots);
    } finally {
      state.slotMutationBusy = false;
      swapBtns.forEach((b) => b.classList.remove("is-busy-btn"));
      updateActionButtonsState();
    }
  }

  function hasAudioContextSupport() {
    return Boolean(window.AudioContext || window.webkitAudioContext);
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

  // Must be called synchronously on line 1 of click handlers before any await!
  function unlockAudioContextSync() {
    const ctx = ensureAudioContext();
    if (ctx && ctx.state === "suspended") {
      ctx.resume().catch(() => {});
    }
    return ctx;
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

  function computeBufferRms(audioBuffer) {
    if (!audioBuffer || typeof audioBuffer.numberOfChannels !== "number" || !audioBuffer.length) {
      return -300;
    }
    if (typeof audioBuffer._kWeightedDbfs === "number" && Number.isFinite(audioBuffer._kWeightedDbfs)) {
      return audioBuffer._kWeightedDbfs;
    }
    const fs = Math.max(8000, Number(audioBuffer.sampleRate) || 44100);
    // Stage 1: ITU-R BS.1770 high-shelf pre-filter (+4 dB @ ~1.5 kHz)
    const db1 = 3.999843853973347;
    const f1 = 1681.974450955533;
    const q1 = 0.7071752369554196;
    const k1 = Math.tan((Math.PI * f1) / fs);
    const vh = Math.pow(10, db1 / 20);
    const vb = Math.pow(vh, 0.4996667741545416);
    const d1 = 1 + k1 / q1 + k1 * k1;
    const b10 = (vh + (vb * k1) / q1 + k1 * k1) / d1;
    const b11 = (2 * (k1 * k1 - vh)) / d1;
    const b12 = (vh - (vb * k1) / q1 + k1 * k1) / d1;
    const a11 = (2 * (k1 * k1 - 1)) / d1;
    const a12 = (1 - k1 / q1 + k1 * k1) / d1;

    // Stage 2: 2nd-order Butterworth 60 Hz high-pass
    const f2 = 60.0;
    const q2 = Math.SQRT1_2;
    const k2 = Math.tan((Math.PI * f2) / fs);
    const d2 = 1 + k2 / q2 + k2 * k2;
    const b20 = 1 / d2;
    const b21 = -2 / d2;
    const b22 = 1 / d2;
    const a21 = (2 * (k2 * k2 - 1)) / d2;
    const a22 = (1 - k2 / q2 + k2 * k2) / d2;

    const numCh = audioBuffer.numberOfChannels;
    const len = audioBuffer.length;
    let totalMeanSq = 0;
    for (let c = 0; c < numCh; c++) {
      const ch = audioBuffer.getChannelData(c);
      let z1a = 0;
      let z1b = 0;
      let z2a = 0;
      let z2b = 0;
      let sumSq = 0;
      for (let i = 0; i < len; i++) {
        const x = ch[i];
        const y1 = b10 * x + z1a;
        z1a = b11 * x - a11 * y1 + z1b;
        z1b = b12 * x - a12 * y1;

        const y2 = b20 * y1 + z2a;
        z2a = b21 * y1 - a21 * y2 + z2b;
        z2b = b22 * y1 - a22 * y2;
        sumSq += y2 * y2;
      }
      totalMeanSq += sumSq / len;
    }
    const avgMeanSq = totalMeanSq / Math.max(1, numCh);
    const dbfs = avgMeanSq > 1e-18 ? 10 * Math.log10(avgMeanSq) : -300;
    audioBuffer._kWeightedDbfs = dbfs;
    return dbfs;
  }

  function computeAttenuatingGains() {
    const prePeakDbfs =
      state.outputTelemetry?.preCeilingPeakDbfs ??
      state.outputTelemetry?.peakDbfs ??
      0;
    const preCeilingPeak = prePeakDbfs > -299 ? Math.pow(10, prePeakDbfs / 20) : 0;
    const wetHeadroomGain = isCeilingEffectivelyBypassed() ? 1.0 / Math.max(1.0, preCeilingPeak) : 1.0;
    const dryPeakDbfs = state.host?.peak_dbfs ?? 0;
    const dryPeak = dryPeakDbfs > -299 ? Math.pow(10, dryPeakDbfs / 20) : 0;
    const dryHeadroomGain = 1.0 / Math.max(1.0, dryPeak);

    if (state.abMode === "null") {
      const sharedSafe = Math.min(wetHeadroomGain, dryHeadroomGain);
      return {
        wetGain: sharedSafe,
        dryGain: -sharedSafe,
        wetAbs: sharedSafe,
        dryAbs: sharedSafe,
      };
    }

    let wetMatch = 1.0;
    let dryMatch = 1.0;
    if (els.rmsLevelMatch.checked && state.host && state.outputTelemetry) {
      const rawDryDb = state.dryAudioBuffer
        ? computeBufferRms(state.dryAudioBuffer)
        : state.host.rms_dbfs;
      const rawWetDb = state.wetAudioBuffer
        ? computeBufferRms(state.wetAudioBuffer)
        : state.outputTelemetry.rmsDbfs;
      const dryEffDb = rawDryDb + 20 * Math.log10(Math.max(1e-6, dryHeadroomGain));
      const wetEffDb = rawWetDb + 20 * Math.log10(Math.max(1e-6, wetHeadroomGain));
      if (dryEffDb > -250 && wetEffDb > -250) {
        if (dryEffDb > wetEffDb) {
          dryMatch = Math.max(0.05, Math.min(1.0, Math.pow(10, (wetEffDb - dryEffDb) / 20)));
        } else if (wetEffDb > dryEffDb) {
          wetMatch = Math.max(0.05, Math.min(1.0, Math.pow(10, (dryEffDb - wetEffDb) / 20)));
        }
      }
    }

    const wetGain = Math.min(1.0, wetHeadroomGain * wetMatch);
    const dryGain = Math.min(1.0, dryHeadroomGain * dryMatch);
    return {
      wetGain,
      dryGain,
      wetAbs: wetGain,
      dryAbs: dryGain,
    };
  }

  function gainToDbStr(g) {
    if (g <= 1e-6) return "-inf";
    const db = cleanZero(20 * Math.log10(g), 0.05);
    return `${db > 0 ? "+" : ""}${db.toFixed(1)} dB`;
  }

  function applyPlaybackGainMatch() {
    const gains = computeAttenuatingGains();
    if (els.monitorTrimReadout) {
      if (state.abMode === "null") {
        els.monitorTrimReadout.textContent = `What Changed (Sculpted − Original · ${gainToDbStr(gains.wetAbs)})`;
      } else {
        els.monitorTrimReadout.textContent = `Dry ${gainToDbStr(gains.dryAbs)} · Wet ${gainToDbStr(gains.wetAbs)}`;
      }
    }

    const mode = state.abMode;
    if (state.audioCtx && state.wetGainNode && state.dryGainNode) {
      const now = state.audioCtx.currentTime;
      if (mode === "null") {
        state.wetGainNode.gain.setTargetAtTime(gains.wetGain, now, 0.008);
        state.dryGainNode.gain.setTargetAtTime(gains.dryGain, now, 0.008);
      } else if (mode === "dry") {
        state.wetGainNode.gain.setTargetAtTime(0.0, now, 0.008);
        state.dryGainNode.gain.setTargetAtTime(gains.dryGain, now, 0.008);
      } else {
        state.wetGainNode.gain.setTargetAtTime(gains.wetGain, now, 0.008);
        state.dryGainNode.gain.setTargetAtTime(0.0, now, 0.008);
      }
      state.masterGainNode.gain.setTargetAtTime(1.0, now, 0.008);
    } else if (!isCeilingEffectivelyBypassed()) {
      els.previewAudio.volume = Math.min(1.0, mode === "dry" ? gains.dryAbs : gains.wetAbs);
    }
  }

  function getActiveDurationSec() {
    if (state.playingRawSlot === "donor" && state.donorAudioBuffer) {
      return state.donorAudioBuffer.duration || 0;
    }
    if (state.playingRawSlot === "instant" && state.instantDemoBuffer) {
      return state.instantDemoBuffer.duration || 0;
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

  function updatePlayheadUi() {
    const dur = getActiveDurationSec();
    const pos = getPlayheadSec();
    if (els.playheadReadout) {
      els.playheadReadout.textContent = `${formatClock(pos)} / ${formatClock(dur)}`;
    }
    if (els.playheadScrub) {
      if (!state.isScrubbingPlayhead) {
        const frac = dur > 1e-6 ? Math.min(1, Math.max(0, pos / dur)) : 0;
        els.playheadScrub.value = String(Math.round(frac * 1000));
      }
      els.playheadScrub.setAttribute("aria-valuetext", `${formatClock(pos)} of ${formatClock(dur)}`);
    }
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
    const label = Boolean(playing || (state.pendingAutoPlay && !state.userPausedDuringLoad)) ? "Pause" : "Play";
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
    updatePlayheadUi();
    if (state.canvasView === "waveform") drawHistogram();
  }

  function schedulePlayheadAnimation() {
    if (state.playheadRaf) cancelAnimationFrame(state.playheadRaf);
    const tick = () => {
      if (!state.isPlaying && els.previewAudio.paused) {
        state.playheadRaf = null;
        return;
      }
      updatePlayheadUi();
      if (state.canvasView === "waveform") {
        drawHistogram();
      }
      state.playheadRaf = requestAnimationFrame(tick);
    };
    state.playheadRaf = requestAnimationFrame(tick);
  }

  async function startWebAudioBufferOnly(buffer, offsetSec = 0) {
    const ctx = ensureAudioContext();
    if (!ctx || !buffer) return false;
    if (ctx.state === "suspended") {
      try {
        await ctx.resume();
      } catch {
        return false;
      }
    }
    stopSourcesOnly();
    state.playingRawSlot = "instant";
    const loop = els.loopToggle.checked;
    const now = ctx.currentTime + 0.01;
    const src = ctx.createBufferSource();
    src.buffer = buffer;
    src.loop = loop;
    state.dryGainNode.gain.setValueAtTime(1.0, ctx.currentTime);
    state.wetGainNode.gain.setValueAtTime(0.0, ctx.currentTime);
    src.connect(state.dryGainNode);
    const dur = Math.max(0.01, buffer.duration);
    const startOff = loop ? offsetSec % dur : Math.min(offsetSec, Math.max(0, dur - 0.01));
    src.start(now, startOff);
    state.rawSource = src;
    state.isPlaying = true;
    state.playbackStartCtxTime = now;
    state.playbackOffsetSec = startOff;
    src.onended = () => {
      if (!loop && state.rawSource === src) stopPlayback(true);
    };
    syncPlayButtonLabels(true);
    updatePlayheadUi();
    schedulePlayheadAnimation();
    return true;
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
      updatePlayheadUi();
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

    const activeBuf = state.abMode === "dry" ? dryBuf || wetBuf : wetBuf || dryBuf;
    const refDur = Math.max(0.01, activeBuf.duration);
    const startOff = loop ? offsetSec % refDur : Math.min(offsetSec, Math.max(0, refDur - 0.01));
    const stretchMismatch = hasBufferDurationMismatch(wetBuf, dryBuf);

    applyPlaybackGainMatch();

    if (wetBuf && (!stretchMismatch || state.abMode !== "dry")) {
      const ws = ctx.createBufferSource();
      ws.buffer = wetBuf;
      ws.loop = loop;
      ws.connect(state.wetGainNode);
      const wOff = stretchMismatch && state.abMode === "dry" ? (startOff / refDur) * wetBuf.duration : startOff;
      ws.start(now, Math.min(wOff, Math.max(0, wetBuf.duration - 0.005)));
      state.wetSource = ws;
      ws.onended = () => {
        if (!loop && state.abMode !== "dry" && state.wetSource === ws) {
          stopPlayback(true);
        }
      };
    }

    if (dryBuf && (!stretchMismatch || state.abMode === "dry")) {
      const ds = ctx.createBufferSource();
      ds.buffer = dryBuf;
      ds.loop = loop;
      ds.connect(state.dryGainNode);
      const dOff = stretchMismatch && state.abMode !== "dry" ? (startOff / refDur) * dryBuf.duration : startOff;
      ds.start(now, Math.min(dOff, Math.max(0, dryBuf.duration - 0.005)));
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
    updatePlayheadUi();
    schedulePlayheadAnimation();
    return true;
  }

  function syncFallbackAudioElement(url) {
    if (!url || isCeilingEffectivelyBypassed() || url.includes("bit_depth=32")) {
      els.previewAudio.removeAttribute("src");
      els.previewAudio.load();
      return;
    }
    els.previewAudio.loop = els.loopToggle.checked;
    els.previewAudio.src = url;
  }

  function setAbMode(nextMode) {
    const prevMode = state.abMode;
    let resolvedMode = nextMode === "dry" ? "dry" : nextMode === "null" ? "null" : "wet";
    if (resolvedMode === "null" && isNullAuditionStretchMismatched()) {
      resolvedMode = "wet";
      setStatus(
        "ok",
        "What Changed (Sculpted minus Original) requires Time Stretch = 1.00x (equal Wet and Dry lengths)"
      );
    }
    state.abMode = resolvedMode;
    const isDry = state.abMode === "dry";
    const isWet = state.abMode === "wet";
    const isNull = state.abMode === "null";

    const syncGroup = (dryBtn, wetBtn, nullBtn) => {
      if (dryBtn) {
        dryBtn.classList.toggle("active", isDry);
        dryBtn.setAttribute("aria-pressed", String(isDry));
      }
      if (wetBtn) {
        wetBtn.classList.toggle("active", isWet);
        wetBtn.setAttribute("aria-pressed", String(isWet));
      }
      if (nullBtn) {
        nullBtn.classList.toggle("active", isNull);
        nullBtn.setAttribute("aria-pressed", String(isNull));
      }
    };
    syncGroup(els.abDryBtn, els.abWetBtn, els.abNullBtn);
    syncGroup(els.stickyAbDryBtn, els.stickyAbWetBtn, els.stickyAbNullBtn);
    updateAuditioningDryIndicator(false);

    if (state.audioCtx && (state.wetAudioBuffer || state.dryAudioBuffer)) {
      const wetBuf = state.wetAudioBuffer;
      const dryBuf = state.dryAudioBuffer;
      const stretchMismatch = hasBufferDurationMismatch(wetBuf, dryBuf);
      if (stretchMismatch && prevMode !== state.abMode) {
        const prevDur = Math.max(1e-6, prevMode === "dry" ? dryBuf.duration : wetBuf.duration);
        const nextDur = Math.max(1e-6, isDry ? dryBuf.duration : wetBuf.duration);
        const frac = Math.min(1, Math.max(0, getPlayheadSec() / prevDur));
        const mappedOff = frac * nextDur;
        state.playbackOffsetSec = mappedOff;
        if (state.isPlaying || state.playingRawSlot === "donor") {
          startWebAudioPlayback(mappedOff);
          return;
        }
        updatePlayheadUi();
      }
      if (
        state.isPlaying &&
        !isDry &&
        state.wetAudioBuffer &&
        (!state.wetSource || state.wetSource.buffer !== state.wetAudioBuffer)
      ) {
        startWebAudioPlayback(getPlayheadSec());
        return;
      }
      applyPlaybackGainMatch();
      if (state.playingRawSlot === "donor" && state.host) {
        startWebAudioPlayback(0);
      }
      return;
    }

    if (isNull) {
      showError("What Changed audition requires WebAudio (AudioContext) support in this browser.");
      return;
    }

    const targetUrl = isDry ? state.dryPlayUrl : state.previewBlobUrl;
    if (targetUrl && !isCeilingEffectivelyBypassed() && !targetUrl.includes("bit_depth=32") && !targetUrl.startsWith("webaudio:")) {
      const wasPlaying = !els.previewAudio.paused;
      const prevDur = Math.max(1e-6, Number.isFinite(els.previewAudio.duration) ? els.previewAudio.duration : 1);
      const frac = Math.min(1, Math.max(0, (els.previewAudio.currentTime || 0) / prevDur));
      els.previewAudio.src = targetUrl;
      els.previewAudio.addEventListener(
        "loadedmetadata",
        () => {
          if (Number.isFinite(els.previewAudio.duration) && els.previewAudio.duration > 0) {
            els.previewAudio.currentTime = Math.min(frac * els.previewAudio.duration, Math.max(0, els.previewAudio.duration - 0.02));
          }
          applyPlaybackGainMatch();
          if (wasPlaying) els.previewAudio.play().catch((err) => showError(`Playback failed: ${err.message}`));
        },
        { once: true }
      );
    }
  }

  function isPrimaryHostSlot() {
    return !state.host || state.host.id === "host";
  }

  async function flushPatchSyncNow() {
    clearTimeout(state.patchSyncTimer);
    state.patchSyncTimer = null;
    if (!isPrimaryHostSlot()) {
      state.pendingPatchSync = false;
      return;
    }
    if (!state.pendingPatchSync) return;
    try {
      const effective = collectEffectiveState();
      const body = {
        mode: state.mode,
        preset: null,
        recipe: null,
        params: effective.params,
        chimera: state.mode === "chimera" ? effective.chimera : null,
        layer_mask: currentLayerMask(),
      };
      const res = await fetch("/api/patch", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
      });
      const verRaw = res.headers.get("X-Active-Patch-Version");
      if (verRaw !== null) {
        const parsedVer = Number(verRaw);
        if (Number.isFinite(parsedVer) && parsedVer >= 0) {
          state.activePatchVersion = parsedVer;
        }
      }
      if (res.ok) {
        state.pendingPatchSync = false;
      }
    } catch {
      // Non-fatal background sync.
    }
  }

  function schedulePatchSync(opts = {}) {
    const { forcePatchPost = false } = opts;
    if (!isPrimaryHostSlot()) return;
    state.pendingPatchSync = true;
    const willAutoPreview =
      !forcePatchPost &&
      Boolean(els.autoPreview?.checked) &&
      Boolean(state.host) &&
      (state.mode === "single" || Boolean(state.donor));
    if (willAutoPreview) {
      clearTimeout(state.patchSyncTimer);
      state.patchSyncTimer = null;
      return;
    }
    clearTimeout(state.patchSyncTimer);
    state.patchSyncTimer = setTimeout(() => {
      flushPatchSyncNow();
    }, 180);
  }

  function scheduleAutoPreview() {
    if (!els.autoPreview.checked) return;
    if (!state.host) return;
    if (state.mode === "chimera" && !state.donor) return;

    if (state.previewAbort) {
      ++state.activePreviewReqId;
      state.previewAbort.abort();
      state.previewAbort = null;
      clearInterval(state.renderElapsedTimer);
      state.renderElapsedTimer = null;
      els.renderPreviewBtn.classList.remove("is-busy-btn");
      if (els.cancelPreviewBtn) els.cancelPreviewBtn.hidden = true;
      updateGainStagingStrip(false);
      if (els.statusPill.classList.contains("is-busy")) {
        setStatus("ok", "Render queued...");
      }
    } else if (state.renderElapsedTimer) {
      clearInterval(state.renderElapsedTimer);
      state.renderElapsedTimer = null;
    }

    clearTimeout(state.previewTimer);
    els.renderMs.textContent = "Render: Queued...";
    state.previewTimer = setTimeout(() => {
      renderPreview();
    }, 180);
  }

  async function fetchLayerHistogramsTelemetry(payload) {
    try {
      const res = await fetch("/api/preview?telemetry=json", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      });
      if (!res.ok) return;
      const json = await res.json();
      if (json.sculpted_profile && typeof json.sculpted_profile.input_sub_lr_correlation === "number" && state.sculptedProfile) {
        state.sculptedProfile.inputSubLrCorr = json.sculpted_profile.input_sub_lr_correlation;
        renderTelemetry(state.host);
      }
      if (json.layer_histograms) {
        state.sculptedLayerHistograms = json.layer_histograms;
        drawHistogram();
        if (state.hoverIndex !== null) updateReadoutForIndex(state.hoverIndex);
      }
    } catch {
      // Optional telemetry fallback.
    }
  }

  async function renderPreview(opts = {}) {
    const { autoPlay = false, resumeOffsetOverride = null, demoToken = null } = opts;
    if (!state.host) {
      showError("Load Host audio first", null, { offerDemo: true });
      return;
    }
    if (state.mode === "chimera" && !state.donor) {
      showError("Load Donor audio in Slot B for Chimera Graft mode");
      return;
    }

    clearError();
    clearTimeout(state.previewTimer);
    state.previewTimer = null;
    if (state.previewAbort) {
      state.previewAbort.abort();
    }
    const controller = new AbortController();
    state.previewAbort = controller;
    const reqId = ++state.activePreviewReqId;
    if (autoPlay && !state.userPausedDuringLoad) state.pendingAutoPlay = true;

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

    clearTimeout(state.patchSyncTimer);
    state.patchSyncTimer = null;
    const wantsSyncPatch = Boolean(state.pendingPatchSync && isPrimaryHostSlot());

    let outcome = "ok";
    try {
      const bitDepth = hasAudioContextSupport() || isCeilingEffectivelyBypassed() ? 32 : 16;
      const payload = collectPayload({ bit_depth: bitDepth, sync_patch: wantsSyncPatch });
      const res = await fetch("/api/preview", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
        signal: controller.signal,
      });
      if (reqId !== state.activePreviewReqId) return;

      if (res.status === 499) {
        outcome = "cancelled";
        if (reqId === state.activePreviewReqId) {
          state.previewAbort = null;
          clearInterval(state.renderElapsedTimer);
          els.renderPreviewBtn.classList.remove("is-busy-btn");
          if (els.cancelPreviewBtn) els.cancelPreviewBtn.hidden = true;
          if (state.previewTimer !== null) return;
          els.renderMs.textContent = "Render: Cancelled";
          if (hasPriorRenderTelemetry()) {
            markGainStripStale();
          } else {
            updateGainStagingStrip(false);
          }
          setStatus("ok", "Preview cancelled");
          if (wantsSyncPatch) schedulePatchSync({ forcePatchPost: true });
        }
        return;
      }
      if (!res.ok) {
        outcome = "error";
        const errJson = await res.json().catch(() => ({}));
        throw Object.assign(new Error(errJson.error || `HTTP ${res.status}`), {
          retry: () => renderPreview(opts),
        });
      }

      const patchVerRaw = res.headers.get("X-Active-Patch-Version");
      if (patchVerRaw !== null) {
        const parsedVer = Number(patchVerRaw);
        if (Number.isFinite(parsedVer) && parsedVer >= 0) {
          state.activePatchVersion = parsedVer;
        }
      }
      if (wantsSyncPatch && reqId === state.activePreviewReqId) {
        state.pendingPatchSync = false;
      }

      const postNullRaw = res.headers.get("X-Post-Render-Null-Db");
      if (postNullRaw !== null) {
        const trimmedNull = postNullRaw.trim();
        state.postRenderNullDb =
          trimmedNull && trimmedNull !== "null" && Number.isFinite(Number(trimmedNull))
            ? Number(trimmedNull)
            : null;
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
      const channelRmsRaw = res.headers.get("X-Output-Channel-Rms") || "";
      const channelRms = channelRmsRaw ? channelRmsRaw.split(",").map((s) => s.trim()) : null;
      const ceilingSamples = Number(res.headers.get("X-Ceiling-Samples") || "0");
      const limitedSamples = Number(res.headers.get("X-Limited-Samples") || String(ceilingSamples));
      const over0dbfsSamples = Number(res.headers.get("X-Over-0dbfs-Samples") || "0");

      const histRaw = res.headers.get("X-Sculpted-Histogram") || "";
      state.sculptedHistogram = histRaw ? histRaw.split(",").map((s) => Number(s) || 0) : [];

      const layerHistRaw = res.headers.get("X-Layer-Histograms");
      if (layerHistRaw) {
        try {
          state.sculptedLayerHistograms = JSON.parse(layerHistRaw);
        } catch {
          // Ignore malformed optional header.
        }
      } else {
        state.sculptedLayerHistograms = null;
        if (state.canvasView === "layers") {
          fetchLayerHistogramsTelemetry(payload);
        }
      }

      const ratiosRaw = res.headers.get("X-Sculpted-Ratios") || "";
      state.sculptedRatios = ratiosRaw ? ratiosRaw.split(",").map((s) => Number(s) || 0) : null;

      const profRaw = res.headers.get("X-Sculpted-Profile") || "";
      const inSubCorrRaw = res.headers.get("X-Input-Sub-Lr-Corr");
      const inSubCorr =
        inSubCorrRaw !== null && inSubCorrRaw.trim() !== "" && Number.isFinite(Number(inSubCorrRaw))
          ? Number(inSubCorrRaw)
          : null;
      if (profRaw) {
        const parts = profRaw.split(",").map((s) => Number(s) || 0);
        state.sculptedProfile = parts.length >= 5
          ? {
              centroidErb: parts[0],
              spreadErb: parts[1],
              driftVolatility: parts[2],
              subBassRatio: parts[3],
              transientDensityHz: parts[4],
              subLrCorr: parts.length >= 6 ? parts[5] : null,
              inputSubLrCorr: inSubCorr,
            }
          : null;
      } else {
        state.sculptedProfile = null;
      }

      const wfRaw = res.headers.get("X-Waveform-Envelope") || "";
      state.waveformEnvelope = wfRaw
        ? wfRaw.split(",").map((tuple) => {
            const [a, b, c, d] = tuple.split(":");
            return {
              inPeak: Number(a) || 0,
              outPeak: Number(b) || 0,
              inRms: c !== undefined ? Number(c) || 0 : undefined,
              outRms: d !== undefined ? Number(d) || 0 : undefined,
            };
          })
        : [];

      state.outputTelemetry = {
        durationSec: durSec,
        peakDbfs,
        rmsDbfs,
        preCeilingPeakDbfs,
        crestDb,
        channelPeaks,
        channelRms,
        ceilingSamples,
        limitedSamples,
        over0dbfsSamples,
      };
      state.gainStripStale = false;

      const playingDry = (state.isPlaying || !els.previewAudio.paused) && state.abMode === "dry";
      const wavBytes = await res.arrayBuffer();
      if (reqId !== state.activePreviewReqId) return;
      if (state.previewBlobUrl && state.previewBlobUrl.startsWith("blob:")) {
        URL.revokeObjectURL(state.previewBlobUrl);
      }
      if (bitDepth === 16) {
        state.previewBlobUrl = URL.createObjectURL(new Blob([wavBytes], { type: "audio/wav" }));
        if (!playingDry) {
          syncFallbackAudioElement(state.previewBlobUrl);
        }
      } else {
        state.previewBlobUrl = "webaudio:32f";
        if (!playingDry) {
          syncFallbackAudioElement(null);
        }
      }
      releaseWetDownloadBlob();
      state.wetDownloadBlobUrl =
        bitDepth === 16 || typeof URL?.createObjectURL !== "function"
          ? null
          : URL.createObjectURL(new Blob([wavBytes], { type: "audio/wav" }));
      updateDragWetDawBtn();

      const ctx = ensureAudioContext();
      if (ctx) {
        const decoded = await ctx.decodeAudioData(wavBytes.slice(0));
        if (reqId !== state.activePreviewReqId) return;
        state.wetAudioBuffer = decoded;
        updateActionButtonsState();
      }

      const wasPlaying = state.isPlaying || !els.previewAudio.paused;
      const isMatchingInstant = Boolean(demoToken && state.instantDemoToken === demoToken);
      const resumeOffset = resumeOffsetOverride !== null ? resumeOffsetOverride : getPlayheadSec();

      if (state.abMode === "dry" && wasPlaying && state.playingRawSlot !== "instant") {
        if (state.wetSource) {
          try {
            state.wetSource.onended = null;
            state.wetSource.stop();
            state.wetSource.disconnect();
          } catch (_) {
            // Ignore already-stopped source.
          }
          state.wetSource = null;
        }
        applyPlaybackGainMatch();
      } else if (wasPlaying || ((autoPlay || isMatchingInstant) && !state.userPausedDuringLoad)) {
        if (ctx) {
          const targetOff =
            resumeOffsetOverride !== null
              ? resumeOffsetOverride
              : autoPlay && !wasPlaying
              ? 0
              : resumeOffset;
          await startWebAudioPlayback(targetOff);
          if (reqId !== state.activePreviewReqId) return;
        } else if (bitDepth === 16 && els.previewAudio.src) {
          els.previewAudio.currentTime = autoPlay ? 0 : Math.min(resumeOffset, durSec);
          els.previewAudio.play().catch((err) => showError(`Playback failed: ${err.message}`));
        }
      } else {
        applyPlaybackGainMatch();
      }

      const warnHdr = res.headers.get("X-Sculpt-Warnings");
      state.serverSculptWarnings = warnHdr
        ? warnHdr.split(" | ").map((s) => s.trim()).filter(Boolean)
        : [];
      updateGatedSliderStates();

      els.renderMs.textContent = `Render: ${ms} ms`;
      renderTelemetry(state.host);
      updateGainStagingStrip(false);
      updateActionButtonsState();
      updatePlayheadUi();
      drawHistogram();
      if (state.hoverIndex !== null) updateReadoutForIndex(state.hoverIndex);
      if (reqId === state.activePreviewReqId) {
        state.previewAbort = null;
        clearInterval(state.renderElapsedTimer);
        els.renderPreviewBtn.classList.remove("is-busy-btn");
        if (els.cancelPreviewBtn) els.cancelPreviewBtn.hidden = true;
      }
      const clampNotice = state.pendingClampNotice;
      state.pendingClampNotice = null;
      setStatus(
        "ok",
        state.serverSculptWarnings.length > 0
          ? `Preview ready — Note: ${state.serverSculptWarnings[0]}`
          : clampNotice
          ? `Preview ready — ${clampNotice}`
          : "Preview ready"
      );
    } catch (err) {
      if (reqId !== state.activePreviewReqId) return;
      state.previewAbort = null;
      clearInterval(state.renderElapsedTimer);
      els.renderPreviewBtn.classList.remove("is-busy-btn");
      if (els.cancelPreviewBtn) els.cancelPreviewBtn.hidden = true;
      if (err.name === "AbortError") {
        outcome = "cancelled";
        if (state.previewTimer !== null) return;
        els.renderMs.textContent = "Render: Cancelled";
        if (hasPriorRenderTelemetry()) {
          markGainStripStale();
        } else {
          updateGainStagingStrip(false);
        }
        if (wantsSyncPatch) schedulePatchSync({ forcePatchPost: true });
        return;
      }
      outcome = "error";
      els.renderMs.textContent = "Render: Error";
      if (hasPriorRenderTelemetry()) {
        markGainStripStale();
      } else {
        updateGainStagingStrip(false);
      }
      if (wantsSyncPatch) schedulePatchSync({ forcePatchPost: true });
      showError(`Preview failed: ${err.message}`, err.retry || (() => renderPreview(opts)));
    } finally {
      if (reqId === state.activePreviewReqId) {
        state.previewAbort = null;
        clearInterval(state.renderElapsedTimer);
        els.renderPreviewBtn.classList.remove("is-busy-btn");
        if (els.cancelPreviewBtn) els.cancelPreviewBtn.hidden = true;
        if (outcome === "cancelled" && els.renderMs.textContent.startsWith("Rendering")) {
          els.renderMs.textContent = "Render: Cancelled";
        }
        if (state.pendingAutoPlay) {
          state.pendingAutoPlay = false;
          syncPlayButtonLabels(Boolean(state.isPlaying || (els.previewAudio && !els.previewAudio.paused)));
        }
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

  function sanitizeSlotWavStem(rawPath, fallback) {
    const raw = String(rawPath || "").trim();
    if (!raw) return fallback;
    const base = raw.split(/[\\/]/).pop() || raw;
    const noDemo = base.replace(/^demo:/i, "");
    const noExt = noDemo.replace(/\.(wav|m4a|mp4|flac|aif|aiff|mp3|caf|ogg|opus|aac)$/i, "");
    const safe = noExt.replace(/[^A-Za-z0-9._-]+/g, "_").replace(/^_+|_+$/g, "");
    return safe || fallback;
  }

  function slotSavedWavFilename(slot) {
    const slotData = state[slot];
    const fallback = slot === "host" ? "host_slot" : "donor_slot";
    const stem = sanitizeSlotWavStem(slotData?.path, fallback);
    const suffix = slot === "host" ? "_slotA" : "_slotB";
    return stem.endsWith(suffix) ? `${stem}.wav` : `${stem}${suffix}.wav`;
  }

  function downloadSlotWav(slot) {
    if (!state[slot]) return;
    const filename = slotSavedWavFilename(slot);
    triggerBrowserDownload(`/api/original?slot=${encodeURIComponent(slot)}`, filename);
    const slotLabel = slot === "host" ? "Slot A (Host)" : "Slot B (Donor)";
    if (typeof state[slot].peak_dbfs === "number" && state[slot].peak_dbfs > 0.0) {
      setStatus(
        "ok",
        `Saved ${slotLabel} WAV (${filename}) (auto-promoted to 32-bit Float to preserve >0 dBFS headroom)`
      );
    } else {
      setStatus("ok", `Downloading ${slotLabel} WAV (${filename})`);
    }
  }

  function appendCopyDiskPathButton(container, diskPath) {
    if (!diskPath) return;
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "btn btn-ghost btn-compact";
    btn.textContent = "Copy Disk Path";
    btn.title = diskPath;
    btn.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(diskPath);
        setStatus("ok", `Copied disk path: ${diskPath}`);
      } catch {
        setStatus("ok", diskPath);
      }
    });
    container.appendChild(btn);
  }

  async function exportWav(bitDepth, bypassGuard = false) {
    if (!state.host) {
      showError("Load Host audio first", null, { offerDemo: true });
      return;
    }
    if (state.mode === "chimera" && !state.donor) {
      showError("Load Donor audio for Chimera mode");
      return;
    }

    if (bypassGuard !== true && (bitDepth === 16 || bitDepth === 24) && isCeilingEffectivelyBypassed() && (state.gainStripStale || !state.outputTelemetry)) {
      await renderPreview();
    }

    const overCount = state.outputTelemetry?.over0dbfsSamples || 0;
    const peakDb = state.outputTelemetry?.peakDbfs ?? -300;
    if (
      bypassGuard !== true &&
      (bitDepth === 16 || bitDepth === 24) &&
      isCeilingEffectivelyBypassed() &&
      (overCount > 0 || peakDb > 0) &&
      els.clipWarnDialog
    ) {
      state.pendingClipExportAction = { kind: "wav", depth: bitDepth };
      els.clipWarnMsg.textContent = `Bypass Soft-Ceiling Limiter is enabled and output peaks reach +${Math.max(0, peakDb).toFixed(1)} dBFS (${overCount} ${overCount === 1 ? "sample" : "samples"} over 0 dBFS). Exporting ${bitDepth}-bit integer PCM will hard-clip those peaks. Download 32-bit Float to preserve full headroom, or lower Master Output Gain.`;
      els.clipWarnDialog.showModal();
      return;
    }

    state.lastExportBitDepth = bitDepth;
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
        const retry = res.status >= 500 ? () => exportWav(bitDepth, true) : null;
        showError(`Export failed: ${json.error || `HTTP ${res.status}`}`, retry);
        return;
      }

      if (json.download_url) {
        triggerBrowserDownload(json.download_url, json.filename);
      }

      els.exportStatus.innerHTML = "";
      const summary = document.createElement("span");
      const rmsTxt = typeof json.rms_dbfs === "number" ? `, ${json.rms_dbfs.toFixed(1)} dBFS RMS` : "";
      const clipTxt = typeof json.clipped_samples === "number" && json.clipped_samples > 0
        ? `, ${json.clipped_samples} clipped`
        : "";
      const ceilTxt = typeof json.limited_samples === "number" && json.limited_samples > 0
        ? `, ${json.limited_samples} limited`
        : "";
      const depthLabel =
        json.bit_depth === "32f" || json.bit_depth === 32
          ? "32-bit Float"
          : `${json.bit_depth}-bit`;
      summary.textContent = `Exported (${depthLabel}, ${(json.bytes / 1024).toFixed(1)} KB, ${json.duration_sec.toFixed(2)}s, ${json.peak_dbfs.toFixed(1)} dBFS peak${rmsTxt}${clipTxt}${ceilTxt}) — click to download or drag to DAW:`;
      els.exportStatus.appendChild(summary);

      if (json.download_url) {
        const wavLink = document.createElement("a");
        wavLink.href = json.download_url;
        wavLink.download = json.filename;
        wavLink.textContent = json.filename;
        makeDawDraggableWavLink(wavLink, json.filename, json.download_url, json.exported_path);
        els.exportStatus.appendChild(wavLink);
      }
      state.lastExportedWav = json.download_url
        ? { filename: json.filename, downloadUrl: json.download_url, exportedPath: json.exported_path || "" }
        : null;
      updateDragWetDawBtn();
      if (json.sidecar_download_url) {
        const jsonLink = document.createElement("a");
        jsonLink.href = json.sidecar_download_url;
        jsonLink.download = json.filename.replace(/\.wav$/i, ".json");
        jsonLink.textContent = "Patch JSON";
        els.exportStatus.appendChild(jsonLink);
      }
      appendCopyDiskPathButton(els.exportStatus, json.exported_path);

      setStatus("ok", `Exported ${json.filename}`);
      loadFixtures().catch(() => {});
    } catch (err) {
      showError(`Export failed: ${err.message}`, () => exportWav(bitDepth, true));
    } finally {
      btns.forEach((b) => b.classList.remove("is-busy-btn"));
      updateActionButtonsState();
    }
  }

  function formatStemGainTelemetry(stem) {
    if (!stem || typeof stem !== "object") return "";
    const parts = [];
    if (typeof stem.peak_dbfs === "number") {
      parts.push(`Peak ${stem.peak_dbfs.toFixed(1)} dBFS`);
    }
    if (typeof stem.rms_dbfs === "number") {
      parts.push(`RMS ${stem.rms_dbfs.toFixed(1)} dBFS`);
    }
    if (typeof stem.limited_samples === "number" && stem.limited_samples > 0) {
      parts.push(`${stem.limited_samples} limited`);
    }
    if (typeof stem.clipped_samples === "number" && stem.clipped_samples > 0) {
      parts.push(`${stem.clipped_samples} clipped`);
    }
    return parts.join(", ");
  }

  async function exportThreeStems(bypassGuard = false, depthOverride = null) {
    if (!state.host) return;
    clearError();
    const depth = depthOverride || Number(els.stemBitDepth?.value) || (isCeilingEffectivelyBypassed() ? 32 : 24);
    if (bypassGuard !== true && (depth === 16 || depth === 24) && isCeilingEffectivelyBypassed()) {
      if (state.gainStripStale || !state.outputTelemetry) {
        await renderPreview();
      }
      const overCount = state.outputTelemetry?.over0dbfsSamples || 0;
      const peakDb = state.outputTelemetry?.peakDbfs ?? -300;
      if ((overCount > 0 || peakDb > 0) && els.clipWarnDialog) {
        state.pendingClipExportAction = { kind: "stems", depth };
        els.clipWarnMsg.textContent = `Bypass Soft-Ceiling Limiter is enabled and output peaks reach +${Math.max(0, peakDb).toFixed(1)} dBFS (${overCount} ${overCount === 1 ? "sample" : "samples"} over 0 dBFS). Exporting ${depth}-bit integer PCM stems may hard-clip hot peaks. Download 32-bit Float to preserve full headroom, or lower Master Output Gain.`;
        els.clipWarnDialog.showModal();
        return;
      }
    }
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
        const retry = res.status >= 500 ? () => exportThreeStems(true, depth) : null;
        showError(`Stem export failed: ${json.error || `HTTP ${res.status}`}`, retry);
        return;
      }

      const stems = json.stems || [];
      els.exportStatus.innerHTML = "";
      const lbl = document.createElement("span");
      lbl.textContent = `Saved 3 unzipped WAV stems to disk (${depth === 32 ? "32-bit Float" : `${depth}-bit`}) — click to download or drag to DAW:`;
      els.exportStatus.appendChild(lbl);
      for (const stem of stems) {
        const link = document.createElement("a");
        link.href = stem.download_url;
        link.download = stem.filename;
        const telemetry = formatStemGainTelemetry(stem);
        const telSuffix = telemetry ? ` · ${telemetry}` : "";
        link.textContent = `${stem.layer.toUpperCase()} (${(stem.bytes / 1024).toFixed(0)} KB${telSuffix})`;
        makeDawDraggableWavLink(link, stem.filename, stem.download_url, stem.exported_path);
        els.exportStatus.appendChild(link);
      }
      if (stems.some((stem) => stem?.download_url)) {
        const allBtn = document.createElement("button");
        allBtn.type = "button";
        allBtn.className = "btn btn-secondary btn-compact";
        allBtn.textContent = "Download All 3 WAVs";
        allBtn.title = "Download the Body, Hits, and Dust WAV stems as 3 separate files";
        allBtn.addEventListener("click", () => {
          for (const stem of stems) {
            if (stem?.download_url) triggerBrowserDownload(stem.download_url, stem.filename);
          }
        });
        els.exportStatus.appendChild(allBtn);
      }
      if (json.sidecar_download_url) {
        const jsonLink = document.createElement("a");
        jsonLink.href = json.sidecar_download_url;
        const urlTail = String(json.sidecar_download_url).split("/").pop() || "";
        let decodedTail = urlTail.split("?")[0];
        try {
          decodedTail = decodeURIComponent(decodedTail);
        } catch {
          // Keep raw basename fallback.
        }
        jsonLink.download = json.sidecar_filename || decodedTail || "patch.json";
        jsonLink.textContent = "Patch JSON";
        els.exportStatus.appendChild(jsonLink);
      }
      if (stems[0]?.exported_path) {
        const sepIdx = Math.max(stems[0].exported_path.lastIndexOf("/"), stems[0].exported_path.lastIndexOf("\\"));
        const dirPath = sepIdx > 0 ? stems[0].exported_path.slice(0, sepIdx) : stems[0].exported_path;
        appendCopyDiskPathButton(els.exportStatus, dirPath);
      }
      setStatus("ok", "Saved 3 stems to disk (links ready below)");
      loadFixtures().catch(() => {});
    } catch (err) {
      showError(`Stem export failed: ${err.message}`, () => exportThreeStems(true, depth));
    } finally {
      els.exportStemsBtn.classList.remove("is-busy-btn");
      updateActionButtonsState();
    }
  }

  async function exportThreeStemsZip(bypassGuard = false, depthOverride = null) {
    if (!state.host) return;
    clearError();
    const depth = depthOverride || Number(els.stemBitDepth?.value) || (isCeilingEffectivelyBypassed() ? 32 : 24);
    if (bypassGuard !== true && (depth === 16 || depth === 24) && isCeilingEffectivelyBypassed()) {
      if (state.gainStripStale || !state.outputTelemetry) {
        await renderPreview();
      }
      const overCount = state.outputTelemetry?.over0dbfsSamples || 0;
      const peakDb = state.outputTelemetry?.peakDbfs ?? -300;
      if ((overCount > 0 || peakDb > 0) && els.clipWarnDialog) {
        state.pendingClipExportAction = { kind: "stems-zip", depth };
        els.clipWarnMsg.textContent = `Bypass Soft-Ceiling Limiter is enabled and output peaks reach +${Math.max(0, peakDb).toFixed(1)} dBFS (${overCount} ${overCount === 1 ? "sample" : "samples"} over 0 dBFS). Exporting ${depth}-bit integer PCM stems (.zip) may hard-clip hot peaks. Download 32-bit Float to preserve full headroom, or lower Master Output Gain.`;
        els.clipWarnDialog.showModal();
        return;
      }
    }
    els.exportStemsZipBtn.disabled = true;
    els.exportStemsZipBtn.classList.add("is-busy-btn");
    setStatus("busy", `Bundling 3 ${depth}-bit stems into .zip...`);
    els.exportStatus.textContent = "";
    try {
      const payload = collectPayload({
        bit_depth: depth,
        base_name: els.exportFilename.value.trim(),
      });
      const res = await fetch("/api/export-stems-zip", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      });
      const json = await res.json();
      if (!res.ok) {
        const retry = res.status >= 500 ? () => exportThreeStemsZip(true, depth) : null;
        showError(`Stems ZIP export failed: ${json.error || `HTTP ${res.status}`}`, retry);
        return;
      }

      if (json.download_url) {
        triggerBrowserDownload(json.download_url, json.filename);
      }
      els.exportStatus.innerHTML = "";
      const summary = document.createElement("span");
      summary.textContent = `Exported 3-stem ZIP (${(json.bytes / 1024).toFixed(1)} KB):`;
      els.exportStatus.appendChild(summary);
      if (json.download_url) {
        const zipLink = document.createElement("a");
        zipLink.href = json.download_url;
        zipLink.download = json.filename;
        zipLink.textContent = json.filename;
        els.exportStatus.appendChild(zipLink);
      }
      let stemsTelemetry = [];
      const rawHeader = res.headers?.get?.("X-Stems-Telemetry-Json");
      if (rawHeader) {
        try {
          const parsed = JSON.parse(rawHeader);
          if (Array.isArray(parsed)) {
            stemsTelemetry = parsed;
          }
        } catch {
          // Ignore malformed header and fall back to JSON body.
        }
      }
      if (stemsTelemetry.length === 0 && Array.isArray(json.stems)) {
        stemsTelemetry = json.stems;
      }
      const stemParts = stemsTelemetry
        .map((stem) => {
          const tel = formatStemGainTelemetry(stem);
          const layerName = typeof stem?.layer === "string" ? stem.layer.toUpperCase() : "STEM";
          return tel ? `${layerName}: ${tel}` : null;
        })
        .filter(Boolean);
      if (stemParts.length > 0) {
        const telSpan = document.createElement("span");
        telSpan.textContent = stemParts.join(" · ");
        els.exportStatus.appendChild(telSpan);
      }
      appendCopyDiskPathButton(els.exportStatus, json.exported_path || json.zip_path);
      setStatus("ok", `Exported ${json.filename}`);
    } catch (err) {
      showError(`Stems ZIP export failed: ${err.message}`, () => exportThreeStemsZip(true, depth));
    } finally {
      els.exportStemsZipBtn.classList.remove("is-busy-btn");
      updateActionButtonsState();
    }
  }

  const SHORT_PARAM_LABELS = {
    pitch_shift_erb: "Pitch",
    dispersion_stretch: "Bell/Glass",
    time_stretch: "Stretch",
    tone_body_tilt: "Tilt",
    micro_drift_scale: "Drift",
    hit_punch: "Punch",
    tonal_mix: "Body",
    dust_mix: "Dust",
    sub_lock_unified: "Sub-Lock",
    sub_clean_cutoff_hz: "Sub Hz",
    clash_unified: "Chord",
    roughness_boost: "Buzz",
    missing_fundamental: "Sub Harm",
    squeeze_amount: "Squeeze",
    squeeze_ratio: "Ratio",
    warmth_drive: "Warmth",
    warmth_asymmetry: "Warmth Bias",
    fracture_steps: "Glitch",
    transient_duck_tonal: "Duck Body",
    duck_dust: "Duck Dust",
    duck_release_ms: "Duck Rel",
    tonal_excite_dust: "Shimmer",
    tonal_nonlinear: "Body FX",
    transient_nonlinear: "Hits FX",
    dust_nonlinear: "Dust FX",
    body_squeeze: "Body Sq",
    body_warmth: "Body Warm",
    hits_squeeze: "Hits Sq",
    hits_warmth: "Hits Warm",
    dust_squeeze: "Dust Sq",
    dust_warmth: "Dust Warm",
    output_gain_db: "Gain",
    body_from_donor: "Donor Body",
    drift_from_donor: "Donor Drift",
    transients_from_donor: "Donor Hits",
    dust_from_donor: "Donor Dust",
  };

  function collectModifiedEditSummaries(wasChimera) {
    const edits = [];
    for (const row of sliderRows()) {
      const grp = row.dataset.group;
      const param = row.dataset.param;
      if (grp === "chimera" && !wasChimera) continue;
      if (state.bypassed[grp] && !row.closest(".sub-lock-zone")) continue;
      if (!row.classList.contains("is-modified")) continue;
      const val = getSliderModelValue(row);
      const formatted = formatValue(param, val);
      if (param === "pitch_shift_erb") {
        edits.push(formatted.replace(/\s*\([^)]*\)/, ""));
      } else if (param === "warmth_drive") {
        edits.push(`Warmth ${formatted.replace(/\s+Drive$/, "")}`);
      } else if (param === "tone_body_tilt" || param === "clash_unified") {
        const shortName = SHORT_PARAM_LABELS[param] || param;
        edits.push(`${shortName} ${formatted.replace(/\s*\([^)]*\)/, "")}`);
      } else {
        const shortName = SHORT_PARAM_LABELS[param] || param;
        edits.push(`${shortName} ${formatted}`);
      }
      if (edits.length >= 2) break;
    }
    return edits;
  }

  const LAYER_SOLO_TAGS = {
    tonal: "Body Solo",
    transients: "Hits Solo",
    dust: "Dust Solo",
  };

  function describeLayerMaskTag(mask) {
    if (!mask || typeof mask !== "object") return null;
    const t = mask.tonal !== false;
    const h = mask.transients !== false;
    const d = mask.dust !== false;
    if (t && h && d) return null;
    if (t && !h && !d) return "Body Solo";
    if (!t && h && !d) return "Hits Solo";
    if (!t && !h && d) return "Dust Solo";
    if (t && h && !d) return "Body+Hits";
    if (t && !h && d) return "Body+Dust";
    if (!t && h && d) return "Hits+Dust";
    return "Muted";
  }

  function buildDescriptiveBounceLabel(wasChimera) {
    const raw = collectRawState();
    const edits = collectModifiedEditSummaries(wasChimera);
    const maskTag = describeLayerMaskTag(currentLayerMask());
    if (state.activePresetSlug) {
      const preset = state.presets.find((p) => p.slug === state.activePresetSlug);
      const displayName = preset?.name || state.activePresetSlug;
      const soloPresetLayer = LAYER_SOLO_PRESETS[state.activePresetSlug];
      const mod = preset
        ? paramsDiffer(raw.params, preset.params, {
            ignoreLayerMix: Boolean(soloPresetLayer),
            baselineExtreme: state.presetBaselineExtreme,
          }) ||
          state.bypassed.macros ||
          state.bypassed.nonlinear ||
          state.bypassed.psycho ||
          state.bypassed.output
        : false;
      const maskTagToAdd =
        maskTag && !(soloPresetLayer && maskTag === LAYER_SOLO_TAGS[soloPresetLayer])
          ? maskTag
          : null;
      let chimeraPrefix = null;
      if (wasChimera && !state.bypassed.chimera) {
        if (state.activeRecipeSlug) {
          const recipe = state.chimeraRecipes.find((r) => r.slug === state.activeRecipeSlug);
          chimeraPrefix = recipe?.name || state.activeRecipeSlug;
        } else {
          const ch = raw.chimera || {};
          const hasDonorBlend =
            (ch.body_from_donor ?? 0) > 1e-4 ||
            (ch.drift_from_donor ?? 0) > 1e-4 ||
            (ch.transients_from_donor ?? 0) > 1e-4 ||
            (ch.dust_from_donor ?? 0) > 1e-4;
          if (hasDonorBlend) {
            chimeraPrefix = "Chimera";
          }
        }
      }
      const baseLabel = chimeraPrefix ? `${chimeraPrefix} + ${displayName}` : displayName;
      if (!mod) {
        return maskTagToAdd ? `${baseLabel} (${maskTagToAdd})` : baseLabel;
      }
      const tagParts = maskTagToAdd ? [maskTagToAdd, ...edits] : [...edits];
      return tagParts.length > 0
        ? `${baseLabel} (${tagParts.join(", ")})`
        : `${baseLabel} (modified)`;
    }
    if (wasChimera && state.activeRecipeSlug) {
      const recipe = state.chimeraRecipes.find((r) => r.slug === state.activeRecipeSlug);
      const displayName = recipe?.name || state.activeRecipeSlug;
      const mod = recipe
        ? paramsDiffer(raw.params, recipe.params, {
            baselineExtreme: state.presetBaselineExtreme,
          }) ||
          chimeraDiffers(raw.chimera, recipe.chimera) ||
          state.bypassed.chimera ||
          state.bypassed.macros ||
          state.bypassed.nonlinear ||
          state.bypassed.psycho ||
          state.bypassed.output
        : false;
      if (!mod) {
        return maskTag ? `${displayName} (${maskTag})` : displayName;
      }
      const tagParts = maskTag ? [maskTag, ...edits] : [...edits];
      return tagParts.length > 0
        ? `${displayName} (${tagParts.join(", ")})`
        : `${displayName} (modified)`;
    }
    const base = wasChimera ? "Chimera" : "Sculpt";
    const tagParts = maskTag ? [maskTag, ...edits] : [...edits];
    return tagParts.length > 0 ? `${base} (${tagParts.join(", ")})` : base;
  }

  async function bounceToSlot(targetSlot) {
    if (state.slotMutationBusy || !state.host) return;
    if (state.mode === "chimera" && !state.donor) return;
    clearError();
    state.slotMutationBusy = true;
    updateActionButtonsState();
    const bounceBtns = [els.bounceHostBtn, els.bounceDonorBtn].filter(Boolean);
    bounceBtns.forEach((b) => b.classList.add("is-busy-btn"));
    setStatus("busy", `Bouncing into ${targetSlot}...`);
    try {
      const wasChimera = state.mode === "chimera";
      const label = buildDescriptiveBounceLabel(wasChimera);
      const preBounceSnap = JSON.stringify(collectRawState());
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
      if (targetSlot === "donor" && !wasChimera) {
        setMode("chimera");
      }
      const uiRes = updateSlotUi(targetSlot, json);

      const shouldReset = els.resetAfterBounce.checked;
      state.bounceUndoHistory[targetSlot].push({
        didReset: shouldReset,
        prevSnap: preBounceSnap,
        wasSingleMode: !wasChimera,
      });
      if (state.bounceUndoHistory[targetSlot].length > 3) {
        state.bounceUndoHistory[targetSlot].shift();
      }
      state.bounceOrderStack.push(targetSlot);
      if (state.bounceOrderStack.length > 6) {
        state.bounceOrderStack.shift();
      }

      if (shouldReset) {
        pushUndoSnapshot(preBounceSnap);
        resetAllParameters(false, { keepExtreme: true, keepMask: false });
        schedulePatchSync();
      }
      saveLocalState();
      const staleNotice = uiRes?.stoppedStaleWet ? " — playback stopped (Auto-Render off)" : "";
      setStatus("ok", `Bounced to ${targetSlot.toUpperCase()}${staleNotice}`);
      if (els.autoPreview.checked && state.host && (state.mode === "single" || state.donor)) {
        await renderPreview();
      }
    } catch (err) {
      showError(`Bounce failed: ${err.message}`, () => bounceToSlot(targetSlot));
    } finally {
      state.slotMutationBusy = false;
      bounceBtns.forEach((b) => b.classList.remove("is-busy-btn"));
      updateActionButtonsState();
    }
  }

  async function undoBounce(preferredSlot = null) {
    if (state.slotMutationBusy) return;
    let slot = preferredSlot;
    if (!slot) {
      for (let i = state.bounceOrderStack.length - 1; i >= 0; i--) {
        const cand = state.bounceOrderStack[i];
        if (
          (cand === "host" && state.host?.can_undo) ||
          (cand === "donor" && state.donor?.can_undo)
        ) {
          slot = cand;
          break;
        }
      }
      if (!slot) {
        slot = state.host?.can_undo ? "host" : state.donor?.can_undo ? "donor" : null;
      }
    }
    if (!slot) return;
    const focusedBefore = document.activeElement;
    const wasUndoBtn =
      focusedBefore === els.hostUndoBounceBtn ||
      focusedBefore === els.donorUndoBounceBtn ||
      focusedBefore === els.undoBounceBtn;
    clearError();
    state.slotMutationBusy = true;
    updateActionButtonsState();
    const undoBtns = [els.undoBounceBtn, els.hostUndoBounceBtn, els.donorUndoBounceBtn].filter(Boolean);
    undoBtns.forEach((b) => b.classList.add("is-busy-btn"));
    setStatus("busy", `Undoing bounce on ${slot}...`);
    try {
      const res = await fetch("/api/undo-bounce", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ slot }),
      });
      const json = await res.json().catch(() => ({}));
      if (!res.ok) {
        showError(
          `Undo bounce failed: ${json.error || `HTTP ${res.status}`}`,
          () => undoBounce(slot)
        );
        return;
      }
      const idx = state.bounceOrderStack.lastIndexOf(slot);
      if (idx >= 0) state.bounceOrderStack.splice(idx, 1);
      const bounceRec = state.bounceUndoHistory[slot]?.pop();
      const uiRes =
        json.cleared === true || json.loaded === false
          ? updateSlotUi(slot, null)
          : updateSlotUi(slot, json);
      if (bounceRec?.didReset && bounceRec.prevSnap) {
        try {
          const parsedSnap = JSON.parse(bounceRec.prevSnap);
          if (
            parsedSnap &&
            parsedSnap.mode === "single" &&
            state.mode === "chimera" &&
            Boolean(state.donor)
          ) {
            parsedSnap.mode = "chimera";
          }
          restoreFullSnapshotObj(parsedSnap);
          schedulePatchSync();
        } catch {
          // Ignore malformed persisted pre-bounce snapshot.
        }
      }
      if (slot === "donor" && bounceRec?.wasSingleMode && !state.donor) {
        setMode("single");
      }
      updateActionButtonsState();
      saveLocalState();
      const staleNotice = uiRes?.stoppedStaleWet ? " — playback stopped (Auto-Render off)" : "";
      setStatus(
        "ok",
        (json.cleared === true || json.loaded === false
          ? `Cleared bounced ${slot.toUpperCase()}`
          : `Restored previous ${slot.toUpperCase()}`) + staleNotice
      );
      if (els.autoPreview.checked && state.host && (state.mode === "single" || state.donor)) {
        await renderPreview();
      }
    } catch (err) {
      showError(`Undo bounce failed: ${err.message}`, () => undoBounce(slot));
    } finally {
      state.slotMutationBusy = false;
      undoBtns.forEach((b) => b.classList.remove("is-busy-btn"));
      updateActionButtonsState();
      const inErrorBanner = Boolean(
        els.errorBanner &&
          !els.errorBanner.hidden &&
          els.errorBanner.contains(document.activeElement)
      );
      if (
        wasUndoBtn &&
        !inErrorBanner &&
        (document.activeElement === document.body ||
          document.activeElement === null ||
          document.activeElement === focusedBefore)
      ) {
        if (isFocusableVisibleElement(focusedBefore)) {
          focusedBefore.focus();
        } else {
          focusFirstAvailable(undoBounceFallbackChain(focusedBefore));
        }
      }
    }
  }

  function resetChamber(chamber) {
    state.serverSculptWarnings = [];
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
      if (chamber === "macros" && param === "pitch_shift_erb") {
        state.pitchHasBoth = false;
        state.pitchSecondaryVal = 0;
      }
      if (isOptionalRow(row)) {
        row.dataset.overrideActive = "false";
      }
      let targetVal = Number(row.dataset.default || "0");
      if (chamber === "macros" && def.macros && typeof def.macros[param] === "number") {
        targetVal = def.macros[param];
      }
      setSliderModelValue(row, targetVal, false);
    }
    if (chamber === "macros") {
      state.autoRaisedSoloMix = { tonal_mix: false, hit_punch: false, dust_mix: false };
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
    if (before === after) {
      updateAllSliderDisplays();
      refreshPresetModifiedBadges();
      setStatus("ok", `${CHAMBER_NAMES[chamber] || chamber} already at neutral defaults`);
      return;
    }
    pushUndoSnapshot(before);
    updateAllSliderDisplays();
    refreshPresetModifiedBadges();
    markGainStripStale();
    drawHistogram();
    schedulePatchSync();
    scheduleAutoPreview();
    saveLocalState();
    setStatus("ok", `Reset ${CHAMBER_NAMES[chamber] || chamber}`);
  }

  function resetAllParameters(recordUndo = true, opts = {}) {
    state.serverSculptWarnings = [];
    const { keepExtreme = true, keepMask = false } = opts;
    const before = JSON.stringify(collectRawState());
    const prevExtreme = state.extremePhysics;
    const prevPitchUnit = state.pitchUnit;
    state.activePresetSlug = null;
    state.activeRecipeSlug = null;
    state.stashedChimeraRecipeSlug = null;
    state.presetBaselineExtreme = false;
    state.stashedChimeraBaselineExtreme = false;
    state.pitchHasBoth = false;
    state.pitchSecondaryVal = 0;
    if (state.defaults) {
      applySculptParams(state.defaults, { stickyExtreme: keepExtreme });
    }
    setPitchUnit(prevPitchUnit, false);
    if (keepExtreme && prevExtreme) setExtremePhysics(true);
    resetChimeraDefaults();
    applyAllBypassUi({ macros: false, nonlinear: false, psycho: false, chimera: false, output: false });
    state.autoPromotedStemDepth = false;
    state.stemDepthBeforeBypass = "24";
    if (els.stemBitDepth) els.stemBitDepth.value = "24";
    if (!keepMask) {
      state.solo = { tonal: false, transients: false, dust: false };
      state.mute = { tonal: false, transients: false, dust: false };
      state.preSoloMix = { tonal_mix: 1, hit_punch: 1, dust_mix: 1 };
      state.autoRaisedSoloMix = { tonal_mix: false, hit_punch: false, dust_mix: false };
      updateSoloMuteUi();
      updateLayerButtonStates();
    }
    const after = JSON.stringify(collectRawState());
    if (recordUndo && before === after) {
      updateAllSliderDisplays();
      refreshPresetModifiedBadges();
      setStatus("ok", "All controls already at neutral defaults");
      return;
    }
    if (recordUndo && before !== after) {
      pushUndoSnapshot(before);
    }
    updateAllSliderDisplays();
    refreshPresetModifiedBadges();
    markGainStripStale();
    drawHistogram();
    if (recordUndo) {
      schedulePatchSync();
      scheduleAutoPreview();
      setStatus("ok", "Reset all controls to neutral defaults");
    }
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
    const rawSeed = els.mutateSeedInput?.value.trim() || "";
    let seed;
    let seedLabel;
    if (rawSeed !== "" && /^\d+$/.test(rawSeed)) {
      seed = Number(rawSeed) >>> 0;
      seedLabel = `Seed: ${seed}`;
    } else if (rawSeed !== "") {
      let hash = 0x811c9dc5;
      for (const ch of rawSeed) {
        hash ^= ch.codePointAt(0);
        hash = Math.imul(hash, 0x01000193) >>> 0;
      }
      seed = hash >>> 0;
      seedLabel = `Seed '${rawSeed}' -> ${seed}`;
    } else {
      seed = (Date.now() ^ Math.floor(Math.random() * 0xffffffff)) >>> 0;
      seedLabel = `Seed: ${seed}`;
    }
    const rng = seededRandom(seed);
    const intensity = Math.max(0.01, Math.min(1, Number(els.mutateIntensity?.value) || 0.1));

    const before = JSON.stringify(collectRawState());
    let anyAudibleChange = false;
    const bypassedStages = new Set();
    for (const row of sliderRows()) {
      const grp = row.dataset.group;
      const param = row.dataset.param;
      if (chamberScope && grp !== chamberScope) continue;
      if (grp === "chimera" && state.mode !== "chimera") continue;
      if (param === "output_gain_db") continue;
      if (isOptionalRow(row) && !isOptionalActive(row)) continue;
      if (state.locks[param]) continue;
      const input = row.querySelector('input[type="range"]');
      if (!input || input.disabled) continue;
      const { min, max, step } = getModelBounds(row);
      const cur = getSliderModelValue(row);
      const reflect = (raw, lo, hi) =>
        raw < lo ? Math.min(hi, lo + (lo - raw)) : raw > hi ? Math.max(lo, hi - (raw - hi)) : raw;
      let next;
      if (CURVED_PARAMS[param]) {
        const curUi = modelToUi(param, cur, min, max);
        const rawUi = curUi + (rng() * 2 - 1) * intensity;
        const nextUi = reflect(rawUi, 0, 1);
        next = uiToModel(param, nextUi, min, max);
      } else {
        const jitter = (rng() * 2 - 1) * intensity * (max - min);
        const reflected = reflect(cur + jitter, min, max);
        next = Math.min(max, Math.max(min, Math.round(reflected / step) * step));
      }
      setSliderModelValue(row, next, false);
      const applied = getSliderModelValue(row);
      if (Math.abs(applied - cur) > 1e-9) {
        const isBypassed = Boolean(grp && state.bypassed[grp] && !row.closest(".sub-lock-zone"));
        if (isBypassed) {
          bypassedStages.add(STAGE_LABELS[grp] || grp);
        } else {
          anyAudibleChange = true;
        }
      }
    }
    const after = JSON.stringify(collectRawState());
    if (before === after) {
      setStatus("ok", "All sliders in target scope are locked — unlock sliders to Mutate");
      return;
    }

    state.lastMutateSeed = seed;
    state.serverSculptWarnings = [];
    if (els.lastSeedBadge) {
      els.lastSeedBadge.textContent = `${seedLabel} (click to pin)`;
      els.lastSeedBadge.hidden = false;
    }
    pushUndoSnapshot(before);
    updateAllSliderDisplays();
    refreshPresetModifiedBadges();
    drawHistogram();
    saveLocalState();

    let statusMsg = `Mutated ±${Math.round(intensity * 100)}% (${seedLabel}) · Cmd/Ctrl+Z to undo`;
    if (bypassedStages.size > 0) {
      const stageList = Array.from(bypassedStages).join(", ");
      statusMsg += ` — Note: ${stageList} is Bypassed (un-bypass to hear changes)`;
    }
    if (!state.host) {
      statusMsg += unloadedStatusHintSuffix();
    }
    if (anyAudibleChange) {
      markGainStripStale();
      schedulePatchSync();
      scheduleAutoPreview();
    } else {
      schedulePatchSync({ forcePatchPost: true });
    }
    setStatus("ok", statusMsg);
  }

  function clearSnapshotSlot(slotKey, btn) {
    state.snapshots[slotKey] = null;
    if (btn) {
      btn.classList.remove("has-snapshot");
      btn.removeAttribute("aria-pressed");
      btn.setAttribute("aria-label", `Save Snapshot ${slotKey}`);
      btn.textContent = `Snap ${slotKey}`;
    }
  }

  function handleSnapshot(slotKey, btn) {
    const existing = state.snapshots[slotKey];
    if (!existing) {
      state.snapshots[slotKey] = JSON.stringify(collectRawState());
      btn.classList.add("has-snapshot");
      btn.removeAttribute("aria-pressed");
      btn.setAttribute("aria-label", `Recall Snapshot ${slotKey} (Shift+Click to overwrite)`);
      btn.textContent = `Snap ${slotKey} ✓`;
      setStatus("ok", `Saved Snapshot ${slotKey}`);
      return;
    }
    pushUndoSnapshot();
    const parsed = JSON.parse(existing);
    restoreFullSnapshotObj(parsed);
    markGainStripStale();
    schedulePatchSync();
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

    const hostNeedsExport = Boolean(state.host && !state.host.cli_path);
    const donorNeedsExport = Boolean(state.mode === "chimera" && state.donor && !state.donor.cli_path);
    const hostPath = state.host?.cli_path || (hostNeedsExport ? slotSavedWavFilename("host") : "<path/to/host.wav>");
    const donorPath = state.donor?.cli_path || (donorNeedsExport ? slotSavedWavFilename("donor") : "<path/to/donor.wav>");
    const subcmd = state.mode === "chimera" ? "chimera" : "sculpt";
    const posParts =
      state.mode === "chimera"
        ? [shellQuote(hostPath), shellQuote(donorPath)]
        : [shellQuote(hostPath)];
    const parts = [];
    if (state.mode === "chimera") {
      parts.push("--align", c.alignment || "loop");
      if (c.body_from_donor) parts.push("--body", String(Number(c.body_from_donor.toFixed(6))));
      if (c.drift_from_donor) parts.push("--drift", String(Number(c.drift_from_donor.toFixed(6))));
      if (c.transients_from_donor) parts.push("--transients", String(Number(c.transients_from_donor.toFixed(6))));
      if (c.dust_from_donor) parts.push("--dust", String(Number(c.dust_from_donor.toFixed(6))));
    }

    if (Math.abs(m.micro_drift_scale - 1) > 1e-4) {
      parts.push("--micro-drift", String(Number(m.micro_drift_scale.toFixed(6))));
    }

    const outName = els.exportFilename.value.trim()
      ? `${els.exportFilename.value.trim().replace(/\.wav$/i, "")}.wav`
      : "out.wav";
    parts.push("-o", shellQuote(outName));

    if (Math.abs(m.pitch_shift_semitones || 0) > 1e-4) {
      parts.push("--pitch-semitones", String(Number(m.pitch_shift_semitones.toFixed(6))));
    }
    if (Math.abs(m.pitch_shift_erb || 0) > 1e-4) {
      parts.push("--pitch-erb", String(Number(m.pitch_shift_erb.toFixed(6))));
    }
    if (Math.abs(m.dispersion_stretch - 1) > 1e-4) parts.push("--dispersion", String(Number(m.dispersion_stretch.toFixed(6))));
    if (Math.abs(m.time_stretch - 1) > 1e-4) parts.push("--time-stretch", String(Number(m.time_stretch.toFixed(6))));
    if (Math.abs(m.tone_body_tilt) > 1e-4) parts.push("--tone-tilt", String(Number(m.tone_body_tilt.toFixed(6))));
    if (Math.abs(m.hit_punch - 1) > 1e-4) parts.push("--punch", String(Number(m.hit_punch.toFixed(6))));
    if (Math.abs(m.tonal_mix - 1) > 1e-4) parts.push("--tonal-mix", String(Number(m.tonal_mix.toFixed(6))));
    if (Math.abs(m.dust_mix - 1) > 1e-4) parts.push("--dust-mix", String(Number(m.dust_mix.toFixed(6))));

    const subStr = resolveSyncedPair(0, 0, m.sub_lock, y.sub_clean_strength);
    if (subStr > 1e-4) {
      parts.push("--sub-lock", String(Number(subStr.toFixed(6))));
    }
    if (subStr > 1e-4 || y.sub_mono_fold || Math.abs(y.sub_clean_cutoff_hz - 100) > 1e-4) {
      parts.push("--sub-clean-cutoff", String(Number(y.sub_clean_cutoff_hz.toFixed(3))));
    }
    if (y.sub_mono_fold) parts.push("--sub-mono");
    if (Math.abs(y.dissonance_gravity) > 1e-4) parts.push("--blend-clash", String(Number(y.dissonance_gravity.toFixed(6))));

    const anyLayerSq =
      (typeof n.body_squeeze === "number" && n.body_squeeze > 1e-4) ||
      (typeof n.hits_squeeze === "number" && n.hits_squeeze > 1e-4) ||
      (typeof n.dust_squeeze === "number" && n.dust_squeeze > 1e-4);
    const anyLayerWarm =
      (typeof n.body_warmth === "number" && n.body_warmth > 1e-4) ||
      (typeof n.hits_warmth === "number" && n.hits_warmth > 1e-4) ||
      (typeof n.dust_warmth === "number" && n.dust_warmth > 1e-4);

    if (n.squeeze_amount > 1e-4) parts.push("--squeeze", String(Number(n.squeeze_amount.toFixed(6))));
    if (typeof n.body_squeeze === "number") parts.push("--body-squeeze", String(Number(n.body_squeeze.toFixed(6))));
    if (typeof n.hits_squeeze === "number") parts.push("--hits-squeeze", String(Number(n.hits_squeeze.toFixed(6))));
    if (typeof n.dust_squeeze === "number") parts.push("--dust-squeeze", String(Number(n.dust_squeeze.toFixed(6))));
    if (n.squeeze_amount > 1e-4 || anyLayerSq) {
      parts.push("--squeeze-ratio", String(Number(n.squeeze_ratio.toFixed(4))));
    }

    if (n.warmth_drive > 1e-4) parts.push("--warmth", String(Number(n.warmth_drive.toFixed(6))));
    if (typeof n.body_warmth === "number") parts.push("--body-warmth", String(Number(n.body_warmth.toFixed(6))));
    if (typeof n.hits_warmth === "number") parts.push("--hits-warmth", String(Number(n.hits_warmth.toFixed(6))));
    if (typeof n.dust_warmth === "number") parts.push("--dust-warmth", String(Number(n.dust_warmth.toFixed(6))));
    if (n.warmth_drive > 1e-4 || anyLayerWarm) {
      parts.push("--warmth-bias", String(Number(n.warmth_asymmetry.toFixed(6))));
    }

    if (n.fracture_steps > 1e-4) parts.push("--fracture", String(Number(n.fracture_steps.toFixed(6))));
    if (n.transient_duck_tonal > 1e-4) parts.push("--duck", String(Number(n.transient_duck_tonal.toFixed(6))));
    if (n.tonal_excite_dust > 1e-4) parts.push("--shimmer", String(Number(n.tonal_excite_dust.toFixed(6))));
    if (Math.abs(n.tonal_nonlinear - 1) > 1e-4) parts.push("--body-fx", String(Number(n.tonal_nonlinear.toFixed(6))));
    if (Math.abs(n.transient_nonlinear - 1) > 1e-4) parts.push("--hits-fx", String(Number(n.transient_nonlinear.toFixed(6))));
    if (Math.abs(n.dust_nonlinear - 1) > 1e-4) parts.push("--dust-fx", String(Number(n.dust_nonlinear.toFixed(6))));
    if (n.duck_dust > 1e-4) parts.push("--duck-dust", String(Number(n.duck_dust.toFixed(6))));
    if (Math.abs((n.duck_release_ms ?? 120) - 120) > 0.1) parts.push("--duck-release-ms", String(Number(n.duck_release_ms.toFixed(2))));
    if (n.preserve_transient_crest) parts.push("--bypass-hits-squeeze");

    if (y.roughness_boost > 1e-4) parts.push("--grit", String(Number(y.roughness_boost.toFixed(6))));
    if (y.missing_fundamental > 1e-4) parts.push("--missing-fund", String(Number(y.missing_fundamental.toFixed(6))));
    if (Math.abs(p.output_gain_db) > 1e-4) parts.push("--output-gain-db", String(Number(p.output_gain_db.toFixed(4))));
    if (p.bypass_ceiling) parts.push("--bypass-ceiling");
    if (p.extreme_physics) parts.push("--extreme");

    const mask = currentLayerMask();
    const activeLayers = [];
    if (mask.tonal) activeLayers.push("body");
    if (mask.transients) activeLayers.push("hits");
    if (mask.dust) activeLayers.push("dust");
    if (activeLayers.length === 1 || activeLayers.length === 2) {
      parts.push("--layers", activeLayers.join(","));
    } else if (activeLayers.length === 0) {
      parts.push("--mute", "body", "--mute", "hits", "--mute", "dust");
    }

    const hostFft = state.host?.fft_size || Number(els.hostFftSize?.value) || 2048;
    const donorFft = state.mode === "chimera" ? state.donor?.fft_size || Number(els.donorFftSize?.value) || 2048 : 2048;
    if (hostFft === 4096 || donorFft === 4096) parts.push("--fft-size", "4096");
    if (state.host?.was_trimmed) {
      parts.push("--max-seconds", String(Number(state.host.duration_sec.toFixed(3))));
    } else if (state.mode === "chimera" && state.donor?.was_trimmed) {
      parts.push("--max-seconds", String(Number(state.donor.duration_sec.toFixed(3))));
    }
    const chosenDepth = p.bypass_ceiling
      ? "32f"
      : state.lastExportBitDepth === 16
      ? "16"
      : state.lastExportBitDepth === 32
      ? "32f"
      : "24";
    parts.push("--bit-depth", chosenDepth);

    const needsEndOfOptions =
      hostPath.startsWith("-") || (state.mode === "chimera" && donorPath.startsWith("-"));
    return needsEndOfOptions
      ? ["sacredwaves", subcmd, ...parts, "--", ...posParts].join(" ")
      : ["sacredwaves", subcmd, ...posParts, ...parts].join(" ");
  }

  async function copyCliCommand() {
    const cmd = buildCliCommand();
    const hostNeedsExport = Boolean(state.host && !state.host.cli_path);
    const donorNeedsExport = Boolean(state.mode === "chimera" && state.donor && !state.donor.cli_path);
    const needsExportSlots = [];
    if (hostNeedsExport) needsExportSlots.push("Host");
    if (donorNeedsExport) needsExportSlots.push("Donor");
    const reminder =
      needsExportSlots.length > 0
        ? ` — save/export ${needsExportSlots.join(" & ")} Slot WAV to disk first before running`
        : "";
    const isUnbouncedUpload = (slot) => {
      if (!slot || slot.cli_path || slot.can_undo) return false;
      const displayName = String(slot.name || slot.path || "");
      return displayName.length > 0 && !displayName.includes(" → ");
    };
    const hostUploadName =
      hostNeedsExport && isUnbouncedUpload(state.host)
        ? String(state.host.name || state.host.path || "")
        : null;
    const donorUploadName =
      donorNeedsExport && isUnbouncedUpload(state.donor)
        ? String(state.donor.name || state.donor.path || "")
        : null;
    let privacyHint = "";
    if (hostUploadName && donorUploadName) {
      privacyHint = ` (or replace '${slotSavedWavFilename("host")}' / '${slotSavedWavFilename("donor")}' with your local '${hostUploadName}' / '${donorUploadName}' paths — browsers hide local folder paths on drag-and-drop)`;
    } else if (hostUploadName) {
      privacyHint = ` (or replace '${slotSavedWavFilename("host")}' with your local '${hostUploadName}' path — browsers hide local folder paths on drag-and-drop)`;
    } else if (donorUploadName) {
      privacyHint = ` (or replace '${slotSavedWavFilename("donor")}' with your local '${donorUploadName}' path — browsers hide local folder paths on drag-and-drop)`;
    }
    const exportNote =
      needsExportSlots.length > 0
        ? `Note: Save/export ${needsExportSlots.join(" & ")} Slot WAV to disk first before running${privacyHint}.`
        : "";
    try {
      await navigator.clipboard.writeText(cmd);
      setStatus("ok", `Copied CLI command${reminder}`);
      els.cliToolsStatus.textContent = exportNote ? `Copied: ${cmd}\n${exportNote}` : `Copied: ${cmd}`;
    } catch {
      els.cliToolsStatus.textContent = exportNote ? `${cmd}\n${exportNote}` : cmd;
      setStatus("ok", `CLI command shown below${reminder}`);
    }
  }

  function buildJsonPatchObject() {
    const raw = collectRawState();
    const params = cloneDeep(raw.params);
    if (params?.macros) {
      delete params.macros.sub_lock;
      delete params.macros.blend_clash;
    }
    return {
      schema_version: 1,
      mode: state.mode,
      preset: state.activePresetSlug || null,
      recipe: state.activePresetSlug ? null : state.activeRecipeSlug || null,
      bypassed: raw.bypassed,
      layer_mask: currentLayerMask(),
      params,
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
    if (els.cliToolsStatus) {
      els.cliToolsStatus.textContent = "Exported " + fname;
    }
  }

  async function copyJsonPatch() {
    const txt = JSON.stringify(buildJsonPatchObject(), null, 2);
    try {
      await navigator.clipboard.writeText(txt);
      setStatus("ok", "Copied JSON patch");
      if (els.cliToolsStatus) {
        els.cliToolsStatus.textContent = "Copied JSON patch to clipboard";
      }
    } catch {
      els.cliToolsStatus.textContent = txt;
      setStatus("ok", "JSON patch shown below");
    }
  }

  function applyLayerMaskFromPatch(mask) {
    if (!mask || typeof mask !== "object") return;
    const t = mask.tonal !== false;
    const h = mask.transients !== false;
    const d = mask.dust !== false;
    const activeCount = (t ? 1 : 0) + (h ? 1 : 0) + (d ? 1 : 0);
    if (activeCount === 1) {
      state.solo = { tonal: t, transients: h, dust: d };
      state.mute = { tonal: false, transients: false, dust: false };
      for (const [layerKey, mixParam] of [
        ["tonal", "tonal_mix"],
        ["transients", "hit_punch"],
        ["dust", "dust_mix"],
      ]) {
        const row = document.querySelector(`.slider-row[data-param="${mixParam}"]`);
        const curVal = row ? getSliderModelValue(row) : 1;
        state.preSoloMix[mixParam] = curVal >= 0.005 ? curVal : 1.0;
        if (state.solo[layerKey] && row && curVal < 0.005) {
          setSliderModelValue(row, 1.0, false);
          updateSliderDisplay(row);
        }
      }
    } else {
      state.solo = { tonal: false, transients: false, dust: false };
      state.mute = {
        tonal: !t,
        transients: !h,
        dust: !d,
      };
    }
    updateSoloMuteUi();
    updateLayerButtonStates();
  }

  function cloneDeep(obj) {
    return JSON.parse(JSON.stringify(obj));
  }

  function findPresetByNameOrSlug(nameOrSlug) {
    if (!nameOrSlug) return null;
    const q = String(nameOrSlug).trim().toLowerCase();
    return (
      state.presets.find(
        (p) =>
          p.slug.toLowerCase() === q ||
          p.name.toLowerCase() === q ||
          (Array.isArray(p.aliases) && p.aliases.some((a) => a.toLowerCase() === q))
      ) || null
    );
  }

  function findRecipeByNameOrSlug(nameOrSlug) {
    if (!nameOrSlug) return null;
    const q = String(nameOrSlug).trim().toLowerCase();
    return (
      state.chimeraRecipes.find((r) => r.slug.toLowerCase() === q || r.name.toLowerCase() === q) || null
    );
  }

  const ROOT_READONLY_KEYS = [
    "aliases",
    "kind",
    "slug",
    "name",
    "description",
    "extreme_physics",
    "non_default_params",
    "cli_flags",
    "equivalent_command",
    "tool_version",
    "input_path",
    "host_path",
    "donor_path",
    "output_path",
    "mutation_seed",
    "render_ms",
    "sample_rate",
    "channels",
    "total_samples",
    "duration_sec",
    "rms",
    "peak",
    "rms_dbfs",
    "peak_dbfs",
    "pre_ceiling_peak_dbfs",
    "crest_factor_db",
    "ceiling_samples",
    "limited_samples",
    "over_0dbfs_samples",
    "layer_energies",
    "layer_percentages",
    "per_channel",
    "warnings",
    "recommended_host_demo",
    "recommended_donor_demo",
    "clipped_samples",
    "quantized_peak_dbfs",
    "quantized_rms_dbfs",
    "effective_bit_depth",
    "parseval_layer_energies",
    "parseval_layer_percentages",
    "energy_estimator",
    "stems",
    "items",
    "out_dir",
    "count",
    "failed_count",
    "errors",
    "renders",
  ];
  const ROOT_WRAPPED_KEYS = [
    "schema_version",
    "mode",
    "preset",
    "recipe",
    "bit_depth",
    "layer_mask",
    "bypassed",
    "params",
    "chimera",
  ];
  const ROOT_BARE_KEYS = [
    ...ROOT_WRAPPED_KEYS,
    "extreme_physics",
    "output_gain_db",
    "bypass_ceiling",
    "macros",
    "nonlinear",
    "psycho",
  ];
  const PARAMS_KEYS = [
    "extreme_physics",
    "output_gain_db",
    "bypass_ceiling",
    "macros",
    "nonlinear",
    "psycho",
  ];
  const MACROS_KEYS = [
    "pitch_shift_erb",
    "pitch_shift_semitones",
    "dispersion_stretch",
    "time_stretch",
    "tone_body_tilt",
    "micro_drift_scale",
    "hit_punch",
    "tonal_mix",
    "dust_mix",
    "sub_lock",
    "blend_clash",
  ];
  const NONLINEAR_KEYS = [
    "squeeze_amount",
    "squeeze_ratio",
    "warmth_drive",
    "warmth_asymmetry",
    "fracture_steps",
    "transient_duck_tonal",
    "tonal_excite_dust",
    "tonal_nonlinear",
    "transient_nonlinear",
    "dust_nonlinear",
    "duck_dust",
    "duck_release_ms",
    "preserve_transient_crest",
    "body_squeeze",
    "hits_squeeze",
    "dust_squeeze",
    "body_warmth",
    "hits_warmth",
    "dust_warmth",
  ];
  const OPTIONAL_NONLINEAR_KEYS = new Set([
    "body_squeeze",
    "hits_squeeze",
    "dust_squeeze",
    "body_warmth",
    "hits_warmth",
    "dust_warmth",
  ]);
  const BOOL_SECTION_KEYS = new Set(["preserve_transient_crest", "sub_mono_fold"]);
  const PSYCHO_KEYS = [
    "dissonance_gravity",
    "roughness_boost",
    "sub_clean_cutoff_hz",
    "sub_clean_strength",
    "missing_fundamental",
    "sub_mono_fold",
  ];
  const CHIMERA_KEYS = [
    "alignment",
    "body_from_donor",
    "drift_from_donor",
    "transients_from_donor",
    "dust_from_donor",
    "extreme_physics",
  ];
  const LAYER_MASK_KEYS = ["tonal", "transients", "dust"];
  const BYPASSED_KEYS = ["macros", "nonlinear", "psycho", "chimera", "output"];

  const isPlainObject = (v) => v !== null && typeof v === "object" && !Array.isArray(v);

  function levenshteinDistance(a, b) {
    const aChars = Array.from(a);
    const bChars = Array.from(b);
    const n = bChars.length;
    let prev = Array.from({ length: n + 1 }, (_, j) => j);
    let curr = new Array(n + 1).fill(0);
    for (let i = 0; i < aChars.length; i++) {
      curr[0] = i + 1;
      for (let j = 0; j < n; j++) {
        const cost = aChars[i] === bChars[j] ? 0 : 1;
        curr[j + 1] = Math.min(curr[j] + 1, prev[j + 1] + 1, prev[j] + cost);
      }
      [prev, curr] = [curr, prev];
    }
    return prev[n];
  }

  function closestKeyHint(key, candidates) {
    const q = String(key).toLowerCase();
    let bestCand = null;
    let bestDist = Infinity;
    for (const cand of candidates) {
      const d = levenshteinDistance(q, cand);
      if (d < bestDist) {
        bestDist = d;
        bestCand = cand;
      }
    }
    const maxDist = Math.min(5, Math.max(2, Math.floor(q.length / 2) + 1));
    return bestCand !== null && bestDist <= maxDist ? bestCand : null;
  }

  function validatePatchObjectKeys(obj, allowed, context, checkNested = false) {
    const allowedSet = new Set(allowed);
    const nestedGroups = [
      ["macros", MACROS_KEYS],
      ["nonlinear", NONLINEAR_KEYS],
      ["psycho", PSYCHO_KEYS],
      ["chimera", CHIMERA_KEYS],
    ];
    for (const key of Object.keys(obj)) {
      if (allowedSet.has(key)) continue;
      if (checkNested) {
        for (const [section, keys] of nestedGroups) {
          if (keys.includes(key)) {
            throw new Error(
              `Unknown JSON key '${key}' in ${context}; '${key}' must be nested inside '${section}' (did you mean '${section}.${key}'?)`
            );
          }
        }
        const allRefs = [
          ...allowed,
          ...nestedGroups.flatMap(([sec, keys]) => keys.map((k) => `${sec}.${k}`)),
        ];
        const hint = closestKeyHint(key, allRefs);
        if (hint) {
          throw new Error(`Unknown JSON key '${key}' in ${context} (did you mean '${hint}'?)`);
        }
      } else {
        const hint = closestKeyHint(key, allowed);
        if (hint) {
          throw new Error(`Unknown JSON key '${key}' in ${context} (did you mean '${hint}'?)`);
        }
      }
      throw new Error(`Unknown JSON key '${key}' in ${context}`);
    }
  }

  function validateAndNormalizeChimeraPatch(chimeraObj) {
    validatePatchObjectKeys(chimeraObj, CHIMERA_KEYS, "chimera", false);
    const out = { ...chimeraObj };
    if (Object.prototype.hasOwnProperty.call(chimeraObj, "alignment")) {
      const rawAlign = chimeraObj.alignment;
      if (typeof rawAlign !== "string") {
        throw new Error("JSON field 'chimera.alignment' must be a string");
      }
      const norm = rawAlign.toLowerCase();
      if (norm === "loop" || norm === "loopdonor" || norm === "loop_donor") {
        out.alignment = "loop";
      } else if (
        norm === "stretch" ||
        norm === "stretchdonortohost" ||
        norm === "stretch_donor_to_host"
      ) {
        out.alignment = "stretch";
      } else if (
        norm === "trim" ||
        norm === "trimorpadtohost" ||
        norm === "trim_or_pad_to_host"
      ) {
        out.alignment = "trim";
      } else {
        throw new Error(
          `Invalid chimera.alignment '${rawAlign}' (expected loop, stretch, or trim)`
        );
      }
    }
    for (const k of [
      "body_from_donor",
      "drift_from_donor",
      "transients_from_donor",
      "dust_from_donor",
    ]) {
      if (Object.prototype.hasOwnProperty.call(chimeraObj, k)) {
        const v = chimeraObj[k];
        if (typeof v !== "number" || !Number.isFinite(v)) {
          throw new Error(`JSON field 'chimera.${k}' must be a finite number`);
        }
      }
    }
    if (Object.prototype.hasOwnProperty.call(chimeraObj, "extreme_physics")) {
      if (typeof chimeraObj.extreme_physics !== "boolean") {
        throw new Error("JSON field 'chimera.extreme_physics' must be a boolean");
      }
    }
    return out;
  }

  function validateBooleanSectionMap(obj, allowedKeys, context) {
    validatePatchObjectKeys(obj, allowedKeys, context, false);
    for (const k of Object.keys(obj)) {
      if (typeof obj[k] !== "boolean") {
        throw new Error(`JSON field '${context}.${k}' must be a boolean`);
      }
    }
  }

  const FALLBACK_PARAM_RANGES_NORMAL = {
    pitch_shift_erb: [-12, 12],
    pitch_shift_semitones: [-24, 24],
    dispersion_stretch: [0.25, 3],
    time_stretch: [0.25, 8],
    tone_body_tilt: [-1, 1],
    micro_drift_scale: [0, 3],
    hit_punch: [0, 3],
    tonal_mix: [0, 2],
    dust_mix: [0, 2.5],
    squeeze_amount: [0, 1],
    squeeze_ratio: [1, 16],
    warmth_drive: [0, 4],
    warmth_asymmetry: [-1, 1],
    fracture_steps: [0, 1],
    transient_duck_tonal: [0, 1],
    tonal_excite_dust: [0, 1],
    tonal_nonlinear: [0, 1],
    transient_nonlinear: [0, 1],
    dust_nonlinear: [0, 1],
    duck_dust: [0, 1],
    duck_release_ms: [20, 500],
    body_squeeze: [0, 1],
    hits_squeeze: [0, 1],
    dust_squeeze: [0, 1],
    body_warmth: [0, 4],
    hits_warmth: [0, 4],
    dust_warmth: [0, 4],
    dissonance_gravity: [-1, 1],
    roughness_boost: [0, 2],
    sub_clean_cutoff_hz: [40, 160],
    sub_clean_strength: [0, 1],
    missing_fundamental: [0, 1],
    output_gain_db: [-24, 12],
  };

  const FALLBACK_PARAM_RANGES_EXTREME = {
    pitch_shift_erb: [-24, 24],
    pitch_shift_semitones: [-48, 48],
    dispersion_stretch: [0.05, 8],
    time_stretch: [0.1, 12],
    tone_body_tilt: [-3, 3],
    micro_drift_scale: [0, 10],
    hit_punch: [0, 8],
    tonal_mix: [0, 6],
    dust_mix: [0, 6],
    squeeze_amount: [0, 1],
    squeeze_ratio: [1, 32],
    warmth_drive: [0, 12],
    warmth_asymmetry: [-1, 1],
    fracture_steps: [0, 1],
    transient_duck_tonal: [0, 1],
    tonal_excite_dust: [0, 1],
    tonal_nonlinear: [0, 1],
    transient_nonlinear: [0, 1],
    dust_nonlinear: [0, 1],
    duck_dust: [0, 1],
    duck_release_ms: [10, 1000],
    body_squeeze: [0, 1],
    hits_squeeze: [0, 1],
    dust_squeeze: [0, 1],
    body_warmth: [0, 12],
    hits_warmth: [0, 12],
    dust_warmth: [0, 12],
    dissonance_gravity: [-3, 3],
    roughness_boost: [0, 4],
    sub_clean_cutoff_hz: [28, 220],
    sub_clean_strength: [0, 1],
    missing_fundamental: [0, 2],
    output_gain_db: [-36, 24],
  };

  function collectWebImportRangeWarnings(params, chimera) {
    const warnings = [];
    const extreme = Boolean(params?.extreme_physics);
    const liveMap = extreme ? state.ranges?.extreme : state.ranges?.normal;
    const fallbackMap = extreme ? FALLBACK_PARAM_RANGES_EXTREME : FALLBACK_PARAM_RANGES_NORMAL;
    const checkVal = (jsonPath, rangeKey, val) => {
      if (val === null || val === undefined) return;
      if (typeof val !== "number" || !Number.isFinite(val)) return;
      const spec = liveMap?.[rangeKey] || fallbackMap[rangeKey];
      if (!Array.isArray(spec) || spec.length < 2) return;
      const [min, max] = spec;
      if (val < min || val > max) {
        const clamped = Math.min(max, Math.max(min, val));
        warnings.push(`${jsonPath} (${val} → ${clamped})`);
      }
    };
    if (params && typeof params === "object") {
      checkVal("output_gain_db", "output_gain_db", params.output_gain_db);
      const macros = params.macros || {};
      for (const k of [
        "pitch_shift_erb",
        "pitch_shift_semitones",
        "dispersion_stretch",
        "time_stretch",
        "tone_body_tilt",
        "micro_drift_scale",
        "hit_punch",
        "tonal_mix",
        "dust_mix",
      ]) {
        checkVal(`macros.${k}`, k, macros[k]);
      }
      const nonlinear = params.nonlinear || {};
      for (const k of [
        "squeeze_amount",
        "squeeze_ratio",
        "warmth_drive",
        "warmth_asymmetry",
        "fracture_steps",
        "transient_duck_tonal",
        "tonal_excite_dust",
        "tonal_nonlinear",
        "transient_nonlinear",
        "dust_nonlinear",
        "duck_dust",
        "duck_release_ms",
        "body_squeeze",
        "hits_squeeze",
        "dust_squeeze",
        "body_warmth",
        "hits_warmth",
        "dust_warmth",
      ]) {
        checkVal(`nonlinear.${k}`, k, nonlinear[k]);
      }
      const psycho = params.psycho || {};
      for (const k of [
        "dissonance_gravity",
        "roughness_boost",
        "sub_clean_cutoff_hz",
        "sub_clean_strength",
        "missing_fundamental",
      ]) {
        checkVal(`psycho.${k}`, k, psycho[k]);
      }
    }
    if (chimera && typeof chimera === "object") {
      for (const k of [
        "body_from_donor",
        "drift_from_donor",
        "transients_from_donor",
        "dust_from_donor",
      ]) {
        const val = chimera[k];
        if (typeof val === "number" && Number.isFinite(val) && (val < 0 || val > 1)) {
          const clamped = Math.min(1, Math.max(0, val));
          warnings.push(`chimera.${k} (${val} → ${clamped})`);
        }
      }
    }
    return warnings;
  }

  function mergeSculptParamsObj(base, overlay, opts = {}) {
    const { allowedKeys = PARAMS_KEYS, context = "params", warnings = null } = opts;
    const out = cloneDeep(base || state.defaults || {});
    if (overlay === null || overlay === undefined) return out;
    if (!isPlainObject(overlay)) {
      throw new Error(`JSON field '${context}' must be an object`);
    }
    validatePatchObjectKeys(overlay, allowedKeys, context, true);

    if (Object.prototype.hasOwnProperty.call(overlay, "extreme_physics")) {
      if (typeof overlay.extreme_physics !== "boolean") {
        throw new Error(`JSON field '${context}.extreme_physics' must be a boolean`);
      }
      out.extreme_physics = overlay.extreme_physics;
    }
    if (Object.prototype.hasOwnProperty.call(overlay, "output_gain_db")) {
      if (typeof overlay.output_gain_db !== "number" || !Number.isFinite(overlay.output_gain_db)) {
        throw new Error(`JSON field '${context}.output_gain_db' must be a finite number`);
      }
      out.output_gain_db = overlay.output_gain_db;
    }
    if (Object.prototype.hasOwnProperty.call(overlay, "bypass_ceiling")) {
      if (typeof overlay.bypass_ceiling !== "boolean") {
        throw new Error(`JSON field '${context}.bypass_ceiling' must be a boolean`);
      }
      out.bypass_ceiling = overlay.bypass_ceiling;
    }
    for (const [grp, keys] of [
      ["macros", MACROS_KEYS],
      ["nonlinear", NONLINEAR_KEYS],
      ["psycho", PSYCHO_KEYS],
    ]) {
      if (!Object.prototype.hasOwnProperty.call(overlay, grp) || overlay[grp] === null) continue;
      const sectionObj = overlay[grp];
      if (!isPlainObject(sectionObj)) {
        throw new Error(`JSON field '${grp}' must be an object`);
      }
      validatePatchObjectKeys(sectionObj, keys, grp, false);
      for (const k of Object.keys(sectionObj)) {
        const v = sectionObj[k];
        if (grp === "nonlinear" && OPTIONAL_NONLINEAR_KEYS.has(k)) {
          if (v !== null && (typeof v !== "number" || !Number.isFinite(v))) {
            throw new Error(`JSON field '${grp}.${k}' must be a finite number or null`);
          }
        } else if (BOOL_SECTION_KEYS.has(k)) {
          if (typeof v !== "boolean") {
            throw new Error(`JSON field '${grp}.${k}' must be a boolean`);
          }
        } else if (typeof v !== "number" || !Number.isFinite(v)) {
          throw new Error(`JSON field '${grp}.${k}' must be a finite number`);
        }
      }
      out[grp] = { ...(out[grp] || {}), ...sectionObj };
    }
    out.macros = out.macros || {};
    out.psycho = out.psycho || {};

    const baseSubL = typeof base?.macros?.sub_lock === "number" ? base.macros.sub_lock : 0;
    const baseSubC = typeof base?.psycho?.sub_clean_strength === "number" ? base.psycho.sub_clean_strength : baseSubL;
    const inSubL = overlay?.macros?.sub_lock;
    const inSubC = overlay?.psycho?.sub_clean_strength;
    if (
      Array.isArray(warnings) &&
      typeof inSubL === "number" &&
      Number.isFinite(inSubL) &&
      typeof inSubC === "number" &&
      Number.isFinite(inSubC) &&
      Math.abs(inSubL - baseSubL) > 1e-12 &&
      Math.abs(inSubC - baseSubC) > 1e-12 &&
      Math.abs(inSubL - inSubC) > 1e-6
    ) {
      warnings.push(
        "macros.sub_lock conflicts with canonical psycho.sub_clean_strength; using psycho.sub_clean_strength"
      );
    }
    const chosenSub = resolveSyncedPair(baseSubL, baseSubC, inSubL, inSubC);
    out.macros.sub_lock = chosenSub;
    out.psycho.sub_clean_strength = chosenSub;

    const baseClashL = typeof base?.macros?.blend_clash === "number" ? base.macros.blend_clash : 0;
    const baseClashC = typeof base?.psycho?.dissonance_gravity === "number" ? base.psycho.dissonance_gravity : baseClashL;
    const inClashL = overlay?.macros?.blend_clash;
    const inClashC = overlay?.psycho?.dissonance_gravity;
    if (
      Array.isArray(warnings) &&
      typeof inClashL === "number" &&
      Number.isFinite(inClashL) &&
      typeof inClashC === "number" &&
      Number.isFinite(inClashC) &&
      Math.abs(inClashL - baseClashL) > 1e-12 &&
      Math.abs(inClashC - baseClashC) > 1e-12 &&
      Math.abs(inClashL - inClashC) > 1e-6
    ) {
      warnings.push(
        "macros.blend_clash conflicts with canonical psycho.dissonance_gravity; using psycho.dissonance_gravity"
      );
    }
    const chosenClash = resolveSyncedPair(baseClashL, baseClashC, inClashL, inClashC);
    out.macros.blend_clash = chosenClash;
    out.psycho.dissonance_gravity = chosenClash;

    return out;
  }

  function detectLayerSoloSlug(parsed) {
    if (!parsed || typeof parsed !== "object") return null;
    const lm = parsed.layer_mask;
    const maskAllTrue =
      !lm ||
      (lm.tonal !== false && lm.transients !== false && lm.dust !== false);
    if (!maskAllTrue) return null;
    const rawMacros = parsed.params?.macros || parsed.macros;
    if (typeof parsed.preset === "string" && parsed.preset.trim()) {
      const found = findPresetByNameOrSlug(parsed.preset);
      if (found && LAYER_SOLO_PRESETS[found.slug]) {
        const m = rawMacros && typeof rawMacros === "object" ? rawMacros : found.params?.macros;
        if (!m || typeof m !== "object") return found.slug;
        const t = typeof m.tonal_mix === "number" ? m.tonal_mix : 1;
        const h = typeof m.hit_punch === "number" ? m.hit_punch : 1;
        const d = typeof m.dust_mix === "number" ? m.dust_mix : 1;
        if (found.slug === "05_body_only") return h <= 1e-4 && d <= 1e-4 ? found.slug : null;
        if (found.slug === "06b_hits_only") return t <= 1e-4 && d <= 1e-4 ? found.slug : null;
        if (found.slug === "06_dust_only") return t <= 1e-4 && h <= 1e-4 ? found.slug : null;
      }
    }
    if (!rawMacros || typeof rawMacros !== "object") return null;
    const t = typeof rawMacros.tonal_mix === "number" ? rawMacros.tonal_mix : 1;
    const h = typeof rawMacros.hit_punch === "number" ? rawMacros.hit_punch : 1;
    const d = typeof rawMacros.dust_mix === "number" ? rawMacros.dust_mix : 1;
    if (Math.abs(t - 1) < 1e-4 && Math.abs(h) < 1e-4 && Math.abs(d) < 1e-4) {
      return "05_body_only";
    }
    if (Math.abs(t) < 1e-4 && Math.abs(h - 1) < 1e-4 && Math.abs(d) < 1e-4) {
      return "06b_hits_only";
    }
    if (Math.abs(t) < 1e-4 && Math.abs(h) < 1e-4 && Math.abs(d - 1) < 1e-4) {
      return "06_dust_only";
    }
    return null;
  }

  function importJsonPatchText(txt, sourceLabel = "JSON patch") {
    clearError();
    if (els.pastePatchError) {
      els.pastePatchError.hidden = true;
      els.pastePatchError.textContent = "";
    }
    try {
      const parsed = JSON.parse(txt);
      if (!isPlainObject(parsed)) {
        throw new Error("Patch must be a JSON object");
      }

      if (
        Object.prototype.hasOwnProperty.call(parsed, "params") &&
        parsed.params !== null &&
        !isPlainObject(parsed.params)
      ) {
        throw new Error("JSON patch 'params' field must be an object or null");
      }
      if (Object.prototype.hasOwnProperty.call(parsed, "chimera") && parsed.chimera !== null) {
        if (!isPlainObject(parsed.chimera)) {
          throw new Error("JSON patch 'chimera' field must be an object or null");
        }
      }
      if (Object.prototype.hasOwnProperty.call(parsed, "bypassed") && parsed.bypassed !== null) {
        if (!isPlainObject(parsed.bypassed)) {
          throw new Error("JSON patch 'bypassed' field must be an object or null");
        }
      }
      if (Object.prototype.hasOwnProperty.call(parsed, "layer_mask") && parsed.layer_mask !== null) {
        if (!isPlainObject(parsed.layer_mask)) {
          throw new Error("JSON patch 'layer_mask' field must be an object or null");
        }
      }

      const importWarnings = [];
      let baseParams = cloneDeep(state.defaults || {});
      let baseChimera = null;
      let matchedPresetSlug = null;
      let matchedRecipeSlug = null;

      const isPlaceholder = (v) => {
        const lc = String(v).trim().toLowerCase();
        return lc === "single" || lc === "chimera";
      };
      const rawRecipe = typeof parsed.recipe === "string" ? parsed.recipe.trim() : "";
      const rawPreset = typeof parsed.preset === "string" ? parsed.preset.trim() : "";

      if (rawRecipe && !isPlaceholder(rawRecipe)) {
        const rec = findRecipeByNameOrSlug(rawRecipe);
        if (rec) {
          baseParams = cloneDeep(rec.params);
          baseChimera = cloneDeep(rec.chimera);
          matchedRecipeSlug = rec.slug;
        } else {
          importWarnings.push(
            `Unknown recipe '${rawRecipe}' in JSON patch; falling back to default base parameters`
          );
        }
      } else if (rawPreset && !isPlaceholder(rawPreset)) {
        const p = findPresetByNameOrSlug(rawPreset);
        if (p) {
          baseParams = cloneDeep(p.params);
          matchedPresetSlug = p.slug;
        } else {
          const rec = findRecipeByNameOrSlug(rawPreset);
          if (rec) {
            baseParams = cloneDeep(rec.params);
            baseChimera = cloneDeep(rec.chimera);
            matchedRecipeSlug = rec.slug;
          } else {
            importWarnings.push(
              `Unknown preset '${rawPreset}' in JSON patch; falling back to default base parameters`
            );
          }
        }
      }

      let mergedParams;
      if (isPlainObject(parsed.params)) {
        validatePatchObjectKeys(
          parsed,
          [...ROOT_WRAPPED_KEYS, ...ROOT_READONLY_KEYS],
          "root",
          true
        );
        mergedParams = mergeSculptParamsObj(baseParams, parsed.params, {
          allowedKeys: PARAMS_KEYS,
          context: "params",
          warnings: importWarnings,
        });
      } else {
        mergedParams = mergeSculptParamsObj(baseParams, parsed, {
          allowedKeys: [...ROOT_BARE_KEYS, ...ROOT_READONLY_KEYS],
          context: "root",
          warnings: importWarnings,
        });
      }

      const normalizedChimera = isPlainObject(parsed.chimera)
        ? validateAndNormalizeChimeraPatch(parsed.chimera)
        : null;
      if (isPlainObject(parsed.bypassed)) {
        validateBooleanSectionMap(parsed.bypassed, BYPASSED_KEYS, "bypassed");
      }
      if (isPlainObject(parsed.layer_mask)) {
        validateBooleanSectionMap(parsed.layer_mask, LAYER_MASK_KEYS, "layer_mask");
      }

      const recognizedKeys = [
        "params",
        "macros",
        "nonlinear",
        "psycho",
        "chimera",
        "mode",
        "preset",
        "recipe",
        "bypassed",
        "layer_mask",
        "output_gain_db",
        "extreme_physics",
        "bypass_ceiling",
      ];
      if (!recognizedKeys.some((k) => Object.prototype.hasOwnProperty.call(parsed, k))) {
        throw new Error("Unrecognized JSON patch: missing 'params', 'preset', 'recipe', or 'chimera'");
      }

      const mergedChimera = normalizedChimera
        ? { ...(baseChimera || state.chimeraDefaults || {}), ...normalizedChimera }
        : baseChimera;
      importWarnings.push(...collectWebImportRangeWarnings(mergedParams, mergedChimera));

      pushUndoSnapshot();
      resetAllParameters(false, { keepExtreme: false, keepMask: false });

      applySculptParams(mergedParams, { preferredPitchUnit: state.pitchUnit });
      state.autoRaisedSoloMix = { tonal_mix: false, hit_punch: false, dust_mix: false };

      if (isPlainObject(parsed.bypassed)) {
        applyAllBypassUi(parsed.bypassed);
      }
      applyLayerMaskFromPatch(parsed.layer_mask);

      const soloSlug = detectLayerSoloSlug({
        ...parsed,
        preset: matchedPresetSlug || parsed.preset,
        params: mergedParams,
      });
      if (soloSlug) {
        const soloLayer = LAYER_SOLO_PRESETS[soloSlug];
        matchedPresetSlug = soloSlug;
        state.solo = {
          tonal: soloLayer === "tonal",
          transients: soloLayer === "transients",
          dust: soloLayer === "dust",
        };
        state.mute = { tonal: false, transients: false, dust: false };
        for (const mixParam of ["tonal_mix", "hit_punch", "dust_mix"]) {
          const row = document.querySelector(`.slider-row[data-param="${mixParam}"]`);
          const curVal = row ? getSliderModelValue(row) : 1;
          state.preSoloMix[mixParam] = curVal >= 0.005 ? curVal : 1.0;
          if (row && curVal < 0.005) {
            setSliderModelValue(row, 1.0, false);
            updateSliderDisplay(row);
          }
        }
        state.serverSculptWarnings = [];
        updateGatedSliderStates();
        updateSoloMuteUi();
        updateLayerButtonStates();
        updateStageBreadcrumb();
      }

      if (mergedChimera) {
        applyChimeraParams(mergedChimera);
      }

      const isChimera =
        parsed.mode === "chimera" ||
        (parsed.mode !== "single" && Boolean(parsed.chimera || parsed.recipe || matchedRecipeSlug));
      state.activePresetSlug = matchedPresetSlug;
      state.activeRecipeSlug = isChimera ? matchedRecipeSlug : null;
      state.stashedChimeraRecipeSlug = null;
      state.presetBaselineExtreme = false;
      state.stashedChimeraBaselineExtreme = false;
      setMode(isChimera ? "chimera" : "single", { skipRecipeClear: true });
      refreshPresetModifiedBadges();
      markGainStripStale();
      schedulePatchSync();
      scheduleAutoPreview();
      saveLocalState();
      if (importWarnings.length > 0) {
        const warnText = importWarnings.join("; ");
        setStatus("ok", `Imported ${sourceLabel} (warnings: ${warnText})`);
        if (els.cliToolsStatus) {
          els.cliToolsStatus.textContent = `Import warnings (${sourceLabel}): ${warnText}`;
        }
      } else {
        setStatus("ok", `Imported ${sourceLabel}`);
        if (els.cliToolsStatus) {
          els.cliToolsStatus.textContent = "Loaded " + sourceLabel + " (ready to preview or export)";
        }
      }
      return true;
    } catch (err) {
      const msg = `Invalid JSON patch: ${err.message}`;
      if (els.pastePatchDialog?.open && els.pastePatchError) {
        els.pastePatchError.textContent = msg;
        els.pastePatchError.hidden = false;
      } else {
        showError(msg);
      }
      return false;
    }
  }

  async function importJsonPatchFile(file) {
    if (!file) return;
    try {
      const txt = await file.text();
      importJsonPatchText(txt, file.name);
    } catch (err) {
      showError(`Invalid JSON patch: ${err.message}`);
    }
  }

  async function pullServerPatch(opts = {}) {
    const { onlyIfNewer = false, silent = false } = opts;
    try {
      const res = await fetch("/api/patch");
      if (!res.ok) {
        if (!silent) showError(`Pull /api/patch failed: HTTP ${res.status}`);
        return false;
      }
      const verRaw = res.headers.get("X-Active-Patch-Version");
      const serverVer = verRaw !== null && Number.isFinite(Number(verRaw)) ? Number(verRaw) : null;
      if (onlyIfNewer) {
        if (serverVer === null || serverVer === 0 || serverVer <= state.activePatchVersion) {
          return false;
        }
      }
      const parsed = await res.json();
      if (!parsed || typeof parsed !== "object") return false;
      if (serverVer !== null) {
        state.activePatchVersion = serverVer;
      }

      pushUndoSnapshot();
      state.activePresetSlug = null;
      state.activeRecipeSlug = null;
      state.stashedChimeraRecipeSlug = null;
      state.presetBaselineExtreme = false;
      state.stashedChimeraBaselineExtreme = false;
      applyAllBypassUi({});
      state.autoRaisedSoloMix = { tonal_mix: false, hit_punch: false, dust_mix: false };
      if (parsed.layer_mask && typeof parsed.layer_mask === "object") {
        applyLayerMaskFromPatch(parsed.layer_mask);
      } else {
        state.solo = { tonal: false, transients: false, dust: false };
        state.mute = { tonal: false, transients: false, dust: false };
        updateSoloMuteUi();
        updateLayerButtonStates();
      }
      const patchMacros = parsed.macros || {};
      const patchSt = typeof patchMacros.pitch_shift_semitones === "number" ? patchMacros.pitch_shift_semitones : 0;
      const patchErb = typeof patchMacros.pitch_shift_erb === "number" ? patchMacros.pitch_shift_erb : 0;
      const applyOpts =
        Math.abs(patchErb) <= 1e-6 && Math.abs(patchSt) <= 1e-6
          ? { preferredPitchUnit: state.pitchUnit }
          : {};
      if (parsed.chimera && typeof parsed.chimera === "object") {
        applySculptParams(parsed, applyOpts);
        applyChimeraParams(parsed.chimera);
        setMode("chimera");
      } else {
        applySculptParams(parsed, applyOpts);
        setMode("single");
      }
      const soloSlug = detectLayerSoloSlug(parsed);
      if (soloSlug) {
        const soloLayer = LAYER_SOLO_PRESETS[soloSlug];
        state.activePresetSlug = soloSlug;
        state.solo = {
          tonal: soloLayer === "tonal",
          transients: soloLayer === "transients",
          dust: soloLayer === "dust",
        };
        state.mute = { tonal: false, transients: false, dust: false };
        for (const mixParam of ["tonal_mix", "hit_punch", "dust_mix"]) {
          const row = document.querySelector(`.slider-row[data-param="${mixParam}"]`);
          const curVal = row ? getSliderModelValue(row) : 1;
          state.preSoloMix[mixParam] = curVal >= 0.005 ? curVal : 1.0;
          if (row && curVal < 0.005) {
            setSliderModelValue(row, 1.0, false);
            updateSliderDisplay(row);
          }
        }
        state.serverSculptWarnings = [];
        updateGatedSliderStates();
        updateSoloMuteUi();
        updateLayerButtonStates();
        updateStageBreadcrumb();
      }
      refreshPresetModifiedBadges();
      markGainStripStale();
      if (state.host && (state.mode === "single" || state.donor)) {
        scheduleAutoPreview();
      }
      saveLocalState();
      setStatus("ok", "Synced patch from /api/patch");
      return true;
    } catch (err) {
      if (!silent) showError(`Pull /api/patch failed: ${err.message}`);
      return false;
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

  function openUserPresetDialog() {
    if (!els.userPresetDialog) return;
    const defaultName = els.exportFilename.value.trim() || `User Patch ${state.userPresets.length + 1}`;
    els.userPresetNameInput.value = defaultName;
    els.userPresetDialog.showModal();
    els.userPresetNameInput.focus();
    els.userPresetNameInput.select();
  }

  function commitUserPresetSave(name) {
    const cleanName = String(name || "").trim();
    if (!cleanName) return;
    state.lastDeletedUserPreset = null;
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
    updateHistoryButtons();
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
      btn.addEventListener("click", async () => {
        const p = entry.patch || {};
        const targetMode = p.mode === "chimera" ? "chimera" : "single";
        const needsLoad = !state.host || (targetMode === "chimera" && !state.donor);
        if (needsLoad) unlockAudioContextSync();
        pushUndoSnapshot();
        state.activePresetSlug = null;
        state.activeRecipeSlug = null;
        state.stashedChimeraRecipeSlug = null;
        state.presetBaselineExtreme = false;
        state.stashedChimeraBaselineExtreme = false;
        applyAllBypassUi(p.bypassed || {});
        if (p.params) applySculptParams(p.params, { stickyExtreme: false });
        if (p.layer_mask) {
          applyLayerMaskFromPatch(p.layer_mask);
        } else {
          state.solo = { tonal: false, transients: false, dust: false };
          state.mute = { tonal: false, transients: false, dust: false };
          updateSoloMuteUi();
          updateLayerButtonStates();
        }
        if (p.chimera) applyChimeraParams(p.chimera);
        setMode(targetMode);

        let demoToken = null;
        if (!state.host) {
          state.userPausedDuringLoad = false;
          demoToken = ++state.instantDemoToken;
          startInstantDemoStream("corner1_percussive", demoToken);
        }

        if (needsLoad) {
          refreshPresetModifiedBadges();
          markGainStripStale();
          schedulePatchSync();
          if (targetMode === "chimera") {
            if (!state.host) {
              await analyzeFixture("host", "demo:corner1_percussive", null, { skipAutoPreview: true, demoToken });
            }
            if (!state.donor) {
              const donorDemo =
                state.host?.path === "demo:corner2_polyphonic"
                  ? "demo:corner3_microtexture"
                  : "demo:corner2_polyphonic";
              await analyzeFixture("donor", donorDemo, null, { skipAutoPreview: true });
            }
            await renderPreview({ autoPlay: true, demoToken });
          } else {
            await analyzeFixture("host", "demo:corner1_percussive", null, { autoPlay: true, demoToken });
          }
        } else {
          refreshPresetModifiedBadges();
          markGainStripStale();
          schedulePatchSync();
          scheduleAutoPreview();
        }
        saveLocalState();
        setStatus("ok", `Loaded user preset '${entry.name}'`);
      });
      const exp = document.createElement("button");
      exp.type = "button";
      exp.className = "btn btn-ghost btn-compact";
      exp.textContent = "⇩";
      exp.setAttribute("aria-label", `Export User Preset '${entry.name}' as JSON`);
      exp.title = `Download '${entry.name}' patch JSON without loading audio`;
      exp.addEventListener("click", () => {
        const safeSlug =
          String(entry.name || "")
            .trim()
            .replace(/[^A-Za-z0-9._-]+/g, "_")
            .replace(/^_+|_+$/g, "") || "user_preset";
        const blob = new Blob([JSON.stringify(entry.patch || {}, null, 2)], {
          type: "application/json",
        });
        const url = URL.createObjectURL(blob);
        const fname = `${safeSlug}.json`;
        triggerBrowserDownload(url, fname);
        setTimeout(() => URL.revokeObjectURL?.(url), 1000);
        setStatus("ok", `Exported user preset '${entry.name}'`);
        if (els.exportStatus) els.exportStatus.textContent = "Exported " + fname;
      });
      const del = document.createElement("button");
      del.type = "button";
      del.className = "btn btn-ghost btn-compact";
      del.textContent = "×";
      del.setAttribute("aria-label", `Delete user preset ${entry.name}`);
      del.addEventListener("click", () => {
        state.lastDeletedUserPreset = { entry: cloneDeep(entry), index: idx };
        state.userPresets.splice(idx, 1);
        try {
          localStorage.setItem(USER_PRESETS_KEY, JSON.stringify(state.userPresets));
        } catch {
          // Ignore.
        }
        renderUserPresets();
        updateHistoryButtons();
        setStatus("ok", `Deleted preset '${entry.name}' — click Undo or Ctrl/Cmd+Z to restore`);
        const wraps = els.userPresetButtons.querySelectorAll(".user-preset-wrap");
        if (wraps.length > 0) {
          const targetIdx = Math.min(idx, wraps.length - 1);
          const nextFocus = wraps[targetIdx].querySelector(".preset-btn");
          if (nextFocus) nextFocus.focus();
        } else if (els.saveUserPresetBtn) {
          els.saveUserPresetBtn.focus();
        }
      });
      wrap.appendChild(btn);
      wrap.appendChild(exp);
      wrap.appendChild(del);
      els.userPresetButtons.appendChild(wrap);
    });
  }

  function saveLocalState() {
    try {
      const raw = collectRawState();
      const sanitizeBounceList = (list) =>
        Array.isArray(list)
          ? list
              .filter((e) => e && typeof e === "object" && typeof e.prevSnap === "string")
              .slice(-8)
              .map((e) => ({
                didReset: Boolean(e.didReset),
                prevSnap: e.prevSnap,
                wasSingleMode: Boolean(e.wasSingleMode),
              }))
          : [];
      const payload = {
        mode: state.mode,
        activePresetSlug: state.activePresetSlug,
        activeRecipeSlug: state.activeRecipeSlug,
        stashedChimeraRecipeSlug: state.stashedChimeraRecipeSlug,
        presetBaselineExtreme: Boolean(state.presetBaselineExtreme),
        stashedChimeraBaselineExtreme: Boolean(state.stashedChimeraBaselineExtreme),
        pitchUnit: state.pitchUnit,
        monitorHpf: state.monitorHpf,
        locks: state.locks,
        params: raw.params,
        chimera: raw.chimera,
        bypassed: raw.bypassed,
        solo: raw.solo,
        mute: raw.mute,
        bounceUndoHistory: {
          host: sanitizeBounceList(state.bounceUndoHistory?.host),
          donor: sanitizeBounceList(state.bounceUndoHistory?.donor),
        },
        bounceOrderStack: Array.isArray(state.bounceOrderStack)
          ? state.bounceOrderStack.filter((s) => s === "host" || s === "donor").slice(-16)
          : [],
        autoPreview: els.autoPreview.checked,
        rmsMatch: els.rmsLevelMatch.checked,
        loop: els.loopToggle.checked,
        resetAfterBounce: Boolean(els.resetAfterBounce?.checked),
        canvasView: state.canvasView,
        scaleMode: state.scaleMode,
        showCliHints: Boolean(state.showCliHints),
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
      if (saved.onboardingDismissed) {
        els.onboardingBanner.hidden = true;
        refreshUnloadedHostMeta();
      }
      syncWrappedFlowArrows();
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
      if (typeof saved.resetAfterBounce === "boolean" && els.resetAfterBounce) {
        els.resetAfterBounce.checked = saved.resetAfterBounce;
      }
      if (["waveform", "spectrum", "delta", "layers"].includes(saved.canvasView)) {
        setCanvasView(saved.canvasView, false);
      }
      if (saved.scaleMode === "shared" || saved.scaleMode === "peak") {
        setScaleMode(saved.scaleMode, false);
      }
      if (typeof saved.showCliHints === "boolean") {
        setShowCliHints(saved.showCliHints, false);
      }
      if (saved.params) {
        const preferredPitchUnit =
          saved.pitchUnit === "erb" || saved.pitchUnit === "st" ? saved.pitchUnit : undefined;
        applySculptParams(saved.params, { preferredPitchUnit });
      } else if (saved.pitchUnit === "erb" || saved.pitchUnit === "st") {
        setPitchUnit(saved.pitchUnit, false);
      }
      if (saved.chimera) applyChimeraParams(saved.chimera);
      if (saved.bypassed) applyAllBypassUi(saved.bypassed);
      if (saved.solo) state.solo = { ...saved.solo };
      if (saved.mute) state.mute = { ...saved.mute };
      const restoreBounceList = (list) =>
        Array.isArray(list)
          ? list
              .filter((e) => e && typeof e === "object" && typeof e.prevSnap === "string")
              .slice(-8)
              .map((e) => ({
                didReset: Boolean(e.didReset),
                prevSnap: e.prevSnap,
                wasSingleMode: Boolean(e.wasSingleMode),
              }))
          : new Array();
      state.bounceUndoHistory = {
        host: restoreBounceList(saved.bounceUndoHistory?.host),
        donor: restoreBounceList(saved.bounceUndoHistory?.donor),
      };
      state.bounceOrderStack = Array.isArray(saved.bounceOrderStack)
        ? saved.bounceOrderStack.filter((s) => s === "host" || s === "donor").slice(-16)
        : new Array();
      if (saved.activePresetSlug !== undefined) {
        state.activePresetSlug = saved.activePresetSlug || null;
      }
      if (saved.activeRecipeSlug !== undefined) {
        state.activeRecipeSlug = saved.activeRecipeSlug || null;
      }
      if (saved.stashedChimeraRecipeSlug !== undefined) {
        state.stashedChimeraRecipeSlug = saved.stashedChimeraRecipeSlug || null;
      }
      state.presetBaselineExtreme =
        state.activePresetSlug || state.activeRecipeSlug
          ? Boolean(saved.presetBaselineExtreme ?? false)
          : false;
      state.stashedChimeraBaselineExtreme = Boolean(saved.stashedChimeraBaselineExtreme ?? false);
      updateSoloMuteUi();
      if (saved.mode) setMode(saved.mode, { skipRecipeClear: true, persist: false });
    } catch {
      // Ignore malformed stored state.
    }
  }

  function updateLegendVisibility() {
    const isLayers = state.canvasView === "layers";
    const isDelta = state.canvasView === "delta";
    const isWave = state.canvasView === "waveform";
    if (els.legendLayers) {
      els.legendLayers.hidden = !isLayers;
      els.legendLayers.innerHTML = state.sculptedLayerHistograms
        ? '<i class="swatch swatch-body-layer"></i>Body · <i class="swatch swatch-hits-layer"></i>Hits · <i class="swatch swatch-dust-layer"></i>Dust (solid = Sculpted, dashed = Input)'
        : '<i class="swatch swatch-body-layer"></i>Body · <i class="swatch swatch-hits-layer"></i>Hits · <i class="swatch swatch-dust-layer"></i>Dust (dashed = Input baseline · render preview for solid Sculpted)';
    }
    if (els.legendDelta) {
      els.legendDelta.hidden = !isDelta;
    }
    if (els.legendHost) els.legendHost.hidden = isLayers || isDelta;
    if (els.legendHostLabel) {
      els.legendHostLabel.textContent = isWave ? "Input Host (outer Peak / inner RMS)" : "Input Host";
    }
    if (els.legendSculpted) els.legendSculpted.hidden = isLayers || isDelta;
    if (els.legendSculptedLabel) {
      els.legendSculptedLabel.textContent = isWave ? "Sculpted Output (outer Peak / inner RMS)" : "Sculpted Output";
    }
    if (els.legendDonor) els.legendDonor.hidden = isLayers || isDelta || state.mode !== "chimera";
    if (els.legendSub) els.legendSub.hidden = isWave;
  }

  function setCanvasView(view, persist = true) {
    state.canvasView = ["waveform", "delta", "layers", "spectrum"].includes(view) ? view : "spectrum";
    const isSpec = state.canvasView === "spectrum";
    const isLayers = state.canvasView === "layers";
    const isDelta = state.canvasView === "delta";
    const isWave = state.canvasView === "waveform";
    els.viewSpectrumBtn.classList.toggle("active", isSpec);
    els.viewSpectrumBtn.setAttribute("aria-pressed", String(isSpec));
    if (els.viewLayersBtn) {
      els.viewLayersBtn.classList.toggle("active", isLayers);
      els.viewLayersBtn.setAttribute("aria-pressed", String(isLayers));
    }
    if (els.viewDeltaBtn) {
      els.viewDeltaBtn.classList.toggle("active", isDelta);
      els.viewDeltaBtn.setAttribute("aria-pressed", String(isDelta));
    }
    els.viewWaveformBtn.classList.toggle("active", isWave);
    els.viewWaveformBtn.setAttribute("aria-pressed", String(isWave));
    if (els.scalePeakBtn) {
      els.scalePeakBtn.textContent = isWave ? "Compare Envelope Shape" : "Compare Tone Shape";
      els.scalePeakBtn.title = isWave
        ? "Matches each waveform to its own peak so envelope shapes are easy to compare"
        : "Matches each curve to its own peak so tonal shapes are easy to compare";
    }
    updateLegendVisibility();
    if (isLayers && state.host && !state.sculptedLayerHistograms) {
      fetchLayerHistogramsTelemetry(collectPayload({ bit_depth: 16 }));
    }
    state.hoverIndex = null;
    if (els.canvasHoverReadout) {
      els.canvasHoverReadout.textContent = defaultCanvasReadoutText();
    }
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
      els.pitchUnitToggle.setAttribute(
        "aria-label",
        isSt
          ? "Pitch Mode: Semitones (activate to switch to ERB Warp)"
          : "Pitch Mode: ERB Warp (activate to switch to Semitones)"
      );
      els.pitchUnitToggle.textContent = isSt ? "Semitones" : "ERB Warp";
      els.pitchUnitToggle.title = isSt
        ? "In-Tune Musical Pitch Mode — keeps chords & intervals harmonic (--pitch-semitones)"
        : "Inharmonic Ear-Band Warp Mode — bends overtone spacing into bell/glass timbres (--pitch-erb)";
    }
    if (els.pitchUnitLabel) {
      els.pitchUnitLabel.textContent = isSt ? "(Semitones)" : "(ERB Warp)";
    }
    const pitchRow = document.querySelector('.slider-row[data-param="pitch_shift_erb"]');
    if (pitchRow) {
      const spec = getPitchRangeSpec(state.extremePhysics, state.pitchUnit);
      const input = pitchRow.querySelector('input[type="range"]');
      pitchRow.dataset.modelMin = String(spec[0]);
      pitchRow.dataset.modelMax = String(spec[1]);
      pitchRow.dataset.modelStep = String(spec[2]);
      if (input) {
        input.min = String(spec[0]);
        input.max = String(spec[1]);
        input.step = String(spec[2]);
        input.dataset.baseStep = String(spec[2]);
      }
      updateSliderDisplay(pitchRow);
    }
    if (persist) saveLocalState();
  }

  function togglePitchUnitFromUser() {
    const pitchRow = document.querySelector('.slider-row[data-param="pitch_shift_erb"]');
    if (!pitchRow) return;
    pushUndoSnapshot();
    const curVal = getSliderModelValue(pitchRow);
    const nextUnit = state.pitchUnit === "st" ? "erb" : "st";
    let nextVal;
    if (state.pitchHasBoth) {
      nextVal = state.pitchSecondaryVal;
      state.pitchSecondaryVal = curVal;
    } else {
      nextVal = nextUnit === "erb" ? semitonesToErbDeltaAt1k(curVal) : erbDeltaToSemitonesAt1k(curVal);
      state.pitchSecondaryVal = 0;
    }
    setPitchUnit(nextUnit, false);
    const spec = getPitchRangeSpec(state.extremePhysics, nextUnit);
    const clamped = Math.min(spec[1], Math.max(spec[0], nextVal));
    setSliderModelValue(pitchRow, clamped, false);
    syncSliderChange(pitchRow, { triggerRender: true, persist: true, editingInDry: true });
    if (Math.abs(clamped - nextVal) > 1e-4) {
      const unitTok = nextUnit === "st" ? "st" : "ERB";
      const sign = clamped > 0 ? "+" : "";
      if (!state.extremePhysics) {
        const extSpec = getPitchRangeSpec(true, nextUnit);
        setStatus(
          "ok",
          `Pitch Shift clamped to ${sign}${clamped.toFixed(1)} ${unitTok} (enable Extreme Physics for ±${extSpec[1].toFixed(1)} ${unitTok})`
        );
      } else {
        setStatus("ok", `Pitch Shift clamped to ${sign}${clamped.toFixed(1)} ${unitTok}`);
      }
    } else if (Math.abs(clamped) > 1e-4 || Math.abs(curVal) > 1e-4) {
      setStatus(
        "ok",
        nextUnit === "erb"
          ? "Switched Pitch Mode to ERB Warp (inharmonic overtone bend)"
          : "Switched Pitch Mode to Semitones (in-tune harmonic shift)"
      );
    } else {
      setStatus("ok", `Pitch unit: ${nextUnit === "st" ? "Semitones" : "ERB Warp"}`);
    }
  }

  function setMonitorHpf(enabled, persist = true) {
    state.monitorHpf = Boolean(enabled);
    if (els.monitorHpfBtn) {
      els.monitorHpfBtn.setAttribute("aria-pressed", String(state.monitorHpf));
    }
    updateAudioMonitorRouting();
    if (persist) saveLocalState();
  }

  function setShowCliHints(enabled, persist = true) {
    state.showCliHints = Boolean(enabled);
    document.body?.classList?.toggle("show-cli-hints", state.showCliHints);
    if (els.toggleCliHintsBtn) {
      els.toggleCliHintsBtn.setAttribute("aria-pressed", String(state.showCliHints));
    }
    if (state.showCliHints && els.cliToolsDrawer) {
      els.cliToolsDrawer.open = true;
    }
    if (persist) saveLocalState();
  }

  function syncLockPinsUi() {
    const pins = Array.from(document.querySelectorAll(".lock-pin"));
    let allLocked = pins.length > 0;
    for (const btn of pins) {
      const p = btn.dataset.lockParam;
      const locked = Boolean(state.locks[p]);
      if (!locked) allLocked = false;
      btn.setAttribute("aria-pressed", String(locked));
      btn.textContent = locked ? "Locked" : "Lock";
    }
    if (els.lockAllBtn) {
      els.lockAllBtn.textContent = allLocked ? "Unlock All" : "Lock All";
      els.lockAllBtn.classList.toggle("is-all-locked", allLocked);
    }
  }

  async function withDemoLoading(fn) {
    state.demoLoading = true;
    if (els.loadDemoCta) {
      els.loadDemoCta.disabled = true;
      els.loadDemoCta.textContent = "Loading Demo...";
      els.loadDemoCta.classList.add("is-busy-btn");
    }
    if (els.renderPreviewBtn) {
      els.renderPreviewBtn.disabled = true;
      els.renderPreviewBtn.classList.add("is-busy-btn");
    }
    try {
      return await fn();
    } finally {
      state.demoLoading = false;
      if (els.loadDemoCta) {
        els.loadDemoCta.disabled = false;
        els.loadDemoCta.textContent = "Load & Play Built-in Demo";
        els.loadDemoCta.classList.remove("is-busy-btn");
      }
      if (els.renderPreviewBtn) {
        els.renderPreviewBtn.classList.remove("is-busy-btn");
      }
      updateActionButtonsState();
    }
  }

  async function loadBuiltInDemo() {
    unlockAudioContextSync();
    state.userPausedDuringLoad = false;
    state.pendingAutoPlay = true;
    syncPlayButtonLabels(state.isPlaying);
    const token = ++state.instantDemoToken;
    try {
      await withDemoLoading(async () => {
        if (state.mode !== "single") setMode("single");
        startInstantDemoStream("corner1_percussive", token);
        await analyzeFixture("host", "demo:corner1_percussive", null, { autoPlay: true, demoToken: token });
        saveLocalState();
      });
    } finally {
      if (!state.host && state.instantDemoToken === token && state.pendingAutoPlay) {
        state.pendingAutoPlay = false;
        syncPlayButtonLabels(state.isPlaying);
      }
    }
  }

  function makePresetButton(preset) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "preset-btn";
    btn.textContent = preset.name;
    btn.dataset.baseName = preset.name;
    btn.title = stripCliPresetTip(preset.description);
    btn.dataset.slug = preset.slug;
    btn.setAttribute("aria-pressed", "false");
    btn.addEventListener("mouseenter", () => previewPresetSummary(preset));
    btn.addEventListener("focus", () => previewPresetSummary(preset));
    btn.addEventListener("mouseleave", restorePresetSummary);
    btn.addEventListener("blur", restorePresetSummary);
    btn.addEventListener("click", async () => {
      const needsLoad = !state.host || (state.mode === "chimera" && !state.donor);
      if (needsLoad) unlockAudioContextSync();
      pushUndoSnapshot();

      const soloLayer = LAYER_SOLO_PRESETS[preset.slug];
      if (soloLayer) {
        const mixRows = ["tonal_mix", "hit_punch", "dust_mix"]
          .map((p) => document.querySelector(`.slider-row[data-param="${p}"]`))
          .filter(Boolean);
        const zeroMixRows = mixRows.filter((r) => getSliderModelValue(r) < 0.005);
        const wasSoloPreset = Boolean(state.activePresetSlug && LAYER_SOLO_PRESETS[state.activePresetSlug]);
        const mixParam =
          soloLayer === "tonal"
            ? "tonal_mix"
            : soloLayer === "transients"
            ? "hit_punch"
            : "dust_mix";
        const mixRow = document.querySelector(`.slider-row[data-param="${mixParam}"]`);
        const alreadySoloOnly =
          state.solo[soloLayer] === true &&
          Object.keys(state.solo).every((k) => k === soloLayer || !state.solo[k]) &&
          !state.mute.tonal &&
          !state.mute.transients &&
          !state.mute.dust;
        if (alreadySoloOnly) {
          state.solo = { tonal: false, transients: false, dust: false };
          state.mute = { tonal: false, transients: false, dust: false };
          if (wasSoloPreset) {
            for (const r of mixRows) {
              const cur = getSliderModelValue(r);
              state.preSoloMix[r.dataset.param] = cur >= 0.005 ? cur : 1.0;
            }
            for (const r of zeroMixRows) {
              setSliderModelValue(r, 1.0, false);
              updateSliderDisplay(r);
            }
            state.autoRaisedSoloMix = { tonal_mix: false, hit_punch: false, dust_mix: false };
            state.activePresetSlug = null;
            state.presetBaselineExtreme = false;
          } else if (mixRow && state.autoRaisedSoloMix?.[mixParam]) {
            setSliderModelValue(mixRow, state.preSoloMix[mixParam] ?? 0, false);
            updateSliderDisplay(mixRow);
            state.autoRaisedSoloMix[mixParam] = false;
          }
        } else {
          state.solo = {
            tonal: soloLayer === "tonal",
            transients: soloLayer === "transients",
            dust: soloLayer === "dust",
          };
          state.mute = { tonal: false, transients: false, dust: false };
          if (wasSoloPreset) {
            for (const r of mixRows) {
              const cur = getSliderModelValue(r);
              state.preSoloMix[r.dataset.param] = cur >= 0.005 ? cur : 1.0;
            }
            for (const r of zeroMixRows) {
              setSliderModelValue(r, 1.0, false);
              updateSliderDisplay(r);
            }
            state.autoRaisedSoloMix = { tonal_mix: false, hit_punch: false, dust_mix: false };
            if (mixRow && getSliderModelValue(mixRow) < 0.005) {
              setSliderModelValue(mixRow, 1.0, false);
              updateSliderDisplay(mixRow);
            }
            state.activePresetSlug = preset.slug;
            state.presetBaselineExtreme =
              Boolean(preset.params?.extreme_physics) || Boolean(state.extremePhysics);
          } else {
            for (const p of ["tonal_mix", "hit_punch", "dust_mix"]) {
              if (p !== mixParam && state.autoRaisedSoloMix?.[p]) {
                const prevRow = document.querySelector(`.slider-row[data-param="${p}"]`);
                if (prevRow) {
                  setSliderModelValue(prevRow, state.preSoloMix[p] ?? 0, false);
                  updateSliderDisplay(prevRow);
                }
                state.autoRaisedSoloMix[p] = false;
              }
            }
            if (mixRow) {
              const cur = getSliderModelValue(mixRow);
              if (cur < 0.005) {
                state.preSoloMix[mixParam] = cur;
                state.autoRaisedSoloMix[mixParam] = true;
                setSliderModelValue(mixRow, 1.0, false);
                updateSliderDisplay(mixRow);
              }
            }
          }
        }
        state.serverSculptWarnings = [];
        updateGatedSliderStates();
        updateSoloMuteUi();
        updateLayerButtonStates();
        updateStageBreadcrumb();
      } else {
        applyAllBypassUi({
          macros: false,
          nonlinear: false,
          psycho: false,
          chimera: state.mode === "chimera" ? state.bypassed.chimera : false,
          output: false,
        });
        state.activePresetSlug = preset.slug;
        state.activeRecipeSlug = null;
        state.stashedChimeraRecipeSlug = null;
        state.stashedChimeraBaselineExtreme = false;
        state.presetBaselineExtreme =
          Boolean(preset.params?.extreme_physics) || Boolean(state.extremePhysics);
        state.solo = { tonal: false, transients: false, dust: false };
        state.mute = { tonal: false, transients: false, dust: false };
        updateSoloMuteUi();
        updateLayerButtonStates();
        applySculptParams(preset.params, { stickyExtreme: true, preferredPitchUnit: state.pitchUnit });
      }

      let demoToken = null;
      if (!state.host) {
        state.userPausedDuringLoad = false;
        demoToken = ++state.instantDemoToken;
        startInstantDemoStream("corner1_percussive", demoToken);
      }

      if (needsLoad) {
        await withDemoLoading(async () => {
          schedulePatchSync();
          if (state.mode === "chimera") {
            if (!state.host) {
              await analyzeFixture("host", "demo:corner1_percussive", null, { skipAutoPreview: true, demoToken });
            }
            if (!state.donor) {
              const donorDemo =
                state.host?.path === "demo:corner2_polyphonic"
                  ? "demo:corner3_microtexture"
                  : "demo:corner2_polyphonic";
              await analyzeFixture("donor", donorDemo, null, { skipAutoPreview: true });
            }
            await renderPreview({ autoPlay: true, demoToken });
          } else {
            await analyzeFixture("host", "demo:corner1_percussive", null, { autoPlay: true, demoToken });
          }
        });
      } else {
        markGainStripStale();
        schedulePatchSync();
        scheduleAutoPreview();
      }
      refreshPresetModifiedBadges();
      saveLocalState();
    });
    return btn;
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
    if (els.soloPresetButtons) els.soloPresetButtons.innerHTML = "";

    const placedSlugs = new Set();
    for (const grp of PRESET_VIBE_GROUPS) {
      const items = grp.slugs
        .map((s) => state.presets.find((p) => p.slug === s))
        .filter(Boolean);
      if (items.length === 0) continue;
      const groupRow = document.createElement("div");
      groupRow.className = "preset-group";
      const lbl = document.createElement("span");
      lbl.className = "preset-group-lbl";
      lbl.textContent = grp.label;
      groupRow.appendChild(lbl);
      for (const preset of items) {
        placedSlugs.add(preset.slug);
        groupRow.appendChild(makePresetButton(preset));
      }
      els.presetButtons.appendChild(groupRow);
    }

    if (els.soloPresetButtons) {
      for (const soloSlug of ["05_body_only", "06b_hits_only", "06_dust_only"]) {
        const soloPreset = state.presets.find((p) => p.slug === soloSlug);
        if (soloPreset) {
          els.soloPresetButtons.appendChild(makePresetButton(soloPreset));
        }
      }
    }
    const extraPresets = [];
    for (const preset of state.presets) {
      if (!LAYER_SOLO_PRESETS[preset.slug] && !placedSlugs.has(preset.slug)) {
        extraPresets.push(preset);
      }
    }
    if (extraPresets.length > 0) {
      const groupRow = document.createElement("div");
      groupRow.className = "preset-group";
      const lbl = document.createElement("span");
      lbl.className = "preset-group-lbl";
      lbl.textContent = "Other";
      groupRow.appendChild(lbl);
      for (const p of extraPresets) groupRow.appendChild(makePresetButton(p));
      els.presetButtons.appendChild(groupRow);
    }

    els.recipeButtons.innerHTML = "";
    for (const recipe of state.chimeraRecipes) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "preset-btn";
      btn.dataset.baseName = recipe.name;
      btn.title = stripCliPresetTip(recipe.description);
      btn.dataset.slug = recipe.slug;
      btn.setAttribute("aria-pressed", "false");

      const nameSpan = document.createElement("span");
      nameSpan.className = "recipe-name-txt";
      nameSpan.textContent = recipe.name;
      const tag = document.createElement("span");
      tag.className = "recipe-meta-tag";
      const alignMode = recipe.chimera?.alignment || "loop";
      const alignLabels = {
        loop: "loops donor",
        stretch: "stretches donor",
        trim: "trims/pads donor",
      };
      const alignTitles = {
        loop: "Loops shorter Donor clip cleanly to match Host duration",
        stretch: "Time-stretches Donor to match Host duration",
        trim: "Trims or zero-pads Donor to match Host duration",
      };
      tag.textContent = alignLabels[alignMode] || alignMode;
      tag.title = alignTitles[alignMode] || `Donor alignment: ${alignMode}`;
      btn.appendChild(nameSpan);
      btn.appendChild(tag);

      btn.addEventListener("mouseenter", () => previewPresetSummary(recipe));
      btn.addEventListener("focus", () => previewPresetSummary(recipe));
      btn.addEventListener("mouseleave", restorePresetSummary);
      btn.addEventListener("blur", restorePresetSummary);
      btn.addEventListener("click", async () => {
        const needsLoad = !state.host || !state.donor;
        if (needsLoad) unlockAudioContextSync();
        pushUndoSnapshot();
        applyAllBypassUi({ macros: false, nonlinear: false, psycho: false, chimera: false, output: false });
        state.activeRecipeSlug = recipe.slug;
        state.activePresetSlug = null;
        state.stashedChimeraRecipeSlug = null;
        state.stashedChimeraBaselineExtreme = false;
        state.presetBaselineExtreme =
          Boolean(recipe.params?.extreme_physics) || Boolean(state.extremePhysics);
        state.solo = { tonal: false, transients: false, dust: false };
        state.mute = { tonal: false, transients: false, dust: false };
        updateSoloMuteUi();
        updateLayerButtonStates();
        if (state.mode !== "chimera") setMode("chimera");
        applySculptParams(recipe.params, { stickyExtreme: true, preferredPitchUnit: state.pitchUnit });
        applyChimeraParams(recipe.chimera);

        const recHost = recipe.recommended_host_demo || "demo:corner2_polyphonic";
        let recDonor = recipe.recommended_donor_demo || "demo:corner3_microtexture";
        const activeHostPath = state.host?.path || recHost;
        if (recDonor === activeHostPath) {
          recDonor = activeHostPath === "demo:corner1_percussive" ? "demo:corner2_polyphonic" : "demo:corner1_percussive";
        }

        let demoToken = null;
        if (!state.host) {
          state.userPausedDuringLoad = false;
          demoToken = ++state.instantDemoToken;
          startInstantDemoStream(recHost.replace(/^demo:/, ""), demoToken);
        }

        if (needsLoad) {
          await withDemoLoading(async () => {
            if (!state.host) {
              await analyzeFixture("host", recHost, null, { skipAutoPreview: true, demoToken });
            }
            if (!state.donor) {
              await analyzeFixture("donor", recDonor, null, { skipAutoPreview: true });
            }
            refreshPresetModifiedBadges();
            markGainStripStale();
            schedulePatchSync();
            if (els.autoPreview.checked || needsLoad) {
              await renderPreview({ autoPlay: needsLoad, demoToken });
            }
          });
        } else {
          refreshPresetModifiedBadges();
          markGainStripStale();
          schedulePatchSync();
          scheduleAutoPreview();
        }
        saveLocalState();
      });
      els.recipeButtons.appendChild(btn);
    }

    if (els.presetGuideList) {
      els.presetGuideList.innerHTML = "";
      const makeGuideSection = (heading, items) => {
        if (!items || items.length === 0) return;
        const sec = document.createElement("div");
        sec.className = "preset-guide-section";
        const h3 = document.createElement("h3");
        h3.textContent = heading;
        sec.appendChild(h3);
        const ul = document.createElement("ul");
        for (const item of items) {
          const li = document.createElement("li");
          const strong = document.createElement("strong");
          strong.textContent = `${item.name}: `;
          li.appendChild(strong);
          li.appendChild(document.createTextNode(stripCliPresetTip(item.description || "")));
          ul.appendChild(li);
        }
        sec.appendChild(ul);
        els.presetGuideList.appendChild(sec);
      };
      const soloGuideSlugs = ["05_body_only", "06b_hits_only", "06_dust_only"];
      const soloGuidePresets = soloGuideSlugs
        .map((s) => state.presets.find((p) => p.slug === s))
        .filter(Boolean);
      const sculptGuidePresets = state.presets.filter((p) => !soloGuideSlugs.includes(p.slug));
      makeGuideSection("1-Click Layer Solos (Layers Bar)", soloGuidePresets);
      makeGuideSection("Sculpt Presets (Stages 2–5)", sculptGuidePresets);
      makeGuideSection("Chimera Recipes (Stage 1–5 Cross-Grafts)", state.chimeraRecipes);
    }
  }

  async function loadFixtures() {
    const res = await fetch("/api/fixtures");
    if (!res.ok) throw new Error(`HTTP ${res.status} from /api/fixtures`);
    const data = await res.json();
    const fixtures = data.fixtures || [];
    const exportsList = data.exports || [];
    const isTortureSuite = (item) => {
      if (!item) return false;
      const re = /(^|[\/\\:])torture_suite([\/\\:]|$)/i;
      return (
        re.test(String(item.path || "")) ||
        re.test(String(item.group || "")) ||
        re.test(String(item.label || ""))
      );
    };
    const filteredFixtures = fixtures.filter((f) => !isTortureSuite(f));
    const filteredExports = exportsList.filter((ex) => !isTortureSuite(ex));

    const populateSelect = (selectEl, quickEl, slot) => {
      const prevVal = selectEl.value;
      selectEl.innerHTML = "";
      quickEl.innerHTML = "";
      quickEl.setAttribute("role", "group");
      quickEl.setAttribute("aria-label", slot === "host" ? "Slot A Host Demo Sounds" : "Slot B Donor Demo Sounds");

      const builtinGroup = document.createElement("optgroup");
      builtinGroup.label = "Built-in 4-Corner Demos";
      const extraGroup = document.createElement("optgroup");
      extraGroup.label = "Fixtures Directory";

      for (const f of filteredFixtures) {
        const opt = document.createElement("option");
        opt.value = f.path;
        opt.textContent = f.label;
        if (f.builtin) {
          builtinGroup.appendChild(opt);
          const chip = document.createElement("button");
          chip.type = "button";
          chip.className = "corner-chip";
          chip.textContent = f.label;
          chip.setAttribute("aria-label", `Load ${f.label} into ${slot === "host" ? "Slot A (Host)" : "Slot B (Donor)"}`);
          chip.title = f.description || f.label;
          chip.addEventListener("click", async () => {
            unlockAudioContextSync();
            selectEl.value = f.path;
            const canAutoPlayHost =
              slot === "host" &&
              !state.host &&
              (state.mode === "single" || Boolean(state.donor));
            if (canAutoPlayHost) {
              state.userPausedDuringLoad = false;
              const token = ++state.instantDemoToken;
              startInstantDemoStream(f.slug || f.path.replace(/^demo:/, ""), token);
              await analyzeFixture(slot, f.path, null, { autoPlay: true, demoToken: token });
            } else {
              await analyzeFixture(slot, f.path, null);
            }
          });
          quickEl.appendChild(chip);
        } else {
          extraGroup.appendChild(opt);
        }
      }
      selectEl.appendChild(builtinGroup);
      if (extraGroup.children.length > 0) selectEl.appendChild(extraGroup);

      if (filteredExports.length > 0) {
        const og = document.createElement("optgroup");
        og.label = "Saved Exports";
        for (const ex of filteredExports) {
          const opt = document.createElement("option");
          opt.value = ex.path;
          const displayLabel =
            ex.group && ex.group !== "top-level" ? `${ex.group}/${ex.label}` : ex.label;
          opt.textContent = `${displayLabel} (${(ex.bytes / 1024).toFixed(0)} KB)`;
          og.appendChild(opt);
        }
        selectEl.appendChild(og);
      }

      if (prevVal && Array.from(selectEl.options).some((o) => o.value === prevVal)) {
        selectEl.value = prevVal;
      } else if (filteredFixtures.length > 0) {
        selectEl.value = filteredFixtures[0].path;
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
      const entry = ev.dataTransfer?.items?.[0]?.webkitGetAsEntry?.();
      if (entry?.isDirectory) {
        showError("Cannot load a folder — drop an audio file (.wav, .m4a, .flac, .mp3, ...) or a .json patch file.");
        return;
      }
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
    const ctx = unlockAudioContextSync();
    if (state.isPlaying || !els.previewAudio.paused || (state.pendingAutoPlay && !state.userPausedDuringLoad)) {
      state.userPausedDuringLoad = true;
      state.pendingAutoPlay = false;
      stopPlayback(false);
      if (!state.host) setStatus("ok", "Paused (loading demo...)");
      return;
    }

    if (!state.host && state.userPausedDuringLoad && (state.previewAbort || els.loadDemoCta?.disabled || state.pendingAnalyses > 0)) {
      state.userPausedDuringLoad = false;
      state.pendingAutoPlay = true;
      syncPlayButtonLabels(true);
      setStatus("ok", "Resuming demo...");
      return;
    }

    if (!state.host && (state.previewAbort || els.loadDemoCta?.disabled)) {
      state.userPausedDuringLoad = !state.userPausedDuringLoad;
      setStatus("ok", state.userPausedDuringLoad ? "Paused (loading demo...)" : "Resuming demo...");
      return;
    }

    state.userPausedDuringLoad = false;

    if (!state.host) {
      await loadBuiltInDemo();
      return;
    }

    if (state.abMode === "dry") {
      if (ctx) {
        if (!state.dryAudioBuffer && state.dryBufferPromise) {
          await state.dryBufferPromise;
        }
        if (!state.dryAudioBuffer && state.dryBufferUrl) {
          await fetchDryAudioBuffer(state.dryBufferUrl);
        }
        if (state.dryAudioBuffer) {
          await startWebAudioPlayback(state.playbackOffsetSec);
          return;
        }
      } else if (state.dryPlayUrl) {
        if (els.previewAudio.getAttribute("src") !== state.dryPlayUrl) {
          syncFallbackAudioElement(state.dryPlayUrl);
        }
        applyPlaybackGainMatch();
        els.previewAudio.play().catch((err) => showError(`Playback failed: ${err.message}`));
        return;
      }
    }

    if (!state.wetAudioBuffer && !els.previewAudio.src) {
      await renderPreview({ autoPlay: true });
      return;
    }

    if (ctx && (state.wetAudioBuffer || state.dryAudioBuffer)) {
      await startWebAudioPlayback(state.playbackOffsetSec);
    } else if (!isCeilingEffectivelyBypassed() && els.previewAudio.src) {
      applyPlaybackGainMatch();
      els.previewAudio.play().catch((err) => showError(`Playback failed: ${err.message}`));
    }
  }

  function updateSoloMuteUi() {
    const mask = currentLayerMask();
    const anySilenced = !mask.tonal || !mask.transients || !mask.dust;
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
      if (layer) {
        chip.classList.toggle("is-silenced", !mask[layer]);
        chip.classList.toggle("is-active-layer", Boolean(mask[layer] && anySilenced));
      }
    }
    const allLayersOn =
      mask.tonal && mask.transients && mask.dust && !state.solo.tonal && !state.solo.transients && !state.solo.dust;
    if (els.clearSmBtn) {
      els.clearSmBtn.setAttribute("aria-pressed", String(Boolean(allLayersOn)));
      els.clearSmBtn.classList.toggle("active", Boolean(allLayersOn));
    }
    drawHistogram();
  }

  const LAYER_DISPLAY_NAMES = { tonal: "Body", transients: "Hits", dust: "Dust" };
  const LAYER_MIX_PARAMS = { tonal: "tonal_mix", transients: "hit_punch", dust: "dust_mix" };

  function toggleSolo(layer) {
    state.solo[layer] = !state.solo[layer];
    if (state.solo[layer]) {
      if (state.mute[layer]) {
        state.mute[layer] = false;
      }
      const mixParam = LAYER_MIX_PARAMS[layer];
      const mixRow = mixParam
        ? document.querySelector(`.slider-row[data-param="${mixParam}"]`)
        : null;
      if (mixRow && getSliderModelValue(mixRow) < 0.005) {
        const restoreVal = state.preSoloMix?.[mixParam] || 1.0;
        setSliderModelValue(mixRow, restoreVal, false);
        updateSliderDisplay(mixRow);
        updateStageBreadcrumb();
      }
    }
    updateSoloMuteUi();
    updateLayerButtonStates();
    refreshPresetModifiedBadges();
    markGainStripStale();
    saveLocalState();
    schedulePatchSync();
    scheduleAutoPreview();
    setStatus(
      "ok",
      `${LAYER_DISPLAY_NAMES[layer] || layer} Solo ${state.solo[layer] ? "On" : "Off"}${
        !state.host ? unloadedStatusHintSuffix() : ""
      }`
    );
  }

  function toggleMute(layer) {
    state.mute[layer] = !state.mute[layer];
    if (state.mute[layer]) {
      if (state.solo[layer]) state.solo[layer] = false;
    }
    updateSoloMuteUi();
    updateLayerButtonStates();
    refreshPresetModifiedBadges();
    markGainStripStale();
    saveLocalState();
    schedulePatchSync();
    scheduleAutoPreview();
    setStatus(
      "ok",
      `${LAYER_DISPLAY_NAMES[layer] || layer} Mute ${state.mute[layer] ? "On" : "Off"}${
        !state.host ? unloadedStatusHintSuffix() : ""
      }`
    );
  }

  function clearSoloMute() {
    state.solo = { tonal: false, transients: false, dust: false };
    state.mute = { tonal: false, transients: false, dust: false };
    const mixRows = ["tonal_mix", "hit_punch", "dust_mix"]
      .map((p) => document.querySelector(`.slider-row[data-param="${p}"]`))
      .filter(Boolean);
    const zeroMixRows = mixRows.filter((r) => getSliderModelValue(r) < 0.005);
    const wasSoloPreset = Boolean(state.activePresetSlug && LAYER_SOLO_PRESETS[state.activePresetSlug]);
    if (wasSoloPreset) {
      for (const r of mixRows) {
        const cur = getSliderModelValue(r);
        state.preSoloMix[r.dataset.param] = cur >= 0.005 ? cur : 1.0;
      }
      for (const r of zeroMixRows) {
        setSliderModelValue(r, 1.0, false);
        updateSliderDisplay(r);
      }
      state.autoRaisedSoloMix = { tonal_mix: false, hit_punch: false, dust_mix: false };
      state.activePresetSlug = null;
    } else {
      for (const p of ["tonal_mix", "hit_punch", "dust_mix"]) {
        if (state.autoRaisedSoloMix?.[p]) {
          const r = document.querySelector(`.slider-row[data-param="${p}"]`);
          if (r) {
            setSliderModelValue(r, state.preSoloMix[p] ?? 0, false);
            updateSliderDisplay(r);
          }
          state.autoRaisedSoloMix[p] = false;
        }
      }
    }
    updateSoloMuteUi();
    updateLayerButtonStates();
    updateStageBreadcrumb();
    refreshPresetModifiedBadges();
    markGainStripStale();
    saveLocalState();
    schedulePatchSync();
    scheduleAutoPreview();
    setStatus("ok", "All layers active");
  }

  function switchHelpModalTab(tabName) {
    const isConcepts = tabName === "concepts";
    if (els.tabShortcutsBtn) {
      els.tabShortcutsBtn.classList.toggle("active", !isConcepts);
      els.tabShortcutsBtn.setAttribute("aria-selected", String(!isConcepts));
      els.tabShortcutsBtn.setAttribute("tabindex", !isConcepts ? "0" : "-1");
    }
    if (els.tabConceptsBtn) {
      els.tabConceptsBtn.classList.toggle("active", isConcepts);
      els.tabConceptsBtn.setAttribute("aria-selected", String(isConcepts));
      els.tabConceptsBtn.setAttribute("tabindex", isConcepts ? "0" : "-1");
    }
    if (els.panelShortcutsTab) els.panelShortcutsTab.hidden = isConcepts;
    if (els.panelConceptsTab) els.panelConceptsTab.hidden = !isConcepts;
  }

  function bindEvents() {
    window.addEventListener("dragover", (ev) => {
      ev.preventDefault();
      if (ev.dataTransfer) ev.dataTransfer.dropEffect = "copy";
    });
    window.addEventListener("drop", (ev) => {
      ev.preventDefault();
      const entry = ev.dataTransfer?.items?.[0]?.webkitGetAsEntry?.();
      if (entry?.isDirectory) {
        showError("Cannot load a folder — drop an audio file (.wav, .m4a, .flac, .mp3, ...) or a .json patch file.");
        return;
      }
      const file = ev.dataTransfer?.files?.[0];
      if (!file) return;
      if (file.name.toLowerCase().endsWith(".json")) {
        importJsonPatchFile(file);
      } else if (state.mode !== "chimera" || !state.host) {
        uploadSlotFile("host", file);
      } else if (state.mode === "chimera" && state.host && !state.donor) {
        uploadSlotFile("donor", file);
      } else {
        setStatus("ok", "Both Host & Donor are loaded — drop directly onto Slot A (Host) or Slot B (Donor) to replace one");
      }
    });

    for (const stepBtn of document.querySelectorAll(".bc-step[data-stage-target]")) {
      stepBtn.addEventListener("click", () => {
        const target = document.getElementById(stepBtn.dataset.stageTarget);
        if (target) {
          const reduceMotion = window.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches;
          target.scrollIntoView({ behavior: reduceMotion ? "auto" : "smooth", block: "start" });
          const heading = target.querySelector("h2");
          if (heading) {
            heading.setAttribute("tabindex", "-1");
            heading.focus({ preventScroll: true });
          }
        }
      });
    }

    els.modeSingle.addEventListener("click", () => {
      setMode("single");
      schedulePatchSync();
      scheduleAutoPreview();
    });
    els.modeChimera.addEventListener("click", () => {
      setMode("chimera");
      schedulePatchSync();
      scheduleAutoPreview();
    });
    els.enableChimeraSlotBtn.addEventListener("click", () => {
      setMode("chimera");
      schedulePatchSync();
      scheduleAutoPreview();
      (els.donorFixture || els.chimeraAlignment)?.focus();
    });
    els.enableChimeraPanelBtn.addEventListener("click", () => {
      setMode("chimera");
      schedulePatchSync();
      scheduleAutoPreview();
      els.chimeraAlignment?.focus();
    });
    if (els.chimeraSwapBtn) {
      els.chimeraSwapBtn.addEventListener("click", swapSlots);
    }

    els.extremeCheck.addEventListener("change", () => {
      pushUndoSnapshot();
      setExtremePhysics(els.extremeCheck.checked);
      refreshPresetModifiedBadges();
      markGainStripStale();
      schedulePatchSync();
      scheduleAutoPreview();
      saveLocalState();
    });

    els.loadDemoCta.addEventListener("click", loadBuiltInDemo);
    if (els.errorLoadDemoBtn) {
      els.errorLoadDemoBtn.addEventListener("click", loadBuiltInDemo);
    }
    els.dismissOnboardingBtn.addEventListener("click", () => {
      els.onboardingBanner.hidden = true;
      refreshUnloadedHostMeta();
      syncWrappedFlowArrows();
      saveLocalState();
      (els.hostFixture || els.stickyPlayBtn)?.focus();
    });

    els.errorDismissBtn.addEventListener("click", clearError);
    els.errorRetryBtn.addEventListener("click", () => {
      if (typeof state.lastFailedAction === "function") state.lastFailedAction();
    });
    if (els.cancelPreviewBtn) {
      els.cancelPreviewBtn.addEventListener("click", () => {
        if (state.previewAbort) {
          state.activePreviewReqId += 1;
          state.previewAbort.abort();
          state.previewAbort = null;
          clearInterval(state.renderElapsedTimer);
          els.renderPreviewBtn.classList.remove("is-busy-btn");
          els.renderMs.textContent = "Render: Cancelled";
          if (hasPriorRenderTelemetry()) {
            markGainStripStale();
          } else {
            updateGainStagingStrip(false);
          }
        }
        if (document.activeElement === els.cancelPreviewBtn) {
          const focusTarget =
            els.renderPreviewBtn && !els.renderPreviewBtn.disabled
              ? els.renderPreviewBtn
              : els.stickyPlayBtn;
          focusTarget?.focus();
        }
        setStatus("ok", "Render cancelled");
        els.cancelPreviewBtn.hidden = true;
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
    if (els.downloadHostSlotBtn) {
      els.downloadHostSlotBtn.addEventListener("click", () => downloadSlotWav("host"));
    }
    if (els.downloadDonorSlotBtn) {
      els.downloadDonorSlotBtn.addEventListener("click", () => downloadSlotWav("donor"));
    }

    els.playHostRawBtn.addEventListener("click", async () => {
      if (!state.host) return;
      unlockAudioContextSync();
      setAbMode("dry");
      if (!state.dryAudioBuffer && state.dryBufferPromise) {
        await state.dryBufferPromise;
      }
      if (!state.dryAudioBuffer && state.dryBufferUrl) {
        await fetchDryAudioBuffer(state.dryBufferUrl);
      }
      if (state.dryAudioBuffer) {
        await startWebAudioPlayback(0);
      } else if (!isCeilingEffectivelyBypassed() && state.dryPlayUrl) {
        syncFallbackAudioElement(state.dryPlayUrl);
        els.previewAudio.play().catch((err) => showError(`Playback failed: ${err.message}`));
      }
      setStatus("ok", "Auditioning Dry Host");
    });

    els.playDonorRawBtn.addEventListener("click", async () => {
      if (!state.donor) return;
      const ctx = unlockAudioContextSync();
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
    if (els.viewLayersBtn) {
      els.viewLayersBtn.addEventListener("click", () => setCanvasView("layers"));
    }
    if (els.viewDeltaBtn) {
      els.viewDeltaBtn.addEventListener("click", () => setCanvasView("delta"));
    }
    els.viewWaveformBtn.addEventListener("click", () => setCanvasView("waveform"));
    els.scalePeakBtn.addEventListener("click", () => setScaleMode("peak"));
    els.scaleSharedBtn.addEventListener("click", () => setScaleMode("shared"));

    els.canvas.addEventListener("mousemove", handleCanvasHover);
    els.canvas.addEventListener("mouseleave", () => {
      state.hoverIndex = null;
      els.canvasHoverReadout.textContent = defaultCanvasReadoutText();
      drawHistogram();
    });
    els.canvas.addEventListener("blur", () => {
      state.hoverIndex = null;
      els.canvasHoverReadout.textContent = defaultCanvasReadoutText();
      drawHistogram();
    });
    els.canvas.addEventListener("keydown", (ev) => {
      if (ev.key !== "ArrowLeft" && ev.key !== "ArrowRight") return;
      ev.preventDefault();
      const wfBins =
        state.waveformEnvelope && state.waveformEnvelope.length > 0
          ? state.waveformEnvelope
          : buildDryEnvelopeFromBuffer(state.dryAudioBuffer, 128);
      const count =
        state.canvasView === "waveform"
          ? wfBins.length || 128
          : Math.max(
              state.host?.profile?.band_energy_histogram?.length || 0,
              state.sculptedHistogram?.length || 0,
              48
            );
      if (count <= 0) return;
      if (state.hoverIndex === null) {
        state.hoverIndex = ev.key === "ArrowRight" ? 0 : count - 1;
      } else {
        const dir = ev.key === "ArrowRight" ? 1 : -1;
        state.hoverIndex = (state.hoverIndex + dir + count) % count;
      }
      updateReadoutForIndex(state.hoverIndex);
      drawHistogram();
    });

    els.renderPreviewBtn.addEventListener("click", async () => {
      unlockAudioContextSync();
      if (!state.host) {
        await loadBuiltInDemo();
      } else {
        await renderPreview();
      }
    });
    els.playPauseBtn.addEventListener("click", togglePlayPause);
    if (els.stickyPlayBtn) {
      els.stickyPlayBtn.addEventListener("click", togglePlayPause);
    }

    for (const btn of [
      els.abDryBtn,
      els.abWetBtn,
      els.abNullBtn,
      els.stickyAbDryBtn,
      els.stickyAbWetBtn,
      els.stickyAbNullBtn,
    ]) {
      if (!btn) continue;
      btn.addEventListener("click", () => {
        const next = btn.dataset.ab || "wet";
        setAbMode(next);
        if (next === "null" && state.abMode !== "null") return;
        const label =
          state.abMode === "dry"
            ? "Dry (Original)"
            : state.abMode === "null"
            ? "What Changed (Sculpted − Original)"
            : "Wet (Sculpted)";
        setStatus("ok", `Audition: ${label}`);
      });
    }

    if (els.playheadScrub) {
      let pointerScrubbing = false;
      const commitPlayheadSeek = (target) => {
        state.playbackOffsetSec = target;
        if (state.isPlaying && state.audioCtx) {
          startWebAudioPlayback(target);
        } else if (!els.previewAudio.paused && els.previewAudio.src) {
          els.previewAudio.currentTime = target;
        }
      };
      els.playheadScrub.addEventListener("pointerdown", () => {
        pointerScrubbing = true;
        state.isScrubbingPlayhead = true;
      });
      els.playheadScrub.addEventListener("input", () => {
        const dur = getActiveDurationSec();
        if (dur <= 0) return;
        const target = (Number(els.playheadScrub.value) / 1000) * dur;
        state.playbackOffsetSec = target;
        if (els.playheadReadout) {
          els.playheadReadout.textContent = `${formatClock(target)} / ${formatClock(dur)}`;
        }
        els.playheadScrub.setAttribute("aria-valuetext", `${formatClock(target)} of ${formatClock(dur)}`);
        if (state.canvasView === "waveform") drawHistogram();
        if (!pointerScrubbing) {
          commitPlayheadSeek(target);
        }
      });
      const finishScrub = () => {
        const wasPointer = pointerScrubbing;
        pointerScrubbing = false;
        state.isScrubbingPlayhead = false;
        const dur = getActiveDurationSec();
        if (dur <= 0) return;
        const target = (Number(els.playheadScrub.value) / 1000) * dur;
        if (wasPointer || state.playbackOffsetSec !== target) {
          commitPlayheadSeek(target);
        }
      };
      els.playheadScrub.addEventListener("change", finishScrub);
      els.playheadScrub.addEventListener("pointerup", finishScrub);
      els.playheadScrub.addEventListener("pointercancel", finishScrub);
      els.playheadScrub.addEventListener("keydown", (ev) => {
        if (ev.key === "PageUp" || ev.key === "PageDown") {
          ev.preventDefault();
          const cur = Number(els.playheadScrub.value) || 0;
          const next = Math.min(1000, Math.max(0, cur + (ev.key === "PageUp" ? 100 : -100)));
          els.playheadScrub.value = String(next);
          els.playheadScrub.dispatchEvent(new Event("input", { bubbles: true }));
          return;
        }
        if (["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End"].includes(ev.key)) {
          pointerScrubbing = false;
          state.isScrubbingPlayhead = false;
        }
      });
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
    if (els.resetAfterBounce) {
      els.resetAfterBounce.addEventListener("change", saveLocalState);
    }
    if (els.monitorHpfBtn) {
      els.monitorHpfBtn.addEventListener("click", () => {
        setMonitorHpf(!state.monitorHpf);
        setStatus("ok", `Laptop Speaker Check (110 Hz Bass Cut) ${state.monitorHpf ? "On" : "Off"}`);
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

    els.exportStemsBtn.addEventListener("click", () => exportThreeStems());
    if (els.stemBitDepth) {
      els.stemBitDepth.addEventListener("change", () => {
        state.autoPromotedStemDepth = false;
        state.stemDepthBeforeBypass = els.stemBitDepth.value || "24";
      });
    }
    if (els.exportStemsZipBtn) {
      els.exportStemsZipBtn.addEventListener("click", () => exportThreeStemsZip());
    }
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

    if (els.clipWarnCancelBtn) {
      els.clipWarnCancelBtn.addEventListener("click", () => {
        state.pendingClipExportAction = null;
        els.clipWarnDialog.close();
      });
    }
    if (els.clipWarn32fBtn) {
      els.clipWarn32fBtn.addEventListener("click", () => {
        const action = state.pendingClipExportAction || { kind: "wav", depth: 32 };
        state.pendingClipExportAction = null;
        els.clipWarnDialog.close();
        if (action.kind === "stems") {
          if (els.stemBitDepth) els.stemBitDepth.value = "32";
          exportThreeStems(true, 32);
        } else if (action.kind === "stems-zip") {
          if (els.stemBitDepth) els.stemBitDepth.value = "32";
          exportThreeStemsZip(true, 32);
        } else {
          exportWav(32, true);
        }
      });
    }
    if (els.clipWarnProceedBtn) {
      els.clipWarnProceedBtn.addEventListener("click", () => {
        const action = state.pendingClipExportAction || { kind: "wav", depth: 24 };
        state.pendingClipExportAction = null;
        els.clipWarnDialog.close();
        if (action.kind === "stems") {
          exportThreeStems(true, action.depth || 24);
        } else if (action.kind === "stems-zip") {
          exportThreeStemsZip(true, action.depth || 24);
        } else {
          exportWav(action.depth || 24, true);
        }
      });
    }

    els.mutateBtn.addEventListener("click", () => mutateParameters(null));
    if (els.lastSeedBadge) {
      els.lastSeedBadge.addEventListener("click", () => {
        if (state.lastMutateSeed === null || state.lastMutateSeed === undefined) return;
        if (els.mutateSeedInput) {
          els.mutateSeedInput.value = String(state.lastMutateSeed);
        }
        setStatus("ok", `Pinned Mutate seed ${state.lastMutateSeed}`);
      });
    }
    for (const btn of document.querySelectorAll(".chamber-mutate")) {
      btn.addEventListener("click", () => mutateParameters(btn.dataset.chamber));
    }
    if (els.lockAllBtn) {
      els.lockAllBtn.addEventListener("click", () => {
        const pins = Array.from(document.querySelectorAll(".lock-pin"));
        const allCurrentlyLocked = pins.every((b) => Boolean(state.locks[b.dataset.lockParam]));
        const nextVal = !allCurrentlyLocked;
        for (const b of pins) {
          state.locks[b.dataset.lockParam] = nextVal;
        }
        syncLockPinsUi();
        saveLocalState();
        setStatus("ok", nextVal ? "Locked all sliders for Mutate" : "Unlocked all sliders for Mutate");
      });
    }
    if (els.pitchUnitToggle) {
      els.pitchUnitToggle.addEventListener("click", togglePitchUnitFromUser);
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
      els.saveUserPresetBtn.addEventListener("click", openUserPresetDialog);
    }
    if (els.userPresetCancel) {
      els.userPresetCancel.addEventListener("click", () => els.userPresetDialog.close());
    }
    if (els.userPresetForm) {
      els.userPresetForm.addEventListener("submit", (ev) => {
        ev.preventDefault();
        const name = els.userPresetNameInput.value;
        els.userPresetDialog.close();
        commitUserPresetSave(name);
      });
    }

    els.undoBtn.addEventListener("click", undoParamEdit);
    if (els.stickyUndoBtn) {
      els.stickyUndoBtn.addEventListener("click", undoParamEdit);
    }
    els.redoBtn.addEventListener("click", redoParamEdit);
    els.snapABtn.addEventListener("click", (ev) => {
      if (ev.shiftKey) state.snapshots.A = null;
      handleSnapshot("A", els.snapABtn);
    });
    if (els.saveSnapABtn) {
      els.saveSnapABtn.addEventListener("click", () => {
        state.snapshots.A = null;
        handleSnapshot("A", els.snapABtn);
      });
    }
    els.snapBBtn.addEventListener("click", (ev) => {
      if (ev.shiftKey) state.snapshots.B = null;
      handleSnapshot("B", els.snapBBtn);
    });
    if (els.saveSnapBBtn) {
      els.saveSnapBBtn.addEventListener("click", () => {
        state.snapshots.B = null;
        handleSnapshot("B", els.snapBBtn);
      });
    }
    els.copyCliBtn.addEventListener("click", copyCliCommand);
    if (els.copyJsonPatchBtn) {
      els.copyJsonPatchBtn.addEventListener("click", copyJsonPatch);
    }
    if (els.pastePatchBtn && els.pastePatchDialog) {
      els.pastePatchBtn.addEventListener("click", () => {
        if (els.pastePatchTextarea) els.pastePatchTextarea.value = "";
        if (els.pastePatchError) {
          els.pastePatchError.hidden = true;
          els.pastePatchError.textContent = "";
        }
        els.pastePatchDialog.showModal();
        els.pastePatchTextarea?.focus();
      });
    }
    if (els.pastePatchCancelBtn && els.pastePatchDialog) {
      els.pastePatchCancelBtn.addEventListener("click", () => {
        if (els.pastePatchError) {
          els.pastePatchError.hidden = true;
          els.pastePatchError.textContent = "";
        }
        els.pastePatchDialog.close();
      });
    }
    if (els.pastePatchLoadBtn && els.pastePatchDialog) {
      els.pastePatchLoadBtn.addEventListener("click", () => {
        const txt = els.pastePatchTextarea?.value || "";
        if (importJsonPatchText(txt, "pasted JSON patch")) {
          if (els.pastePatchError) {
            els.pastePatchError.hidden = true;
            els.pastePatchError.textContent = "";
          }
          els.pastePatchDialog.close();
        }
      });
    }
    els.exportPatchBtn.addEventListener("click", exportJsonPatch);
    els.importPatchBtn.addEventListener("click", () => els.importPatchFile.click());
    els.importPatchFile.addEventListener("change", (ev) => {
      const f = ev.target.files?.[0];
      if (f) importJsonPatchFile(f);
      ev.target.value = "";
    });
    if (els.pullPatchBtn) {
      els.pullPatchBtn.addEventListener("click", () => pullServerPatch({ onlyIfNewer: false, silent: false }));
    }
    if (els.toggleCliHintsBtn) {
      els.toggleCliHintsBtn.addEventListener("click", () => {
        setShowCliHints(!state.showCliHints);
        setStatus("ok", state.showCliHints ? "CLI / JSON flags shown" : "CLI / JSON flags hidden");
      });
    }
    if (els.inlineExtremeTimeBtn) {
      els.inlineExtremeTimeBtn.addEventListener("click", () => {
        pushUndoSnapshot();
        setExtremePhysics(true);
        refreshPresetModifiedBadges();
        markGainStripStale();
        schedulePatchSync();
        scheduleAutoPreview();
        saveLocalState();
        setStatus("ok", "Extreme Physics enabled — Time Stretch unlocked up to 12.00x");
        document.getElementById("s-time_stretch")?.focus();
      });
    }
    window.addEventListener("focus", () => {
      pullServerPatch({ onlyIfNewer: true, silent: true });
    });
    els.resetIdentityBtn.addEventListener("click", () => resetAllParameters(true));

    for (const btn of document.querySelectorAll(".chamber-bypass")) {
      btn.addEventListener("click", () => {
        const ch = btn.dataset.chamber;
        pushUndoSnapshot();
        applyChamberBypassUi(ch, !state.bypassed[ch]);
        if (ch === "output") {
          syncStemDepthWithCeiling();
          updateGainStagingStrip(false);
          applyPlaybackGainMatch();
        }
        refreshPresetModifiedBadges();
        markGainStripStale();
        schedulePatchSync();
        scheduleAutoPreview();
        saveLocalState();
        setStatus("ok", `${CHAMBER_NAMES[ch] || ch} ${state.bypassed[ch] ? "Bypassed" : "Active"}`);
      });
    }
    for (const btn of document.querySelectorAll(".chamber-reset")) {
      btn.addEventListener("click", () => resetChamber(btn.dataset.chamber));
    }

    els.bypassCeiling.addEventListener("change", () => {
      pushUndoSnapshot();
      state.serverSculptWarnings = [];
      syncStemDepthWithCeiling();
      updateGatedSliderStates();
      refreshPresetModifiedBadges();
      updateStageBreadcrumb();
      saveLocalState();
      if (state.bypassed.output) {
        schedulePatchSync({ forcePatchPost: true });
        setStatus("ok", "Stage 5 is bypassed — un-bypass Stage 5 to hear ceiling changes");
        return;
      }
      markGainStripStale();
      updateGainStagingStrip(false);
      schedulePatchSync();
      scheduleAutoPreview();
    });
    if (els.subMonoFold) {
      els.subMonoFold.addEventListener("change", () => {
        pushUndoSnapshot();
        state.serverSculptWarnings = [];
        updateGatedSliderStates();
        refreshPresetModifiedBadges();
        markGainStripStale();
        updateStageBreadcrumb();
        schedulePatchSync();
        scheduleAutoPreview();
        saveLocalState();
      });
    }
    if (els.preserveTransientCrest) {
      els.preserveTransientCrest.addEventListener("change", () => {
        pushUndoSnapshot();
        state.serverSculptWarnings = [];
        updateGatedSliderStates();
        refreshPresetModifiedBadges();
        updateStageBreadcrumb();
        saveLocalState();
        if (state.bypassed.nonlinear) {
          schedulePatchSync({ forcePatchPost: true });
          setStatus("ok", "Stage 4 is bypassed — un-bypass Stage 4 to hear drum snap changes");
          return;
        }
        markGainStripStale();
        schedulePatchSync();
        scheduleAutoPreview();
      });
    }
    if (els.uncheckKeepDrumSnapBtn && els.preserveTransientCrest) {
      els.uncheckKeepDrumSnapBtn.addEventListener("click", () => {
        pushUndoSnapshot();
        state.serverSculptWarnings = [];
        els.preserveTransientCrest.checked = false;
        updateGatedSliderStates();
        refreshPresetModifiedBadges();
        updateStageBreadcrumb();
        saveLocalState();
        if (state.bypassed.nonlinear) {
          schedulePatchSync({ forcePatchPost: true });
          setStatus("ok", "Unchecked Keep Drum Snap (Stage 4 is bypassed — un-bypass Stage 4 to hear drum snap changes)");
        } else {
          markGainStripStale();
          schedulePatchSync();
          scheduleAutoPreview();
          setStatus("ok", "Unchecked Keep Drum Snap — Hits Squeeze Override active");
        }
        document.getElementById("s-hits_squeeze")?.focus();
      });
    }
    els.chimeraAlignment.addEventListener("change", () => {
      pushUndoSnapshot();
      state.serverSculptWarnings = [];
      updateGatedSliderStates();
      refreshPresetModifiedBadges();
      updateStageBreadcrumb();
      saveLocalState();
      if (state.bypassed.chimera) {
        schedulePatchSync({ forcePatchPost: true });
        setStatus("ok", "Stage 1 is bypassed — un-bypass Stage 1 to hear alignment changes");
        return;
      }
      markGainStripStale();
      schedulePatchSync();
      scheduleAutoPreview();
    });

    for (const row of sliderRows()) {
      const input = row.querySelector('input[type="range"]');
      if (!input) continue;

      let beforeDrag = null;
      let downX = 0;
      let downTime = 0;
      let inputCount = 0;
      let wasDragged = false;
      row._clearPendingRangeDrag = () => {
        beforeDrag = null;
        wasDragged = false;
        inputCount = 0;
      };
      input.addEventListener("pointerdown", (ev) => {
        if (!ev.shiftKey && !ev.altKey) {
          const now = Date.now();
          downX = ev.clientX ?? 0;
          downTime = now;
          inputCount = 0;
          wasDragged = false;
          if (state.lastTrackUndoParam !== row.dataset.param || now - state.lastTrackUndoTime > 500) {
            state.gestureUndoBaseLen = state.undoStack.length;
            state.gestureStartSnap = JSON.stringify(collectRawState());
            state.lastTrackUndoParam = row.dataset.param;
          }
          state.lastTrackUndoTime = now;
          beforeDrag = JSON.stringify(collectRawState());
        }
      });
      input.addEventListener("pointermove", (ev) => {
        if (beforeDrag !== null && Math.abs((ev.clientX ?? downX) - downX) >= 3) {
          wasDragged = true;
        }
      });
      input.addEventListener("change", () => {
        if (beforeDrag) {
          const after = JSON.stringify(collectRawState());
          if (beforeDrag !== after) {
            pushUndoSnapshot(beforeDrag);
            if (wasDragged || Date.now() - downTime >= 250) {
              state.gestureStartSnap = null;
              state.lastTrackUndoTime = 0;
            } else {
              state.lastTrackUndoTime = Date.now();
              state.lastTrackUndoParam = row.dataset.param;
            }
          }
        }
        beforeDrag = null;
        wasDragged = false;
        inputCount = 0;
      });

      input.addEventListener("input", () => {
        if (beforeDrag !== null && ++inputCount > 1) {
          wasDragged = true;
        }
        const param = row.dataset.param;
        delete row.dataset.exactModelVal;
        input.step = CURVED_PARAMS[param]
          ? String(CURVED_PARAMS[param].uiStep || 0.001)
          : row.dataset.modelStep || input.dataset.baseStep || "0.01";
        if (isOptionalRow(row)) {
          row.dataset.overrideActive = "true";
        }
        syncSliderChange(row, { triggerRender: true, persist: true, editingInDry: true });
      });
    }

    els.shortcutsBtn.addEventListener("click", () => {
      switchHelpModalTab("concepts");
      els.shortcutsModal.showModal();
      els.tabConceptsBtn?.focus();
    });
    els.closeShortcutsBtn.addEventListener("click", () => els.shortcutsModal.close());
    if (els.tabShortcutsBtn) {
      els.tabShortcutsBtn.addEventListener("click", () => switchHelpModalTab("shortcuts"));
    }
    if (els.tabConceptsBtn) {
      els.tabConceptsBtn.addEventListener("click", () => switchHelpModalTab("concepts"));
    }
    const modalTabList = els.shortcutsModal?.querySelector('[role="tablist"]');
    if (modalTabList) {
      modalTabList.addEventListener("keydown", (ev) => {
        if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(ev.key)) return;
        ev.preventDefault();
        const tabs = [els.tabConceptsBtn, els.tabShortcutsBtn].filter(Boolean);
        if (tabs.length === 0) return;
        const curIdx = tabs.indexOf(document.activeElement);
        let nextIdx = curIdx >= 0 ? curIdx : 0;
        if (ev.key === "ArrowRight") nextIdx = (nextIdx + 1) % tabs.length;
        else if (ev.key === "ArrowLeft") nextIdx = (nextIdx - 1 + tabs.length) % tabs.length;
        else if (ev.key === "Home") nextIdx = 0;
        else if (ev.key === "End") nextIdx = tabs.length - 1;
        const nextTab = tabs[nextIdx];
        switchHelpModalTab(nextTab === els.tabConceptsBtn ? "concepts" : "shortcuts");
        nextTab.focus();
      });
    }

    document.addEventListener("keydown", (ev) => {
      if (els.shortcutsModal.open) {
        if (ev.key === "?") {
          ev.preventDefault();
          els.shortcutsModal.close();
        }
        return;
      }
      if (els.userPresetDialog?.open || els.clipWarnDialog?.open || els.pastePatchDialog?.open) {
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
        flushKbUndo();
        if (ev.shiftKey) redoParamEdit();
        else undoParamEdit();
        return;
      }

      if (ev.metaKey || ev.ctrlKey || ev.altKey) return;

      if (ev.key === " ") {
        const isInteractiveControl =
          active &&
          (tag === "BUTTON" ||
            tag === "A" ||
            tag === "SELECT" ||
            tag === "TEXTAREA" ||
            tag === "AUDIO" ||
            tag === "SUMMARY" ||
            (tag === "INPUT" && active.type !== "range"));
        if (isInteractiveControl) return;
        ev.preventDefault();
        togglePlayPause();
        return;
      }

      if (tag === "INPUT" && active.type !== "range" && active.type !== "checkbox" && active.type !== "file" && active.type !== "radio") return;

      if (!ev.shiftKey && (ev.key === "a" || ev.key === "A")) {
        if (state.host) {
          setAbMode("dry");
          setStatus("ok", "Audition: Dry (Original)");
        }
      } else if (!ev.shiftKey && (ev.key === "b" || ev.key === "B")) {
        if (state.host && (state.wetAudioBuffer || state.previewBlobUrl)) {
          setAbMode("wet");
          setStatus("ok", "Audition: Wet (Sculpted)");
        }
      } else if (!ev.shiftKey && (ev.key === "n" || ev.key === "N")) {
        if (
          state.host &&
          (state.wetAudioBuffer || state.previewBlobUrl) &&
          !isNullAuditionStretchMismatched()
        ) {
          setAbMode("null");
          setStatus("ok", "Audition: What Changed (Sculpted − Original)");
        }
      } else if (ev.shiftKey && (ev.key === "b" || ev.key === "B")) {
        ev.preventDefault();
        flushKbUndo();
        if (!state.slotMutationBusy && !els.bounceHostBtn.disabled) bounceToSlot("host");
      } else if (ev.shiftKey && (ev.key === "d" || ev.key === "D")) {
        ev.preventDefault();
        flushKbUndo();
        if (!state.slotMutationBusy && !els.bounceDonorBtn.disabled) bounceToSlot("donor");
      } else if (ev.shiftKey && (ev.key === "u" || ev.key === "U")) {
        ev.preventDefault();
        flushKbUndo();
        if (!state.slotMutationBusy && !els.undoBounceBtn.disabled) undoBounce();
      } else if (ev.shiftKey && (ev.key === "s" || ev.key === "S")) {
        ev.preventDefault();
        flushKbUndo();
        if (!state.slotMutationBusy && !els.swapSlotsBtn.disabled) swapSlots();
      } else if (!ev.shiftKey && (ev.key === "l" || ev.key === "L")) {
        els.loopToggle.checked = !els.loopToggle.checked;
        els.previewAudio.loop = els.loopToggle.checked;
        if (state.wetSource) state.wetSource.loop = els.loopToggle.checked;
        if (state.drySource) state.drySource.loop = els.loopToggle.checked;
        if (state.rawSource) state.rawSource.loop = els.loopToggle.checked;
        saveLocalState();
        setStatus("ok", `Loop ${els.loopToggle.checked ? "On" : "Off"}`);
      } else if (!ev.shiftKey && ev.key === "1") {
        flushKbUndo();
        toggleSolo("tonal");
      } else if (!ev.shiftKey && ev.key === "2") {
        flushKbUndo();
        toggleSolo("transients");
      } else if (!ev.shiftKey && ev.key === "3") {
        flushKbUndo();
        toggleSolo("dust");
      } else if (ev.shiftKey && (ev.code === "Digit1" || ev.key === "1" || ev.key === "!")) {
        ev.preventDefault();
        flushKbUndo();
        toggleMute("tonal");
      } else if (ev.shiftKey && (ev.code === "Digit2" || ev.key === "2" || ev.key === "@")) {
        ev.preventDefault();
        flushKbUndo();
        toggleMute("transients");
      } else if (ev.shiftKey && (ev.code === "Digit3" || ev.key === "3" || ev.key === "#")) {
        ev.preventDefault();
        flushKbUndo();
        toggleMute("dust");
      } else if (ev.shiftKey && (ev.key === "m" || ev.key === "M")) {
        ev.preventDefault();
        flushKbUndo();
        mutateParameters(null);
      } else if (ev.shiftKey && (ev.key === "r" || ev.key === "R")) {
        ev.preventDefault();
        flushKbUndo();
        resetAllParameters(true);
      } else if (ev.key === "?") {
        ev.preventDefault();
        switchHelpModalTab("concepts");
        els.shortcutsModal.showModal();
        els.tabConceptsBtn?.focus();
      }
    });

    window.addEventListener("resize", () => {
      drawHistogram();
      syncWrappedFlowArrows();
    });
  }

  async function fetchInitialSlots() {
    try {
      const res = await fetch("/api/slots");
      if (!res.ok) return null;
      return await res.json();
    } catch {
      return null;
    }
  }

  async function loadInitialData() {
    clearError();
    setStatus("busy", "Loading presets & fixtures...");
    try {
      const [, , slotsData] = await Promise.all([
        loadPresets(),
        loadFixtures(),
        fetchInitialSlots(),
      ]);
      restoreLocalState();
      await pullServerPatch({ onlyIfNewer: true, silent: true });
      const loadedSlots = Array.isArray(slotsData?.slots) ? slotsData.slots : [];
      const hostSlot = loadedSlots.find((s) => s.id === "host");
      const donorSlot = loadedSlots.find((s) => s.id === "donor");
      if (slotsData && Array.isArray(slotsData.slots)) {
        const hasServerUndo = (s) =>
          Boolean(s && (typeof s.undo_depth === "number" ? s.undo_depth > 0 : s.can_undo === true));
        let prunedStaleBounce = false;
        for (const [slot, slotObj] of [
          ["host", hostSlot],
          ["donor", donorSlot],
        ]) {
          if (!hasServerUndo(slotObj)) {
            if (state.bounceUndoHistory[slot].length > 0) {
              state.bounceUndoHistory[slot] = new Array();
              prunedStaleBounce = true;
            }
          } else if (typeof slotObj.undo_depth === "number" && slotObj.undo_depth > 0) {
            if (state.bounceUndoHistory[slot].length > slotObj.undo_depth) {
              state.bounceUndoHistory[slot] = state.bounceUndoHistory[slot].slice(-slotObj.undo_depth);
              prunedStaleBounce = true;
            }
          }
        }
        const maxDepthFor = (slotObj) => {
          if (!hasServerUndo(slotObj)) return 0;
          if (typeof slotObj.undo_depth === "number" && slotObj.undo_depth > 0) return slotObj.undo_depth;
          return Infinity;
        };
        const hostMax = maxDepthFor(hostSlot);
        const donorMax = maxDepthFor(donorSlot);
        const keptReversed = new Array();
        let hostCount = 0;
        let donorCount = 0;
        for (let i = state.bounceOrderStack.length - 1; i >= 0; i--) {
          const s = state.bounceOrderStack[i];
          if (s === "host" && hostCount < hostMax) {
            hostCount += 1;
            keptReversed.push(s);
          } else if (s === "donor" && donorCount < donorMax) {
            donorCount += 1;
            keptReversed.push(s);
          } else {
            prunedStaleBounce = true;
          }
        }
        const nextOrderStack = Array.from(keptReversed.reverse());
        if (nextOrderStack.length !== state.bounceOrderStack.length) {
          state.bounceOrderStack = nextOrderStack;
          prunedStaleBounce = true;
        }
        if (prunedStaleBounce) {
          saveLocalState();
        }
      }
      if (hostSlot) updateSlotUi("host", hostSlot);
      if (donorSlot) {
        updateSlotUi("donor", donorSlot);
        let savedMode = null;
        try {
          const rawSaved = localStorage.getItem(STORAGE_KEY);
          savedMode = rawSaved ? JSON.parse(rawSaved)?.mode : null;
        } catch {
          // Ignore malformed stored mode.
        }
        if (state.mode !== "chimera" && savedMode !== "single") {
          setMode("chimera");
        }
      }
      updateAllSliderDisplays();
      updateLayerButtonStates();
      refreshPresetModifiedBadges();
      syncWrappedFlowArrows();
      clearError();
      setStatus("ok", "Ready");
      if (els.autoPreview.checked && state.host && (state.mode === "single" || state.donor)) {
        renderPreview();
      }
    } catch (err) {
      showError(`Init failed: ${err.message}`, loadInitialData);
    }
  }

  async function init() {
    const webAudioOk = hasAudioContextSupport();
    if (els.previewAudio) {
      els.previewAudio.hidden = webAudioOk;
    }
    if (els.playheadWrap) {
      els.playheadWrap.hidden = !webAudioOk;
    }
    enhanceSliders();
    setPitchUnit(state.pitchUnit, false);
    setMonitorHpf(state.monitorHpf, false);
    setScaleMode(state.scaleMode, false);
    setShowCliHints(false, false);
    if (els.inlineExtremeTimeBtn) {
      els.inlineExtremeTimeBtn.hidden = state.extremePhysics;
    }
    syncLockPinsUi();
    setMode("single", { persist: false });
    bindEvents();
    refreshUnloadedHostMeta();
    updateAllSliderDisplays();
    syncWrappedFlowArrows();
    updateActionButtonsState();
    updateGainStagingStrip(false);
    updatePlayheadUi();
    loadUserPresets();
    drawHistogram();
    await loadInitialData();
  }

  init();
})();
