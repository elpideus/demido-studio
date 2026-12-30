//! Indicators, worked out here (DECISIONS M2): each takes a series and gives one of the same length, with `NaN`
//! where there is not enough yet (Pine's `na`). As TradingView's `ta.*` work them out, so that a Pine script
//! gives the same numbers in Demido's engine for these.

/// The mean of the last `n`.
pub fn sma(x: &[f64], n: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; x.len()];
    if n == 0 {
        return out;
    }
    for i in (n - 1)..x.len() {
        let w = &x[i + 1 - n..=i];
        out[i] = if w.iter().any(|v| v.is_nan()) { f64::NAN } else { w.iter().sum::<f64>() / n as f64 };
    }
    out
}

/// An exponential mean with `alpha`, seeded with the plain mean of the first `n` that are there.
fn smoothed(x: &[f64], n: usize, alpha: f64) -> Vec<f64> {
    let mut out = vec![f64::NAN; x.len()];
    if n == 0 {
        return out;
    }
    let mut prev = f64::NAN;
    let mut seed = Vec::new();
    for (i, v) in x.iter().enumerate() {
        if v.is_nan() {
            continue;
        }
        if prev.is_nan() {
            seed.push(*v);
            if seed.len() == n {
                prev = seed.iter().sum::<f64>() / n as f64;
                out[i] = prev;
            }
        } else {
            prev = alpha * v + (1.0 - alpha) * prev;
            out[i] = prev;
        }
    }
    out
}

/// `ta.ema`: alpha = 2 / (n + 1).
pub fn ema(x: &[f64], n: usize) -> Vec<f64> {
    smoothed(x, n, 2.0 / (n as f64 + 1.0))
}

/// `ta.rma`, Wilder's: alpha = 1 / n.
pub fn rma(x: &[f64], n: usize) -> Vec<f64> {
    smoothed(x, n, 1.0 / n.max(1) as f64)
}

/// The population standard deviation of the last `n` (`ta.stdev`).
pub fn stdev(x: &[f64], n: usize) -> Vec<f64> {
    let means = sma(x, n);
    let mut out = vec![f64::NAN; x.len()];
    for i in 0..x.len() {
        if means[i].is_nan() {
            continue;
        }
        let w = &x[i + 1 - n..=i];
        out[i] = (w.iter().map(|v| (v - means[i]).powi(2)).sum::<f64>() / n as f64).sqrt();
    }
    out
}

/// `ta.rsi`: Wilder's smoothing of the gains and the losses.
pub fn rsi(x: &[f64], n: usize) -> Vec<f64> {
    let change = change(x, 1);
    let up: Vec<f64> = change.iter().map(|c| if c.is_nan() { f64::NAN } else { c.max(0.0) }).collect();
    let down: Vec<f64> = change.iter().map(|c| if c.is_nan() { f64::NAN } else { (-c).max(0.0) }).collect();
    let (u, d) = (rma(&up, n), rma(&down, n));
    u.iter()
        .zip(&d)
        .map(|(u, d)| {
            if u.is_nan() || d.is_nan() {
                f64::NAN
            } else if *d == 0.0 {
                100.0
            } else if *u == 0.0 {
                0.0
            } else {
                100.0 - 100.0 / (1.0 + u / d)
            }
        })
        .collect()
}

/// The highest of the last `n`.
pub fn highest(x: &[f64], n: usize) -> Vec<f64> {
    window(x, n, |w| w.iter().copied().fold(f64::NEG_INFINITY, f64::max))
}

/// The lowest of the last `n`.
pub fn lowest(x: &[f64], n: usize) -> Vec<f64> {
    window(x, n, |w| w.iter().copied().fold(f64::INFINITY, f64::min))
}

fn window(x: &[f64], n: usize, f: impl Fn(&[f64]) -> f64) -> Vec<f64> {
    let mut out = vec![f64::NAN; x.len()];
    if n == 0 {
        return out;
    }
    for i in (n - 1)..x.len() {
        let w = &x[i + 1 - n..=i];
        if !w.iter().any(|v| v.is_nan()) {
            out[i] = f(w);
        }
    }
    out
}

