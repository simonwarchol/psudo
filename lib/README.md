# psudo

WASM palette optimization for multi-channel microscopy imaging (C3 color-name distances, perceptual separation, optional spatial overlap).

Paper: [psudo: Exploring Multi-Channel Biomedical Image Data with Spatially and Perceptually Optimized Pseudocoloring](https://www.biorxiv.org/content/10.1101/2024.04.11.589087v1)

## Installation

```bash
npm install psudo
```

Requires a bundler that supports WebAssembly (Vite recommended).

### Vite

```bash
npm install vite-plugin-wasm vite-plugin-top-level-await
```

```javascript
// vite.config.js
import wasm from "vite-plugin-wasm";
import topLevelAwait from "vite-plugin-top-level-await";

export default {
  plugins: [wasm(), topLevelAwait()],
  worker: {
    plugins: () => [wasm(), topLevelAwait()],
  },
};
```

## Import (Web Worker by default)

All exports are **async**. `optimize()` uses an adaptive **pool of module workers** (up to 6) so NM multistarts—and the 6ch rescue pass—run in parallel off the main thread. Other calls use one worker from the pool. Call `setWorkerPoolSize(n)` before `warmup()` to override the adaptive size.

```javascript
import * as psudo from "psudo";

// optional: preload WASM before the user clicks Optimize
await psudo.warmup();

const optimized = await psudo.optimize(/* ... */);
```

TypeScript types: `index.d.ts`. For **synchronous** WASM on the main thread (tests, debugging):

```javascript
import * as psudo from "psudo/sync";
const optimized = psudo.optimize(/* ... */);
```

Named imports:

```javascript
import { optimize, calculate_palette_loss, channel_gmm, ln, warmup } from "psudo";
```

## `optimize` — palette colors (main API)

Returns a `Float32Array` of display-encoded **sRGB** in **0–1**, length `3 × nChannels` (channel-major: `[r,g,b, r,g,b, …]`). The historical result field name `srgb_linear` is retained for compatibility but contains the same display-encoded values.

```javascript
import * as psudo from "psudo";

const nChannels = 4;
const nRows = 1024;

// Per-channel RGB 0–255 (flat)
const colors = new Uint16Array([
  255, 0, 0,    // ch0 red
  0, 255, 0,    // ch1 green
  0, 0, 255,    // ch2 blue
  255, 255, 0,  // ch3 yellow
]);

// 1 = locked (held fixed), 0 = free to optimize
const locked = new Uint16Array([0, 0, 1, 0]);

// Intensities: column-major, shape nRows × nChannels
// index = channel * nRows + row
const intensities = new Uint16Array(nRows * nChannels);
for (let ch = 0; ch < nChannels; ch++) {
  for (let row = 0; row < nRows; row++) {
    intensities[ch * nRows + row] = 8000 + ((row * 13 + ch * 997) % 50000);
  }
}

// Per channel: [min, max] contrast (uint16)
const contrastLimits = new Uint16Array(nChannels * 2);
for (let i = 0; i < nChannels; i++) {
  contrastLimits[i * 2] = 0;
  contrastLimits[i * 2 + 1] = 65535;
}

// OKLab L bounds × 100 (e.g. 0.60–0.92)
const luminance = new Uint16Array([60, 92]);

const excluded = ["grey", "white", "lightgrey", "darkgrey", "offwhite"];
const colorNames = ["red", "", "blue", ""]; // C3 name per channel; "" = none

const optimized = await psudo.optimize(
  colors,
  locked,
  intensities,
  contrastLimits,
  luminance,
  excluded,
  colorNames,
  undefined, // max_iters (WASM default 2700, scaled by channel count)
  undefined, // confusion_baseline_samples
  false,     // include_spatial_channel_overlap (false = fast color-only path)
  undefined  // num_restarts
);

// Display RGB 0–255
for (let ch = 0; ch < nChannels; ch++) {
  const i = ch * 3;
  const rgb = [
    Math.round(optimized[i] * 255),
    Math.round(optimized[i + 1] * 255),
    Math.round(optimized[i + 2] * 255),
  ];
  console.log(`channel ${ch}:`, rgb);
}
```

### React (client-only)

Call `optimize` inside `useEffect` or an event handler so WASM runs in the browser, not during SSR:

```jsx
import { useState, useCallback } from "react";
import * as psudo from "psudo";

export function usePaletteOptimizer() {
  const [busy, setBusy] = useState(false);

  const runOptimize = useCallback(async (colors, locked, intensities, contrast, lum, excluded, names) => {
    setBusy(true);
    try {
      return await psudo.optimize(
        colors,
        locked,
        intensities,
        contrast,
        lum,
        excluded,
        names,
        undefined,
        undefined,
        false
      );
    } finally {
      setBusy(false);
    }
  }, []);

  return { runOptimize, busy };
}
```

## Other exports

| Function | Description |
|----------|-------------|
| `optimize` | Parallel Nelder–Mead palette optimization → display-encoded sRGB `Float32Array` |
| `optimize_with_status` | Same colors as `optimize`, plus per-channel name status |
| `color_names` | The 153 accepted C3 terms |
| `reachable_color_names` | The terms an 8-bit color can actually read as |
| `name_color(r, g, b)` | Best C3 term for a display sRGB triple in 0–255, with its probability |
| `calculate_palette_loss` | Loss breakdown object for a palette + intensities |
| `channel_gmm` | Per-channel GMM contrast limits from raw `Uint16Array` data; optional `subsample` (default 40000), `tol` (1e-6), `max_iter` (1000), `n_runs` (10) |
| `channel_gmm_with_status` | Same arguments as `channel_gmm`, plus per-channel `ok` / `fallback-minmax` / `empty` |
| `channel_gmm_f32` | `channel_gmm` for a `Float32Array`: float data, or 8/16-bit data widened to f32. Limits are in the input's units |
| `channel_gmm_f32_with_status` | `channel_gmm_with_status` for a `Float32Array`. NaN and infinities are ignored; `empty` also means no finite values |
| `ln` | Log transform of intensity data |
| `optimize_in_lens` | Lens-local confusion metric (scalar) |

### `channel_gmm_with_status`

Same arguments as `channel_gmm`. `status` has one entry for that channel. `ok` means `limits` is the fitted window, the same array `channel_gmm` returns. A fit can land on the ends of the sample, so those numbers are not a failure. `fallback-minmax` means the fit failed and `limits` is the min and max of the subsampled values (not the raw buffer, and not 0–65535). `channel_gmm` still returns an empty array in that case. `empty` means the subsample had no samples; `limits` stays empty, not 0–65535. Call once per channel and skip `empty`. A failed channel does not change a channel whose fit succeeded.

### `calculate_palette_loss`

```javascript
import { calculate_palette_loss } from "psudo";

const loss = await calculate_palette_loss(
  intensities,
  colors,
  contrastLimits,
  luminance,
  excluded,
  colorNames,
  false // include_spatial_channel_overlap
);

console.log(loss.perceptual_distance, loss.name_distance, loss.min_display_rgb_distance);
```

## Optional parameters (`optimize`)

| Argument | Default (WASM) | Notes |
|----------|----------------|-------|
| `max_iters` | 2700 (× channels/3) | Higher = slower, often better |
| `confusion_baseline_samples` | 32 | MC samples when spatial overlap is on |
| `include_spatial_channel_overlap` | `false` | `true` uses an occupancy-sketch mix-vs-P_k term |
| `num_restarts` | 18 (× channels/3, max 40) | Nelder–Mead multistarts; best total wins |
| `signal` | — | Optional `AbortSignal`; rejects with `AbortError`, stops dispatching restarts, and replaces busy pool workers |

Callers pass `luminance_values` as OKLab L × 100; the study / app default is `[60, 92]`.

### Color names

`color_names[i]` asks channel `i` to read as that C3 term. Names are case-insensitive, and spaces and hyphens are ignored (`"Light Blue"` is `lightblue`). `""` means no name. An unknown string does not move the search; `optimize_with_status` reports it as `unknown-name`.

A name is met when the 8-bit sRGB color's C3 argmax — the top related term, with no salience filter — is the requested term. The returned channel is that byte color (`n / 255`), so rounding it again does not change the name. The objective charges a penalty large enough that separation cannot buy its way off a feasible name. Unnamed channels stay inside the lightness band and are left as floats. A named channel uses an in-band swatch when one exists, and may leave the band when it does not: C3's magenta is dark, and white sits at L = 1. Named channels may also fall below the saturation floor, so those colors are not repainted. `color_names()` is the whole vocabulary. `reachable_color_names()` is the subset that is the argmax of some 8-bit color; the rest are `unmet-infeasible` (hotpink, skyblue, gold, and the other terms a byte never reads as). `unmet-infeasible` also means the channel is locked to a different color. Two channels may share a name; each is `met` when it reads as that name. `unmet-conflict` means a later channel could not be given a distinct swatch of a name that does exist.

`optimize` itself is unchanged when every name is blank, and its return type is unchanged when names are set. Status comes back from `optimize_with_status`.

On **native** builds, multistarts run in parallel via `rayon`. In the browser, `optimize()` parallelizes the same multistarts across workers (`setParallelMultistart(false)` falls back to one sequential WASM run per call).

## Building from source

```bash
# From the psudo repo root
pnpm run wasm-build
# Artifacts: lib/pkg/ (index.js, psudo.worker.js, psudo.js, psudo_bg.wasm, …)
```

Publish to npm from `lib/pkg` after `wasm-pack build` (see repo root README).

## Publication

Developed by Simon Warchol, Jakob Troidl, Jeremy Muhlich, Robert Krueger, John Hoffer, Tica Lin, Johanna Beyer, Elena Glassman, Peter Sorger, and Hanspeter Pfister.

### Affiliations

- Harvard John A. Paulson School of Engineering and Applied Sciences
- Harvard Medical School
- New York University Tandon School of Engineering
