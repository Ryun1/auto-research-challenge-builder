//! The mean a `decision = "pooled"` promotion is decided on: the geometric mean of
//! candidate/record over all of an attempt's runs, so that runs on different machines cannot
//! split.
//!
//! `exp` and `ln` round, and a mean that lies on the bar could land on either side of it. So
//! the mean is worked out exactly: the ratios' product is an integer times a power of two, and
//! the float returned is the last one on the record's side of its n-th root. That float decides
//! as the exact mean would against any bar that is itself a float and may be reached: with every
//! ratio on the bar it is the bar, and with any one of them a last digit short it falls short.

use std::cmp::Ordering;

/// `m × 2^e`, with `m` in little-endian limbs, the last one not zero.
struct Exact {
    m: Vec<u64>,
    e: i64,
}

impl Exact {
    fn one() -> Exact {
        Exact { m: vec![1], e: 0 }
    }

    /// Times `x`, which is finite and above zero.
    fn times(mut self, x: f64) -> Exact {
        let bits = x.to_bits();
        let (exp, frac) = ((bits >> 52 & 0x7ff) as i64, bits & ((1 << 52) - 1));
        // A subnormal has no implied leading bit.
        let (m, e) = if exp == 0 {
            (frac, -1074)
        } else {
            (frac | 1 << 52, exp - 1075)
        };
        let mut carry = 0u128;
        for limb in &mut self.m {
            carry += u128::from(*limb) * u128::from(m);
            *limb = carry as u64;
            carry >>= 64;
        }
        if carry > 0 {
            self.m.push(carry as u64);
        }
        self.e += e;
        self
    }

    /// The position of the highest bit, counted from 2^0.
    fn top(&self) -> i64 {
        let last = self
            .m
            .last()
            .map_or(0, |l| 64 - i64::from(l.leading_zeros()));
        self.m.len() as i64 * 64 - 64 + last + self.e
    }

    /// `m` shifted left by `by` bits.
    fn shifted(&self, by: usize) -> Vec<u64> {
        let mut out = vec![0; by / 64];
        let by = by % 64;
        let mut carry = 0;
        for limb in &self.m {
            out.push(limb << by | carry);
            carry = if by == 0 { 0 } else { limb >> (64 - by) };
        }
        if carry > 0 {
            out.push(carry);
        }
        out
    }

    fn cmp(&self, other: &Exact) -> Ordering {
        // With the highest bits level, the exponents differ by no more than the lengths do.
        self.top().cmp(&other.top()).then_with(|| {
            let e = self.e.min(other.e);
            let (a, b) = (
                self.shifted((self.e - e) as usize),
                other.shifted((other.e - e) as usize),
            );
            a.len()
                .cmp(&b.len())
                .then_with(|| a.iter().rev().cmp(b.iter().rev()))
        })
    }
}

