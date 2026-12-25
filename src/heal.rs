//! Makes a part of a picture look as if nothing had been there. No AI. On a plain background
//! the colours at the edge flow in. Elsewhere texture is copied from around: every pixel of the
//! hole looks for the 7×7 patch nearby that fits best (PatchMatch), first on a small copy of
//! the picture, then on finer ones.

use image::{Rgba, RgbaImage, imageops};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

/// Patches reach this far from their centre.
const R: usize = 3;
/// How far around the hole to look, in pixels.
const NEAR: std::ops::RangeInclusive<u32> = 48..=400;
/// Bigger levels than this only refine what the smaller ones found.
const FULL_SEARCH: usize = 80_000;
/// Those are worked on in this many parts side by side. The same number on every computer,
/// because it has an influence on the result.
const PARTS: usize = 8;

/// Misfit of a source as far away as the surroundings are wide.
const FAR: f32 = 30_000.0;

/// Red, green and blue, then how rough the picture is around here, sideways and up-down.
/// Without the roughness, blurred guesses drift towards smooth places: rocks in the sea turn to sky.
/// Last the opacity, which the colours are already multiplied by.
type Px = [f32; 6];
/// How much roughness counts against colour.
const ROUGH: f32 = 4.0;
/// Shortest piece of the edge whose tone is matched.
const STRETCH: usize = 12;
/// Roughness is averaged over this many pixels each way.
const AROUND: usize = 8;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Known,
    Hole,
    /// Transparent in an otherwise solid picture: neither filled nor copied from.
    Void,
}

/// The surroundings of the hole at one resolution.
struct Level {
    w: usize,
    h: usize,
    px: Vec<Px>,
    kind: Vec<Kind>,
    /// How much a pixel counts when comparing patches: less the deeper it is in the hole.
    trust: Vec<f32>,
    /// Centres of the patches that are known all over.
    sources: Vec<usize>,
    is_source: Vec<bool>,
    /// Centres of the patches that touch the hole, in reading order.
    targets: Vec<usize>,
}

/// Same numbers every time, so the same picture always gives the same result.
struct Random(u32);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as usize % n
    }
}

impl Level {
    fn new(w: usize, h: usize, px: Vec<Px>, kind: Vec<Kind>) -> Self {
        let whole = |i: usize, ok: &dyn Fn(usize) -> bool| {
            let (x, y) = (i % w, i / w);
            (y.saturating_sub(R)..=(y + R).min(h - 1)).all(|y| (x.saturating_sub(R)..=(x + R).min(w - 1)).all(|x| ok(y * w + x)))
        };
        let inside = |i: usize| (R..w.saturating_sub(R)).contains(&(i % w)) && (R..h.saturating_sub(R)).contains(&(i / w));
        let is_source: Vec<_> = (0..w * h).map(|i| inside(i) && whole(i, &|j| kind[j] == Kind::Known)).collect();
        let targets = (0..w * h).filter(|&i| !whole(i, &|j| kind[j] != Kind::Hole)).collect();
        // Steps to the nearest known pixel, one sweep each way.
        let mut deep: Vec<f32> = kind.iter().map(|k| if *k == Kind::Known { 0.0 } else { 1e6 }).collect();
        for i in 0..w * h {
            if i % w > 0 { deep[i] = deep[i].min(deep[i - 1] + 1.0) }
            if i >= w { deep[i] = deep[i].min(deep[i - w] + 1.0) }
        }
        for i in (0..w * h).rev() {
            if i % w + 1 < w { deep[i] = deep[i].min(deep[i + 1] + 1.0) }
            if i + w < w * h { deep[i] = deep[i].min(deep[i + w] + 1.0) }
        }
        let trust = deep.iter().zip(&kind).map(|(d, k)| if *k == Kind::Void { 0.0 } else { 1.3f32.powf(-d.min(20.0)) }).collect();
        let sources = (0..w * h).filter(|&i| is_source[i]).collect();
        Self { w, h, px, kind, trust, sources, is_source, targets }
    }

