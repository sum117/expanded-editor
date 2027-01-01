//! Cuts a long text into messages: between paragraphs first, then lines, sentences, words and
//! graphemes. A cut code block is closed and reopened, and a `>>> ` quote continues.
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

const FENCE: &str = "```";
const FENCE_CLOSE: &str = "\n```";
const QUOTE: &str = ">>> ";

/// Where a message ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boundary {
	Paragraph,
	Line,
	Sentence,
	Word,
	Grapheme,
	Fence,
	End,
}

impl Boundary {
	fn finer(self) -> Option<Self> {
		match self {
			Self::Paragraph => Some(Self::Line),
			Self::Line => Some(Self::Sentence),
			Self::Sentence => Some(Self::Word),
			Self::Word => Some(Self::Grapheme),
			Self::Grapheme | Self::Fence | Self::End => None,
		}
	}
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
	pub content: String,
	/// The bytes of the source this message covers.
	pub span: Range<usize>,
	/// Markup repeated in front of the source, because the cut fell inside it.
	carry: String,
	pub boundary: Boundary,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
	source: String,
	pub parts: Vec<Part>,
}

impl Plan {
	/// Messages of at most `limit` characters each.
	pub fn new(source: &str, limit: usize) -> Self {
		let mut plan = Self {
			source: source.to_owned(),
			parts: Vec::new(),
		};
		let Some(whole) = trimmed(source, 0..source.len()) else {
			return plan;
		};
		if source[whole.clone()].chars().count() <= limit {
			plan.parts.push(Part {
				content: source[whole.clone()].to_owned(),
				span: whole,
				carry: String::new(),
				boundary: Boundary::End,
			});
			return plan;
		}
		let mut planner = Planner {
			source,
			starts: source.char_indices().map(|(at, _)| at).collect(),
			limit,
			quote: lines(source, 0..source.len())
				.find(|line| source[line.clone()].starts_with(QUOTE))
				.map(|line| line.start),
			parts: Vec::new(),
			current: None,
		};
		planner.pack(&blocks(source), Boundary::Paragraph);
		planner.flush(Boundary::End);
		plan.parts = planner.parts;
		if let Some(last) = plan.parts.last_mut() {
			last.boundary = Boundary::End;
		}
		plan
	}

	/// The source from message `sent` on, or nothing once every message was sent.
	pub fn remainder(&self, sent: usize) -> String {
		self.parts.get(sent).map_or_else(String::new, |part| {
			format!("{}{}", part.carry, &self.source[part.span.start..])
		})
	}
}

struct Unit {
	span: Range<usize>,
	/// The language tag, for a code block.
	fence: Option<String>,
}

impl From<Range<usize>> for Unit {
	fn from(span: Range<usize>) -> Self {
		Self { span, fence: None }
	}
}

fn trimmed(source: &str, span: Range<usize>) -> Option<Range<usize>> {
	let text = &source[span.clone()];
	let start = span.start + text.len() - text.trim_start().len();
	let end = start + text.trim().len();
	(start < end).then_some(start..end)
}

fn lines(source: &str, span: Range<usize>) -> impl Iterator<Item = Range<usize>> + '_ {
	let mut next = Some(span.start);
	std::iter::from_fn(move || {
		let start = next?;
		let end = source[start..span.end]
			.find('\n')
			.map_or(span.end, |at| start + at);
		next = (end < span.end).then_some(end + 1);
		Some(start..end)
	})
}

/// Paragraphs and whole code blocks.
fn blocks(source: &str) -> Vec<Unit> {
	let mut out = Vec::new();
	let mut paragraph: Option<Range<usize>> = None;
	let mut fence: Option<(usize, String)> = None;
	for line in lines(source, 0..source.len()) {
		let text = &source[line.clone()];
		let body = text.trim_start();
		let opens = body
			.strip_prefix(FENCE)
			.filter(|info| !info.contains(FENCE));
		if let Some((start, info)) = &fence {
			if body.starts_with(FENCE) {
				out.push(Unit {
					span: *start..line.end,
					fence: Some(info.clone()),
				});
				fence = None;
			}
		} else if let Some(info) = opens {
			out.extend(
				paragraph
					.take()
					.and_then(|span| trimmed(source, span))
					.map(Unit::from),
			);
			fence = Some((line.start + text.len() - body.len(), info.trim().to_owned()));
		} else if body.is_empty() {
			out.extend(
				paragraph
					.take()
					.and_then(|span| trimmed(source, span))
					.map(Unit::from),
			);
		} else {
			paragraph = Some(paragraph.map_or(line.start, |span| span.start)..line.end);
		}
	}
	if let Some((start, info)) = fence {
		out.extend(trimmed(source, start..source.len()).map(|span| Unit {
			span,
			fence: Some(info),
		}));
	}
	out.extend(
		paragraph
			.and_then(|span| trimmed(source, span))
			.map(Unit::from),
	);
	out
}

