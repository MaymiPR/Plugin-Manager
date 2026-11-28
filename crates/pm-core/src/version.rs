use std::cmp::Ordering;

/// Compare dotted versions numerically ("4.10" > "4.9", "4.1" == "4.1.0").
/// Non-numeric suffixes ("4.1b") are ignored for ordering.
pub fn compare(a: &str, b: &str) -> Ordering {
    let pa = parts(a);
    let pb = parts(b);
    let len = pa.len().max(pb.len());
    for i in 0..len {
        let x = pa.get(i).copied().unwrap_or(0);
        let y = pb.get(i).copied().unwrap_or(0);
        match x.cmp(&y) {
            Ordering::Equal => continue,
            other => return other,
        }
    }
    Ordering::Equal
}

pub fn is_newer(candidate: &str, installed: &str) -> bool {
    compare(candidate, installed) == Ordering::Greater
}

fn parts(v: &str) -> Vec<u64> {
    v.trim()
        .trim_start_matches(['v', 'V'])
        .split(['.', '_'])
        .map(|p| {
            let digits: String = p.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse().unwrap_or(0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_numerically() {
        assert!(is_newer("4.10", "4.9"));
        assert!(is_newer("4.1.1", "4.1"));
        assert_eq!(compare("4.1", "4.1.0"), Ordering::Equal);
        assert_eq!(compare("v4.1b", "4.1.0"), Ordering::Equal);
        assert!(!is_newer("4.0.0", "4.1.0"));
    }
}