/// The value now less the value `n` bars back (`ta.change`).
pub fn change(x: &[f64], n: usize) -> Vec<f64> {
    (0..x.len()).map(|i| if i >= n { x[i] - x[i - n] } else { f64::NAN }).collect()
}

/// `x` shifted `n` bars back (`x[n]`).
pub fn back(x: &[f64], n: usize) -> Vec<f64> {
    (0..x.len()).map(|i| if i >= n { x[i - n] } else { f64::NAN }).collect()
}

/// `ta.crossover`: `a` was at or under `b`, and is over it now. 1 or 0.
pub fn crossover(a: &[f64], b: &[f64]) -> Vec<f64> {
    (0..a.len()).map(|i| if i > 0 && a[i] > b[i] && a[i - 1] <= b[i - 1] { 1.0 } else { 0.0 }).collect()
}

pub fn crossunder(a: &[f64], b: &[f64]) -> Vec<f64> {
    (0..a.len()).map(|i| if i > 0 && a[i] < b[i] && a[i - 1] >= b[i - 1] { 1.0 } else { 0.0 }).collect()
}

/// The true range, on the first bar how far it went (`ta.tr(true)`, which `ta.atr` takes).
pub fn tr(h: &[f64], l: &[f64], c: &[f64]) -> Vec<f64> {
    (0..h.len()).map(|i| if i == 0 { h[0] - l[0] } else { (h[i] - l[i]).max((h[i] - c[i - 1]).abs()).max((l[i] - c[i - 1]).abs()) }).collect()
}

/// The true range where there is a bar before (Pine's `ta.tr` without its `handle_na`): `ta.dmi` and `ta.kc` take this one.
pub fn tr_after_the_first(h: &[f64], l: &[f64], c: &[f64]) -> Vec<f64> {
    let mut out = tr(h, l, c);
    if let Some(first) = out.first_mut() {
        *first = f64::NAN;
    }
    out
}

/// `ta.wma`: weights n, n-1, … 1, the newest the heaviest.
pub fn wma(x: &[f64], n: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; x.len()];
    if n == 0 {
        return out;
    }
    let total = (n * (n + 1) / 2) as f64;
    for i in (n - 1)..x.len() {
        let w = &x[i + 1 - n..=i];
        out[i] = if w.iter().any(|v| v.is_nan()) { f64::NAN } else { w.iter().enumerate().map(|(k, v)| v * (k + 1) as f64).sum::<f64>() / total };
    }
    out
}

/// `ta.cum`: the running total, `na` read as nothing added.
pub fn cum(x: &[f64]) -> Vec<f64> {
    let mut total = 0.0;
    x.iter()
        .map(|v| {
            if !v.is_nan() {
                total += v;
            }
            total
        })
        .collect()
}

/// `ta.barssince`: bars since the condition last held (0 on a bar where it holds), `na` before it ever did.
pub fn barssince(cond: &[f64]) -> Vec<f64> {
    let mut last: Option<usize> = None;
    (0..cond.len())
        .map(|i| {
            if cond[i] != 0.0 && !cond[i].is_nan() {
                last = Some(i);
            }
            last.map_or(f64::NAN, |l| (i - l) as f64)
        })
        .collect()
}

/// `ta.valuewhen`: the source's value on the bar the condition held, `occurrence` times back (0: the latest).
pub fn valuewhen(cond: &[f64], src: &[f64], occurrence: usize) -> Vec<f64> {
    let mut seen: Vec<f64> = Vec::new();
    (0..cond.len())
        .map(|i| {
            if cond[i] != 0.0 && !cond[i].is_nan() {
                seen.push(src[i]);
            }
            if seen.len() > occurrence { seen[seen.len() - 1 - occurrence] } else { f64::NAN }
        })
        .collect()
}

/// `ta.vwma`: the mean of the last `n`, each by how much was traded.
pub fn vwma(x: &[f64], v: &[f64], n: usize) -> Vec<f64> {
    let xv: Vec<f64> = x.iter().zip(v).map(|(x, v)| x * v).collect();
    over(&sma(&xv, n), &sma(v, n))
}