fn cut(source: &str, span: &Range<usize>, level: Boundary) -> Vec<Unit> {
	let text = &source[span.clone()];
	let within = |(at, piece): (usize, &str)| span.start + at..span.start + at + piece.len();
	let pieces: Vec<Range<usize>> = match level {
		Boundary::Sentence => text.split_sentence_bound_indices().map(within).collect(),
		Boundary::Word => text.split_word_bound_indices().fold(
			Vec::<Range<usize>>::new(),
			|mut words, (at, piece)| {
				let piece_span = within((at, piece));
				match words.last_mut() {
					// Punctuation stays with its word; only white space separates.
					Some(last)
						if last.end == piece_span.start
							&& !piece.trim().is_empty()
							&& !source[last.clone()].trim().is_empty() =>
					{
						last.end = piece_span.end;
					}
					_ => words.push(piece_span),
				}
				words
			},
		),
		Boundary::Grapheme => {
			return text
				.grapheme_indices(true)
				.map(|piece| Unit::from(within(piece)))
				.collect();
		}
		_ => lines(source, span.clone()).collect(),
	};
	pieces
		.into_iter()
		.filter_map(|piece| trimmed(source, piece))
		.map(Unit::from)
		.collect()
}

struct Planner<'a> {
	source: &'a str,
	/// Byte offset of every character, so a length needs no recount.
	starts: Vec<usize>,
	limit: usize,
	/// Where a `>>> ` quote begins; it runs to the end of the text.
	quote: Option<usize>,
	parts: Vec<Part>,
	current: Option<Range<usize>>,
}

