//! Money in paise: splitting, balances, settle transfers. Port of lib/splitlib/ledger.py.

use std::collections::{BTreeMap, HashMap, HashSet};

/// '1,234.5' / '₹99' -> 123450 / 9900. Err for anything else, including 0 or negatives.
pub fn paise(text: &str) -> Result<i64, String> {
    let digits: String = text
        .chars()
        .filter(|c| *c != '₹' && *c != ',' && !c.is_whitespace())
        .collect();
    let err = || format!("not an amount: {text:?}");
    if digits.is_empty() {
        return Err(err());
    }
    let (whole, frac) = match digits.split_once('.') {
        Some((w, f)) => (w, f),
        None => (digits.as_str(), ""),
    };
    if whole.is_empty() || whole.len() > 9 || !whole.bytes().all(|b| b.is_ascii_digit()) {
        return Err(err());
    }
    if !frac.is_empty() && (frac.len() > 2 || !frac.bytes().all(|b| b.is_ascii_digit())) {
        return Err(err());
    }
    let whole_v: i64 = whole.parse().map_err(|_| err())?;
    let frac_v: i64 = if frac.is_empty() {
        0
    } else {
        let mut f = frac.to_string();
        while f.len() < 2 {
            f.push('0');
        }
        f.parse().map_err(|_| err())?
    };
    let value = whole_v * 100 + frac_v;
    if value <= 0 {
        return Err("amount must be more than zero".into());
    }
    Ok(value)
}

/// Paise -> '₹1,23,456.78' (Indian grouping); whole rupees drop the .00.
pub fn rupees(p: i64) -> String {
    let sign = if p < 0 { "-" } else { "" };
    let a = p.unsigned_abs();
    let (whole, frac) = (a / 100, a % 100);
    let s = whole.to_string();
    let grouped = if s.len() > 3 {
        let (head, tail) = s.split_at(s.len() - 3);
        let mut out = String::new();
        let hb = head.as_bytes();
        // Indian grouping: first group 1-2 digits, then pairs.
        let first = if hb.len() % 2 == 0 { 2 } else { 1 };
        out.push_str(&head[..first]);
        let mut i = first;
        while i < head.len() {
            out.push(',');
            out.push_str(&head[i..i + 2]);
            i += 2;
        }
        out.push(',');
        out.push_str(tail);
        out
    } else {
        s
    };
    if frac == 0 {
        format!("{sign}₹{grouped}")
    } else {
        format!("{sign}₹{grouped}.{frac:02}")
    }
}

fn proportional(total: i64, weights: &[i64]) -> Result<Vec<i64>, String> {
    let whole: i64 = weights.iter().sum();
    if whole <= 0 {
        return Err("shares are too small to split".into());
    }
    let mut parts: Vec<i64> = weights.iter().map(|w| total * w / whole).collect();
    let mut order: Vec<usize> = (0..weights.len()).collect();
    order.sort_by(|&a, &b| {
        let ra = (total * weights[a] % whole).abs();
        let rb = (total * weights[b] % whole).abs();
        rb.cmp(&ra).then(a.cmp(&b))
    });
    let mut left = total - parts.iter().sum::<i64>();
    for &i in &order {
        if left <= 0 {
            break;
        }
        parts[i] += 1;
        left -= 1;
    }
    Ok(parts)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    Equal,
    Exact,
    Shares,
    Percent,
}