    /// The same picture at half the size.
    fn half(&self) -> Self {
        let (w, h) = (self.w.div_ceil(2), self.h.div_ceil(2));
        let (mut px, mut kind) = (vec![[0.0; 6]; w * h], vec![Kind::Void; w * h]);
        for i in 0..w * h {
            let four = [(0, 0), (1, 0), (0, 1), (1, 1)]
                .map(|(dx, dy)| ((i / w * 2 + dy).min(self.h - 1)) * self.w + (i % w * 2 + dx).min(self.w - 1));
            kind[i] = if four.iter().any(|&j| self.kind[j] == Kind::Hole) {
                Kind::Hole
            } else if four.iter().all(|&j| self.kind[j] == Kind::Known) {
                Kind::Known
            } else {
                Kind::Void
            };
            for c in 0..6 {
                px[i][c] = four.iter().map(|&j| self.px[j][c]).sum::<f32>() / 4.0;
            }
        }
        Self::new(w, h, px, kind)
    }

    /// First guess: rings of the hole, outermost first, each pixel from the patch that
    /// best continues what is there already.
    fn start(&mut self) -> Vec<usize> {
        let mut from = vec![self.sources[0]; self.px.len()];
        let trust = self.trust.clone();
        for &t in self.targets.iter().filter(|&&t| self.kind[t] == Kind::Hole) {
            self.trust[t] = 0.0;
        }
        let mut order = self.targets.clone();
        order.sort_by(|a, b| trust[*b].total_cmp(&trust[*a]));
        // Very long holes have too many patches to try them all.
        let step = (self.sources.len() * order.len()).div_ceil(4_000_000);
        for t in order {
            let mut low = f32::MAX;
            for &s in self.sources.iter().step_by(step) {
                let m = self.misfit(t, s, low);
                if m < low { (from[t], low) = (s, m) }
            }
            if self.kind[t] == Kind::Hole {
                (self.px[t], self.trust[t]) = (self.px[from[t]], trust[t]);
            }
        }
        from
    }

    /// How badly the patch at `source` fits at `target`; stops counting once past `limit`.
    fn misfit(&self, target: usize, source: usize, limit: f32) -> f32 {
        let (x, y) = (target % self.w, target / self.w);
        let (x0, x1) = (x.saturating_sub(R), (x + R).min(self.w - 1));
        // Between equals take the nearer one: far away the light and the scale differ.
        let far = [x.abs_diff(source % self.w), y.abs_diff(source / self.w)].map(|d| d as f32 / self.w.max(self.h) as f32);
        let mut sum = FAR * (far[0] * far[0] + far[1] * far[1]) * self.trust[target];
        for ty in y.saturating_sub(R)..=(y + R).min(self.h - 1) {
            let t = ty * self.w + x0..ty * self.w + x1 + 1;
            // Sources are never closer than R to an edge, so this stays in the picture.
            let s = source + t.start - target;
            for ((a, b), k) in self.px[t.clone()].iter().zip(&self.px[s..]).zip(&self.trust[t]) {
                sum += k * (0..6).map(|c| (a[c] - b[c]) * (a[c] - b[c])).sum::<f32>();
            }
            if sum >= limit {
                break;
            }
        }
        sum
    }

    /// Improves `from`, the best source known for each pixel, and returns the misfits.
    fn search(&self, from: &mut [usize], wide: bool, backwards: bool, random: &mut Random) -> Vec<f32> {
        let mut cost = vec![f32::MAX; from.len()];
        if self.targets.len() <= FULL_SEARCH {
            self.search_part(&self.targets, 0, from, &mut cost, wide, backwards, random);
            return cost;
        }
        std::thread::scope(|threads| {
            let (mut from, mut costs, mut start) = (from, &mut cost[..], 0);
            for targets in self.targets.chunks(self.targets.len().div_ceil(PARTS)) {
                let end = targets[targets.len() - 1] + 1;
                let (from_part, from_rest) = from.split_at_mut(end - start);
                let (cost_part, cost_rest) = costs.split_at_mut(end - start);
                let mut random = Random(random.below(usize::MAX) as u32 | 1);
                threads.spawn(move || self.search_part(targets, start, from_part, cost_part, wide, backwards, &mut random));
                (from, costs, start) = (from_rest, cost_rest, end);
            }
        });
        cost
    }