impl Planner<'_> {
	fn carry(&self, from: usize) -> &'static str {
		if self.quote.is_some_and(|at| from > at) {
			QUOTE
		} else {
			""
		}
	}

	fn chars(&self, span: &Range<usize>) -> usize {
		let index = |byte: usize| self.starts.partition_point(|start| *start < byte);
		index(span.end) - index(span.start)
	}

	fn fits(&self, span: &Range<usize>) -> bool {
		self.carry(span.start).len() + self.chars(span) <= self.limit
	}

	fn flush(&mut self, boundary: Boundary) {
		if let Some(span) = self.current.take() {
			let carry = self.carry(span.start);
			self.parts.push(Part {
				content: format!("{carry}{}", &self.source[span.clone()]),
				span,
				carry: carry.to_owned(),
				boundary,
			});
		}
	}

	fn pack(&mut self, units: &[Unit], level: Boundary) {
		for unit in units {
			if let Some(current) = &self.current {
				let grown = current.start..unit.span.end;
				if self.fits(&grown) {
					self.current = Some(grown);
					continue;
				}
			}
			self.flush(level);
			if self.fits(&unit.span) {
				self.current = Some(unit.span.clone());
				continue;
			}
			// A block that never leaves its opening line has no code to fence again.
			if let Some(info) = &unit.fence
				&& self.source[unit.span.clone()].contains('\n')
			{
				self.pack_fence(&unit.span, info);
			} else if let Some(finer) = level.finer() {
				self.pack(&cut(self.source, &unit.span, finer), finer);
			} else {
				self.current = Some(unit.span.clone());
			}
			self.flush(level);
		}
	}

	fn pack_fence(&mut self, unit: &Range<usize>, info: &str) {
		let source = self.source;
		let quote = self.carry(unit.start);
		let mut rows: Vec<_> = lines(source, unit.clone()).skip(1).collect();
		if rows.len() > 1
			&& rows
				.last()
				.is_some_and(|row| source[row.clone()].trim_start().starts_with(FENCE))
		{
			rows.pop();
		}
		// A tag too long to repeat is dropped, so the code always keeps most of the message.
		let open = if info.chars().count() * 2 < self.limit {
			format!("{FENCE}{info}\n")
		} else {
			format!("{FENCE}\n")
		};
		let budget = self
			.limit
			.saturating_sub(quote.len() + open.chars().count() + FENCE_CLOSE.len());
		let mut pieces: Vec<Range<usize>> = Vec::new();
		for row in rows {
			let units = if self.chars(&row) > budget {
				cut(source, &row, Boundary::Grapheme)
			} else {
				vec![Unit::from(row)]
			};
			for piece in units {
				match pieces.last_mut() {
					Some(last) if self.chars(&(last.start..piece.span.end)) <= budget => {
						last.end = piece.span.end;
					}
					_ => pieces.push(piece.span),
				}
			}
		}
		let last = pieces.len().saturating_sub(1);
		for (index, piece) in pieces.into_iter().enumerate() {
			self.parts.push(Part {
				content: format!("{quote}{open}{}{FENCE_CLOSE}", &source[piece.clone()]),
				carry: if index == 0 {
					quote.to_owned()
				} else {
					format!("{quote}{open}")
				},
				span: if index == 0 { unit.start } else { piece.start }..if index == last {
					unit.end
				} else {
					piece.end
				},
				boundary: Boundary::Fence,
			});
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn squash(text: &str) -> String {
		text.split_whitespace().collect()
	}

	fn paragraph(words: usize) -> String {
		format!("{}.", vec!["word"; words].join(" "))
	}

	/// Every message fits, closes its code blocks, and together they cover the source once.
	fn check(source: &str, limit: usize) -> Plan {
		let plan = Plan::new(source, limit);
		let mut end = 0;
		let mut covered = String::new();
		for part in &plan.parts {
			assert!(!part.content.is_empty());
			assert!(part.content.chars().count() <= limit, "{:?}", part.content);
			assert!(part.span.start >= end);
			assert_eq!(part.content.matches(FENCE).count() % 2, 0);
			end = part.span.end;
			covered.push_str(&source[part.span.clone()]);
		}
		assert_eq!(squash(&covered), squash(source));
		plan
	}

	#[test]
	fn short_text_is_one_trimmed_message_and_blank_text_none() {
		assert!(Plan::new("  \n\n ", 2000).parts.is_empty());
		let plan = check("\n  hello **world**  \n", 2000);
		assert_eq!(plan.parts.len(), 1);
		assert_eq!(plan.parts[0].content, "hello **world**");
	}

	#[test]
	fn long_text_is_cut_at_the_largest_boundary_that_fits() {
		let paragraphs: Vec<_> = (0..12)
			.map(|index| format!("P{index} {}", paragraph(60)))
			.collect();
		let plan = check(&paragraphs.join("\n\n"), 2000);
		assert!(plan.parts.len() >= 2);
		for part in &plan.parts {
			assert!(part.content.starts_with('P') && part.content.ends_with('.'));
		}
		let sentences: Vec<_> = (0..40)
			.map(|index| format!("Sentence number {index} goes on for a while, then it ends."))
			.collect();
		let plan = check(&sentences.join(" "), 500);
		assert_eq!(plan.parts[0].boundary, Boundary::Sentence);
		assert_eq!(plan.parts.last().unwrap().boundary, Boundary::End);
		assert!(plan.parts.iter().all(|part| part.content.ends_with('.')));
		let plan = check(&"word-with,punctuation! ".repeat(100), 500);
		assert!(plan.parts.iter().all(|part| part.content.ends_with('!')));
		// A family emoji is seven scalars and must never be cut inside.
		let family = "👨\u{200d}👩\u{200d}👧\u{200d}👦";
		let plan = check(&family.repeat(400), 2000);
		assert_eq!(plan.parts[0].boundary, Boundary::Grapheme);
		assert!(plan.parts.iter().all(|part| part.content.ends_with('👦')));
	}

	#[test]
	fn code_blocks_travel_whole_or_are_fenced_again() {
		let code = format!("```js\n{}\n```", ["const value = 1;"; 10].join("\n"));
		let source = format!("{}\n\n{code}\n\n{}", paragraph(170), paragraph(20));
		let plan = check(&source, 1000);
		assert!(plan.parts.iter().any(|part| part.content.contains(&code)));
		let rows: Vec<_> = (0..200)
			.map(|index| format!("line {index} of the code"))
			.collect();
		let source = format!("Intro.\n\n```py\n{}\n```\n\nOutro.", rows.join("\n"));
		let plan = check(&source, 2000);
		let fenced: Vec<_> = plan
			.parts
			.iter()
			.filter(|part| part.content.starts_with("```py\n"))
			.collect();
		assert!(fenced.len() >= 2);
		assert!(fenced.iter().all(|part| part.content.ends_with("\n```")));
		let rest = plan.remainder(2);
		assert!(rest.starts_with("```py\n") && rest.ends_with("Outro."));
		// An unclosed block and a single endless line still end.
		check(&format!("```\n{}", "x".repeat(5000)), 2000);
		let plan = Plan::new(&format!("```{}", "x".repeat(5000)), 2000);
		assert_eq!(plan.parts.len(), 3);
	}

	#[test]
	fn the_remainder_is_the_unsent_source_and_keeps_an_open_quote() {
		let source = vec![paragraph(80); 6].join("\n\n\n");
		let plan = check(&source, 1000);
		assert_eq!(plan.remainder(0), source);
		assert_eq!(plan.remainder(1), source[plan.parts[1].span.start..]);
		assert_eq!(plan.remainder(plan.parts.len()), "");
		let plan = check(&format!(">>> {source}"), 1000);
		assert!(
			plan.parts
				.iter()
				.all(|part| part.content.starts_with(QUOTE))
		);
		assert!(plan.remainder(1).starts_with(QUOTE));
	}
}
