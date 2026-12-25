//! Conversion between host values (0 to 1 if continuous, the position from 0 for steps) and the values and text people read (docs/spec.md, chapter 5)

use crate::glue::{Curve, ParamInfo};

const FADER_OFF: f64 = -100.0;

/// Puts 0 to 1 on a scale with marks of 2^-40
fn tidy(x: f64) -> f64 {
    x + 6144.0 - 6144.0
}

/// Puts a value that is off 0 only because of the scale back to exactly 0. `slope` is the slope of the curve at 0
fn exact_zero(v: f64, slope: f64) -> f64 {
    if v.abs() < slope * 4.6e-13 { 0.0 } else { v }
}

impl ParamInfo {
    fn is_step(&self) -> bool {
        self.curve == Curve::Step
    }

    /// The upper limit of the host value
    pub(crate) fn host_max(&self) -> f64 {
        if self.is_step() { self.steps.len() as f64 - 1.0 } else { 1.0 }
    }

    /// The default if it is not finite, the end if it is out of range
    pub(crate) fn clean_host(&self, x: f64) -> f64 {
        if !x.is_finite() {
            return self.default_host();
        }
        let x = x.clamp(0.0, self.host_max());
        // steps are rounded down (the rule of CLAP). Keeps errors in the computing from making it one lower
        if self.is_step() { (x + 1.0e-6).floor() } else { x }
    }

    /// The value used for the sound and for saving. Turned into the value people read and back, it is the same number
    pub(crate) fn tidy_host(&self, x: f64) -> f64 {
        let x = self.clean_host(x);
        if self.is_step() { x } else { tidy(x) }
    }

    /// Many DAWs keep values in 32 bits. When one sends back the value it was told, the original finer value stays.
    /// Without this, only choosing a sound would leave every knob a little off from it
    #[inline]
    pub(crate) fn finer(now: f64, sent: f64) -> f64 {
        if f64::from(now as f32) == sent { now } else { sent }
    }

    /// Whether they differ only by rounding in the computing, which does not reach the sound
    pub(crate) fn same_host(&self, a: f64, b: f64) -> bool {
        self.tidy_host(a) == self.tidy_host(b)
    }

    pub(crate) fn default_host(&self) -> f64 {
        if self.is_step() { self.default } else { self.to_host(self.default) }
    }

    pub(crate) fn is_bypass(&self) -> bool {
        self.id == "volund.bypass"
    }

    pub(crate) fn to_plain(&self, x: f64) -> f64 {
        let range = self.max - self.min;
        match self.curve {
            Curve::Step => x,
            Curve::Lin if x >= 1.0 => self.max,
            Curve::Lin => exact_zero(self.min + x * range, range),
            Curve::Log | Curve::Skew if x <= 0.0 => self.min,
            Curve::Log | Curve::Skew if x >= 1.0 => self.max,
            Curve::Log => self.min * (self.max / self.min).powf(x),
            Curve::Skew => exact_zero(self.min + range * x.powf(self.k), -self.min * self.k / x),
            Curve::SymLog => {
                let u = 2.0 * x - 1.0;
                (self.max * ((1.0 + self.k).powf(u.abs()) - 1.0) / self.k).copysign(u)
            }
            Curve::Fader if x < 0.25 => FADER_OFF + 200.0 * x,
            Curve::Fader if x < 0.5 => -50.0 + 120.0 * (x - 0.25),
            Curve::Fader if x < 0.75 => -20.0 + 80.0 * (x - 0.5),
            Curve::Fader => 40.0 * (x - 0.75),
        }
    }

    pub(crate) fn to_host(&self, v: f64) -> f64 {
        if !v.is_finite() {
            return self.default_host();
        }
        let x = match self.curve {
            Curve::Step => return self.clean_host(v),
            Curve::Lin => (v - self.min) / (self.max - self.min),
            Curve::Log | Curve::Skew if v <= self.min => 0.0,
            Curve::Log => (v / self.min).ln() / (self.max / self.min).ln(),
            Curve::Skew => ((v - self.min) / (self.max - self.min)).powf(1.0 / self.k),
            Curve::SymLog => 0.5 + 0.5 * (((v.abs() / self.max).min(1.0) * self.k).ln_1p() / self.k.ln_1p()).copysign(v),
            Curve::Fader if v < -50.0 => (v - FADER_OFF) / 200.0,
            Curve::Fader if v < -20.0 => 0.25 + (v + 50.0) / 120.0,
            Curve::Fader if v < 0.0 => 0.5 + (v + 20.0) / 80.0,
            Curve::Fader => 0.75 + v / 40.0,
        };
        tidy(x.clamp(0.0, 1.0))
    }

    /// Turns dB into a gain. Off of a fader is 0
    pub(crate) fn plain_to_gain(&self, plain: f64) -> f64 {
        if self.curve == Curve::Fader && plain <= FADER_OFF {
            return 0.0;
        }
        (plain * 0.115_129_254_649_702_29).exp() // ln(10) / 20
    }

