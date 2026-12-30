//! The widest of a line's candidates without laying out each of them.
//!
//! A character's width depends on the font and, through kerning and ligatures, on the
//! characters beside it. The thousands of candidates of a date share a few hundred of
//! those surroundings. One long layout measures them all, additions then give the width
//! of every candidate, and only those that can decide the answer are laid out.
//!
//! The answer is that of laying out everything if a character's width depends on no
//! more than [`REACH`] characters on each side, the farther one counting only as "a
//! digit" if it is one, and if only the first and last character of a text know that
//! they are, each depending on its one neighbour. Every candidate that is laid out
//! checks this. [`widest`] gives `None` when a check fails, and when it cannot be true
//! from the start: a script that joins, reorders or stacks its letters, or characters
//! that one font does not have. A font that breaks the rule only in candidates that are
//! not laid out can still give a wrong width; the clock measures the text it draws too.
use super::{RenderError, TextMeasurer, ceil_px};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

const REACH: usize = 2;
/// Below this many candidates, laying them out costs about the same.
const FEW: usize = 16;
/// How far, in pixels, an addition may be from the layout: rounding of floats only.
const ROUNDING: f64 = 1.0 / 64.0;

/// Width and height in whole pixels over all `texts`, or `None` if each must be laid
/// out. Quickest when texts that start alike are neighbours, as in a sorted list.
pub(super) fn widest<M: TextMeasurer>(
    measurer: &mut M,
    texts: &[&str],
) -> Result<Option<(i32, i32)>, RenderError> {
    if texts.len() <= FEW || !texts.iter().all(|text| text.chars().all(is_simple)) {
        return Ok(None);
    }
    let pieces = Pieces::of(texts);
    let Some(advances) = measurer.advances(&pieces.sample)? else {
        return Ok(None);
    };
    let Some(sums) = pieces.sums(&advances) else {
        return Ok(None);
    };
    let Some(first) = (0..sums.len()).max_by(|a, b| sums[*a].width.total_cmp(&sums[*b].width))
    else {
        return Ok(None);
    };
    let (mut width, mut height) = (0, 0);
    let mut seen = HashSet::new();
    for index in std::iter::once(first).chain(0..sums.len()) {
        let Sum {
            width: sum,
            advances,
        } = sums[index];
        // Equal advances in the same order round equally, so one of them will do.
        if index != first && sum + ROUNDING <= f64::from(width) || !seen.insert(advances) {
            continue;
        }
        let extent = measurer.measure_line(texts[index])?;
        let off = (f64::from(extent.width) - sum).abs();
        if off.is_nan() || off > ROUNDING {
            return Ok(None);
        }
        width = width.max(ceil_px(extent.width)?);
        height = height.max(ceil_px(extent.height)?);
    }
    // A line is as tall as its fonts. One font should have them all, but that is asked
    // of the font and not of the layout, which may choose another for a symbol.
    // No candidate can be taller than all characters on one line.
    let all: String = pieces.characters.into_iter().collect();
    let tallest = ceil_px(measurer.measure_line(&all)?.height)?;
    Ok((height == tallest).then_some((width, height)))
}

/// Characters that stand side by side from left to right, at most kerned or in a
/// ligature: Latin, Greek, Cyrillic, Chinese, Japanese and Korean, the usual
/// punctuation, and lines and blocks. No combining marks, controls or soft hyphen.
fn is_simple(c: char) -> bool {
    matches!(c,
        ' '..='~' | '\u{a0}'..='\u{ac}' | '\u{ae}'..='\u{24f}' | '\u{1e00}'..='\u{1eff}'
        | '\u{370}'..='\u{482}' | '\u{48a}'..='\u{52f}'
        | '\u{2010}'..='\u{2027}' | '\u{202f}'..='\u{203a}' | '\u{2190}'..='\u{2193}'
        | '\u{2500}'..='\u{259f}'
        | '\u{3000}'..='\u{3029}' | '\u{3030}'..='\u{3096}' | '\u{309b}'..='\u{30ff}'
        | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}')
}

/// What the width of the character at `at` may depend on, as one number: itself and
/// [`REACH`] characters on each side, 0 beyond the ends. Which digit it is matters only
/// next to it, and for the first and last of the text only their neighbour does: dates
/// have many digits, and many breaks in the sample would be slow.
fn surroundings(line: &[char], at: usize) -> u128 {
    let outer = at == 0 || at + 1 == line.len();
    let near = |i: usize| {
        let i = (at + i).checked_sub(REACH)?;
        let c = *line.get(i)?;
        match i.abs_diff(at) {
            0 | 1 => Some(c),
            _ if outer => None,
            _ => Some(if c.is_ascii_digit() { '0' } else { c }),
        }
    };
    (0..=2 * REACH).fold(0, |all, i| {
        all << 21 | near(i).map_or(0, |c| u128::from(u32::from(c)))
    })
}

