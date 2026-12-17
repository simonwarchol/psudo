/* Async worker-backed API (default package entry). */

export function warmup(): Promise<boolean[]>;

/** Toggle parallel NM multistarts across a worker pool (default on). */
export function setParallelMultistart(enabled: boolean): void;

/** Set worker count before warmup or the first worker-backed operation. */
export function setWorkerPoolSize(size: number): void;

export function ln(array: Uint16Array): Promise<Float32Array>;

/** Defaults: subsample=40000, tol=1e-6, max_iter=1000, n_runs=10 */
export function channel_gmm(
  array: Uint16Array,
  subsample?: number,
  tol?: number,
  max_iter?: number,
  n_runs?: number
): Promise<Float32Array>;

export type ChannelGmmFitStatus = "ok" | "fallback-minmax" | "empty";

export interface ChannelGmmStatusResult {
  /**
   * Fitted `[min, max]` when `status` is `ok` (same values as `channel_gmm`).
   * Subsampled min and max when `status` is `fallback-minmax`.
   * Empty when `status` is `empty`.
   */
  limits: Float32Array;
  /** One entry for this channel. */
  status: ChannelGmmFitStatus[];
}

/**
 * Same arguments as `channel_gmm`. Read `status`: a successful fit can sit on
 * the ends of the sample. `fallback-minmax` is the subsampled min and max, not
 * 0–65535. `empty` leaves `limits` empty.
 */
export function channel_gmm_with_status(
  array: Uint16Array,
  subsample?: number,
  tol?: number,
  max_iter?: number,
  n_runs?: number
): Promise<ChannelGmmStatusResult>;

/**
 * `channel_gmm` for float data, or any integer type widened to f32 (exact up
 * to 2^24). Fits values above zero; NaN and infinities are ignored. Limits are
 * in the input's units.
 */
export function channel_gmm_f32(
  array: Float32Array,
  subsample?: number,
  tol?: number,
  max_iter?: number,
  n_runs?: number
): Promise<Float32Array>;

/**
 * `channel_gmm_with_status` for a `Float32Array`. `fallback-minmax` uses the
 * subsample's finite values; `empty` also means none were finite.
 */
export function channel_gmm_f32_with_status(
  array: Float32Array,
  subsample?: number,
  tol?: number,
  max_iter?: number,
  n_runs?: number
): Promise<ChannelGmmStatusResult>;

/** Returns display-encoded sRGB values in [0, 1]. WASM defaults: max_iters=2700, confusion=32, spatial=false, num_restarts=18 (× n/3, max 40). luminance_values: recommended [60, 92] (OKLab L × 100). */
export function optimize(
  colors: Uint16Array,
  locked_colors: Uint16Array,
  intensities: Uint16Array,
  contrast_limits: Uint16Array,
  luminance_values: Uint16Array,
  excluded_colors: string[],
  color_names: string[],
  max_iters?: number,
  confusion_baseline_samples?: number,
  include_spatial_channel_overlap?: boolean,
  num_restarts?: number,
  signal?: AbortSignal
): Promise<Float32Array>;

export interface PaletteObjectiveProfile {
  total: number;
  minus_mean_color_name_distance: number;
  minus_min_color_name_distance: number;
  minus_min_perceptual_distance: number;
  perceptual_deficit_penalty: number;
  min_display_rgb_distance: number;
  hue_separation_reward: number;
  hue_separation_deficit: number;
  min_hue_gap_deg: number;
  term_loss: number;
  confusion_weighted: number;
  minus_min_saturation: number;
  saturation_deficit_penalty: number;
  min_srgb_saturation: number;
  min_oklab_chroma: number;
}

export interface PalettePhaseProfile {
  context_ms: number;
  initial_polish_ms: number;
  refine_ms: number;
  restart_wall_ms: number;
  finalize_wall_ms: number;
  restart_context_worker_ms: number;
  solver_worker_ms: number;
  restart_polish_worker_ms: number;
  solver_objective_evaluations: number;
  restart_polish_objective_evaluations: number;
  initial_polish_objective_evaluations: number;
  refine_objective_evaluations: number;
  restarts_completed: number;
}

export interface PaletteRestartProfile {
  oklab: Float32Array;
  total: number;
  min_display_rgb_distance: number;
  context_ms: number;
  solver_ms: number;
  polish_ms: number;
  solver_objective_evaluations: number;
  polish_objective_evaluations: number;
}

export interface PaletteOptimizeProfile {
  /** Display-encoded sRGB in [0, 1]; the historical field name is retained for compatibility. */
  srgb_linear: Float32Array;
  oklab: Float32Array;
  objective: PaletteObjectiveProfile;
  phases: PalettePhaseProfile;
  restart_metrics: PaletteRestartProfile[];
}

/** @experimental Browser worker-backed benchmark path with full objective and phase telemetry. */
export function optimize_profiled(
  colors: Uint16Array,
  locked_colors: Uint16Array,
  intensities: Uint16Array,
  contrast_limits: Uint16Array,
  luminance_values: Uint16Array,
  excluded_colors: string[],
  color_names: string[],
  max_iters?: number,
  confusion_baseline_samples?: number,
  include_spatial_channel_overlap?: boolean,
  num_restarts?: number,
  polish_each_restart?: boolean,
  signal?: AbortSignal
): Promise<PaletteOptimizeProfile>;

export function calculate_palette_loss(
  intensities: Uint16Array,
  colors: Uint16Array,
  contrast_limits: Uint16Array,
  luminance_values: Uint16Array,
  excluded_colors: string[],
  color_names: string[],
  include_spatial_channel_overlap?: boolean
): Promise<Record<string, number>>;

export type ColorNameStatus =
  | ""
  | "met"
  | "unmet-infeasible"
  | "unmet-conflict"
  | "unknown-name";

export interface OptimizeStatusResult {
  /** Display-encoded sRGB in [0, 1], same array `optimize` returns. */
  srgb_linear: Float32Array;
  /** Per channel. `""` when the caller passed no name. */
  name_status: ColorNameStatus[];
  /** C3 argmax of each returned color. */
  reads_as: string[];
  /** Probability of `reads_as`. */
  name_probability: Float32Array;
}

/** Same search as `optimize`, plus per-channel name status. See the README for the name rules. */
export function optimize_with_status(
  colors: Uint16Array,
  locked_colors: Uint16Array,
  intensities: Uint16Array,
  contrast_limits: Uint16Array,
  luminance_values: Uint16Array,
  excluded_colors: string[],
  color_names: string[],
  max_iters?: number,
  confusion_baseline_samples?: number,
  include_spatial_channel_overlap?: boolean,
  num_restarts?: number,
  signal?: AbortSignal
): Promise<OptimizeStatusResult>;

/** The 153 C3 color-name terms, in vocabulary order. */
export function color_names(): Promise<string[]>;

/** Terms that can be `met`: each is the C3 argmax of some 8-bit sRGB color. */
export function reachable_color_names(): Promise<string[]>;

/** Best C3 term for display sRGB in 0–255. */
export function name_color(
  r: number,
  g: number,
  b: number
): Promise<{ term: string; probability: number }>;

export function optimize_in_lens(
  intensities: Uint16Array,
  colors: Uint16Array,
  contrast_limits: Uint16Array,
  luminance_values: Uint16Array
): Promise<number>;