/// The geometric mean of `ratios`, rounded toward the record: down when a higher score is
/// better, up when a lower one is. None when there are none, or one is not a finite number
/// above zero.
pub(crate) fn mean(ratios: &[f64], maximise: bool) -> Option<f64> {
    if ratios.is_empty() || !ratios.iter().all(|r| r.is_finite() && *r > 0.0) {
        return None;
    }
    let product = ratios.iter().fold(Exact::one(), |p, r| p.times(*r));
    let power = |x: f64| (0..ratios.len()).fold(Exact::one(), |p, _| p.times(x));
    let (low, high) = ratios
        .iter()
        .fold((f64::MAX, 0f64), |(l, h), r| (l.min(*r), h.max(*r)));
    // Near enough, then stepped to the largest float whose n-th power is not above the product.
    let logs = ratios.iter().map(|r| r.ln()).sum::<f64>();
    let mut x = (logs / ratios.len() as f64).exp().clamp(low, high);
    while x > low && power(x).cmp(&product).is_gt() {
        x = x.next_down();
    }
    while x < high && power(x.next_up()).cmp(&product).is_le() {
        x = x.next_up();
    }
    if !maximise && power(x).cmp(&product).is_lt() {
        x = x.next_up();
    }
    Some(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ratios around the bars challenges use, and the ends of the range.
    const SOME: [f64; 12] = [
        1.01,
        0.99,
        1.025,
        1.1,
        0.9,
        1.0,
        1.0 / 3.0,
        1.0258346838122532,
        3.481690164634191,
        f64::MIN_POSITIVE,
        5e-324,
        f64::MAX,
    ];

    #[test]
    fn equal_ratios_are_their_own_mean() {
        for x in SOME {
            for n in 1..=8 {
                for maximise in [true, false] {
                    assert_eq!(mean(&vec![x; n], maximise), Some(x), "{n} × {x}");
                }
            }
        }
    }

    /// One ratio a last digit short of the bar, the rest on it: short, in either direction.
    #[test]
    fn a_last_digit_short_is_short() {
        for bips in [1, 50, 100, 250, 1000] {
            for n in 2..=8 {
                let up = 1.0 + f64::from(bips) / 10_000.0;
                let mut r = vec![up; n];
                r[n - 1] = up.next_down();
                assert_eq!(mean(&r, true), Some(up.next_down()), "{bips} {n}");
                r[n - 1] = up.next_up();
                assert_eq!(mean(&r, true), Some(up), "{bips} {n}");
                let down = 1.0 - f64::from(bips) / 10_000.0;
                let mut r = vec![down; n];
                r[n - 1] = down.next_up();
                assert_eq!(mean(&r, false), Some(down.next_up()), "{bips} {n}");
                r[n - 1] = down.next_down();
                assert_eq!(mean(&r, false), Some(down), "{bips} {n}");
            }
        }
    }

    #[test]
    fn exact_roots_are_exact() {
        assert_eq!(mean(&[2.0, 0.5], true), Some(1.0));
        assert_eq!(mean(&[2.0, 0.5], false), Some(1.0));
        assert_eq!(mean(&[1.0, 2.0, 4.0], true), Some(2.0));
        assert_eq!(mean(&[1.25, 5.0], false), Some(2.5));
        assert_eq!(
            mean(&[f64::MAX, 1.0 / f64::MAX, 1.0], true),
            Some(1.0f64.next_down())
        );
        // 2^-1074 and 2^1022: the root is 2^-26.
        assert_eq!(mean(&[5e-324, 2f64.powi(1022)], true), Some(2f64.powi(-26)));
        // √2 is between two floats, one apart.
        let (d, u) = (mean(&[1.0, 2.0], true), mean(&[1.0, 2.0], false));
        assert_eq!(d.map(f64::next_up), u);
        assert!([d, u].contains(&Some(std::f64::consts::SQRT_2)));
    }

    /// A mean of any runs is between them, the same in any order, and its two roundings are at
    /// most one float apart.
    #[test]
    fn a_mean_does_not_depend_on_the_order() {
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        for i in 0..2000 {
            let r: Vec<f64> = (0..2 + i % 7)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    0.5 + (x >> 11) as f64 / (1u64 << 53) as f64
                })
                .collect();
            let (d, u) = (mean(&r, true).unwrap(), mean(&r, false).unwrap());
            assert!(d == u || d.next_up() == u, "{r:?}");
            assert!(
                r.iter().any(|v| *v <= d) && r.iter().any(|v| *v >= u),
                "{r:?}"
            );
            let back: Vec<f64> = r.iter().rev().copied().collect();
            assert_eq!((mean(&back, true), mean(&back, false)), (Some(d), Some(u)));
            let near = (r.iter().map(|v| v.ln()).sum::<f64>() / r.len() as f64).exp();
            assert!((near / d - 1.0).abs() < 1e-14, "{near} {d}");
        }
    }

    #[test]
    fn what_is_not_a_ratio_has_no_mean() {
        assert_eq!(mean(&[], true), None);
        for bad in [0.0, -0.0, -1.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(mean(&[1.02, bad], true), None, "{bad}");
            assert_eq!(mean(&[bad, 0.9, 0.9], false), None, "{bad}");
        }
    }
}