/// {member_id: paise} for one bill.
pub fn split(
    total: i64,
    member_ids: &[i64],
    how: How,
    values: Option<&[f64]>,
) -> Result<BTreeMap<i64, i64>, String> {
    if member_ids.is_empty() {
        return Err("pick at least one person".into());
    }
    let uniq: HashSet<i64> = member_ids.iter().copied().collect();
    if uniq.len() != member_ids.len() {
        return Err("a person is listed twice".into());
    }
    if how == How::Equal {
        let parts = proportional(total, &vec![1; member_ids.len()])?;
        return Ok(member_ids.iter().copied().zip(parts).collect());
    }
    let values = values.ok_or("one value per person")?;
    if values.len() != member_ids.len() {
        return Err("one value per person".into());
    }
    if values.iter().any(|v| !v.is_finite()) {
        return Err("split values must be finite numbers".into());
    }
    match how {
        How::Exact => {
            let paise_vals: Vec<i64> = values.iter().map(|v| v.round() as i64).collect();
            if paise_vals.iter().any(|v| *v < 0) || paise_vals.iter().sum::<i64>() != total {
                return Err("the amounts must add up to the total".into());
            }
            Ok(member_ids.iter().copied().zip(paise_vals).collect())
        }
        How::Shares => {
            if values.iter().any(|v| *v < 0.0) || values.iter().sum::<f64>() <= 0.0 {
                return Err("shares must be zero or more, and not all zero".into());
            }
            let w: Vec<i64> = values.iter().map(|v| (v * 10000.0).round() as i64).collect();
            let parts = proportional(total, &w)?;
            Ok(member_ids.iter().copied().zip(parts).collect())
        }
        How::Percent => {
            if values.iter().any(|v| *v < 0.0) || (values.iter().sum::<f64>() - 100.0).abs() > 1e-6 {
                return Err("the percentages must add up to 100".into());
            }
            let w: Vec<i64> = values.iter().map(|v| (v * 10000.0).round() as i64).collect();
            let parts = proportional(total, &w)?;
            Ok(member_ids.iter().copied().zip(parts).collect())
        }
        How::Equal => unreachable!(),
    }
}

#[derive(Clone, Debug, Default)]
pub struct Balance {
    pub paid: i64,
    pub share: i64,
    pub sent: i64,
    pub received: i64,
    pub pending_out: i64,
    pub pending_in: i64,
    pub net: i64,
}

#[derive(Clone, Debug)]
pub struct ExpenseIn {
    pub id: i64,
    pub paid_by: i64,
    pub amount: i64,
    pub spent_on: String,
    pub shares: BTreeMap<i64, i64>,
}

#[derive(Clone, Debug)]
pub struct PaymentIn {
    pub payer: i64,
    pub payee: i64,
    pub amount: i64,
    pub status: String,
    pub expense_id: Option<i64>,
}

/// Net position per member. Positive = the group owes them. Sums to 0.
pub fn balances(
    member_ids: &[i64],
    expenses: &[ExpenseIn],
    payments: &[PaymentIn],
) -> BTreeMap<i64, Balance> {
    let mut out: BTreeMap<i64, Balance> = member_ids.iter().map(|m| (*m, Balance::default())).collect();
    for e in expenses {
        if let Some(b) = out.get_mut(&e.paid_by) {
            b.paid += e.amount;
        }
        for (m, amount) in &e.shares {
            if let Some(b) = out.get_mut(m) {
                b.share += amount;
            }
        }
    }
    for p in payments {
        match p.status.as_str() {
            "confirmed" => {
                if let Some(b) = out.get_mut(&p.payer) {
                    b.sent += p.amount;
                }
                if let Some(b) = out.get_mut(&p.payee) {
                    b.received += p.amount;
                }
            }
            "claimed" => {
                if let Some(b) = out.get_mut(&p.payer) {
                    b.pending_out += p.amount;
                }
                if let Some(b) = out.get_mut(&p.payee) {
                    b.pending_in += p.amount;
                }
            }
            _ => {}
        }
    }
    for b in out.values_mut() {
        b.net = b.paid - b.share + b.sent - b.received;
    }
    out
}

