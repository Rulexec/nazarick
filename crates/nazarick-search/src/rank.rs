//! The ranking of the blocks (step 8 of the execution of the search).

use nazarick_core::config::WeightsConfig;

use crate::candidates::Column;
use crate::types::How;

/// The factor of each tier: exact 1.0, identifier 1.0, stem 0.7, substring 0.5, typo 0.3.
pub fn how_factor(how: &How) -> f64 {
    match how {
        How::Exact | How::Identifier => 1.0,
        How::Stem => 0.7,
        How::Substring => 0.5,
        How::Typo(_) => 0.3,
    }
}

/// The factor of an item with a terminal status.
pub const ARCHIVED_FACTOR: f64 = 0.5;

/// The weight of a column: `Title` is `weights.title`, `MetaHigh` is `weights.when_to_read`,
/// `MetaLow` is `weights.meta`, and `Body`, `Stems` and `Identifiers` are `weights.body`.
pub fn column_weight(column: Column, weights: &WeightsConfig) -> f64 {
    match column {
        Column::Title => weights.title,
        Column::MetaHigh => weights.when_to_read,
        Column::MetaLow => weights.meta,
        Column::Body | Column::Stems | Column::Identifiers => weights.body,
    }
}

/// The part of `bm25` in the score of a block. `bm25` is the value of the block and `best`
/// is the most negative `bm25` among the candidates of the search: the block with `best`
/// gets 1.0; each other block gets `1 / (1 + (bm25 - best))`.
pub fn bm25_part(bm25: f64, best: f64) -> f64 {
    1.0 / (1.0 + (bm25 - best))
}

/// The score of a block: the sum over its matches of `column_weight × how_factor`, plus
/// the part of `bm25`. `archived` multiplies the result by `ARCHIVED_FACTOR`.
pub fn block_score(
    matches: &[(Column, How)],
    bm25: f64,
    best: f64,
    archived: bool,
    weights: &WeightsConfig,
) -> f64 {
    let mut score: f64 = matches
        .iter()
        .map(|(column, how)| column_weight(*column, weights) * how_factor(how))
        .sum();
    score += bm25_part(bm25, best);
    if archived {
        score *= ARCHIVED_FACTOR;
    }
    score
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_tier_has_its_factor() {
        assert_eq!(how_factor(&How::Exact), 1.0);
        assert_eq!(how_factor(&How::Identifier), 1.0);
        assert_eq!(how_factor(&How::Stem), 0.7);
        assert_eq!(how_factor(&How::Substring), 0.5);
        assert_eq!(how_factor(&How::Typo("logscanner".to_string())), 0.3);
    }

    #[test]
    fn each_column_has_its_weight() {
        let mut weights = WeightsConfig::default();
        assert_eq!(column_weight(Column::Title, &weights), 5.0);
        assert_eq!(column_weight(Column::MetaHigh, &weights), 3.0);
        assert_eq!(column_weight(Column::MetaLow, &weights), 2.0);
        assert_eq!(column_weight(Column::Body, &weights), 1.0);
        assert_eq!(column_weight(Column::Stems, &weights), 1.0);
        assert_eq!(column_weight(Column::Identifiers, &weights), 1.0);

        weights.title = 9.0;
        weights.when_to_read = 8.0;
        weights.meta = 7.0;
        weights.body = 6.0;
        assert_eq!(column_weight(Column::Title, &weights), 9.0);
        assert_eq!(column_weight(Column::MetaHigh, &weights), 8.0);
        assert_eq!(column_weight(Column::MetaLow, &weights), 7.0);
        assert_eq!(column_weight(Column::Body, &weights), 6.0);
    }

    #[test]
    fn bm25_part_gives_one_to_the_best_block() {
        assert_eq!(bm25_part(-3.0, -3.0), 1.0);
        assert_eq!(bm25_part(-2.0, -3.0), 0.5);
        assert_eq!(bm25_part(-1.0, -3.0), 1.0 / 3.0);
        assert_eq!(bm25_part(0.0, 0.0), 1.0);
    }

    #[test]
    fn a_title_match_is_above_a_body_match() {
        let weights = WeightsConfig::default();
        let title = block_score(&[(Column::Title, How::Exact)], -1.0, -1.0, false, &weights);
        let body = block_score(&[(Column::Body, How::Exact)], -1.0, -1.0, false, &weights);
        assert!(title > body);
    }

    #[test]
    fn an_exact_match_is_above_a_stem_match() {
        let weights = WeightsConfig::default();
        let exact = block_score(&[(Column::Body, How::Exact)], -1.0, -1.0, false, &weights);
        let stem = block_score(&[(Column::Stems, How::Stem)], -1.0, -1.0, false, &weights);
        let substring = block_score(
            &[(Column::Body, How::Substring)],
            -1.0,
            -1.0,
            false,
            &weights,
        );
        let typo = block_score(
            &[(Column::Body, How::Typo("x".to_string()))],
            -1.0,
            -1.0,
            false,
            &weights,
        );
        assert!(exact > stem);
        assert!(stem > substring);
        assert!(substring > typo);
    }

    #[test]
    fn the_score_is_the_sum_of_the_matches() {
        let weights = WeightsConfig::default();
        let matches = vec![
            (Column::Title, How::Exact),
            (Column::Body, How::Stem),
            (Column::MetaLow, How::Substring),
        ];
        let score = block_score(&matches, -2.0, -2.0, false, &weights);
        assert!((score - (5.0 + 0.7 + 1.0 + 1.0)).abs() < 1e-9);
        let score = block_score(&matches, -1.0, -2.0, false, &weights);
        assert!((score - (5.0 + 0.7 + 1.0 + 0.5)).abs() < 1e-9);
    }

    #[test]
    fn an_archived_item_gets_the_half() {
        let weights = WeightsConfig::default();
        let matches = [(Column::Body, How::Exact)];
        let live = block_score(&matches, -1.0, -1.0, false, &weights);
        let archived = block_score(&matches, -1.0, -1.0, true, &weights);
        assert!((archived - live * ARCHIVED_FACTOR).abs() < 1e-9);
        assert!(archived < live);
    }
}
