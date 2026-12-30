//! Vertical light fitting for faces with measured baseline, x-height and cap overshoots.

#[cfg(not(feature = "light-hinting"))]
use rune_font::AutoHintMetrics;
#[cfg(feature = "light-hinting")]
use rune_font::hint::LightMetrics as AutoHintMetrics;
use rune_font::{F2Dot14, FontRef};
use rune_svg::Command;

pub(super) struct Grid {
    ppem: f32,
    stretch: f32,
    reference: [f32; 4],
    fitted: [f32; 4],
    overshoot: [f32; 2],
}

fn round_64(v: f32) -> f32 {
    (v * 64.).round() / 64.
}

fn fit_overshoot(v: f32) -> f32 {
    match round_64(v) {
        v if v < 0.5 => 0.,
        v if v <= 0.75 => 0.5,
        v => v,
    }
}

fn each_y(path: &mut [Command], mut f: impl FnMut(&mut f32)) {
    for cmd in path {
        match cmd {
            Command::MoveTo(p) | Command::LineTo(p) => f(&mut p.y),
            Command::QuadTo(a, p) => {
                f(&mut a.y);
                f(&mut p.y);
            }
            Command::CurveTo(a, b, p) => {
                f(&mut a.y);
                f(&mut b.y);
                f(&mut p.y);
            }
            Command::Close => {}
        }
    }
}

impl Grid {
    pub(super) fn measure(font: &FontRef<'_>, ppem: f32, coords: &[F2Dot14]) -> Option<Self> {
        Self::new(&AutoHintMetrics::from_font(font, ppem, coords))
    }

    pub(super) fn new(metrics: &AutoHintMetrics) -> Option<Self> {
        let [desc, base, x, cap, ..] = metrics.blue_zones() else {
            return None;
        };
        if desc.top
            || base.top
            || !x.top
            || !cap.top
            || base.ref_y != 0.
            || base.shoot_y >= 0.
            || x.shoot_y <= x.ref_y
            || cap.shoot_y <= cap.ref_y
        {
            return None;
        }
        let ppem = metrics.ppem();
        let scale = metrics.scale();
        // FreeType's light target biases the rounded x-height upward by 1/8 pixel.
        let reach = round_64(x.shoot_y * scale);
        let stretch = (reach + 40. / 64.).floor() / reach;
        if !stretch.is_finite() || stretch <= 0. || (stretch - 1.).abs() * ppem >= 2. {
            return None;
        }
        let reference = [desc.ref_y, 0., x.ref_y, cap.ref_y].map(|y| y * scale);
        let fitted = reference.map(|v| round_64(v * stretch).round());
        if fitted.windows(2).any(|w| w[0] >= w[1]) {
            return None;
        }
        Some(Self {
            ppem,
            stretch,
            reference,
            fitted,
            overshoot: [-base.shoot_y * scale, (cap.shoot_y - cap.ref_y) * scale],
        })
    }

    pub(super) fn fit(&self, path: &mut [Command]) {
        // Only move the outermost peak or valley in each zone. Moving an inner edge as
        // well would collapse a stem when both fall in the same capture range.
        let mut peaks = [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ];
        let mut top = f32::NEG_INFINITY;
        let tolerance = self.ppem / 60.;
        for contour in path.split_mut(|c| matches!(c, Command::Close)) {
            let (mut prev, mut last) = (None, None);
            each_y(contour, |&mut y| {
                prev = last;
                last = Some(y);
                top = top.max(y);
            });
            let (Some(mut p), Some(mut y)) = (prev, last) else {
                continue;
            };
            each_y(contour, |&mut n| {
                for (i, (&reference, edge)) in self.reference.iter().zip(&mut peaks).enumerate() {
                    if (y - reference).abs() > tolerance {
                        continue;
                    }
                    if i < 2 && y <= p && y <= n {
                        *edge = edge.min(y);
                    }
                    if i >= 2 && y >= p && y >= n {
                        *edge = edge.max(y);
                    }
                }
                p = y;
                y = n;
            });
        }
        let mut anchors = [(0., 0.); 4];
        let mut count = 0;
        let caps = top >= (self.reference[2] + self.reference[3]) * 0.5;
        let overshoot = self.overshoot[usize::from(caps)];
        for (i, y) in peaks.into_iter().enumerate() {
            if !y.is_finite() {
                continue;
            }
            let mut to = self.fitted[i];
            if i == 1 && y < -overshoot * 0.5 {
                to -= fit_overshoot(overshoot * self.stretch);
            }
            if i == 3 && y - self.reference[i] > self.overshoot[1] * 0.5 {
                to += fit_overshoot(self.overshoot[1] * self.stretch);
            }
            anchors[count] = (y, to);
            count += 1;
        }
        let anchors = &anchors[..count];
        if anchors.is_empty()
            || anchors
                .windows(2)
                .any(|a| a[0].0 >= a[1].0 || a[0].1 >= a[1].1)
        {
            return;
        }
        each_y(path, |v| *v = self.map(*v, anchors));
    }

    fn map(&self, y: f32, anchors: &[(f32, f32)]) -> f32 {
        let delta = |(from, to): (f32, f32)| to - from * self.stretch;
        let i = anchors.partition_point(|&(v, _)| v < y);
        let shift = if i == 0 {
            delta(anchors[0])
        } else if i == anchors.len() {
            delta(anchors[i - 1])
        } else {
            let (a, b) = (anchors[i - 1], anchors[i]);
            let span = b.0 - a.0;
            // Translate each stem with its edge. Bound both margins by the shorter
            // of the source and fitted gaps so interpolation stays monotone.
            let pad = (self.ppem * 0.08).min(span.min((b.1 - a.1) / self.stretch) * 0.35);
            let t = ((y - a.0 - pad) / (span - 2. * pad)).clamp(0., 1.);
            delta(a) * (1. - t) + delta(b) * t
        };
        y * self.stretch + shift
    }
}

#[cfg(test)]
#[path = "light_tests.rs"]
mod tests;
