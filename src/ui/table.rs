//! Column widths of a Rich table grid
//!
//! A port of Rich's `Table._calculate_column_widths` for grids whose columns
//! all wrap and have no fixed width (what the help screen's key tables use):
//! every column starts as wide as its widest cell; if that's too wide the
//! widest columns shrink first (`_collapse_widths`), and with `expand` the
//! spare width is shared out in proportion to the widths (`ratio_distribute`).

/// The width of each column, padding included
///
/// `widest` is each column's widest cell, padding included. The result adds
/// up to at most `max_width` (exactly, with `expand`), unless the columns
/// can't get any narrower.
pub fn column_widths(widest: &[usize], max_width: usize, expand: bool) -> Vec<usize> {
    if max_width < 1 {
        return vec![0; widest.len()];
    }
    // `_measure_column` caps each column at the table width; an empty column
    // still counts as 1 wide
    let mut widths: Vec<usize> = widest.iter().map(|&w| w.min(max_width).max(1)).collect();
    let mut table_width: usize = widths.iter().sum();

    if table_width > max_width {
        widths = collapse_widths(&widths, &vec![true; widths.len()], max_width);
        table_width = widths.iter().sum();
        // last resort: take the same from every column
        if table_width > max_width {
            let excess = table_width - max_width;
            widths = ratio_reduce(excess, &vec![1; widths.len()], &widths.clone(), &widths);
            table_width = widths.iter().sum();
        }
    }

    if table_width < max_width && expand {
        let extra = ratio_distribute(max_width - table_width, &widths);
        for (width, extra) in widths.iter_mut().zip(extra) {
            *width += extra;
        }
    }
    widths
}

/// Shrinks the widest columns that may wrap down towards the next widest
/// until the total fits, like Rich's `_collapse_widths`
pub(crate) fn collapse_widths(widths: &[usize], wrapable: &[bool], max_width: usize) -> Vec<usize> {
    let mut widths = widths.to_vec();
    let mut total: usize = widths.iter().sum();
    while total > 0 && total > max_width {
        let excess = total - max_width;
        let Some(widest) = widths
            .iter()
            .zip(wrapable)
            .filter(|(_, wraps)| **wraps)
            .map(|(w, _)| *w)
            .max()
        else {
            break;
        };
        let second = widths
            .iter()
            .zip(wrapable)
            .map(|(&w, &wraps)| if wraps && w != widest { w } else { 0 })
            .max()
            .unwrap_or(0);
        let difference = widest - second;
        let ratios: Vec<usize> = widths
            .iter()
            .zip(wrapable)
            .map(|(&w, &wraps)| usize::from(wraps && w == widest))
            .collect();
        if difference == 0 || ratios.iter().all(|&r| r == 0) {
            break;
        }
        let max_reduce = vec![excess.min(difference); widths.len()];
        widths = ratio_reduce(excess, &ratios, &max_reduce, &widths);
        total = widths.iter().sum();
    }
    widths
}

/// Rich's `ratio_reduce`: takes `total` away from `values` in proportion to
/// `ratios`, at most `maximums` from each
pub(crate) fn ratio_reduce(
    total: usize,
    ratios: &[usize],
    maximums: &[usize],
    values: &[usize],
) -> Vec<usize> {
    let ratios: Vec<usize> = ratios
        .iter()
        .zip(maximums)
        .map(|(&r, &m)| if m > 0 { r } else { 0 })
        .collect();
    let mut total_ratio: usize = ratios.iter().sum();
    if total_ratio == 0 {
        return values.to_vec();
    }
    let mut remaining = total;
    let mut result = Vec::with_capacity(values.len());
    for ((&ratio, &maximum), &value) in ratios.iter().zip(maximums).zip(values) {
        if ratio > 0 && total_ratio > 0 {
            let share = round_half_even(ratio as f64 * remaining as f64 / total_ratio as f64);
            let distributed = maximum.min(share);
            result.push(value.saturating_sub(distributed));
            remaining = remaining.saturating_sub(distributed);
            total_ratio -= ratio;
        } else {
            result.push(value);
        }
    }
    result
}

/// Rich's `ratio_distribute` with minimums: shares `total` out in proportion
/// to `ratios`, rounding up as it goes, each share at least its minimum
/// (`total` may be negative, as in Rich, when the minimums don't fit)
pub(crate) fn ratio_distribute_min(total: i64, ratios: &[usize], minimums: &[usize]) -> Vec<usize> {
    let ratios: Vec<usize> = ratios
        .iter()
        .zip(minimums)
        .map(|(&r, &m)| if m > 0 { r } else { 0 })
        .collect();
    let mut total_ratio: usize = ratios.iter().sum();
    let mut remaining = total;
    let mut result = Vec::with_capacity(ratios.len());
    for (&ratio, &minimum) in ratios.iter().zip(minimums) {
        let share = if total_ratio > 0 {
            let share = (ratio as f64 * remaining as f64 / total_ratio as f64).ceil() as i64;
            share.max(minimum as i64)
        } else {
            remaining
        };
        result.push(share.max(0) as usize);
        total_ratio -= ratio;
        remaining -= share;
    }
    result
}

/// Rich's `ratio_distribute` (without minimums): shares `total` out in
/// proportion to `ratios`, rounding up as it goes
pub(crate) fn ratio_distribute(total: usize, ratios: &[usize]) -> Vec<usize> {
    let mut total_ratio: usize = ratios.iter().sum();
    let mut remaining = total;
    let mut result = Vec::with_capacity(ratios.len());
    for &ratio in ratios {
        let share = if total_ratio > 0 {
            (ratio as f64 * remaining as f64 / total_ratio as f64).ceil() as usize
        } else {
            remaining
        };
        result.push(share);
        total_ratio -= ratio;
        remaining = remaining.saturating_sub(share);
    }
    result
}

/// Python's `round`, which rounds halves to the even neighbour
fn round_half_even(value: f64) -> usize {
    let floor = value.floor();
    let rounded = match value - floor {
        d if d > 0.5 => floor + 1.0,
        d if d < 0.5 => floor,
        _ if floor % 2.0 == 0.0 => floor,
        _ => floor + 1.0,
    };
    rounded.max(0.0) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    // key (8 + 1 padding), arrow (2 + 1), longest description (62)
    const HELP: [usize; 3] = [9, 3, 62];

    #[test]
    fn a_table_that_fits_takes_its_natural_widths() {
        assert_eq!(column_widths(&[3, 4], 10, false), [3, 4]);
    }

    #[test]
    fn expanding_shares_the_spare_width_by_ratio() {
        // the help screen at 200 columns
        assert_eq!(column_widths(&HELP, 152, true), [19, 7, 126]);
    }

    #[test]
    fn the_widest_column_shrinks_first() {
        // the help screen at 100 columns
        assert_eq!(column_widths(&HELP, 72, true), [9, 3, 60]);
    }

    #[test]
    fn columns_of_equal_width_shrink_together() {
        // the help screen at 30 columns; Python rounds 2.5 down to 2
        assert_eq!(column_widths(&HELP, 16, true), [7, 3, 6]);
    }

    #[test]
    fn rounding_matches_python() {
        assert_eq!(round_half_even(2.5), 2);
        assert_eq!(round_half_even(3.5), 4);
        assert_eq!(round_half_even(2.4), 2);
        assert_eq!(round_half_even(2.6), 3);
    }
}