/// `ta.hma`, Hull's.
pub fn hma(x: &[f64], n: usize) -> Vec<f64> {
    let (half, whole) = (wma(x, (n / 2).max(1)), wma(x, n));
    let twice: Vec<f64> = half.iter().zip(&whole).map(|(h, w)| 2.0 * h - w).collect();
    // The doubled mean has nothing at its beginning, which is not a hole in it.
    let from = twice.iter().position(|v| !v.is_nan()).unwrap_or(twice.len());
    let mut out = vec![f64::NAN; from];
    out.extend(wma(&twice[from..], ((n as f64).sqrt().floor() as usize).max(1)));
    out
}

/// One over the other, `na` where there is nothing to divide by.
fn over(a: &[f64], b: &[f64]) -> Vec<f64> {
    a.iter().zip(b).map(|(a, b)| if *b == 0.0 { f64::NAN } else { a / b }).collect()
}

/// `ta.roc`: how much more than `n` bars back, in percent.
pub fn roc(x: &[f64], n: usize) -> Vec<f64> {
    over(&change(x, n), &back(x, n)).iter().map(|r| r * 100.0).collect()
}

/// `ta.stoch`: where the source is between the lowest and the highest of the last `n`, in percent.
pub fn stoch(x: &[f64], h: &[f64], l: &[f64], n: usize) -> Vec<f64> {
    let (top, low) = (highest(h, n), lowest(l, n));
    (0..x.len()).map(|i| if top[i] == low[i] { f64::NAN } else { 100.0 * (x[i] - low[i]) / (top[i] - low[i]) }).collect()
}

/// `ta.cci`: how far from its mean, by its mean distance from it.
pub fn cci(x: &[f64], n: usize) -> Vec<f64> {
    let mean = sma(x, n);
    (0..x.len())
        .map(|i| {
            if mean[i].is_nan() {
                return f64::NAN;
            }
            let far = x[i + 1 - n..=i].iter().map(|v| (v - mean[i]).abs()).sum::<f64>() / n as f64;
            if far == 0.0 { f64::NAN } else { (x[i] - mean[i]) / (0.015 * far) }
        })
        .collect()
}

/// `ta.mfi`: the RSI of what was traded rather than of the price.
pub fn mfi(x: &[f64], v: &[f64], n: usize) -> Vec<f64> {
    let moved = change(x, 1);
    let side = |up: bool| -> Vec<f64> {
        (0..x.len())
            .map(|i| {
                if moved[i].is_nan() {
                    f64::NAN
                } else if (moved[i] > 0.0) == up && moved[i] != 0.0 {
                    x[i] * v[i]
                } else {
                    0.0
                }
            })
            .collect()
    };
    let (up, down) = (sma(&side(true), n), sma(&side(false), n));
    up.iter()
        .zip(&down)
        .map(|(u, d)| {
            if u.is_nan() || d.is_nan() {
                f64::NAN
            } else if *d == 0.0 {
                100.0
            } else {
                100.0 - 100.0 / (1.0 + u / d)
            }
        })
        .collect()
}

/// `ta.obv`: what was traded, added on a bar that rose and taken off on one that fell.
pub fn obv(c: &[f64], v: &[f64]) -> Vec<f64> {
    let moved = change(c, 1);
    cum(&(0..c.len())
        .map(|i| {
            if moved[i] > 0.0 {
                v[i]
            } else if moved[i] < 0.0 {
                -v[i]
            } else {
                0.0
            }
        })
        .collect::<Vec<_>>())
}

/// `ta.vwap`: the mean price of what was traded since the day began, in UTC.
pub fn vwap(x: &[f64], v: &[f64], t: &[i64]) -> Vec<f64> {
    let (mut money, mut amount, mut day) = (0.0, 0.0, i64::MIN);
    (0..x.len())
        .map(|i| {
            let today = t[i].div_euclid(86_400_000);
            if today != day {
                (money, amount, day) = (0.0, 0.0, today);
            }
            money += x[i] * v[i];
            amount += v[i];
            if amount == 0.0 { f64::NAN } else { money / amount }
        })
        .collect()
}

