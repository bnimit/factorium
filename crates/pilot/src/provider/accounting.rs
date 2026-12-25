//! Inference only. Account funding fees never enter token rates.
//! One millionth of a USD micro-unit is the common denominator.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Extras {
    pub cache_read_tokens: u64,
    pub cache_read_micros_per_million: u64,
    pub cache_write_tokens: u64,
    pub cache_write_micros_per_million: u64,
    pub request_micros: u64,
    pub extra_units: u64,
    pub extra_micros_per_unit: u64,
}
impl Extras {
    /// Output already includes reasoning. Cache allowances are additional
    /// tokens, never a discount against the maximum uncached input.
    pub fn total(&self, input: (u64, u64), output: (u64, u64)) -> Result<i64> {
        let mut cost = u128::from(self.request_micros) * 1_000_000;
        for (amount, rate) in [
            input,
            output,
            (self.cache_read_tokens, self.cache_read_micros_per_million),
            (self.cache_write_tokens, self.cache_write_micros_per_million),
        ] {
            ensure!(amount == 0 || rate > 0, "missing rate");
            cost = cost
                .checked_add(u128::from(amount) * u128::from(rate))
                .context("cost overflow")?;
        }
        ensure!(
            self.extra_units == 0 || self.extra_micros_per_unit > 0,
            "missing extra rate"
        );
        let extras = u128::from(self.extra_units) * u128::from(self.extra_micros_per_unit);
        Ok(cost
            .div_ceil(1_000_000)
            .checked_add(extras)
            .context("cost overflow")?
            .try_into()?)
    }
}

/// A single offline reservation. Held units still count against the original limit.
#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TrialBalance {
    pub reserved: i64,
    pub held: i64,
    pub settled: i64,
}
impl TrialBalance {
    pub fn reserve(used: i64, amount: i64, limit: i64) -> Result<Self> {
        ensure!(used >= 0 && amount > 0 && used.checked_add(amount).is_some_and(|n| n <= limit));
        Ok(Self {
            reserved: amount,
            ..Self::default()
        })
    }
    pub fn stop(&mut self) {
        self.reserved = 0;
    }
    pub fn hold(&mut self) -> Result<()> {
        ensure!(self.reserved > 0 && self.held == 0);
        self.held = std::mem::take(&mut self.reserved);
        Ok(())
    }
    pub fn settle(&mut self, verified: i64) -> Result<()> {
        ensure!(self.held > 0 && (0..=self.held).contains(&verified));
        self.settled = verified;
        self.held = 0;
        Ok(())
    }
}

#[test]
fn stop_preserves_unknown_charge() {
    assert!(TrialBalance::reserve(i64::MAX, 1, i64::MAX).is_err());
    let mut b = TrialBalance::reserve(3, 7, 10).unwrap();
    b.hold().unwrap();
    b.stop();
    assert!(b.settle(8).is_err());
    assert_eq!(b.held, 7);
    b.settle(4).unwrap();
    assert!(b.settle(0).is_err());
    assert_eq!(b.settled, 4);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_once_and_reject_unbounded_dimensions() {
        let extras = Extras {
            cache_read_tokens: 1,
            cache_read_micros_per_million: 1,
            cache_write_tokens: 1,
            cache_write_micros_per_million: 1,
            request_micros: 2,
            extra_units: 3,
            extra_micros_per_unit: 2,
        };
        assert_eq!(extras.total((1, 999_997), (1, 1)).unwrap(), 9);
        assert_eq!(extras.total((1, 999_998), (1, 1)).unwrap(), 10);
        assert!(
            extras
                .total((u64::MAX, u64::MAX), (u64::MAX, u64::MAX))
                .is_err()
        );
        assert!(
            Extras {
                extra_units: 1,
                ..Default::default()
            }
            .total((0, 0), (0, 0))
            .is_err()
        );
        assert!(serde_json::from_str::<Extras>(r#"{"request_cents":1}"#).is_err());
    }
}
