//! The Damerau-Levenshtein distance with a maximum.
//!
//! The distance is the one of the optimal string alignment: an operation touches no
//! character that an operation before it touched. Thus no substring is edited two times, and
//! the distance from `ca` to `abc` is 3, and not 2.

/// The Damerau-Levenshtein distance between `a` and `b`: the smallest number of
/// insertions, deletions, substitutions and transpositions of two adjacent characters
/// that change `a` into `b`. Each operation counts 1. A character is a Unicode scalar
/// value. The result is `None` when the distance is more than `max`.
pub fn damerau_levenshtein(a: &str, b: &str, max: usize) -> Option<usize> {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    // Each operation changes the length by 1 at most.
    if a.len().abs_diff(b.len()) > max {
        return None;
    }
    // Each row has the length of the second text, thus the second text is the shorter one.
    if a.len() < b.len() {
        distance(&b, &a, max)
    } else {
        distance(&a, &b, max)
    }
}

/// The distance between `a` and `b`, where `b` is not longer than `a`. The function keeps
/// three rows at most: the row of the prefix `i` reads the rows of the prefixes `i - 1` and
/// `i - 2` (for a transposition).
fn distance(a: &[char], b: &[char], max: usize) -> Option<usize> {
    let n = a.len();
    let m = b.len();
    // The row of the prefix `i - 2`. The first row does not read it.
    let mut prev2 = vec![0; m + 1];
    // The row of the prefix `0`: the distance from an empty text is the length.
    let mut prev: Vec<usize> = (0..=m).collect();
    // The row of the prefix `i`.
    let mut cur = vec![0; m + 1];
    for i in 1..=n {
        cur[0] = i;
        let mut row_min = i;
        for j in 1..=m {
            // A deletion, an insertion, a substitution or a match.
            let mut d = (prev[j] + 1)
                .min(cur[j - 1] + 1)
                .min(prev[j - 1] + usize::from(a[i - 1] != b[j - 1]));
            // A transposition of two adjacent characters.
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(prev2[j - 2] + 1);
            }
            cur[j] = d;
            row_min = row_min.min(d);
        }
        // The smallest value of a row is a lower bound of each value of the rows after it,
        // thus of the distance.
        if row_min > max {
            return None;
        }
        if i == n {
            break;
        }
        // The rows move down: `cur` becomes the row of `i - 2`.
        std::mem::swap(&mut prev2, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
    }
    (cur[m] <= max).then_some(cur[m])
}

#[cfg(test)]
mod tests {
    use super::damerau_levenshtein;

    /// The reference: the full matrix of the optimal string alignment, with no maximum.
    fn reference(a: &str, b: &str) -> usize {
        let a: Vec<char> = a.chars().collect();
        let b: Vec<char> = b.chars().collect();
        let mut matrix = vec![vec![0; b.len() + 1]; a.len() + 1];
        for (i, row) in matrix.iter_mut().enumerate() {
            row[0] = i;
        }
        for (j, value) in matrix[0].iter_mut().enumerate() {
            *value = j;
        }
        for i in 1..=a.len() {
            for j in 1..=b.len() {
                let mut d = (matrix[i - 1][j] + 1)
                    .min(matrix[i][j - 1] + 1)
                    .min(matrix[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]));
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    d = d.min(matrix[i - 2][j - 2] + 1);
                }
                matrix[i][j] = d;
            }
        }
        matrix[a.len()][b.len()]
    }

    /// Pairs of texts: empty texts, equal texts, words near the vocabulary, Cyrillic words,
    /// a change of case, and texts with no candidate in a short row.
    const PAIRS: [(&str, &str); 16] = [
        ("", ""),
        ("", "abc"),
        ("abc", "abc"),
        ("kitten", "sitting"),
        ("flaw", "lawn"),
        ("teh", "the"),
        ("ca", "abc"),
        ("logscanr", "logscanner"),
        ("logsc", "logscanner"),
        ("logscan", "logscanner"),
        ("drfat", "draft"),
        ("cares", "care"),
        ("workforceFilterStore", "workforcefilterstore"),
        ("abcd", "dcba"),
        ("фильтр", "фильтра"),
        ("ёлка", "ель"),
    ];

    #[test]
    fn two_insertions_give_two() {
        assert_eq!(damerau_levenshtein("logscanr", "logscanner", 1), None);
        assert_eq!(damerau_levenshtein("logscanr", "logscanner", 2), Some(2));
        assert_eq!(damerau_levenshtein("logscanner", "logscanr", 2), Some(2));
    }

    #[test]
    fn a_transposition_counts_one() {
        assert_eq!(damerau_levenshtein("teh", "the", 1), Some(1));
        assert_eq!(damerau_levenshtein("the", "teh", 1), Some(1));
        assert_eq!(damerau_levenshtein("draft", "drfat", 1), Some(1));
    }

    #[test]
    fn a_distance_more_than_the_maximum_gives_none() {
        assert_eq!(damerau_levenshtein("logsc", "logscanner", 4), None);
        assert_eq!(damerau_levenshtein("logsc", "logscanner", 5), Some(5));
        // The lengths are equal: the stop comes from a row of the matrix, not from the
        // difference of the lengths. The distance is 3: substitute `a` with `d`, transpose
        // `bc` to `cb`, substitute `d` with `a`.
        assert_eq!(damerau_levenshtein("abcd", "dcba", 2), None);
        assert_eq!(damerau_levenshtein("abcd", "dcba", 3), Some(3));
    }

    #[test]
    fn equal_texts_give_zero_and_an_empty_text_gives_the_length() {
        assert_eq!(damerau_levenshtein("", "", 0), Some(0));
        assert_eq!(damerau_levenshtein("logscanner", "logscanner", 0), Some(0));
        assert_eq!(damerau_levenshtein("", "logscanner", 10), Some(10));
        assert_eq!(damerau_levenshtein("logscanner", "", 9), None);
        assert_eq!(damerau_levenshtein("logscanner", "", 10), Some(10));
    }

    #[test]
    fn cyrillic_letters_count_one_each() {
        assert_eq!(damerau_levenshtein("фильтр", "фильтра", 1), Some(1));
    }

    #[test]
    fn a_substring_is_not_edited_two_times() {
        assert_eq!(damerau_levenshtein("ca", "abc", 2), None);
        assert_eq!(damerau_levenshtein("ca", "abc", 3), Some(3));
    }

    #[test]
    fn the_distance_is_symmetric() {
        for (a, b) in PAIRS {
            let expected = reference(a, b);
            for max in 0..=expected + 1 {
                assert_eq!(
                    damerau_levenshtein(a, b, max),
                    damerau_levenshtein(b, a, max),
                    "`{a}` and `{b}` with the maximum {max}"
                );
            }
        }
    }

    #[test]
    fn the_distance_agrees_with_the_full_matrix() {
        for (a, b) in PAIRS {
            let expected = reference(a, b);
            for max in 0..=expected + 1 {
                assert_eq!(
                    damerau_levenshtein(a, b, max),
                    (expected <= max).then_some(expected),
                    "`{a}` and `{b}` with the maximum {max}"
                );
            }
        }
    }
}
