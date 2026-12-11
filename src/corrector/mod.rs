pub mod source_fix;
pub mod spec_lint;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

/// Optimal string alignment (restricted Damerau-Levenshtein) distance,
/// treating adjacent transpositions (e.g. "dfe" vs "def") as distance 1.
pub fn damerau_levenshtein(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let n = a_chars.len();
    let m = b_chars.len();

    if n == 0 {
        return m;
    }
    if m == 0 {
        return n;
    }

    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate().take(n + 1) {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate().take(m + 1) {
        *cell = j;
    }

    for i in 1..=n {
        for j in 1..=m {
            let cost = usize::from(a_chars[i - 1] != b_chars[j - 1]);
            let mut val = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1
                && j > 1
                && a_chars[i - 1] == b_chars[j - 2]
                && a_chars[i - 2] == b_chars[j - 1]
            {
                val = val.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = val;
        }
    }

    d[n][m]
}

/// Returns the closest candidate within `max_dist` if it is uniquely best (or strictly better than runner-up).
pub fn closest_match<'a>(
    needle: &str,
    candidates: impl IntoIterator<Item = &'a str>,
    max_dist: usize,
) -> Option<&'a str> {
    let mut best: Option<(&'a str, usize)> = None;
    let mut tie = false;

    for cand in candidates {
        if cand == needle {
            return Some(cand);
        }
        let dist = damerau_levenshtein(needle, cand);
        if dist <= max_dist {
            match best {
                None => {
                    best = Some((cand, dist));
                    tie = false;
                }
                Some((_, best_dist)) if dist < best_dist => {
                    best = Some((cand, dist));
                    tie = false;
                }
                Some((best_str, best_dist)) if dist == best_dist && best_str != cand => {
                    tie = true;
                }
                _ => {}
            }
        }
    }

    if tie {
        None
    } else {
        best.map(|(s, _)| s)
    }
}