/// `ta.linreg`: where the straight line nearest to the last `n` is now, or was `offset` bars ago.
pub fn linreg(x: &[f64], n: usize, offset: usize) -> Vec<f64> {
    let k = n as f64;
    let (sx, sxx) = ((0..n).map(|i| i as f64).sum::<f64>(), (0..n).map(|i| (i * i) as f64).sum::<f64>());
    window(x, n, |w| {
        let (sy, sxy) = (w.iter().sum::<f64>(), w.iter().enumerate().map(|(i, v)| i as f64 * v).sum::<f64>());
        let slope = if n > 1 { (k * sxy - sx * sy) / (k * sxx - sx * sx) } else { 0.0 };
        (sy - slope * sx) / k + slope * (k - 1.0 - offset as f64)
    })
}

/// `ta.dmi`: how strong the moves up are, how strong those down, and how strong the trend is (ADX).
pub fn dmi(h: &[f64], l: &[f64], c: &[f64], n: usize, smooth: usize) -> [Vec<f64>; 3] {
    let (up, down) = (change(h, 1), change(l, 1));
    let plus: Vec<f64> = (0..h.len())
        .map(|i| {
            if up[i].is_nan() {
                f64::NAN
            } else if up[i] > -down[i] && up[i] > 0.0 {
                up[i]
            } else {
                0.0
            }
        })
        .collect();
    let minus: Vec<f64> = (0..h.len())
        .map(|i| {
            if down[i].is_nan() {
                f64::NAN
            } else if -down[i] > up[i] && -down[i] > 0.0 {
                -down[i]
            } else {
                0.0
            }
        })
        .collect();
    let range = rma(&tr_after_the_first(h, l, c), n);
    let of = |x: &[f64]| -> Vec<f64> { over(&rma(x, n), &range).iter().map(|v| v * 100.0).collect() };
    let (plus, minus) = (of(&plus), of(&minus));
    let apart: Vec<f64> = plus.iter().zip(&minus).map(|(p, m)| if p + m == 0.0 { 0.0 } else { (p - m).abs() / (p + m) }).collect();
    let adx = rma(&apart, smooth).iter().map(|v| v * 100.0).collect();
    [plus, minus, adx]
}

/// `ta.supertrend`: the line under a rise or over a fall, `factor` true ranges away, and which it is (-1 under a rise, 1
/// over a fall, as Pine has it).
pub fn supertrend(h: &[f64], l: &[f64], c: &[f64], factor: f64, n: usize) -> [Vec<f64>; 2] {
    let range = rma(&tr(h, l, c), n);
    let (mut line, mut side) = (vec![f64::NAN; c.len()], vec![f64::NAN; c.len()]);
    let (mut over, mut under) = (f64::NAN, f64::NAN);
    for i in 0..c.len() {
        if range[i].is_nan() {
            continue;
        }
        let middle = (h[i] + l[i]) / 2.0;
        let (top, low) = (middle + factor * range[i], middle - factor * range[i]);
        let first = over.is_nan();
        let last = if first { f64::NAN } else { c[i - 1] };
        let (was_over, was_under) = (over, under);
        under = if first || low > was_under || last < was_under { low } else { was_under };
        over = if first || top < was_over || last > was_over { top } else { was_over };
        side[i] = if first {
            1.0
        } else if side[i - 1] == 1.0 {
            if c[i] > over { -1.0 } else { 1.0 }
        } else if c[i] < under {
            1.0
        } else {
            -1.0
        };
        line[i] = if side[i] < 0.0 { under } else { over };
    }
    [line, side]
}