    /// Does so for some of the targets; `from` and `cost` begin at pixel `start`.
    #[allow(clippy::too_many_arguments)]
    fn search_part(&self, targets: &[usize], start: usize, from: &mut [usize], cost: &mut [f32], wide: bool, backwards: bool, random: &mut Random) {
        let n = targets.len();
        for k in 0..n {
            let t = targets[if backwards { n - 1 - k } else { k }];
            let i = t - start;
            let (mut best, mut low) = (from[i], self.misfit(t, from[i], f32::MAX));
            let mut try_out = |s: usize| {
                if s < self.is_source.len() && self.is_source[s] && s != best {
                    let m = self.misfit(t, s, low);
                    if m < low { (best, low) = (s, m) }
                }
                best
            };
            // What suits a neighbour, moved along by one, often suits this pixel too.
            for step in [1, self.w] {
                let near = if backwards { i + step } else { i.wrapping_sub(step) };
                if cost.get(near).is_some_and(|c| *c < f32::MAX) {
                    try_out(if backwards { from[near].wrapping_sub(step) } else { from[near] + step });
                }
            }
            let mut reach = if wide { self.w.max(self.h) } else { 2 };
            while reach > 0 {
                let at = try_out(usize::MAX);
                let mut near = |v: usize, max: usize| (v + random.below(2 * reach + 1)).saturating_sub(reach).min(max - 1);
                let (x, y) = (near(at % self.w, self.w), near(at / self.w, self.h));
                try_out(y * self.w + x);
                reach /= 2;
            }
            (from[i], cost[i]) = (best, low);
        }
    }

    /// Repaints the hole: each pixel is the average of what the patches over it say,
    /// where well-fitting patches say more.
    fn vote(&mut self, from: &[usize], cost: &[f32]) {
        let typical = self.targets.iter().map(|&t| cost[t]).sum::<f32>() / self.targets.len() as f32;
        let mut sums = vec![([0.0; 6], 0.0); self.px.len()];
        for &t in &self.targets {
            let weight = self.trust[t].max(1e-3) * (-cost[t] / (typical * 0.5 + 1.0)).exp().max(1e-6);
            let (x, y) = (t % self.w, t / self.w);
            for ty in y.saturating_sub(R)..=(y + R).min(self.h - 1) {
                for tx in x.saturating_sub(R)..=(x + R).min(self.w - 1) {
                    let i = ty * self.w + tx;
                    if self.kind[i] == Kind::Hole {
                        let px = self.px[from[t] + i - t];
                        for c in 0..6 { sums[i].0[c] += px[c] * weight }
                        sums[i].1 += weight;
                    }
                }
            }
        }
        for (px, (sum, n)) in self.px.iter_mut().zip(sums).filter(|(_, s)| s.1 > 0.0) {
            *px = sum.map(|v| v / n);
        }
    }
}

/// Shifts the tones in the hole so that they meet the picture at its edge: how far off the
/// copied patches are just outside, spread inwards.
fn match_tones(level: &mut Level, from: &[usize]) {
    let w = level.w;
    // Stretches of the edge, as (x, y, how far off), averaged so that texture does not count.
    let mut cells: BTreeMap<_, ([f32; 5], f32)> = BTreeMap::new();
    let stretch = STRETCH.max((w + level.h) / 100);
    for &t in level.targets.iter().filter(|&&t| level.kind[t] == Kind::Known) {
        let (x, y) = (t % w, t / w);
        let cell = cells.entry((x / stretch, y / stretch)).or_default();
        let off = [0, 1, 2].map(|c| level.px[t][c] - level.px[from[t]][c]);
        for (sum, v) in cell.0.iter_mut().zip([x as f32, y as f32, off[0], off[1], off[2]]) { *sum += v }
        cell.1 += 1.0;
    }
    let edge: Vec<_> = cells.into_values().map(|(sum, n)| sum.map(|v| v / n)).collect();
    let (edge, kind) = (&edge, &level.kind);
    let rows = level.h.div_ceil(PARTS);
    std::thread::scope(|threads| {
        for (part, pixels) in level.px.chunks_mut(rows * w).enumerate() {
            threads.spawn(move || {
                for (i, px) in pixels.iter_mut().enumerate() {
                    let t = part * rows * w + i;
                    if kind[t] != Kind::Hole {
                        continue;
                    }
                    let (x, y) = ((t % w) as f32, (t / w) as f32);
                    let (mut sum, mut n) = ([0.0; 3], 0.0);
                    for e in edge {
                        let k = 1.0 / ((e[0] - x).powi(2) + (e[1] - y).powi(2)).max(1.0).powi(2);
                        for c in 0..3 { sum[c] += k * e[c + 2] }
                        n += k;
                    }
                    for c in 0..3 { px[c] = (px[c] + sum[c] / n.max(f32::MIN_POSITIVE)).clamp(0.0, 255.0) }
                }
            });
        }
    });
}