/// Direct transfers [(payer, payee, paise)], largest debtor to largest creditor first.
pub fn settle(nets: &BTreeMap<i64, i64>) -> Vec<(i64, i64, i64)> {
    let mut debtors: Vec<(i64, i64)> =
        nets.iter().filter(|(_, n)| **n < 0).map(|(m, n)| (-n, *m)).collect();
    let mut creditors: Vec<(i64, i64)> =
        nets.iter().filter(|(_, n)| **n > 0).map(|(m, n)| (*n, *m)).collect();
    let sort_d = |v: &mut Vec<(i64, i64)>| v.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    sort_d(&mut debtors);
    sort_d(&mut creditors);
    let mut out = Vec::new();
    while let (Some(d), Some(c)) = (debtors.first_mut(), creditors.first_mut()) {
        let amount = (*d).0.min((*c).0);
        out.push((d.1, c.1, amount));
        d.0 -= amount;
        c.0 -= amount;
        debtors.retain(|x| x.0 > 0);
        creditors.retain(|x| x.0 > 0);
        sort_d(&mut debtors);
        sort_d(&mut creditors);
    }
    out
}

/// {expense_id: {member_id: {"paid": paise, "pending": paise}}}
pub fn request_status(
    expenses: &[ExpenseIn],
    payments: &[PaymentIn],
) -> BTreeMap<i64, BTreeMap<i64, (i64, i64)>> {
    let mut order: Vec<&ExpenseIn> = expenses.iter().collect();
    order.sort_by(|a, b| a.spent_on.cmp(&b.spent_on).then(a.id.cmp(&b.id)));
    let mut out: BTreeMap<i64, BTreeMap<i64, (i64, i64)>> = BTreeMap::new();
    for e in &order {
        let mut m = BTreeMap::new();
        for (mem, amt) in &e.shares {
            if *mem != e.paid_by && *amt != 0 {
                m.insert(*mem, (0, 0));
            }
        }
        out.insert(e.id, m);
    }
    let mut pairs: Vec<(i64, i64)> = Vec::new();
    for e in &order {
        if let Some(m) = out.get(&e.id) {
            for d in m.keys() {
                let p = (*d, e.paid_by);
                if !pairs.contains(&p) {
                    pairs.push(p);
                }
            }
        }
    }
    for (d, c) in pairs {
        let reqs: Vec<&ExpenseIn> = order.iter().filter(|e| e.paid_by == c && out.get(&e.id).is_some_and(|m| m.contains_key(&d))).copied().collect();
        let mut left: HashMap<i64, i64> = HashMap::new();
        for e in &reqs {
            left.insert(e.id, e.shares[&d]);
        }
        for (kind, status) in [(0usize, "confirmed"), (1usize, "claimed")] {
            for p in payments {
                if p.payer != d || p.payee != c || p.status != status {
                    continue;
                }
                let mut amount = p.amount;
                if let Some(eid) = p.expense_id {
                    if let Some(l) = left.get_mut(&eid) {
                        let used = amount.min(*l);
                        *l -= used;
                        amount -= used;
                        if let Some(cell) = out.get_mut(&eid).and_then(|m| m.get_mut(&d)) {
                            if kind == 0 {
                                cell.0 += used;
                            } else {
                                cell.1 += used;
                            }
                        }
                    }
                }
                for e in &reqs {
                    if amount <= 0 {
                        break;
                    }
                    let l = left.get_mut(&e.id).unwrap();
                    let used = amount.min(*l);
                    *l -= used;
                    amount -= used;
                    if let Some(cell) = out.get_mut(&e.id).and_then(|m| m.get_mut(&d)) {
                        if kind == 0 {
                            cell.0 += used;
                        } else {
                            cell.1 += used;
                        }
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paise_and_rupees() {
        assert_eq!(paise("₹1,234.5").unwrap(), 123450);
        for bad in ["0", "-5", "abc", "1.234"] {
            assert!(paise(bad).is_err(), "expected err for {bad}");
        }
        assert_eq!(rupees(12345678), "₹1,23,456.78");
        assert_eq!(rupees(40000), "₹400");
    }

    #[test]
    fn split_always_adds_up() {
        let m = split(10000, &[1, 2, 3], How::Equal, None).unwrap();
        assert_eq!(m[&1], 3334);
        assert_eq!(m[&2], 3333);
        assert_eq!(m[&3], 3333);
        let m = split(10000, &[1, 2], How::Shares, Some(&[2.0, 1.0])).unwrap();
        assert_eq!((m[&1], m[&2]), (6667, 3333));
        let m = split(100000, &[1, 2, 3], How::Shares, Some(&[1.0, 1.0, 2.0])).unwrap();
        assert_eq!((m[&1], m[&2], m[&3]), (25000, 25000, 50000));
        let m = split(10000, &[1, 2], How::Shares, Some(&[1.5, 1.0])).unwrap();
        assert_eq!((m[&1], m[&2]), (6000, 4000));
        let m = split(9999, &[1, 2, 3], How::Percent, Some(&[50.0, 25.0, 25.0])).unwrap();
        assert_eq!(m.values().sum::<i64>(), 9999);
        assert!(split(10000, &[1, 2], How::Exact, Some(&[5000.0, 4000.0])).is_err());
        assert!(split(10000, &[1, 2], How::Percent, Some(&[50.0, 40.0])).is_err());
        for v in [&[1e-9, 0.0][..], &[f64::NAN, 1.0][..]] {
            assert!(split(10000, &[1, 2], How::Shares, Some(v)).is_err());
        }
        assert!(split(10000, &[1, 2], How::Percent, Some(&[f64::NAN, 100.0])).is_err());
        assert!(split(10000, &[1, 2], How::Percent, Some(&[f64::INFINITY, 1.0])).is_err());
    }

    #[test]
    fn settle_direct() {
        let nets: BTreeMap<i64, i64> = [(1, 6000), (2, -4000), (3, -2000), (4, 0)].into_iter().collect();
        assert_eq!(settle(&nets), vec![(2, 1, 4000), (3, 1, 2000)]);
        let nets: BTreeMap<i64, i64> = [(1, -3000), (2, 5000), (3, -2000)].into_iter().collect();
        assert_eq!(settle(&nets), vec![(1, 2, 3000), (3, 2, 2000)]);
    }

    fn exp(id: i64, paid_by: i64, amount: i64, shares: &[(i64, i64)]) -> ExpenseIn {
        ExpenseIn {
            id,
            paid_by,
            amount,
            spent_on: format!("2026-12-{:02}", id),
            shares: shares.iter().copied().collect(),
        }
    }
    fn pay(payer: i64, payee: i64, amount: i64, status: &str, expense_id: Option<i64>) -> PaymentIn {
        PaymentIn { payer, payee, amount, status: status.into(), expense_id }
    }

    #[test]
    fn request_status_without_netting() {
        let old = exp(1, 1, 10000, &[(1, 5000), (2, 5000)]);
        let new = exp(2, 1, 6000, &[(1, 3000), (2, 3000)]);
        let back = exp(3, 2, 2000, &[(1, 1000), (2, 1000)]);
        let huge = exp(4, 1, 200000, &[(1, 200000)]);

        let st = request_status(&[old.clone(), new.clone()], &[pay(2, 1, 3000, "confirmed", Some(2))]);
        assert_eq!((st[&1][&2].0, st[&2][&2].0), (0, 3000));

        let st = request_status(
            &[old.clone(), new.clone()],
            &[pay(2, 1, 6000, "confirmed", None), pay(2, 1, 2000, "claimed", None)],
        );
        assert_eq!((st[&1][&2].0, st[&2][&2].0), (5000, 1000));
        assert_eq!((st[&1][&2].1, st[&2][&2].1), (0, 2000));

        let st = request_status(&[old.clone(), back.clone()], &[]);
        assert_eq!((st[&1][&2].0, st[&3][&1].0), (0, 0));

        let st = request_status(&[old.clone(), huge.clone()], &[]);
        assert_eq!((st[&1][&2].0, st.get(&4).and_then(|m| m.get(&2)).map(|v| v.0).unwrap_or(0)), (0, 0));
        // `huge` is paid by 1 for 1 only: no status entry for member 2 (matches Python dict).
        assert!(st[&4].is_empty());
    }
}