struct Pieces {
    /// Each distinct surroundings once, in as few and short lines as is easy.
    sample: String,
    /// Where in `sample`, in characters, each surroundings has its middle.
    middles: Vec<usize>,
    /// Per text: how many characters start like the text before it, and the number of
    /// the surroundings of each character after those.
    texts: Vec<(usize, Vec<u32>)>,
    characters: HashSet<char>,
}
#[derive(Clone, Copy)]
struct Sum {
    width: f64,
    /// Hash of the advances added, in order.
    advances: u64,
}
impl Pieces {
    fn of(texts: &[&str]) -> Self {
        let mut pieces = Self {
            sample: String::new(),
            middles: Vec::new(),
            texts: Vec::with_capacity(texts.len()),
            characters: HashSet::new(),
        };
        let mut numbers: HashMap<u128, u32> = HashMap::new();
        let mut length = 0;
        let mut before: Vec<char> = Vec::new();
        for text in texts {
            let line: Vec<char> = text.chars().collect();
            let same = line.iter().zip(&before).take_while(|(a, b)| a == b).count();
            // The last ones before the difference have it in their surroundings.
            let same = same.saturating_sub(REACH);
            // The part of this line that the sample ends with.
            let mut copied: Option<Range<usize>> = None;
            let mut new = Vec::with_capacity(line.len() - same);
            for at in same..line.len() {
                let last = at + 1 == line.len();
                let around = surroundings(&line, at);
                if let Some(known) = numbers.get(&around) {
                    new.push(*known);
                    continue;
                }
                let needed = at.saturating_sub(REACH)..line.len().min(at + REACH + 1);
                let mut part = match copied.take() {
                    Some(part) if needed.start <= part.end => part,
                    _ => {
                        // Only a break keeps the first character apart from the last
                        // ones: a font can take a space and a letter together.
                        pieces.sample.push(if at == 0 { '\n' } else { ' ' });
                        length += 1;
                        needed.start..needed.start
                    }
                };
                let more = &line[part.end..needed.end];
                pieces.sample.extend(more);
                pieces.characters.extend(more);
                length += more.len();
                part.end = needed.end;
                let number = pieces.middles.len() as u32;
                pieces.middles.push(length - (part.end - at));
                numbers.insert(around, number);
                new.push(number);
                if last {
                    pieces.sample.push('\n');
                    length += 1;
                } else {
                    copied = Some(part);
                }
            }
            pieces.texts.push((same, new));
            before = line;
        }
        pieces
    }
    /// The width of every text, from the advance of every character of the sample.
    fn sums(&self, advances: &[f32]) -> Option<Vec<Sum>> {
        let middles: Option<Vec<f32>> = self
            .middles
            .iter()
            .map(|at| advances.get(*at).copied())
            .collect();
        let middles = middles?;
        // The sum up to each character of the text at hand.
        let mut sums = vec![Sum {
            width: 0.0,
            advances: 0,
        }];
        let total = |(same, new): &(usize, Vec<u32>)| {
            sums.truncate(same + 1);
            let mut sum = sums[*same];
            for number in new {
                let advance = middles[*number as usize];
                sum.width += f64::from(advance);
                sum.advances = (sum.advances.rotate_left(5) ^ u64::from(advance.to_bits()))
                    .wrapping_mul(0x517c_c1b7_2722_0a95);
                sums.push(sum);
            }
            sum
        };
        Some(self.texts.iter().map(total).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Extent, WorstCase, measure_all};
    use super::*;
    use clock_core::CompiledFormat;

    /// A made-up font: every pair may be kerned, "er" is a ligature.
    struct Font {
        seed: u64,
        /// Digits of one width that are not kerned, as in most fonts.
        tabular: bool,
        /// What a whole line is wider than its characters.
        extra: f32,
        /// Characters that come from another, taller font.
        tall: &'static str,
        layouts: usize,
    }
    impl Font {
        fn new(seed: u64) -> Self {
            Self {
                seed,
                tabular: seed.is_multiple_of(2),
                extra: 0.0,
                tall: "",
                layouts: 0,
            }
        }
        fn random(&self, a: char, b: char) -> f32 {
            let mut x = (self.seed << 42 | u64::from(a) << 21 | u64::from(b))
                .wrapping_mul(0x9e37_79b9_7f4a_7c15);
            x = (x ^ x >> 31).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            ((x ^ x >> 29) % 10_000) as f32 / 10_000.0
        }
        fn line(&self, line: &str) -> Vec<f32> {
            let line: Vec<char> = line.chars().collect();
            let digit = |c: char| self.tabular && c.is_ascii_digit();
            let width = |i: usize| {
                let c = line[i];
                let next = line.get(i + 1).copied();
                if c == 'r' && i > 0 && line[i - 1] == 'e' {
                    return 0.0;
                }
                let kerning = match next {
                    Some('r') if c == 'e' => 3.0,
                    Some(next) if !(digit(c) && digit(next)) => self.random(c, next) - 0.5,
                    _ => 0.0,
                };
                4.0 + 6.0 * self.random(if digit(c) { '0' } else { c }, '\0') + kerning
            };
            (0..line.len()).map(width).collect()
        }
    }
    impl TextMeasurer for Font {
        fn measure_line(&mut self, line: &str) -> Result<Extent, RenderError> {
            self.layouts += 1;
            let tall = line.contains(|c| self.tall.contains(c));
            Ok(Extent {
                width: self.line(line).iter().sum::<f32>() + self.extra,
                height: if tall { 21.0 } else { 16.0 },
            })
        }
        fn advances(&mut self, text: &str) -> Result<Option<Vec<f32>>, RenderError> {
            let lines = text.split('\n').map(|line| self.line(line));
            Ok(Some(lines.collect::<Vec<_>>().join(&0.0)))
        }
    }
    fn dates(format: &str) -> WorstCase {
        let format = CompiledFormat::parse(format).unwrap();
        WorstCase::for_format(&format.with_names(crate::test_names::dutch()))
    }
    /// What `widest` says and what laying out everything says.
    fn both(mut font: Font, dates: &WorstCase) -> (Option<(i32, i32)>, (i32, i32), usize) {
        let texts: Vec<&str> = dates.candidates(0).collect();
        let quick = widest(&mut font, &texts).unwrap();
        let layouts = std::mem::take(&mut font.layouts);
        (quick, measure_all(&mut font, &texts).unwrap(), layouts)
    }

    #[test]
    fn additions_find_what_laying_out_everything_finds() {
        for format in ["%g%V.%u", "%d/%m/%Y", "%a %-d %b", "%A %d %B %H:%M", "%B"] {
            let dates = dates(format);
            for seed in 0..20 {
                let (quick, all, layouts) = both(Font::new(seed), &dates);
                if format == "%B" {
                    assert_eq!(quick, None, "too few to be worth it");
                    continue;
                }
                assert_eq!(quick, Some(all), "{format}, font {seed}");
                assert!(layouts < 40, "{format}, font {seed}: {layouts} layouts");
            }
        }
    }
    #[test]
    fn widths_that_are_not_a_sum_are_all_laid_out() {
        let font = Font {
            extra: 1.5,
            ..Font::new(1)
        };
        assert_eq!(both(font, &dates("%A %d %B")).0, None);
    }
    #[test]
    fn a_taller_font_for_some_names_is_not_overlooked() {
        for tall in ["j", "k", "0123456789"] {
            let font = Font {
                tall,
                ..Font::new(2)
            };
            let (quick, all, _) = both(font, &dates("%-d %B"));
            assert_eq!(all.1, 21);
            let in_all = tall.len() == 10;
            assert_eq!(quick, in_all.then_some(all), "{tall}");
        }
    }
    #[test]
    fn letters_that_join_or_stack_are_all_laid_out() {
        for text in [
            "\u{645}\u{627}",
            "\u{92e}\u{93e}",
            "e\u{301}",
            "\u{1f4c5}",
            "\t",
        ] {
            let texts: Vec<String> = (10..99).map(|n| format!("{n} {text}")).collect();
            let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
            assert_eq!(widest(&mut Font::new(1), &texts).unwrap(), None, "{text}");
        }
    }
    #[test]
    fn a_measurer_without_advances_lays_out_everything() {
        struct Plain;
        impl TextMeasurer for Plain {
            fn measure_line(&mut self, line: &str) -> Result<Extent, RenderError> {
                Ok(Extent {
                    width: line.len() as f32,
                    height: 16.0,
                })
            }
        }
        let dates = dates("%A %d %B");
        let texts: Vec<&str> = dates.candidates(0).collect();
        assert_eq!(widest(&mut Plain, &texts).unwrap(), None);
    }
}
