//! What a call costs, for the daily spending limit (Settings › Limits).
//!
//! Amounts are in millionths per million tokens, the unit of
//! [`crate::ModelInfo::price_in`]. Providers publish dollars and Hubio counts
//! euros: a dollar is counted as a euro, so the limit is reached slightly
//! early rather than late.

/// The price of a model.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Price {
    pub input: u64,
    pub output: u64,
    /// Input read from the provider's prompt cache.
    pub cache_read: u64,
    /// Input written to that cache.
    pub cache_write: u64,
}

/// The tokens of a call, as the provider counted them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tokens {
    /// Input that is neither read from nor written to the cache.
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
}

impl Price {
    /// A price without a cache discount.
    pub const fn flat(input: u64, output: u64) -> Self {
        Self {
            input,
            output,
            cache_read: input,
            cache_write: input,
        }
    }

    /// The highest of two prices, field by field.
    pub fn max(self, other: Self) -> Self {
        Self {
            input: self.input.max(other.input),
            output: self.output.max(other.output),
            cache_read: self.cache_read.max(other.cache_read),
            cache_write: self.cache_write.max(other.cache_write),
        }
    }

    pub fn cost(&self, tokens: &Tokens) -> u64 {
        [
            (tokens.input, self.input),
            (tokens.cache_read, self.cache_read),
            (tokens.cache_write, self.cache_write),
            (tokens.output, self.output),
        ]
        .into_iter()
        .fold(0u64, |sum, (count, price)| {
            sum.saturating_add(count.saturating_mul(price) / 1_000_000)
        })
    }
}

impl Tokens {
    /// All the input, cached or not: what fills the context window.
    pub fn all_input(&self) -> u64 {
        self.input
            .saturating_add(self.cache_read)
            .saturating_add(self.cache_write)
    }
}

/// An amount in dollars, as some providers return with each reply, in
/// millionths. Rounded up; a negative or absurd amount counts as 0.
pub fn dollars(amount: f64) -> u64 {
    if amount.is_finite() && amount > 0.0 {
        (amount * 1_000_000.0).ceil() as u64
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_input_costs_less() {
        let price = Price {
            input: 4_000_000,
            output: 20_000_000,
            cache_read: 200_000,
            cache_write: 5_000_000,
        };
        let tokens = Tokens {
            input: 1_000,
            cache_read: 100_000,
            cache_write: 2_000,
            output: 500,
        };
        assert_eq!(price.cost(&tokens), 4_000 + 20_000 + 10_000 + 10_000);
        assert_eq!(tokens.all_input(), 103_000);
        assert_eq!(dollars(0.0123), 12_300);
        assert_eq!(dollars(f64::NAN), 0);
        assert_eq!(dollars(-1.0), 0);
    }
}