/// Colours and roughness of every pixel. In the hole they mean nothing yet.
fn measure(view: &RgbaImage, kind: &[Kind]) -> Vec<Px> {
    let (w, h) = (view.width() as usize, view.height() as usize);
    let mut px: Vec<Px> = view.pixels().map(|c| { let [r, g, b, a] = weighed(c); [r, g, b, 0.0, 0.0, a] }).collect();
    for (c, step) in [(3, 1), (4, w)] {
        // Change of brightness towards the next pixel, and whether both are known.
        let mut rough: Vec<[f32; 2]> = (0..w * h)
            .map(|i| {
                let j = i + step;
                if j >= w * h || step == 1 && j % w == 0 || kind[i] != Kind::Known || kind[j] != Kind::Known {
                    return [0.0; 2];
                }
                [(0..3).map(|c| px[i][c] - px[j][c]).sum::<f32>().abs() / 3.0, 1.0]
            })
            .collect();
        // Sums over a square: along the rows first, then along the columns.
        for (count, len, along, across) in [(h, w, 1, w), (w, h, w, 1)] {
            for line in 0..count {
                let old: Vec<_> = (0..len).map(|k| rough[line * across + k * along]).collect();
                let mut sum = [0.0; 2];
                for k in 0..len + AROUND {
                    for c in 0..2 {
                        if k < len { sum[c] += old[k][c] }
                        if k > 2 * AROUND { sum[c] -= old[k - 2 * AROUND - 1][c] }
                    }
                    if k >= AROUND { rough[line * across + (k - AROUND) * along] = sum }
                }
            }
        }
        for (px, [sum, n]) in px.iter_mut().zip(rough) {
            px[c] = ROUGH * sum / n.max(1.0);
        }
    }
    px
}

/// Colours differ at most this much from one pixel to the next on a plain background.
const PLAIN: i32 = 8;
/// Text differs at least this much from what is behind it.
const INK: i32 = 24;

/// Colours multiplied by their opacity, so that averages with empty pixels come out right.
fn weighed(c: &Rgba<u8>) -> [f32; 4] {
    let a = f32::from(c[3]);
    [f32::from(c[0]) * a / 255.0, f32::from(c[1]) * a / 255.0, f32::from(c[2]) * a / 255.0, a]
}

fn unweighed([r, g, b, a]: [f32; 4]) -> Rgba<u8> {
    let a = a.round();
    if a < 1.0 { Rgba([0; 4]) } else { Rgba([r * 255.0 / a, g * 255.0 / a, b * 255.0 / a, a].map(|v| v.round() as u8)) }
}

fn apart(a: &Rgba<u8>, b: &Rgba<u8>) -> i32 {
    (0..3).map(|c| (i32::from(a[c]) - i32::from(b[c])).abs()).max().unwrap_or(0)
}

fn median(some: &[Rgba<u8>]) -> Rgba<u8> {
    let mut out = Rgba([0, 0, 0, 255]);
    for c in 0..3 {
        let mut v: Vec<u8> = some.iter().map(|p| p[c]).collect();
        let half = v.len() / 2;
        out[c] = *v.select_nth_unstable(half).1;
    }
    out
}

