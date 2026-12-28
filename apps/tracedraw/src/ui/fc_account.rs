#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Account {
    pub customer: String,
    pub currency: String,
    /// Total in cents, or None if no price has been set.
    pub total: Option<u64>,
    pub payments: Vec<Payment>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Payment {
    pub amount: u64,
    pub note: String,
}

impl Account {
    pub fn paid(&self) -> u64 {
        self.payments
            .iter()
            .fold(0u64, |sum, payment| sum.saturating_add(payment.amount))
    }

    pub fn due(&self) -> Option<u64> {
        self.total.map(|total| total.saturating_sub(self.paid()))
    }

    pub fn receive(&mut self, amount: u64, note: &str) -> bool {
        if amount == 0 || self.payments.len() >= 50 || amount > self.due().unwrap_or(0) {
            return false;
        }
        self.payments.push(Payment {
            amount,
            note: note.chars().take(64).collect(),
        });
        true
    }
}

/// Accept ASCII digits with an optional one- or two-digit fractional part.
pub(super) fn parse_money(s: &str) -> Option<u64> {
    let (whole, cents) = match s.split_once('.') {
        Some((whole, fraction)) => {
            if !(1..=2).contains(&fraction.len()) || !fraction.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let value = fraction.parse::<u64>().ok()?;
            (
                whole,
                if fraction.len() == 1 {
                    value * 10
                } else {
                    value
                },
            )
        }
        None => (s, 0),
    };
    if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let units = whole.parse::<u64>().ok()?;
    if units > 999_999_999 {
        return None;
    }
    Some(units * 100 + cents)
}

pub(super) fn money(cents: u64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

/// Whole cents for an amount in the range [`parse_money`] accepts, else
/// None.
pub(super) fn cents(amount: f64) -> Option<u64> {
    let rounded = (amount * 100.0).round();
    (amount.is_finite() && (0.0..=999_999_999.99).contains(&amount)).then_some(rounded as u64)
}
