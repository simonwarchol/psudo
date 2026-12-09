//! Per-channel C3 color names.
//!
//! A name is a constraint on that channel's C3 argmax (the top related term, no salience
//! filter), judged on the 8-bit sRGB color callers draw. The returned channel is
//! `round(rgb * 255) / 255`, so `met` holds for `name_color` of those bytes. Unnamed
//! channels stay inside the caller's OKLab lightness band and are not quantized. A named
//! channel prefers an in-band swatch and may leave the band when no in-band color has that
//! argmax (magenta is dark; white is L = 1). A name that is not the argmax of any 8-bit
//! color is `unmet-infeasible`. Named channels may miss the saturation floor, so
//! achromatic and dark names are not repainted.
//!
//! Repeated names: each channel should read as that name. Seeding and repair prefer an
//! 8-bit swatch not already used by an earlier channel with the same name. If every in-band
//! swatch is already used and this channel does not already read as the name, the status is
//! `unmet-conflict`. Two channels that both already read as the name are `met`.
//!
//! Unknown strings are `unknown-name` and do not enter the objective. With no recognized
//! names the optimizer is unchanged.
//!
//! ponytail: missed names pay a flat [`NAME_MISS_PENALTY`]. That exceeds the separation,
//! hue, and saturation swing for palettes up to ~25 channels. A fully collapsed larger
//! palette could outscore it; scale the penalty with pair count if that shows up.

use crate::c3::C3;
use crate::{evaluate_palette_objective_breakdown_with_excluded_set, OccupancySketch};
use palette::{FromColor, Oklab, Srgb};
use rust_c3::{RelatedTerm, C3_TERM_STRS};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

/// Added to the objective when a named channel's argmax term is not the requested one.
pub(crate) const NAME_MISS_PENALTY: f64 = 512.0;

pub const STATUS_MET: &str = "met";
pub const STATUS_INFEASIBLE: &str = "unmet-infeasible";
pub const STATUS_CONFLICT: &str = "unmet-conflict";
pub const STATUS_UNKNOWN: &str = "unknown-name";

#[derive(Clone, Copy)]
struct Shade {
    l: f32,
    a: f32,
    b: f32,
    score: f32,
    /// 8-bit sRGB whose C3 argmax is this shade's term. This is the color we return.
    rgb: [u8; 3],
}

/// Case-insensitive. Spaces and hyphens are ignored (`"Light-Blue"` → `lightblue`).
pub fn normalize_color_name(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '_')
        .flat_map(|c| c.to_lowercase())
        .collect()
}

pub fn accepted_color_names() -> Vec<String> {
    C3_TERM_STRS.iter().map(|s| (*s).to_string()).collect()
}

/// Terms that are the C3 argmax of some 8-bit sRGB color we can place.
/// The other accepted terms are real words and still `unmet-infeasible`.
pub fn reachable_color_names() -> Vec<String> {
    catalog()
        .iter()
        .enumerate()
        .filter(|(_, shades)| !shades.is_empty())
        .map(|(idx, _)| C3_TERM_STRS[idx].to_string())
        .collect()
}

/// One index per channel. `-1` is unnamed or unknown. Longer name lists are truncated.
pub(crate) fn color_name_indices(c3: &C3, names: &[String], n_channels: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(n_channels);
    for i in 0..n_channels {
        out.push(match names.get(i) {
            Some(raw) => {
                let norm = normalize_color_name(raw);
                if norm.is_empty() {
                    -1.0
                } else {
                    c3.get_term_index(&norm)
                        .map(|idx| idx as f32)
                        .unwrap_or(-1.0)
                }
            }
            None => -1.0,
        });
    }
    out
}

#[inline]
pub(crate) fn channel_is_named(indices: &[f32], channel: usize) -> bool {
    indices.get(channel).copied().unwrap_or(-1.0) >= 0.0
}

pub(crate) fn any_named(indices: &[f32]) -> bool {
    indices.iter().any(|&x| x >= 0.0)
}