/// Marks the pixels in `area` (x, y, width, height) that stand out from what is behind them,
/// as text does, and everything within `grow` pixels of those. None if nothing stands out.
/// shortcut: thin lines and small icons count as text too, and letters with strokes over about
/// 20 pixels do not; use real text recognition if that matters.
pub fn text(img: &RgbaImage, [x, y, w, h]: [u32; 4], grow: usize) -> Option<Vec<bool>> {
    const TILE: u32 = 8;
    const REACH: u32 = 20;
    let mut mask = vec![false; (w * h) as usize];
    for (ty, tx) in (y..y + h).step_by(TILE as usize).flat_map(|ty| (x..x + w).step_by(TILE as usize).map(move |tx| (ty, tx))) {
        let mut near: Vec<_> = (ty.saturating_sub(REACH)..(ty + TILE + REACH).min(img.height()))
            .step_by(3)
            .flat_map(|py| (tx.saturating_sub(REACH)..(tx + TILE + REACH).min(img.width())).step_by(3).map(move |px| (px, py)))
            .map(|(px, py)| *img.get_pixel(px, py))
            .collect();
        // On an empty layer everything stands out.
        let empty = near.iter().filter(|p| p[3] == 0).count() * 2 > near.len();
        near.retain(|p| p[3] == 255);
        if near.is_empty() && !empty {
            continue;
        }
        let behind = if empty { Rgba([0; 4]) } else { median(&near) };
        for (py, px) in (ty..(ty + TILE).min(y + h)).flat_map(|py| (tx..(tx + TILE).min(x + w)).map(move |px| (py, px))) {
            let p = img.get_pixel(px, py);
            mask[((py - y) * w + px - x) as usize] = p[3] > 0 && (empty || apart(p, &behind) >= INK);
        }
    }
    let (w, h) = (w as usize, h as usize);
    for (count, len, along, across) in [(h, w, 1, w), (w, h, w, 1)] {
        for line in 0..count {
            let old: Vec<_> = (0..len).map(|k| mask[line * across + k * along]).collect();
            for k in (0..len).filter(|&k| old[k]) {
                for near in k.saturating_sub(grow)..(k + grow + 1).min(len) { mask[line * across + near * along] = true }
            }
        }
    }
    mask.contains(&true).then_some(mask)
}

/// Lets the known colours flow into the unknown pixels, as evenly as they can.
fn flow(px: &mut [[f32; 4]], known: &[bool], w: usize, h: usize) {
    if !known.contains(&false) || w * h == 1 {
        return;
    }
    // Solve it at half the size first; that carries the colours across big holes.
    let (hw, hh) = (w.div_ceil(2), h.div_ceil(2));
    let mut sums = vec![([0.0; 4], 0.0); hw * hh];
    for i in (0..w * h).filter(|&i| known[i]) {
        let (sum, n) = &mut sums[i / w / 2 * hw + i % w / 2];
        for c in 0..4 { sum[c] += px[i][c] }
        *n += 1.0;
    }
    let half_known: Vec<_> = sums.iter().map(|s| s.1 > 0.0).collect();
    let mut half: Vec<_> = sums.iter().map(|(sum, n)| sum.map(|v| v / f32::max(*n, 1.0))).collect();
    flow(&mut half, &half_known, hw, hh);
    for i in (0..w * h).filter(|&i| !known[i]) {
        px[i] = half[i / w / 2 * hw + i % w / 2];
    }
    for round in 0..20 {
        for k in 0..w * h {
            let i = if round % 2 == 0 { k } else { w * h - 1 - k };
            if known[i] {
                continue;
            }
            let (x, y) = (i % w, i / w);
            let near = [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)];
            let n = near.iter().flatten().count() as f32;
            px[i] = [0, 1, 2, 3].map(|c| near.iter().flatten().map(|&j| px[j][c]).sum::<f32>() / n);
        }
    }
}

