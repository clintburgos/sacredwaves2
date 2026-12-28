(() => {
  "use strict";

  const state = {
    mode: "single",
    extremePhysics: false,
    host: null,
    donor: null,
    presets: [],
    defaults: null,
    ranges: null,
    activePresetSlug: null,
    previewBlobUrl: null,
    previewTimer: null,
    previewAbort: null,
  };

  const els = {
    modeSingle: document.getElementById("mode-single"),
    modeChimera: document.getElementById("mode-chimera"),
    extremeCheck: document.getElementById("extreme-physics"),
    extremeLabel: document.querySelector(".extreme-toggle"),
    statusDot: document.getElementById("status-dot"),
    statusText: document.getElementById("status-text"),

    hostFixture: document.getElementById("host-fixture"),
    hostMaxSec: document.getElementById("host-max-sec"),
    hostLoadBtn: document.getElementById("host-load-btn"),
    hostFile: document.getElementById("host-file"),
    hostQuickCorners: document.getElementById("host-quick-corners"),
    hostMeta: document.getElementById("host-meta"),
    hostBadge: document.getElementById("host-badge"),

    donorFixture: document.getElementById("donor-fixture"),
    donorMaxSec: document.getElementById("donor-max-sec"),
    donorLoadBtn: document.getElementById("donor-load-btn"),
    donorFile: document.getElementById("donor-file"),
    donorQuickCorners: document.getElementById("donor-quick-corners"),
    donorMeta: document.getElementById("donor-meta"),
    donorBadge: document.getElementById("donor-badge"),

    canvas: document.getElementById("erb-canvas"),
    mTonal: document.getElementById("m-tonal"),
    mDust: document.getElementById("m-dust"),
    mTransient: document.getElementById("m-transient"),
    mCentroid: document.getElementById("m-centroid"),
    mSpread: document.getElementById("m-spread"),
    mDrift: document.getElementById("m-drift"),
    mRoughness: document.getElementById("m-roughness"),
    mSub: document.getElementById("m-sub"),

    renderPreviewBtn: document.getElementById("render-preview-btn"),
    autoPreview: document.getElementById("auto-preview"),
    renderMs: document.getElementById("render-ms"),
    previewAudio: document.getElementById("preview-audio"),
    exportFilename: document.getElementById("export-filename"),
    export24Btn: document.getElementById("export-24-btn"),
    export32Btn: document.getElementById("export-32-btn"),
    exportStatus: document.getElementById("export-status"),
    presetButtons: document.getElementById("preset-buttons"),
    resetIdentityBtn: document.getElementById("reset-identity-btn"),

    chimeraPanel: document.getElementById("chimera-panel"),
    chimeraStatePill: document.getElementById("chimera-state-pill"),
    chimeraAlignment: document.getElementById("chimera-alignment"),
  };

  function setStatus(kind, text) {
    els.statusDot.className = "dot" + (kind === "busy" ? " busy" : kind === "err" ? " err" : "");
    els.statusText.textContent = text;
  }

  function sliderRows() {
    return Array.from(document.querySelectorAll(".slider-row"));
  }

  function formatValue(param, val) {
    if (param === "sub_clean_cutoff_hz") {
      return Number(val).toFixed(1);
    }
    return Number(val).toFixed(2);
  }

  function updateSliderDisplay(row) {
    const param = row.dataset.param;
    const input = row.querySelector('input[type="range"]');
    const readout = row.querySelector(".s-val");
    if (input && readout) {
      readout.textContent = formatValue(param, input.value);
    }
  }

  function applySliderRanges(extreme) {
    if (!state.ranges) return;
    const specMap = extreme ? state.ranges.extreme : state.ranges.normal;
    if (!specMap) return;

    for (const row of sliderRows()) {
      const param = row.dataset.param;
      const spec = specMap[param];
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
    els.modeSingle.classList.toggle("active", state.mode === "single");
    els.modeChimera.classList.toggle("active", state.mode === "chimera");
    els.chimeraPanel.classList.toggle("is-active", state.mode === "chimera");
    els.chimeraPanel.classList.toggle("is-inactive", state.mode !== "chimera");
    els.chimeraStatePill.textContent =
      state.mode === "chimera" ? "Active (Host + Donor)" : "Standby (Single Mode)";
    drawHistogram();
  }

  function applySculptParams(params) {
    if (!params) return;
    setExtremePhysics(Boolean(params.extreme_physics));

    for (const row of sliderRows()) {
      const group = row.dataset.group;
      const param = row.dataset.param;
      if (group === "chimera") continue;
      const source = params[group];
      if (!source || typeof source[param] !== "number") continue;
      const input = row.querySelector('input[type="range"]');
      if (!input) continue;
      input.value = String(source[param]);
      updateSliderDisplay(row);
    }
  }

  function resetChimeraDefaults() {
    els.chimeraAlignment.value = "loop";
    for (const row of sliderRows()) {
      if (row.dataset.group !== "chimera") continue;
      const input = row.querySelector('input[type="range"]');
      if (!input) continue;
      input.value = row.dataset.default || "0";
      updateSliderDisplay(row);
    }
  }

  function collectPayload(extra = {}) {
    const params = {
      extreme_physics: state.extremePhysics,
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
      } else if (params[group]) {
        params[group][param] = val;
      }
    }

    return Object.assign(
      {
        mode: state.mode,
        host_id: state.host ? state.host.id : "host",
        donor_id: state.donor ? state.donor.id : "donor",
        params,
        chimera,
      },
      extra
    );
  }

  function renderTelemetry(slotData) {
    if (!slotData || !slotData.profile) return;
    const p = slotData.profile;
    els.mTonal.textContent = `${(p.tonal_energy_ratio * 100).toFixed(1)}%`;
    els.mDust.textContent = `${(p.dust_energy_ratio * 100).toFixed(1)}%`;
    els.mTransient.textContent = `${p.transient_density_hz.toFixed(2)} Hz`;
    els.mCentroid.textContent = `${p.mean_erb_centroid.toFixed(2)} ERB`;
    els.mSpread.textContent = `${p.spectral_spread_erb.toFixed(2)} ERB`;
    els.mDrift.textContent = p.drift_volatility.toFixed(4);
    els.mRoughness.textContent = p.roughness_index.toFixed(4);
    els.mSub.textContent = `${(p.sub_bass_ratio * 100).toFixed(1)}%`;
  }

  function drawHistogram() {
    const canvas = els.canvas;
    const ctx = canvas.getContext("2d");
    const dpr = window.devicePixelRatio || 1;
    const cssWidth = canvas.clientWidth || 840;
    const cssHeight = canvas.clientHeight || 185;
    if (canvas.width !== Math.round(cssWidth * dpr) || canvas.height !== Math.round(cssHeight * dpr)) {
      canvas.width = Math.round(cssWidth * dpr);
      canvas.height = Math.round(cssHeight * dpr);
    }

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.clearRect(0, 0, cssWidth, cssHeight);

    const padL = 12;
    const padR = 12;
    const padT = 14;
    const padB = 24;
    const w = cssWidth - padL - padR;
    const h = cssHeight - padT - padB;

    // Background grid
    ctx.strokeStyle = "#1c2536";
    ctx.lineWidth = 1;
    for (let i = 0; i <= 4; i++) {
      const y = padT + (h * i) / 4;
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + w, y);
      ctx.stroke();
    }

    // <100 Hz Sub-lock zone (~first 4 of 48 ERB bands from 20 Hz..22 kHz)
    const subWidth = (4 / 48) * w;
    ctx.fillStyle = "rgba(16, 185, 129, 0.08)";
    ctx.fillRect(padL, padT, subWidth, h);
    ctx.strokeStyle = "rgba(16, 185, 129, 0.4)";
    ctx.beginPath();
    ctx.moveTo(padL + subWidth, padT);
    ctx.lineTo(padL + subWidth, padT + h);
    ctx.stroke();

    const hostHist = state.host?.profile?.band_energy_histogram || [];
    const donorHist = state.donor?.profile?.band_energy_histogram || [];
    const numBands = Math.max(hostHist.length, donorHist.length, 48);

    const maxHost = hostHist.reduce((m, v) => Math.max(m, v), 1e-6);
    const maxDonor = donorHist.reduce((m, v) => Math.max(m, v), 1e-6);

    if (hostHist.length > 0) {
      const step = w / numBands;
      const barW = Math.max(2, step - 2);
      const grad = ctx.createLinearGradient(0, padT, 0, padT + h);
      grad.addColorStop(0, "#38bdf8");
      grad.addColorStop(1, "#0369a1");
      ctx.fillStyle = grad;

      for (let i = 0; i < hostHist.length; i++) {
        const norm = Math.max(0, Math.min(1, hostHist[i] / maxHost));
        const bh = norm * h;
        const x = padL + i * step + 1;
        const y = padT + h - bh;
        ctx.fillRect(x, y, barW, bh);
      }
    }

    if (donorHist.length > 0 && (state.mode === "chimera" || hostHist.length === 0)) {
      const step = w / numBands;
      ctx.strokeStyle = "#f59e0b";
      ctx.lineWidth = 2;
      ctx.beginPath();
      for (let i = 0; i < donorHist.length; i++) {
        const norm = Math.max(0, Math.min(1, donorHist[i] / maxDonor));
        const x = padL + i * step + step * 0.5;
        const y = padT + h - norm * h;
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();
    }

    if (hostHist.length === 0 && donorHist.length === 0) {
      ctx.fillStyle = "#64748b";
      ctx.font = "12px ui-monospace, monospace";
      ctx.textAlign = "center";
      ctx.fillText("Load Host or Donor audio to inspect the 48-band ERB energy profile", cssWidth / 2, padT + h / 2);
    }

    // ERB Frequency axis labels
    const ticks = [
      { band: 0, label: "20Hz" },
      { band: 4, label: "100Hz" },
      { band: 13, label: "400Hz" },
      { band: 22, label: "1.2kHz" },
      { band: 33, label: "4.0kHz" },
      { band: 45, label: "14kHz" },
    ];
    ctx.fillStyle = "#8b98ad";
    ctx.font = "10px ui-monospace, monospace";
    ctx.textAlign = "center";
    for (const t of ticks) {
      const x = padL + ((t.band + 0.5) / numBands) * w;
      ctx.fillText(t.label, Math.min(cssWidth - 18, Math.max(18, x)), cssHeight - 7);
    }

    ctx.restore();
  }

  function updateSlotUi(slot, data) {
    state[slot] = data;
    const badge = slot === "host" ? els.hostBadge : els.donorBadge;
    const meta = slot === "host" ? els.hostMeta : els.donorMeta;

    badge.textContent = `${data.duration_sec.toFixed(2)}s · ${data.sample_rate}Hz · ${data.channels}ch`;
    badge.classList.add("loaded");
    meta.textContent = `${data.path} — ${data.tonal_tracks} tonal tracks, ${data.transient_events} transients`;

    if (slot === "host" || !state.host) {
      renderTelemetry(data);
    }
    drawHistogram();
  }

  async function analyzeFixture(slot, pathOverride = null, recMaxSec = null) {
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
      setStatus("err", err.message);
    }
  }

  async function uploadSlotFile(slot, file) {
    if (!file) return;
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
      setStatus("err", err.message);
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
      setStatus("err", "Load Host audio first");
      return;
    }
    if (state.mode === "chimera" && !state.donor) {
      setStatus("err", "Load Donor audio for Chimera mode");
      return;
    }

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
      if (!res.ok) {
        const errJson = await res.json().catch(() => ({}));
        throw new Error(errJson.error || `HTTP ${res.status}`);
      }

      const ms = res.headers.get("X-Render-Ms") || "--";
      const wavBlob = await res.blob();
      if (state.previewBlobUrl) {
        URL.revokeObjectURL(state.previewBlobUrl);
      }
      state.previewBlobUrl = URL.createObjectURL(wavBlob);
      els.previewAudio.src = state.previewBlobUrl;
      els.renderMs.textContent = `Render: ${ms} ms`;
      setStatus("ok", "Preview ready");
    } catch (err) {
      if (err.name === "AbortError") return;
      setStatus("err", err.message);
    }
  }

  async function exportWav(bitDepth) {
    if (!state.host) {
      setStatus("err", "Load Host audio first");
      return;
    }
    if (state.mode === "chimera" && !state.donor) {
      setStatus("err", "Load Donor audio for Chimera mode");
      return;
    }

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

      els.exportStatus.textContent = `Exported (${json.bit_depth}-bit, ${(json.bytes / 1024).toFixed(1)} KB): ${json.exported_path}`;
      setStatus("ok", `Exported ${json.filename}`);
      await loadFixtures();
    } catch (err) {
      setStatus("err", err.message);
    }
  }

  async function loadPresets() {
    const res = await fetch("/api/presets");
    const data = await res.json();
    state.presets = data.presets || [];
    state.defaults = data.defaults || null;
    state.ranges = data.ranges || null;

    applySliderRanges(state.extremePhysics);

    els.presetButtons.innerHTML = "";
    for (const preset of state.presets) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "preset-btn";
      btn.textContent = preset.name;
      btn.title = preset.description;
      btn.dataset.slug = preset.slug;
      btn.addEventListener("click", () => {
        state.activePresetSlug = preset.slug;
        for (const b of els.presetButtons.querySelectorAll(".preset-btn")) {
          b.classList.toggle("active", b.dataset.slug === preset.slug);
        }
        applySculptParams(preset.params);
        scheduleAutoPreview();
      });
      els.presetButtons.appendChild(btn);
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

      const optGroupFix = document.createElement("optgroup");
      optGroupFix.label = "4-Corner Torture Suite";
      for (const f of fixtures) {
        const opt = document.createElement("option");
        opt.value = f.path;
        opt.textContent = f.exists ? f.label : `${f.label} [missing]`;
        opt.disabled = !f.exists;
        optGroupFix.appendChild(opt);

        const chip = document.createElement("button");
        chip.type = "button";
        chip.className = "corner-chip";
        chip.textContent = f.slug.replace("corner", "C").replace("_", " · ");
        chip.title = f.path;
        chip.disabled = !f.exists;
        chip.addEventListener("click", () => {
          selectEl.value = f.path;
          analyzeFixture(slot, f.path, f.recommended_max_seconds);
        });
        quickEl.appendChild(chip);
      }
      selectEl.appendChild(optGroupFix);

      if (exportsList.length > 0) {
        const optGroupExp = document.createElement("optgroup");
        optGroupExp.label = "Exports Directory";
        for (const ex of exportsList) {
          const opt = document.createElement("option");
          opt.value = ex.path;
          opt.textContent = `${ex.name} (${(ex.bytes / 1024).toFixed(0)} KB)`;
          optGroupExp.appendChild(opt);
        }
        selectEl.appendChild(optGroupExp);
      }

      if (prevVal) {
        selectEl.value = prevVal;
      } else {
        const firstValid = fixtures.find((f) => f.exists);
        if (firstValid) selectEl.value = firstValid.path;
      }
    };

    populateSelect(els.hostFixture, els.hostQuickCorners, "host");
    populateSelect(els.donorFixture, els.donorQuickCorners, "donor");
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

    els.extremeCheck.addEventListener("change", () => {
      setExtremePhysics(els.extremeCheck.checked);
      scheduleAutoPreview();
    });

    els.hostLoadBtn.addEventListener("click", () => analyzeFixture("host"));
    els.donorLoadBtn.addEventListener("click", () => analyzeFixture("donor"));

    els.hostFile.addEventListener("change", (e) => {
      const f = e.target.files && e.target.files[0];
      if (f) uploadSlotFile("host", f);
    });
    els.donorFile.addEventListener("change", (e) => {
      const f = e.target.files && e.target.files[0];
      if (f) uploadSlotFile("donor", f);
    });

    els.renderPreviewBtn.addEventListener("click", renderPreview);
    els.export24Btn.addEventListener("click", () => exportWav(24));
    els.export32Btn.addEventListener("click", () => exportWav(32));

    els.resetIdentityBtn.addEventListener("click", () => {
      state.activePresetSlug = null;
      for (const b of els.presetButtons.querySelectorAll(".preset-btn")) {
        b.classList.remove("active");
      }
      if (state.defaults) {
        applySculptParams(state.defaults);
      }
      resetChimeraDefaults();
      scheduleAutoPreview();
    });

    els.chimeraAlignment.addEventListener("change", scheduleAutoPreview);

    for (const row of sliderRows()) {
      const input = row.querySelector('input[type="range"]');
      if (!input) continue;

      updateSliderDisplay(row);

      input.addEventListener("input", () => {
        updateSliderDisplay(row);
        scheduleAutoPreview();
      });

      row.addEventListener("dblclick", () => {
        input.value = row.dataset.default || "0";
        updateSliderDisplay(row);
        scheduleAutoPreview();
      });
    }

    window.addEventListener("resize", drawHistogram);
  }

  async function init() {
    setMode("single");
    bindEvents();
    drawHistogram();
    try {
      await Promise.all([loadPresets(), loadFixtures()]);
      setStatus("ok", "Ready");
    } catch (err) {
      setStatus("err", `Init failed: ${err.message}`);
    }
  }

  init();
})();