/// Extra term-loss for recognized names: reward the requested term, cancel its exclusion
/// penalty on this channel, and charge [`NAME_MISS_PENALTY`] when it is not the argmax.
pub(crate) fn name_match_adjustment(
    palette_terms: &[Vec<RelatedTerm>],
    excluded: &HashSet<usize>,
    indices: &[f32],
) -> f64 {
    let mut loss = 0.0;
    for (iter, term) in palette_terms.iter().enumerate() {
        let Some(want) = indices.get(iter).copied().filter(|x| *x >= 0.0) else {
            continue;
        };
        let want = want as usize;
        let top = term.first().map(|rt| rt.index);
        let mut want_score = 0.0;
        for rt in term {
            if rt.index == want {
                want_score = rt.score;
                if excluded.contains(&want) {
                    loss -= rt.score;
                }
            }
        }
        loss -= want_score;
        if top != Some(want) {
            loss += NAME_MISS_PENALTY;
        }
    }
    loss
}

fn catalog() -> &'static Vec<Vec<Shade>> {
    static CATALOG: OnceLock<Vec<Vec<Shade>>> = OnceLock::new();
    CATALOG.get_or_init(build_catalog)
}

fn build_catalog() -> Vec<Vec<Shade>> {
    let c3 = C3::new();
    let mut best: Vec<HashMap<(u16, u16), Shade>> =
        (0..C3_TERM_STRS.len()).map(|_| HashMap::new()).collect();
    let chromas = [0.0f32, 0.04, 0.08, 0.12, 0.16, 0.22, 0.28, 0.34, 0.40];
    for il in 0..=50 {
        let l = il as f32 / 50.0;
        for &chroma in &chromas {
            let n_hue = if chroma < 1e-3 { 1 } else { 24 };
            for ih in 0..n_hue {
                let ang = (ih as f32) * std::f32::consts::TAU / (n_hue as f32);
                let a = (chroma * ang.cos()).clamp(-0.4, 0.4);
                let b = (chroma * ang.sin()).clamp(-0.4, 0.4);
                let bucket_h = if chroma < 1e-3 { 0 } else { ih + 1 };
                consider(&c3, &mut best, l, a, b, il, bucket_h);
            }
        }
    }
    // Anchors the grid can miss: sRGB corners and the hues Minerva names.
    const ANCHORS: &[[u8; 3]] = &[
        [255, 0, 0],
        [255, 128, 0],
        [255, 165, 0],
        [255, 255, 0],
        [0, 255, 0],
        [0, 255, 255],
        [0, 0, 255],
        [34, 26, 255],
        [128, 0, 255],
        [255, 0, 255],
        [255, 105, 180],
        [255, 0, 128],
        [173, 216, 230],
        [128, 128, 255],
        [255, 255, 255],
        [139, 69, 19],
        [102, 51, 0],
        [160, 82, 45],
        [0, 128, 128],
        [0, 180, 180],
    ];
    for (i, rgb) in ANCHORS.iter().enumerate() {
        consider_srgb_byte(&c3, &mut best, *rgb, 1000 + i as u16, 0);
    }
    // One 8-bit exemplar per term the OKLab grid missed. Step 4 is enough to hit the
    // terms that are ever a byte argmax; each term keeps only its best sample.
    for r in (0..=255).step_by(4) {
        for g in (0..=255).step_by(4) {
            for b in (0..=255).step_by(4) {
                consider_srgb_byte(&c3, &mut best, [r, g, b], 3000, 0);
            }
        }
    }
    best.into_iter()
        .map(|map| {
            let mut shades: Vec<Shade> = map.into_values().collect();
            shades.sort_by(|p, q| {
                let hp = p.b.atan2(p.a);
                let hq = q.b.atan2(q.a);
                hp.partial_cmp(&hq)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| p.l.partial_cmp(&q.l).unwrap_or(std::cmp::Ordering::Equal))
            });
            shades
        })
        .collect()
}

fn consider(
    c3: &C3,
    best: &mut [HashMap<(u16, u16), Shade>],
    l: f32,
    a: f32,
    b: f32,
    bucket_l: u16,
    bucket_h: u16,
) {
    let rgb = display_bytes(l, a, b);
    let Some((idx, score)) = argmax_bytes(c3, rgb) else {
        return;
    };
    let shade = Shade {
        l,
        a,
        b,
        score: score as f32,
        rgb,
    };
    // Only keep the sample if the clamped color still reads as `idx` (anchors can clip).
    let slot = best[idx].entry((bucket_l, bucket_h)).or_insert(shade);
    if shade.score > slot.score {
        *slot = shade;
    }
}

/// In-band shades when any exist, otherwise the whole search box. Named channels may leave
/// the caller's lightness band; unnamed channels never call this.
fn shades_for_name(term: usize, lo: f32, hi: f32) -> Vec<Shade> {
    let inside = shades_in_band(term, lo, hi);
    if inside.is_empty() {
        shades_in_band(term, 0.0, 1.0)
    } else {
        inside
    }
}