/// Which pixels along one side of a hole belong to a plain background. None if it is not plain.
/// Bits of text that the selection cut through are left out, so that they do not smear.
fn plain(side: &[Rgba<u8>]) -> Option<Vec<bool>> {
    let around = |i: usize, reach: usize| i.saturating_sub(reach)..(i + reach + 1).min(side.len());
    let clean: Vec<_> = (0..side.len()).map(|i| side[i][3] == 255 && apart(&side[i], &median(&side[around(i, 20)])) < INK).collect();
    // The soft rim of a letter is close to the background, but not part of it.
    let keep: Vec<_> = (0..side.len()).map(|i| clean[around(i, 2)].iter().all(|c| *c)).collect();
    let kept: Vec<_> = side.iter().zip(&keep).filter(|(_, k)| **k).map(|(p, _)| *p).collect();
    // One colour or an even gradient. Clouds are smooth too, but need texture.
    let third = kept.len() / 3;
    let even = third == 0 || {
        let [start, middle, end] = [0, third, kept.len() - third].map(|i| median(&kept[i..i + third]));
        (0..3).all(|c| (i32::from(start[c]) + i32::from(end[c]) - 2 * i32::from(middle[c])).abs() <= 2 * PLAIN)
    };
    (kept.len() * 2 >= side.len() && even && kept.windows(2).all(|p| apart(&p[0], &p[1]) <= PLAIN)).then_some(keep)
}

/// Fills `hole` (x, y, width, height; inside the picture), or only the text in it, and leaves
/// the rest alone. False, with nothing changed, if there is no text or nothing to fill it with,
/// or once `stop` is set.
pub fn fill(img: &mut RgbaImage, hole: [u32; 4], only_text: bool, stop: &AtomicBool) -> bool {
    let [x, y, w, h] = hole;
    if w == 0 || h == 0 {
        return false;
    }
    let mask = if only_text {
        let Some(mask) = text(img, hole, 2) else { return false };
        mask
    } else {
        vec![true; (w * h) as usize]
    };
    let hidden = |px: u32, py: u32| (x..x + w).contains(&px) && (y..y + h).contains(&py) && mask[((py - y) * w + px - x) as usize];

    // The hole with one pixel more on each side, where there is one.
    let (left, top) = (x.saturating_sub(1), y.saturating_sub(1));
    let (right, bottom) = ((x + w + 1).min(img.width()), (y + h + 1).min(img.height()));
    let (fw, fh) = ((right - left) as usize, (bottom - top) as usize);
    let at = |px: u32, py: u32| (py - top) as usize * fw + (px - left) as usize;
    // On a layer that is empty around here, emptiness is part of the picture.
    let around: Vec<_> = (top..bottom).flat_map(|py| (left..right).map(move |px| (px, py))).filter(|&(px, py)| !hidden(px, py)).map(|(px, py)| img.get_pixel(px, py)[3]).collect();
    let airy = around.iter().any(|a| *a < 255);
    let bare = airy && around.iter().all(|a| *a == 0);
    let mut known = vec![false; fw * fh];
    let calm = if bare {
        for (px, py) in (top..bottom).flat_map(|py| (left..right).map(move |px| (px, py))) { known[at(px, py)] = !hidden(px, py) }
        true
    } else if only_text {
        let (mut rough, mut n) = (0, 0);
        for (px, py) in (top..bottom).flat_map(|py| (left..right).map(move |px| (px, py))) {
            let p = img.get_pixel(px, py);
            known[at(px, py)] = (airy || p[3] == 255) && !hidden(px, py);
            if px > left && known[at(px, py)] && known[at(px, py) - 1] {
                n += 1;
                rough += i32::from(apart(p, img.get_pixel(px - 1, py)) > PLAIN / 2);
            }
        }
        airy || rough * 10 <= n
    } else {
        let mut sides: Vec<Vec<(u32, u32)>> = vec![];
        if top < y { sides.push((left..right).map(|px| (px, top)).collect()) }
        if bottom > y + h { sides.push((left..right).map(|px| (px, bottom - 1)).collect()) }
        if left < x { sides.push((top..bottom).map(|py| (left, py)).collect()) }
        if right > x + w { sides.push((top..bottom).map(|py| (right - 1, py)).collect()) }
        sides.iter().all(|side| {
            let colors: Vec<_> = side.iter().map(|&(px, py)| *img.get_pixel(px, py)).collect();
            let keep = plain(&colors);
            for (&(px, py), keep) in side.iter().zip(keep.iter().flatten()) { known[at(px, py)] = *keep }
            keep.is_some()
        })
    };
    if !calm || !known.contains(&true) {
        return copy_in(img, hole, hidden, airy, stop);
    }
    let view = imageops::crop_imm(img, left, top, right - left, bottom - top).to_image();
    let mut colors: Vec<_> = view.pixels().map(weighed).collect();
    flow(&mut colors, &known, fw, fh);
    for (px, py) in (y..y + h).flat_map(|py| (x..x + w).map(move |px| (px, py))).filter(|&(px, py)| hidden(px, py)) {
        img.put_pixel(px, py, unweighed(colors[at(px, py)]));
    }
    true
}

