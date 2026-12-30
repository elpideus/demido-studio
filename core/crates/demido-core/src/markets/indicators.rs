//! The built-in indicators (DECISIONS M2, M17, M37): each a script of the engine's own, with what a person can set as
//! its inputs, so that a built-in one and one of the person's are the same thing to the chart and to an alert.

/// An indicator Demido has: an id, its name, what it tells, its source. The ids stay: layouts and settings hold them.
pub struct BuiltIn {
    pub id: &'static str,
    pub name: &'static str,
    /// `trend`, `momentum`, `spread` or `volume`: where it is in the list.
    pub kind: &'static str,
    pub about: &'static str,
    pub source: &'static str,
}

const fn one(id: &'static str, name: &'static str, kind: &'static str, about: &'static str, source: &'static str) -> BuiltIn {
    BuiltIn { id, name, kind, about, source }
}

pub const BUILT_IN: &[BuiltIn] = &[
    one(
        "ema20",
        "Moving average, exponential (EMA)",
        "trend",
        "The mean of the last prices, the newest counting most.",
        "//@version=6\nindicator(\"EMA\", overlay=true)\nlength = input.int(20, \"Length\", minval=1, maxval=1000)\nsource = input.source(close, \"Source\")\nplot(ta.ema(source, length), \"EMA\", color=input.color(color.orange, \"Colour\"))",
    ),
    one(
        "sma50",
        "Moving average, simple (SMA)",
        "trend",
        "The plain mean of the last prices.",
        "//@version=6\nindicator(\"SMA\", overlay=true)\nlength = input.int(50, \"Length\", minval=1, maxval=1000)\nsource = input.source(close, \"Source\")\nplot(ta.sma(source, length), \"SMA\", color=input.color(color.blue, \"Colour\"))",
    ),
    one(
        "wma",
        "Moving average, weighted (WMA)",
        "trend",
        "The mean of the last prices, weighted evenly from the oldest to the newest.",
        "//@version=6\nindicator(\"WMA\", overlay=true)\nlength = input.int(20, \"Length\", minval=1, maxval=1000)\nsource = input.source(close, \"Source\")\nplot(ta.wma(source, length), \"WMA\", color=input.color(color.teal, \"Colour\"))",
    ),
    one(
        "hma",
        "Moving average, Hull (HMA)",
        "trend",
        "A smooth mean that lags little.",
        "//@version=6\nindicator(\"HMA\", overlay=true)\nlength = input.int(20, \"Length\", minval=2, maxval=1000)\nsource = input.source(close, \"Source\")\nplot(ta.hma(source, length), \"HMA\", color=input.color(color.purple, \"Colour\"))",
    ),
    one(
        "vwma",
        "Moving average, by volume (VWMA)",
        "trend",
        "The mean of the last prices, each by how much was traded.",
        "//@version=6\nindicator(\"VWMA\", overlay=true)\nlength = input.int(20, \"Length\", minval=1, maxval=1000)\nplot(ta.vwma(close, length), \"VWMA\", color=input.color(color.aqua, \"Colour\"))",
    ),
    one(
        "supertrend",
        "Supertrend",
        "trend",
        "A line under a rise and over a fall; it changes sides when the trend does.",
        "//@version=6\nindicator(\"Supertrend\", overlay=true)\nlength = input.int(10, \"Length\", minval=1, maxval=500)\nfactor = input.float(3, \"Factor\", minval=0.1, maxval=50, step=0.1)\n[line, direction] = ta.supertrend(factor, length)\nplot(direction < 0 ? line : na, \"Up\", color=color.green)\nplot(direction > 0 ? line : na, \"Down\", color=color.red)",
    ),
    one(
        "sar",
        "Parabolic SAR",
        "trend",
        "Dots that follow the price and turn with it: where a stop could be.",
        "//@version=6\nindicator(\"Parabolic SAR\", overlay=true)\nstart = input.float(0.02, \"Start\", minval=0.001, maxval=1, step=0.01)\nstep = input.float(0.02, \"Step\", minval=0.001, maxval=1, step=0.01)\nmost = input.float(0.2, \"Highest\", minval=0.01, maxval=1, step=0.01)\nplot(ta.sar(start, step, most), \"SAR\", color=input.color(color.blue, \"Colour\"), style=plot.style_circles)",
    ),
    one(
        "ichimoku",
        "Ichimoku cloud",
        "trend",
        "Five lines from the highs and lows of three spans; the cloud is drawn up to the last candle.",
        "//@version=6\nindicator(\"Ichimoku\", overlay=true)\nshort = input.int(9, \"Conversion\", minval=1, maxval=500)\nmiddle = input.int(26, \"Base\", minval=1, maxval=500)\nlong = input.int(52, \"Span B\", minval=1, maxval=500)\nmoved = input.int(26, \"Moved by\", minval=0, maxval=500)\nconversion = (ta.highest(high, short) + ta.lowest(low, short)) / 2\nbase = (ta.highest(high, middle) + ta.lowest(low, middle)) / 2\nplot(conversion, \"Conversion\", color=color.blue)\nplot(base, \"Base\", color=color.maroon)\nplot((conversion + base) / 2, \"Span A\", color=color.green, offset=moved)\nplot((ta.highest(high, long) + ta.lowest(low, long)) / 2, \"Span B\", color=color.red, offset=moved)\nplot(close, \"Lagging\", color=color.gray, offset=-moved)",
    ),
    one(
        "adx",
        "Trend strength (ADX and DI)",
        "trend",
        "How strong the trend is, whichever way it goes, with the strength of each side.",
        "//@version=6\nindicator(\"ADX\")\nlength = input.int(14, \"DI length\", minval=1, maxval=500)\nsmooth = input.int(14, \"Smoothing\", minval=1, maxval=500)\n[plus, minus, adx] = ta.dmi(length, smooth)\nplot(adx, \"ADX\", color=color.orange)\nplot(plus, \"+DI\", color=color.green)\nplot(minus, \"-DI\", color=color.red)\nhline(25, \"A trend\")",
    ),
    one(
        "bb20",
        "Bollinger Bands",
        "spread",
        "The mean of the last prices, with a band as wide as they are spread.",
        "//@version=6\nindicator(\"Bollinger Bands\", overlay=true)\nlength = input.int(20, \"Length\", minval=1, maxval=1000)\nmult = input.float(2, \"Deviations\", minval=0.1, maxval=50, step=0.1)\nsource = input.source(close, \"Source\")\n[basis, upper, lower] = ta.bb(source, length, mult)\nplot(basis, \"Basis\", color=color.gray)\nplot(upper, \"Upper\", color=color.teal)\nplot(lower, \"Lower\", color=color.teal)",
    ),
    one(
        "keltner",
        "Keltner Channels",
        "spread",
        "A mean with a band of true ranges around it.",
        "//@version=6\nindicator(\"Keltner Channels\", overlay=true)\nlength = input.int(20, \"Length\", minval=1, maxval=1000)\nmult = input.float(2, \"Ranges\", minval=0.1, maxval=50, step=0.1)\n[basis, upper, lower] = ta.kc(close, length, mult)\nplot(basis, \"Basis\", color=color.gray)\nplot(upper, \"Upper\", color=color.blue)\nplot(lower, \"Lower\", color=color.blue)",
    ),
    one(
        "donchian",
        "Donchian Channels",
        "spread",
        "The highest and the lowest price of the last candles.",
        "//@version=6\nindicator(\"Donchian Channels\", overlay=true)\nlength = input.int(20, \"Length\", minval=1, maxval=1000)\nupper = ta.highest(high, length)\nlower = ta.lowest(low, length)\nplot(upper, \"Upper\", color=color.blue)\nplot((upper + lower) / 2, \"Middle\", color=color.orange)\nplot(lower, \"Lower\", color=color.blue)",
    ),
    one(
        "atr",
        "Average true range (ATR)",
        "spread",
        "How far the price moves in a candle, on average.",
        "//@version=6\nindicator(\"ATR\")\nlength = input.int(14, \"Length\", minval=1, maxval=1000)\nplot(ta.atr(length), \"ATR\", color=input.color(color.maroon, \"Colour\"))",
    ),
    one(
        "rsi14",
        "Relative strength (RSI)",
        "momentum",
        "How much of what moved lately moved up: over 70 is much bought, under 30 much sold.",
        "//@version=6\nindicator(\"RSI\")\nlength = input.int(14, \"Length\", minval=1, maxval=500)\nsource = input.source(close, \"Source\")\nupper = input.int(70, \"Upper line\", minval=1, maxval=100)\nlower = input.int(30, \"Lower line\", minval=0, maxval=99)\nplot(ta.rsi(source, length), \"RSI\", color=input.color(color.purple, \"Colour\"))\nhline(upper, \"Overbought\")\nhline(lower, \"Oversold\")",
    ),
    one(
        "macd",
        "MACD",
        "momentum",
        "How far a fast mean is from a slow one, with a mean of that.",
        "//@version=6\nindicator(\"MACD\")\nfast = input.int(12, \"Fast\", minval=1, maxval=500)\nslow = input.int(26, \"Slow\", minval=1, maxval=500)\nsmooth = input.int(9, \"Signal\", minval=1, maxval=500)\nsource = input.source(close, \"Source\")\n[macd, signal, rest] = ta.macd(source, fast, slow, smooth)\nplot(rest, \"Histogram\", color=color.gray, style=plot.style_columns)\nplot(macd, \"MACD\", color=color.blue)\nplot(signal, \"Signal\", color=color.orange)\nhline(0)",
    ),
    one(
        "stoch",
        "Stochastic",
        "momentum",
        "Where the price is between the lowest and the highest of the last candles.",
        "//@version=6\nindicator(\"Stochastic\")\nlength = input.int(14, \"Length\", minval=1, maxval=500)\nk = input.int(1, \"%K smoothing\", minval=1, maxval=100)\nd = input.int(3, \"%D smoothing\", minval=1, maxval=100)\nfast = ta.sma(ta.stoch(close, high, low, length), k)\nplot(fast, \"%K\", color=color.blue)\nplot(ta.sma(fast, d), \"%D\", color=color.orange)\nhline(80, \"Overbought\")\nhline(20, \"Oversold\")",
    ),
    one(
        "cci",
        "Commodity Channel Index (CCI)",
        "momentum",
        "How far the price is from its mean, by how far it usually is.",
        "//@version=6\nindicator(\"CCI\")\nlength = input.int(20, \"Length\", minval=1, maxval=500)\nplot(ta.cci(hlc3, length), \"CCI\", color=input.color(color.blue, \"Colour\"))\nhline(100)\nhline(-100)",
    ),
    one(
        "wpr",
        "Williams %R",
        "momentum",
        "How far under the highest of the last candles the price is.",
        "//@version=6\nindicator(\"Williams %R\")\nlength = input.int(14, \"Length\", minval=1, maxval=500)\nplot(ta.wpr(length), \"%R\", color=input.color(color.purple, \"Colour\"))\nhline(-20)\nhline(-80)",
    ),
    one(
        "roc",
        "Rate of change (ROC)",
        "momentum",
        "How much more the price is than some candles ago, in percent.",
        "//@version=6\nindicator(\"ROC\")\nlength = input.int(9, \"Length\", minval=1, maxval=500)\nplot(ta.roc(close, length), \"ROC\", color=input.color(color.blue, \"Colour\"))\nhline(0)",
    ),
    one(
        "vwap",
        "Volume-weighted price (VWAP)",
        "volume",
        "The mean price of the day so far, by how much was traded: for candles shorter than a day.",
        "//@version=6\nindicator(\"VWAP\", overlay=true)\nplot(ta.vwap(hlc3), \"VWAP\", color=input.color(color.blue, \"Colour\"))",
    ),
    one(
        "volma",
        "Volume and its average",
        "volume",
        "How much was traded in each candle, with the mean of the last ones.",
        "//@version=6\nindicator(\"Volume\")\nlength = input.int(20, \"Average of\", minval=1, maxval=1000)\nplot(volume, \"Volume\", color=color.gray, style=plot.style_columns)\nplot(ta.sma(volume, length), \"Average\", color=input.color(color.orange, \"Colour\"))",
    ),
    one(
        "obv",
        "On-balance volume (OBV)",
        "volume",
        "What was traded, added on a rise and taken off on a fall.",
        "//@version=6\nindicator(\"OBV\")\nplot(ta.obv, \"OBV\", color=input.color(color.blue, \"Colour\"))",
    ),
    one(
        "mfi",
        "Money Flow Index (MFI)",
        "volume",
        "The RSI of the money traded.",
        "//@version=6\nindicator(\"MFI\")\nlength = input.int(14, \"Length\", minval=1, maxval=500)\nplot(ta.mfi(hlc3, length), \"MFI\", color=input.color(color.purple, \"Colour\"))\nhline(80, \"Overbought\")\nhline(20, \"Oversold\")",
    ),
];