fn shades_in_band(term: usize, lo: f32, hi: f32) -> Vec<Shade> {
    catalog()
        .get(term)
        .map(|shades| {
            shades
                .iter()
                .copied()
                .filter(|s| s.l >= lo - 1e-4 && s.l <= hi + 1e-4)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
pub(crate) fn term_feasible(name: &str, lo: f32, hi: f32) -> bool {
    let c3 = C3::new();
    let Some(idx) = c3.get_term_index(&normalize_color_name(name)) else {
        return false;
    };
    !shades_in_band(idx, lo, hi).is_empty()
}

fn shade_bytes(shade: Shade) -> [u8; 3] {
    shade.rgb
}

fn consider_srgb_byte(
    c3: &C3,
    best: &mut [HashMap<(u16, u16), Shade>],
    rgb: [u8; 3],
    bucket_l: u16,
    bucket_h: u16,
) {
    let srgb = Srgb::new(
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
    );
    let okl: Oklab = Oklab::from_color(srgb);
    consider(
        c3,
        best,
        okl.l.clamp(0.0, 1.0),
        okl.a.clamp(-0.4, 0.4),
        okl.b.clamp(-0.4, 0.4),
        bucket_l,
        bucket_h,
    );
}

fn argmax_bytes(c3: &C3, rgb: [u8; 3]) -> Option<(usize, f64)> {
    argmax_srgb(
        c3,
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
    )
}

fn round_bytes(srgb: &[f32], channel: usize) -> [u8; 3] {
    let base = channel * 3;
    [
        (srgb[base] * 255.0).round().clamp(0.0, 255.0) as u8,
        (srgb[base + 1] * 255.0).round().clamp(0.0, 255.0) as u8,
        (srgb[base + 2] * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

fn write_bytes(srgb: &mut [f32], channel: usize, rgb: [u8; 3]) {
    let base = channel * 3;
    srgb[base] = rgb[0] as f32 / 255.0;
    srgb[base + 1] = rgb[1] as f32 / 255.0;
    srgb[base + 2] = rgb[2] as f32 / 255.0;
}

/// Quantize free named channels to 8-bit sRGB. A channel whose rounded bytes no longer
/// read as its name is replaced with a catalog swatch that does. No-op with no names.
pub(crate) fn snap_named_srgb(
    srgb: &mut [f32],
    locked: &[bool],
    luminance: &[f32],
    indices: &[f32],
) {
    if !any_named(indices) {
        return;
    }
    let c3 = C3::new();
    let (lo, hi) = luminance_band(luminance);
    let n = srgb.len() / 3;
    let mut used: Vec<Vec<[u8; 3]>> = vec![Vec::new(); C3_TERM_STRS.len()];
    let mut fix = vec![false; n];
    for ch in 0..n {
        let Some(want) = named_term(indices, ch) else {
            continue;
        };
        let bytes = round_bytes(srgb, ch);
        if locked.get(ch).copied().unwrap_or(false) {
            used[want].push(bytes);
            continue;
        }
        write_bytes(srgb, ch, bytes);
        if argmax_bytes(&c3, bytes).map(|(idx, _)| idx) == Some(want) {
            used[want].push(bytes);
        } else {
            fix[ch] = true;
        }
    }
    for ch in 0..n {
        if !fix[ch] {
            continue;
        }
        let want = named_term(indices, ch).unwrap();
        let distinct: Vec<Shade> = shades_for_name(want, lo, hi)
            .into_iter()
            .filter(|shade| !used[want].iter().any(|u| *u == shade.rgb))
            .collect();
        let Some(shade) = distinct.into_iter().max_by(|p, q| {
            p.score
                .partial_cmp(&q.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        }) else {
            continue;
        };
        write_bytes(srgb, ch, shade.rgb);
        used[want].push(shade.rgb);
    }
}

fn display_bytes(l: f32, a: f32, b: f32) -> [u8; 3] {
    let rgb: Srgb = Srgb::from_color(Oklab::new(l, a, b));
    [
        (rgb.red.clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb.green.clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb.blue.clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

fn channel_bytes(oklab: &[f32], channel: usize) -> [u8; 3] {
    let base = channel * 3;
    display_bytes(oklab[base], oklab[base + 1], oklab[base + 2])
}

fn channel_matches(c3: &C3, oklab: &[f32], channel: usize, want: usize) -> bool {
    argmax_bytes(c3, channel_bytes(oklab, channel))
        .map(|(idx, _)| idx == want)
        .unwrap_or(false)
}

fn pick_unused(shades: &[Shade], used: &[[u8; 3]], restart: u32, ordinal: usize) -> Option<Shade> {
    if shades.is_empty() {
        return None;
    }
    let n = shades.len();
    let start = (restart as usize).wrapping_add(ordinal.wrapping_mul(n / 2 + 1)) % n;
    for k in 0..n {
        let shade = shades[(start + k) % n];
        let bytes = shade_bytes(shade);
        if used.iter().any(|u| *u == bytes) {
            continue;
        }
        return Some(shade);
    }
    None
}

/// Overwrite free named channels with an in-band swatch of the requested term.
/// No-op when nothing is named, so unnamed restarts keep their existing bytes.
pub(crate) fn apply_name_seeds(
    oklab: &mut [f32],
    locked: &[bool],
    luminance: &[f32],
    c3: &C3,
    indices: &[f32],
    restart: u32,
) {
    if !any_named(indices) {
        return;
    }
    let (lo, hi) = luminance_band(luminance);
    let n = oklab.len() / 3;
    let mut used: Vec<Vec<[u8; 3]>> = vec![Vec::new(); C3_TERM_STRS.len()];
    let mut ordinals = vec![0usize; C3_TERM_STRS.len()];
    for ch in 0..n {
        let Some(want) = named_term(indices, ch) else {
            continue;
        };
        if locked.get(ch).copied().unwrap_or(false) {
            used[want].push(channel_bytes(oklab, ch));
            continue;
        }
        let shades = shades_for_name(want, lo, hi);
        let ord = ordinals[want];
        ordinals[want] += 1;
        let Some(shade) = pick_unused(&shades, &used[want], restart, ord).or_else(|| {
            if shades.is_empty() {
                None
            } else {
                Some(shades[(restart as usize + ord) % shades.len()])
            }
        }) else {
            continue;
        };
        let base = ch * 3;
        let saved = [oklab[base], oklab[base + 1], oklab[base + 2]];
        write_shade(oklab, ch, shade);
        if channel_matches(c3, oklab, ch, want) {
            used[want].push(channel_bytes(oklab, ch));
        } else {
            oklab[base] = saved[0];
            oklab[base + 1] = saved[1];
            oklab[base + 2] = saved[2];
        }
    }
}

/// If a free named channel missed its name, snap it to the in-band swatch that scores best.
/// Channels that already match are left alone. No-op when nothing is named.
pub(crate) fn repair_named_channels(
    oklab: &mut [f32],
    locked: &[bool],
    luminance: &[f32],
    c3: &C3,
    intensity: &Arc<OccupancySketch>,
    spatial_w: f32,
    excluded: &HashSet<usize>,
    indices: &[f32],
) {
    if !any_named(indices) {
        return;
    }
    let (lo, hi) = luminance_band(luminance);
    let n = oklab.len() / 3;
    let mut used: Vec<Vec<[u8; 3]>> = vec![Vec::new(); C3_TERM_STRS.len()];
    let mut needs = vec![false; n];
    for ch in 0..n {
        let Some(want) = named_term(indices, ch) else {
            continue;
        };
        if channel_matches(c3, oklab, ch, want) {
            used[want].push(channel_bytes(oklab, ch));
        } else if !locked.get(ch).copied().unwrap_or(false) {
            needs[ch] = true;
        }
    }
    for ch in 0..n {
        if !needs[ch] {
            continue;
        }
        let want = named_term(indices, ch).unwrap();
        let shades = shades_for_name(want, lo, hi);
        let distinct: Vec<Shade> = shades
            .into_iter()
            .filter(|shade| {
                let bytes = shade_bytes(*shade);
                !used[want].iter().any(|u| *u == bytes)
            })
            .collect();
        let Some(shade) = best_shade(
            oklab, ch, &distinct, c3, intensity, spatial_w, excluded, indices, want,
        ) else {
            continue;
        };
        write_shade(oklab, ch, shade);
        used[want].push(channel_bytes(oklab, ch));
    }
}

fn best_shade(
    oklab: &mut [f32],
    channel: usize,
    shades: &[Shade],
    c3: &C3,
    intensity: &Arc<OccupancySketch>,
    spatial_w: f32,
    excluded: &HashSet<usize>,
    indices: &[f32],
    want: usize,
) -> Option<Shade> {
    if shades.is_empty() {
        return None;
    }
    let cap = 12;
    let picked: Vec<Shade> = if shades.len() <= cap {
        shades.to_vec()
    } else {
        (0..cap).map(|i| shades[i * shades.len() / cap]).collect()
    };
    let base = channel * 3;
    let saved = [oklab[base], oklab[base + 1], oklab[base + 2]];
    let mut best: Option<(Shade, f32)> = None;
    for shade in picked {
        write_shade(oklab, channel, shade);
        if !channel_matches(c3, oklab, channel, want) {
            continue;
        }
        let cost = evaluate_palette_objective_breakdown_with_excluded_set(
            c3, oklab, intensity, spatial_w, excluded, indices,
        )
        .total;
        if best.map_or(true, |(_, c)| cost < c) {
            best = Some((shade, cost));
        }
    }
    oklab[base] = saved[0];
    oklab[base + 1] = saved[1];
    oklab[base + 2] = saved[2];
    best.map(|(shade, _)| shade)
}

fn write_shade(oklab: &mut [f32], channel: usize, shade: Shade) {
    let base = channel * 3;
    oklab[base] = shade.l.clamp(0.0, 1.0);
    oklab[base + 1] = shade.a.clamp(-0.4, 0.4);
    oklab[base + 2] = shade.b.clamp(-0.4, 0.4);
}

fn named_term(indices: &[f32], channel: usize) -> Option<usize> {
    let idx = indices.get(channel).copied().unwrap_or(-1.0);
    if idx >= 0.0 {
        Some(idx as usize)
    } else {
        None
    }
}

fn luminance_band(luminance: &[f32]) -> (f32, f32) {
    let lo = luminance.first().copied().unwrap_or(0.0);
    let hi = luminance.get(1).copied().unwrap_or(1.0);
    (lo.min(hi), lo.max(hi))
}

#[derive(Clone, Debug)]
pub struct ChannelNameReport {
    /// `""`, [`STATUS_MET`], [`STATUS_INFEASIBLE`], [`STATUS_CONFLICT`], or [`STATUS_UNKNOWN`].
    pub status: String,
    /// C3 argmax of the returned color. Empty if C3 has no term.
    pub reads_as: String,
    pub probability: f32,
}

pub fn argmax_srgb(c3: &C3, r: f32, g: f32, b: f32) -> Option<(usize, f64)> {
    let rgb = Srgb::new(r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0));
    let lab: palette::Lab = palette::Lab::from_color(rgb);
    c3.argmax_term([lab.l as f64, lab.a as f64, lab.b as f64])
}

/// `r`, `g`, `b` are display sRGB in 0–255.
pub fn name_srgb(r: f64, g: f64, b: f64) -> (String, f32) {
    let c3 = C3::new();
    match argmax_srgb(
        &c3,
        (r / 255.0) as f32,
        (g / 255.0) as f32,
        (b / 255.0) as f32,
    ) {
        Some((idx, score)) => (C3_TERM_STRS[idx].to_string(), score as f32),
        None => (String::new(), 0.0),
    }
}

pub fn reports_for_srgb(
    srgb: &[f32],
    names: &[String],
    locked: &[u16],
    luminance_values: &[u16],
) -> Vec<ChannelNameReport> {
    let _ = luminance_values;
    let c3 = C3::new();
    let n = srgb.len() / 3;
    let mut reports = Vec::with_capacity(n);
    for ch in 0..n {
        let bytes = round_bytes(srgb, ch);
        let (reads_as, probability) = match argmax_bytes(&c3, bytes) {
            Some((idx, score)) => (C3_TERM_STRS[idx].to_string(), score as f32),
            None => (String::new(), 0.0),
        };
        let raw = names.get(ch).map(String::as_str).unwrap_or("");
        let norm = normalize_color_name(raw);
        let status = if norm.is_empty() {
            String::new()
        } else if let Some(want) = c3.get_term_index(&norm) {
            let matched = reads_as == C3_TERM_STRS[want];
            if matched {
                STATUS_MET.to_string()
            } else if locked.get(ch).copied().unwrap_or(0) != 0
                || shades_in_band(want, 0.0, 1.0).is_empty()
            {
                STATUS_INFEASIBLE.to_string()
            } else {
                STATUS_CONFLICT.to_string()
            }
        } else {
            STATUS_UNKNOWN.to_string()
        };
        reports.push(ChannelNameReport {
            status,
            reads_as,
            probability,
        });
    }
    reports
}