/// Fills the `hidden` pixels, all inside `hole`, with texture from around them, which on an
/// `airy` layer has empty parts.
/// False, with nothing changed, if there is no solid picture around to copy from.
///
/// shortcut: only the search and the tones use several cores, so a 4000×3000 hole still takes
/// seconds; split up `vote` and `Level::new` too if people fill such big ones.
fn copy_in(img: &mut RgbaImage, [x, y, w, h]: [u32; 4], hidden: impl Fn(u32, u32) -> bool, airy: bool, stop: &AtomicBool) -> bool {
    let margin = w.max(h).clamp(*NEAR.start(), *NEAR.end());
    let (left, top) = (x.saturating_sub(margin), y.saturating_sub(margin));
    let (right, bottom) = ((x + w + margin).min(img.width()), (y + h + margin).min(img.height()));
    let view = imageops::crop_imm(img, left, top, right - left, bottom - top).to_image();
    let kind: Vec<_> = view
        .enumerate_pixels()
        .map(|(px, py, c)| if hidden(px + left, py + top) { Kind::Hole } else if airy || c[3] == 255 { Kind::Known } else { Kind::Void })
        .collect();
    let px = measure(&view, &kind);
    let mut levels = vec![Level::new(view.width() as usize, view.height() as usize, px, kind)];
    if levels[0].sources.is_empty() {
        return false;
    }
    // Down to where the hole is about as thin as a patch.
    while w.min(h) >> (levels.len() - 1) > R as u32 {
        let next = levels[levels.len() - 1].half();
        if next.sources.len() < 50 {
            break;
        }
        levels.push(next);
    }

    let mut random = Random(0x9E37_79B9);
    let mut coarser: Option<(Level, Vec<usize>)> = None;
    while let Some(mut level) = levels.pop() {
        let any = |random: &mut Random| level.sources[random.below(level.sources.len())];
        let mut from = vec![0; level.px.len()];
        for &t in &level.targets {
            // Start from what the coarser level found here.
            let guess = coarser.as_ref().and_then(|(c, best)| {
                let (x, y) = (t % level.w, t / level.w);
                let s = best[y / 2 * c.w + x / 2];
                let s = (s / c.w * 2 + y % 2) * level.w + s % c.w * 2 + x % 2;
                (s < level.is_source.len() && level.is_source[s]).then_some(s)
            });
            from[t] = guess.unwrap_or_else(|| any(&mut random));
        }
        let first = coarser.is_none();
        if first {
            from = level.start();
        } else {
            let even = vec![0.0; level.px.len()];
            level.vote(&from, &even);
        }
        let wide = level.targets.len() <= FULL_SEARCH;
        let rounds = if first { 20 } else if wide { 6 } else { 2 };
        for round in 0..rounds {
            if stop.load(Ordering::Relaxed) {
                return false;
            }
            let cost = level.search(&mut from, wide, round % 2 == 1, &mut random);
            level.vote(&from, &cost);
        }
        coarser = Some((level, from));
    }
    let Some((mut level, from)) = coarser else { return false };
    match_tones(&mut level, &from);
    for (i, c) in level.px.iter().enumerate().filter(|(i, _)| level.kind[*i] == Kind::Hole) {
        let [r, g, b, _, _, a] = *c;
        img.put_pixel(left + (i % level.w) as u32, top + (i / level.w) as u32, unweighed([r, g, b, a]));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    static GO: AtomicBool = AtomicBool::new(false);

    #[test]
    fn stripes_carry_on_through_the_hole() {
        let stripes = RgbaImage::from_fn(120, 90, |x, _| if x / 6 % 2 == 0 { Rgba([20, 60, 200, 255]) } else { Rgba([240, 230, 90, 255]) });
        let mut img = stripes.clone();
        for (x, y) in (40..70).flat_map(|x| (30..55).map(move |y| (x, y))) {
            img.put_pixel(x, y, Rgba([255, 0, 0, 255]));
        }
        assert!(fill(&mut img, [38, 28, 34, 29], false, &GO));
        for (x, y, px) in img.enumerate_pixels() {
            let want = stripes.get_pixel(x, y);
            assert!((0..4).all(|c| px[c].abs_diff(want[c]) <= 12), "{x},{y}: {px:?} is not {want:?}");
        }
    }

    #[test]
    fn nothing_to_copy_changes_nothing() {
        let mut img = RgbaImage::from_pixel(60, 60, Rgba([9, 9, 9, 255]));
        let before = img.clone();
        assert!(!fill(&mut img, [0, 0, 60, 60], false, &GO));
        assert_eq!(img, before);
        let mut alone = RgbaImage::new(60, 60);
        alone.put_pixel(30, 30, Rgba([9, 9, 9, 255]));
        assert!(fill(&mut alone, [20, 20, 20, 20], false, &GO));
        assert!(alone.pixels().all(|p| p[3] == 0));
    }

    /// A gradient like a window's, with two "letters" of dark strokes on it.
    fn label() -> (RgbaImage, RgbaImage) {
        let plain = RgbaImage::from_fn(120, 60, |x, y| Rgba([200 + (x / 4) as u8, 210, 220 - (y / 4) as u8, 255]));
        let mut img = plain.clone();
        for (x, y) in [40, 48, 60, 68].into_iter().flat_map(|x| (20..36).flat_map(move |y| [(x, y), (x + 1, y)])) {
            img.put_pixel(x, y, Rgba([20, 20, 20, 255]));
        }
        (plain, img)
    }

    #[test]
    fn plain_backgrounds_take_no_letters_from_elsewhere() {
        let (plain, img) = label();
        // The second selection cuts through a letter that stays.
        for (hole, only_text) in [([30, 14, 25, 28], false), ([56, 14, 9, 28], false), ([30, 14, 60, 30], true)] {
            let mut out = img.clone();
            assert!(fill(&mut out, hole, only_text, &GO));
            let [x0, y0, w, h] = hole;
            for (x, y, px) in out.enumerate_pixels() {
                let inside = (x0..x0 + w).contains(&x) && (y0..y0 + h).contains(&y);
                let want = if inside { &plain } else { &img }.get_pixel(x, y);
                assert!(apart(px, want) <= if inside { 3 } else { 0 }, "{hole:?} {x},{y}: {px:?} is not {want:?}");
            }
        }
        assert!(!fill(&mut plain.clone(), [30, 14, 60, 30], true, &GO));

        // A line on an empty layer carries on, and does not fill the hole.
        let line = RgbaImage::from_fn(120, 60, |_, y| if (26..34).contains(&y) { Rgba([20, 20, 20, 255]) } else { Rgba([0; 4]) });
        let mut out = line.clone();
        assert!(fill(&mut out, [50, 12, 20, 36], false, &GO));
        assert!(out.enumerate_pixels().all(|(x, y, p)| p[3].abs_diff(line.get_pixel(x, y)[3]) < 40));

        // The same letters on an empty layer leave nothing behind.
        for only_text in [false, true] {
            let mut out = img.clone();
            for px in out.pixels_mut().filter(|p| p[0] != 20) { *px = Rgba([0; 4]) }
            assert!(fill(&mut out, [30, 14, 25, 28], only_text, &GO));
            assert!(out.enumerate_pixels().all(|(x, _, p)| (p[3] == 255) == (x >= 55 && img.get_pixel(x, 25)[0] == 20 && p[0] == 20)));
        }
    }
}