    /// The text to show
    pub(crate) fn format(&self, x: f64) -> String {
        let x = self.clean_host(x);
        if self.is_step() {
            return self.steps[x as usize].into();
        }
        match (self.min_label, self.max_label) {
            (Some(label), _) if x <= 0.0 => return label.into(),
            (_, Some(label)) if x >= 1.0 => return label.into(),
            _ => {}
        }
        // The unit can change with the rounded value (999.7 Hz → 1.00 kHz), so it goes through once more
        let (_, shown) = self.once(self.to_plain(x));
        let (s, _) = self.once(shown);
        // A value that shows the same as the end when rounded is shown with the text of the end (so that it is the same text when it is read back)
        for (label, end) in [(self.min_label, self.min), (self.max_label, self.max)] {
            if let Some(label) = label
                && s == self.once(end).0
            {
                return label.into();
            }
        }
        s
    }

    /// What is shown in one pass, and the value that text stands for
    fn once(&self, v: f64) -> (String, f64) {
        let a = v.abs();
        let (mut scale, mut unit) = (1.0, self.unit);
        let mut digits = if a >= 100.0 { 0 } else if a >= 10.0 { 1 } else { 2 };
        match unit {
            "Hz" if a >= 1000.0 => {
                (scale, unit) = (1000.0, "kHz");
                digits = if a >= 10000.0 { 1 } else { 2 };
            }
            "Hz" => digits = if a >= 100.0 { 0 } else { 1 },
            "ms" if a >= 1000.0 => (scale, unit, digits) = (1000.0, "s", 2),
            "dB" => digits = if self.max - self.min > 6.0 { 1 } else { 2 },
            "%" => digits = if self.max - self.min >= 50.0 { 0 } else { 1 },
            _ => {}
        }
        let steps = [1.0, 10.0, 100.0][digits];
        let shown = (v / scale * steps).round() / steps * scale;
        let mut s = fixed(v / scale, digits);
        if !unit.is_empty() {
            if unit != "%" {
                s.push(' ');
            }
            s.push_str(unit);
        }
        (s, shown)
    }

    /// Turns text back into a host value. Full-width digits and letters are read too
    pub(crate) fn parse(&self, text: &str) -> Option<f64> {
        let s = normalized(text);
        if s.is_empty() {
            return None;
        }
        if self.is_step() {
            return self.steps.iter().position(|step| s == normalized(step)).map(|i| i as f64);
        }
        if self.min_label.is_some_and(|label| s == normalized(label)) {
            return Some(0.0);
        }
        if self.max_label.is_some_and(|label| s == normalized(label)) {
            return Some(1.0);
        }
        let (v, rest) = number(&s)?;
        let scale = match (self.unit, rest) {
            (_, "") => 1.0,
            (unit, rest) if rest == normalized(unit) => 1.0,
            ("Hz", "k" | "khz") | ("ms", "s") => 1000.0,
            ("s", "ms") => return Some(self.to_host(v / 1000.0)),
            _ => return None,
        };
        Some(self.to_host(v * scale))
    }
}

/// The text with `digits` digits after the decimal point
fn fixed(v: f64, digits: usize) -> String {
    let scale = 10_u64.pow(digits as u32);
    let n = (v.abs() * scale as f64).round().min(9.0e15) as u64;
    let sign = if v < 0.0 && n != 0 { "-" } else { "" };
    if digits == 0 { format!("{sign}{n}") } else { format!("{sign}{}.{:0digits$}", n / scale, n % scale) }
}

/// Turns full-width letters, digits and symbols into half-width ones, takes off the spaces at both ends and makes it lower case
fn normalized(text: &str) -> String {
    let half = |c: char| match c {
        '！'..='～' => char::from((c as u32 - '！' as u32) as u8 + b'!'),
        '\u{2212}' => '-',
        '\u{3000}' => ' ',
        c => c,
    };
    let s: String = text.chars().map(half).collect();
    s.trim_matches([' ', '\t', '\r', '\n']).to_ascii_lowercase()
}

/// The number at the front, and the text after it. The decimal mark can be a point or a comma. "1,000" is one or a thousand depending on
/// the country, so it is not guessed, and gives None
fn number(s: &str) -> Option<(f64, &str)> {
    let (sign, digits) = match s.as_bytes().first()? {
        b'-' => (-1.0, &s[1..]),
        b'+' => (1.0, &s[1..]),
        _ => (1.0, s),
    };
    let (mut value, mut place) = (0.0, 1.0);
    let (mut any, mut point) = (false, false);
    let mut end = digits.len();
    for (i, c) in digits.char_indices() {
        match c {
            '0'..='9' => {
                value = value * 10.0 + f64::from(c as u32 - '0' as u32);
                if point {
                    place *= 10.0;
                }
                any = true;
            }
            '.' | ',' if !point => point = true,
            _ => {
                end = i;
                break;
            }
        }
    }
    let has_groups = digits[..end].split_once(',').is_some_and(|(whole, rest)| rest.len() == 3 && (1..=3).contains(&whole.len()) && !whole.starts_with('0'));
    if has_groups || digits[end..].starts_with(['.', ',']) {
        return None;
    }
    let v = sign * value / place;
    (any && v.is_finite()).then(|| (v, digits[end..].trim_start_matches(' ')))
}