/// The source of a built-in one.
pub fn built_in(id: &str) -> Option<&'static BuiltIn> {
    BUILT_IN.iter().find(|b| b.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markets::{Candle, pine};
    use serde_json::json;

    fn bars(n: i64) -> Vec<Candle> {
        (0..n)
            .map(|i| {
                let p = 100.0 + (i as f64 / 7.0).sin() * 10.0 + i as f64 / 20.0;
                Candle { t: i * 3_600_000, o: p, h: p + 1.0, l: p - 1.0, c: p + (i % 3) as f64 / 3.0, v: 10.0 + (i % 5) as f64 }
            })
            .collect()
    }

    #[test]
    fn every_built_in_indicator_runs_and_draws_something() {
        let bars = bars(200);
        for b in BUILT_IN {
            let ran = pine::run(b.source, &bars).unwrap_or_else(|e| panic!("{}: {e}", b.id));
            assert!(ran.plots.iter().all(|p| p.values.len() == bars.len() && p.values.iter().any(|v| v.is_some())), "{}: a line with nothing in it", b.id);
        }
        // The names of the inputs are what they are set by: none twice.
        for b in BUILT_IN {
            let mut names: Vec<String> = pine::run(b.source, &bars).unwrap().inputs.into_iter().map(|i| i.name).collect();
            let all = names.len();
            names.sort();
            names.dedup();
            assert_eq!(names.len(), all, "{}", b.id);
        }
    }

    #[test]
    fn what_the_person_sets_is_what_it_is_worked_out_with() {
        let bars = bars(60);
        let ema = built_in("ema20").unwrap().source;
        let plain = pine::run(ema, &bars).unwrap();
        assert_eq!((plain.inputs[0].name.as_str(), &plain.inputs[0].value, plain.inputs[0].min), ("Length", &json!(20.0), Some(1.0)));
        assert_eq!(plain.inputs[1].kind, "source");
        let given = |v: serde_json::Value| v.as_object().unwrap().clone().into_iter().collect::<pine::Given>();
        let set = pine::run_given(ema, &bars, pine::Context::default(), &given(json!({ "Length": 5, "Source": "high", "Colour": "#112233" }))).unwrap();
        let high: Vec<f64> = bars.iter().map(|b| b.h).collect();
        let expected = crate::markets::ta::ema(&high, 5);
        assert_eq!(set.plots[0].values[59], Some(expected[59]));
        assert_eq!((set.plots[0].color.as_str(), &set.inputs[0].value, &set.inputs[0].default), ("#112233", &json!(5.0), &json!(20.0)));
        // Out of its bounds it is the nearest there is; of another kind, it is left as it was.
        let odd = pine::run_given(ema, &bars, pine::Context::default(), &given(json!({ "Length": -3, "Source": "weather", "Colour": "red" }))).unwrap();
        assert_eq!((&odd.inputs[0].value, &odd.inputs[1].value, odd.plots[0].color.as_str()), (&json!(1.0), &json!("close"), "#ff9800"));
    }
}