/// `ta.sar`: Wilder's stop that follows a trend and turns with it. In TradingView's order: whether the price went through
/// the stop is asked before the stop is held outside the two bars before, else some turns come a bar late, or never.
pub fn sar(h: &[f64], l: &[f64], c: &[f64], start: f64, step: f64, most: f64) -> Vec<f64> {
    let mut out = vec![f64::NAN; c.len()];
    if c.len() < 2 {
        return out;
    }
    let mut rising = c[1] > c[0];
    let (mut far, mut stop, mut speed) = if rising { (h[1], l[0], start) } else { (l[1], h[0], start) };
    for i in 1..c.len() {
        stop += speed * (far - stop);
        if if rising { stop > l[i] } else { stop < h[i] } {
            rising = !rising;
            (stop, far) = if rising { (l[i].min(far), h[i]) } else { (h[i].max(far), l[i]) };
            speed = start;
        } else if i > 1 && if rising { h[i] > far } else { l[i] < far } {
            far = if rising { h[i] } else { l[i] };
            speed = (speed + step).min(most);
        }
        let before = i.saturating_sub(2);
        stop = if rising { stop.min(l[i - 1]).min(l[before]) } else { stop.max(h[i - 1]).max(h[before]) };
        out[i] = stop;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: &[f64], b: &[f64]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x.is_nan() && y.is_nan()) || (x - y).abs() < 1e-9)
    }

    #[test]
    fn means_and_spreads_are_worked_out_as_pine_works_them_out() {
        let x = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        assert!(close(&sma(&x, 3), &[f64::NAN, f64::NAN, 2.0, 3.0, 4.0, 5.0]));
        // Seeded with the mean of the first three (2), then alpha = 0.5.
        assert!(close(&ema(&x, 3), &[f64::NAN, f64::NAN, 2.0, 3.0, 4.0, 5.0]));
        assert!(close(&rma(&x, 2), &[f64::NAN, 1.5, 2.25, 3.125, 4.0625, 5.03125]));
        let s = stdev(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0], 8);
        assert!((s[7] - 2.0).abs() < 1e-12, "{s:?}");
        assert!(close(&highest(&x, 2), &[f64::NAN, 2.0, 3.0, 4.0, 5.0, 6.0]));
        assert!(close(&change(&x, 2), &[f64::NAN, f64::NAN, 2.0, 2.0, 2.0, 2.0]));
        assert!(close(&crossover(&[1.0, 3.0, 2.0], &[2.0, 2.0, 2.0]), &[0.0, 1.0, 0.0]));
        // (1·1 + 2·2 + 3·3) / 6
        assert!(close(&wma(&x, 3), &[f64::NAN, f64::NAN, 14.0 / 6.0, 20.0 / 6.0, 26.0 / 6.0, 32.0 / 6.0]));
        assert!(close(&cum(&[1.0, f64::NAN, 2.0]), &[1.0, 1.0, 3.0]));
        assert!(close(&barssince(&[0.0, 1.0, 0.0, 0.0, 1.0]), &[f64::NAN, 0.0, 1.0, 2.0, 0.0]));
        assert!(close(&valuewhen(&[1.0, 0.0, 1.0, 0.0], &x[..4], 1), &[f64::NAN, f64::NAN, 1.0, 1.0]));
    }

    #[test]
    fn rsi_is_all_the_way_up_when_nothing_fell_and_halfway_when_it_rose_and_fell_alike() {
        let up: Vec<f64> = (0..20).map(|i| i as f64).collect();
        assert_eq!(rsi(&up, 14)[19], 100.0);
        let saw: Vec<f64> = (0..40).map(|i| if i % 2 == 0 { 10.0 } else { 11.0 }).collect();
        let r = rsi(&saw, 14);
        assert!((r[39] - 50.0).abs() < 5.0, "{}", r[39]);
        assert!(r[13].is_nan() && !r[14].is_nan());
    }

    #[test]
    fn the_indicators_people_look_for_are_worked_out_as_their_makers_wrote_them() {
        let x = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let v = [1.0, 1.0, 2.0, 1.0, 1.0, 2.0];
        // (2·1 + 3·2 + 4·1) / 4, and so on.
        assert!(close(&vwma(&x, &v, 3), &[f64::NAN, f64::NAN, 9.0 / 4.0, 12.0 / 4.0, 15.0 / 4.0, 21.0 / 4.0]));
        // Hull's follows a straight rise without a lag.
        let h = hma(&(0..40).map(|i| i as f64).collect::<Vec<_>>(), 9);
        assert!((h[39] - 39.0).abs() < 1.0 && h[5].is_nan(), "{h:?}");
        assert!(close(&roc(&[10.0, 11.0, 9.9], 1), &[f64::NAN, 10.0, -10.0]));
        assert!(close(&stoch(&[1.0, 2.0, 1.5], &[1.0, 2.0, 2.0], &[1.0, 1.0, 1.0], 2), &[f64::NAN, 100.0, 50.0]));
        assert!(close(&obv(&[1.0, 2.0, 2.0, 1.0], &[5.0, 6.0, 7.0, 8.0]), &[0.0, 6.0, 6.0, -2.0]));
        // A new day begins anew.
        let day = 86_400_000;
        assert!(close(&vwap(&[10.0, 20.0, 5.0], &[1.0, 3.0, 2.0], &[0, 1, day]), &[10.0, 17.5, 5.0]));
        assert!(close(&linreg(&x, 3, 0), &[f64::NAN, f64::NAN, 3.0, 4.0, 5.0, 6.0]));
        assert!(close(&linreg(&x, 3, 1), &[f64::NAN, f64::NAN, 2.0, 3.0, 4.0, 5.0]));
        // Only rises: money only came in, and the trend is as strong as it can be.
        let (h, l, c): (Vec<f64>, Vec<f64>, Vec<f64>) = ((0..60).map(|i| i as f64 + 1.0).collect(), (0..60).map(|i| i as f64).collect(), (0..60).map(|i| i as f64 + 0.5).collect());
        assert_eq!(mfi(&c, &vec![1.0; 60], 14)[59], 100.0);
        let [plus, minus, adx] = dmi(&h, &l, &c, 14, 14);
        assert!(plus[59] > 60.0 && minus[59] == 0.0 && (adx[59] - 100.0).abs() < 1e-6, "{} {} {}", plus[59], minus[59], adx[59]);
        let [line, side] = supertrend(&h, &l, &c, 3.0, 10);
        assert!(side[59] == -1.0 && line[59] < c[59] && line[59] > c[40], "under a rise: {} {}", line[59], side[59]);
        let stop = sar(&h, &l, &c, 0.02, 0.02, 0.2);
        assert!(stop[59] < l[59] && stop[59] > stop[30]);
        assert!((cci(&x, 3)[5] - 100.0).abs() < 1e-9);
    }

    #[test]
    fn the_stop_turns_on_the_bar_tradingview_turns_it_on() {
        // Worked out with the source TradingView gives for `ta.sar`. On the fifth bar the stop comes down to 11.8, under the
        // high of 12: it turns there. Held outside the two bars before first (12.5), it would not.
        let h = [11.0, 12.0, 12.5, 10.5, 12.0, 13.5, 14.5, 16.0, 16.5];
        let l = [9.0, 10.5, 11.5, 9.0, 10.0, 12.5, 13.0, 14.0, 15.0];
        let c = [10.0, 11.0, 12.0, 10.0, 11.0, 13.0, 14.0, 15.0, 16.0];
        let stop = sar(&h, &l, &c, 0.2, 0.2, 0.6);
        assert!(close(&stop, &[f64::NAN, 9.0, 9.0, 12.5, 9.0, 9.0, 10.0, 12.5, 13.0]), "{stop:?}");
        assert!(sar(&h[..1], &l[..1], &c[..1], 0.02, 0.02, 0.2)[0].is_nan() && sar(&[], &[], &[], 0.02, 0.02, 0.2).is_empty());
    }

    #[test]
    fn the_first_bar_has_a_true_range_only_where_it_is_asked_for() {
        let (h, l, c) = ([12.0, 13.0, 16.0], [10.0, 11.0, 14.0], [11.0, 12.0, 15.0]);
        assert_eq!(tr(&h, &l, &c), [2.0, 2.0, 4.0]);
        assert!(close(&tr_after_the_first(&h, &l, &c), &[f64::NAN, 2.0, 4.0]) && tr_after_the_first(&[], &[], &[]).is_empty());
        // So the strength of a trend begins a bar later, with the moves, which need a bar before too.
        let [plus, _, _] = dmi(&h, &l, &c, 2, 1);
        assert!(plus[1].is_nan() && (plus[2] - 100.0 * 2.0 / 3.0).abs() < 1e-9, "{plus:?}");
    }
}
