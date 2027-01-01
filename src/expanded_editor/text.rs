//! Counts shown under the text, and progress towards a word goal.
use unicode_segmentation::UnicodeSegmentation;

const WORDS_PER_MINUTE: usize = 230;

pub fn words(text: &str) -> usize {
	text.unicode_words().count()
}

/// Whole minutes to read `words`, at least one once there is something to read.
pub fn reading_minutes(words: usize) -> usize {
	if words == 0 {
		0
	} else {
		((words + WORDS_PER_MINUTE / 2) / WORDS_PER_MINUTE).max(1)
	}
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Goal {
	pub target: usize,
	pub ratio: f32,
	pub reached: bool,
}

pub fn goal(words: usize, preferences: &model::WritingPreferences) -> Option<Goal> {
	let target = usize::from(*preferences.goals.get(usize::from(preferences.goal?))?);
	Some(Goal {
		target,
		ratio: (words as f32 / target.max(1) as f32).min(1.0),
		reached: words >= target,
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn counts_words_minutes_and_goal_progress() {
		assert_eq!(words("don't stop — now"), 3);
		assert_eq!(words(""), 0);
		assert_eq!([0, 3, 460].map(reading_minutes), [0, 1, 2]);
		let mut preferences = model::WritingPreferences::default();
		assert_eq!(goal(10, &preferences), None);
		preferences.goal = Some(0);
		let half = goal(500, &preferences).unwrap();
		assert_eq!((half.target, half.ratio, half.reached), (1000, 0.5, false));
		assert!(goal(1000, &preferences).unwrap().reached);
	}
}
