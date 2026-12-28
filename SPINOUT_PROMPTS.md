# Spinout Project Startup Prompts

As decided during the `sacredwaves2` design interview, these two sibling ambitions are kept cleanly separated from `sacredwaves2` so each system has a single-sentence responsibility. Paste either prompt below into a fresh project directory and conversation whenever you are ready to launch it.

---

## 1. Spinout Project A: `Oculta` / `Project Anomalous` (Outlier-Sound Harvester & Concatenative Collager)

**Recommended workspace directory:** `~/Documents/Code/project-anomalous` (or `~/Documents/Code/oculta`)

```text
I want to build Project Anomalous (evolving my earlier Oculta specs in ~/Documents/Code/oculta and feature-clustering prototype in ~/extract_features.ipynb).

Core premise ("TLDR"): Existing generative AI music scrapes the web and regresses to statistical averages, which is terminally boring. This project discovers, indexes, and collages acoustic OUTLIERS—the weirdest, most texturally alive micro-moments hidden inside real Creative Commons / public-domain recordings (Internet Archive, Freesound, and my own local sample folders)—so I can assemble them into genuinely new musical creations and export stems straight into Ableton Simpler.

Context already established from my prior repos & notes:
- Inspect ~/Documents/Code/oculta (7 architecture docs + docs/mvp1/MVP1.md) and ~/extract_features.ipynb (spectral centroid, ZCR, spectral flatness clustering) first.
- Keep sacredwaves2 (deep single-sound inner-ear resynthesis) and live <20 ms voice transduction OUT of scope here—this system's one-sentence job is harvesting audio, scoring/indexing high-surprise acoustic micro-segments, and letting me audition and collage them by perceptual novelty and timbral trajectory.
- Follow my engineering rules strictly: minimal tech layer ("the best technological solution is no technology at all"), tiny single-sentence isolated modules, zero-fluff documentation, and no black-box generative waveform slop.

Start with a concise /grill-me interview (one plain-English question at a time, summarizing real expert disagreements on each tradeoff) to lock down:
1. What mathematically defines an "anomalous / non-average" sound segment vs. corrupted static/glitches (e.g., density-outlier scoring in perceptual feature space, micro-temporal surprise/entropy, unusual harmonic-to-noise transitions).
2. Segment granularity (beat/transient-sliced micro-events vs. 1-5s textural phrases) and source scope (local sample libraries first vs. Internet Archive CC crawler).
3. How the concatenative collage engine sequences or layers outliers into musical phrases without turning into random radio static, and the fastest export loop into Ableton Simpler.
```

---

## 2. Spinout Project B: Sub-20 ms Live Voice & Beatbox Transducer

**Recommended workspace directory:** `~/Documents/Code/voice-transducer`

```text
I want to build a dedicated, ultra-low-latency (<10–20 ms round-trip) Live Voice & Beatbox Musical Transducer.

Core premise: When I hum, sing, or beatbox, my voice already carries the immediate oscillating emotion, micro-timing, breath dynamics, and physical energy of a human performance—something mouse-drawn MIDI and text-prompted AI completely lack. I want a causal, real-time performance instrument that listens to my live dry microphone stream and translates my vocal/beatbox energy instantaneously into rich, expressive synthesized or physically modeled sounds (and/or live conversational musical give-and-take where I can hum/beatbox an idea and trade the wheel without breaking flow).

Context already established from my prior notes:
- This project is intentionally separated from sacredwaves2 (my offline 1–2s lookahead inner-ear .wav sculpting workbench) and from Project Anomalous/Oculta (my offline outlier-sound harvester) because <10–20 ms causal physics forbids non-causal full-clip lookahead transforms.
- Remember that even one full cycle of a 50 Hz bass wave takes 20 ms, so causal pitch, onset, breath/noisiness, and vowel-formant tracking must be architected specifically around sub-20 ms physical limits.
- Follow my engineering rules strictly: minimal tech layer, simple isolated modules describable in one sentence, crisp zero-fluff documentation, and fast real-ear testing on my actual mic.

Start with a concise /grill-me interview (one plain-English question at a time, summarizing real expert disagreements on each tradeoff) to lock down:
1. Primary interaction mode for v0: continuous zero-latency "vocal puppeteering" (my voice's instantaneous pitch, transient snaps, loudness, and vowel shapes continuously drive a physical/synth engine like an acoustic extension of my body) vs. turn-based conversational jam partner ("hum/beatbox a bar -> system answers/layers on the next bar").
2. How beatbox percussive consonants (kick/snare/hat plosives & fricatives) vs. hummed/sung tonal pitches are routed and rendered under a strict <15 ms audio callback budget.
3. Sound-generation backend (deterministic causal physical/modal/subtractive DSP vs. lightweight causal neural/DDSP feature extraction, keeping zero generic AI-average slop) and studio routing into Ableton / headphones.
```
