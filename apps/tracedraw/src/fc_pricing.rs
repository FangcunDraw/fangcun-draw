#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Quote {
    pub total: f64,
    pub average: f64,
    pub profit: f64,
    pub margin: Option<f64>,
    pub discount: f64,
}

pub(crate) fn quote(
    cost: f64,
    fee: f64,
    markup: f64,
    minimum: f64,
    copies: u32,
    tiers: [(u32, f64); 2],
) -> Option<Quote> {
    if copies == 0
        || [cost, fee, markup, minimum]
            .iter()
            .any(|&v| !v.is_finite() || v < 0.0)
        || tiers.iter().any(|(_, rate)| !(0.0..=100.0).contains(rate))
        || (tiers[0].0 != 0 && tiers[0].0 == tiers[1].0)
    {
        return None;
    }

    let discount = tiers
        .iter()
        .filter(|&&(start, _)| start > 0 && copies >= start)
        .max_by_key(|&&(start, _)| start)
        .map_or(0.0, |&(_, rate)| rate);

    // Cost covers all copies. Add the one-time fee before markup.
    let base = cost + fee;
    let marked = base * (1.0 + markup / 100.0);
    if !marked.is_finite() {
        return None;
    }
    let cents = |amount: f64| (amount * 100.0).round() / 100.0;
    let total = cents((marked * ((100.0 - discount) / 100.0)).max(minimum));
    let average = cents(total / f64::from(copies));
    let profit = cents(total - base);
    let margin = (total > 0.0).then(|| profit / total * 100.0);
    if !total.is_finite()
        || !average.is_finite()
        || !profit.is_finite()
        || matches!(margin, Some(rate) if !rate.is_finite())
    {
        return None;
    }
    Some(Quote {
        total,
        average,
        profit,
        margin,
        discount,
    })
}
