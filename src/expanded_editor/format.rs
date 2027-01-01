//! Toolbar formatting. Marks toggle around the selection, line formats toggle on every touched
//! line, and both leave the selection on the same words.
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
	Bold,
	Italic,
	Underline,
	Strikethrough,
	Spoiler,
	Code,
	CodeBlock,
	/// Cycles through the three heading sizes and back to plain text.
	Heading,
	Subtext,
	Quote,
	List,
	Dash,
}

/// The new text and selection; offsets are bytes.
#[derive(Debug, PartialEq, Eq)]
pub struct Edit {
	pub text: String,
	pub selection: Range<usize>,
}

pub fn apply(text: &str, selection: Range<usize>, format: Format) -> Edit {
	match format {
		Format::Bold => mark(text, selection, "**"),
		Format::Italic => mark(text, selection, "*"),
		Format::Underline => mark(text, selection, "__"),
		Format::Strikethrough => mark(text, selection, "~~"),
		Format::Spoiler => mark(text, selection, "||"),
		Format::Code => mark(text, selection, "`"),
		Format::CodeBlock => code_block(text, selection),
		Format::Heading | Format::Subtext | Format::Quote | Format::List => {
			toggle_lines(text, selection, format)
		}
		Format::Dash => {
			let before = &text[..selection.start];
			let line = &before[before.rfind('\n').map_or(0, |at| at + 1)..];
			// It opens dialogue at the start of a line and joins words elsewhere.
			let opens = line.is_empty() || line == "> " || before.ends_with(' ');
			replace(text, selection, if opens { "— " } else { "—" })
		}
	}
}

/// Puts `block` in its own paragraph in place of the selection, with the caret below it.
pub fn insert_block(text: &str, selection: Range<usize>, block: &str) -> Edit {
	let before = text[..selection.start].trim_end();
	let after = text[selection.end..].trim_start();
	let gap = if before.is_empty() { "" } else { "\n\n" };
	let head = format!("{before}{gap}{block}\n\n");
	let caret = head.len();
	Edit {
		text: if after.is_empty() {
			head
		} else {
			format!("{head}\n\n{after}")
		},
		selection: caret..caret,
	}
}

pub fn quote(author: &str, content: &str) -> String {
	let mut out = format!("> **{author}**");
	for line in content.trim().lines() {
		out.push_str("\n> ");
		if !line.trim().is_empty() {
			out.push_str(line);
		}
	}
	out
}

fn replace(text: &str, range: Range<usize>, with: &str) -> Edit {
	let caret = range.start + with.len();
	let mut text = text.to_owned();
	text.replace_range(range, with);
	Edit {
		text,
		selection: caret..caret,
	}
}

fn mark(text: &str, selection: Range<usize>, marker: &str) -> Edit {
	// Marks hug the words: Discord ignores a marker next to a space.
	let selected = &text[selection.clone()];
	let start = selection.start + selected.len() - selected.trim_start().len();
	let end = start.max(selection.start + selected.trim_end().len());
	let (before, selected, after) = (&text[..start], &text[start..end], &text[end..]);
	let doubled = marker == "`" && selected.contains('`');
	let (open, close) = if doubled {
		("`` ", " ``")
	} else {
		(marker, marker)
	};
	let sign = marker.chars().next().unwrap_or_default();
	let run = |side: &str, end: bool| {
		if end {
			side.len() - side.trim_end_matches(sign).len()
		} else {
			side.len() - side.trim_start_matches(sign).len()
		}
	};
	// `*` is italic only in an odd run: `**` is bold and `***` is both.
	let carries = |left: usize, right: usize| {
		let run = left.min(right);
		if marker == "*" {
			run % 2 == 1
		} else {
			run >= marker.len()
		}
	};
	let outside = if doubled {
		before.ends_with(open) && after.starts_with(close)
	} else {
		carries(run(before, true), run(after, false))
	};
	if outside {
		return Edit {
			text: format!(
				"{}{selected}{}",
				&before[..before.len() - open.len()],
				&after[close.len()..]
			),
			selection: start - open.len()..end - open.len(),
		};
	}
	let left = run(selected, false);
	if left < selected.len() && !doubled && carries(left, run(selected, true)) {
		let inner = &selected[marker.len()..selected.len() - marker.len()];
		return Edit {
			text: format!("{before}{inner}{after}"),
			selection: start..start + inner.len(),
		};
	}
	Edit {
		text: format!("{before}{open}{selected}{close}{after}"),
		selection: start + open.len()..end + open.len(),
	}
}

fn code_block(text: &str, selection: Range<usize>) -> Edit {
	const OPEN: &str = "```\n";
	const CLOSE: &str = "\n```";
	let (before, after) = (&text[..selection.start], &text[selection.end..]);
	let selected = &text[selection.clone()];
	if let (Some(before), Some(after)) = (before.strip_suffix(OPEN), after.strip_prefix(CLOSE)) {
		return Edit {
			text: format!("{before}{selected}{after}"),
			selection: before.len()..before.len() + selected.len(),
		};
	}
	// The fence needs its own lines.
	let lead = if before.is_empty() || before.ends_with('\n') {
		""
	} else {
		"\n"
	};
	let trail = if after.is_empty() || after.starts_with('\n') {
		""
	} else {
		"\n"
	};
	let start = before.len() + lead.len() + OPEN.len();
	Edit {
		text: format!("{before}{lead}{OPEN}{selected}{CLOSE}{trail}{after}"),
		selection: start..start + selected.len(),
	}
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
	Plain,
	Heading(u8),
	Subtext,
	List,
}

#[derive(Clone, Copy)]
struct Line<'a> {
	quoted: bool,
	kind: Kind,
	body: &'a str,
}

impl<'a> Line<'a> {
	fn parse(line: &'a str) -> Self {
		let (quoted, rest) = match line.strip_prefix("> ") {
			Some(rest) => (true, rest),
			None if line == ">" => (true, ""),
			None => (false, line),
		};
		let (kind, body) = [
			("### ", Kind::Heading(3)),
			("## ", Kind::Heading(2)),
			("# ", Kind::Heading(1)),
			("-# ", Kind::Subtext),
			("- ", Kind::List),
			("* ", Kind::List),
		]
		.into_iter()
		.find_map(|(prefix, kind)| Some((kind, rest.strip_prefix(prefix)?)))
		.unwrap_or((Kind::Plain, rest));
		Self { quoted, kind, body }
	}

	fn prefix(&self) -> String {
		let quote = if self.quoted { "> " } else { "" };
		let kind = match self.kind {
			Kind::Plain => "",
			Kind::Heading(1) => "# ",
			Kind::Heading(2) => "## ",
			Kind::Heading(_) => "### ",
			Kind::Subtext => "-# ",
			Kind::List => "- ",
		};
		format!("{quote}{kind}")
	}

	fn is_blank(&self) -> bool {
		self.kind == Kind::Plain && self.body.trim().is_empty()
	}
}

fn toggle_lines(text: &str, selection: Range<usize>, format: Format) -> Edit {
	let start = text[..selection.start].rfind('\n').map_or(0, |at| at + 1);
	// A selection that ends at the start of a line does not touch that line.
	let last = if selection.end > selection.start && text[..selection.end].ends_with('\n') {
		selection.end - 1
	} else {
		selection.end
	};
	let end = text[last..].find('\n').map_or(text.len(), |at| last + at);
	let lines: Vec<&str> = text[start..end].split('\n').collect();
	let parsed: Vec<Line<'_>> = lines.iter().map(|line| Line::parse(line)).collect();
	let all_blank = parsed.iter().all(Line::is_blank);
	let touched = |line: &Line<'_>| all_blank || !line.is_blank();
	let every =
		|test: &dyn Fn(&Line<'_>) -> bool| parsed.iter().filter(|line| touched(line)).all(test);
	let heading = match parsed
		.iter()
		.find(|line| touched(line))
		.map(|line| line.kind)
	{
		Some(Kind::Heading(3)) => Kind::Plain,
		Some(Kind::Heading(level)) => Kind::Heading(level + 1),
		_ => Kind::Heading(1),
	};
	let toggled = |kind: Kind| {
		if every(&|line| line.kind == kind) {
			Kind::Plain
		} else {
			kind
		}
	};
	let quoted = !every(&|line| line.quoted);
	let kind = match format {
		Format::Heading => heading,
		Format::Subtext => toggled(Kind::Subtext),
		_ => toggled(Kind::List),
	};

	let mut region = String::new();
	let mut moved = selection.clone();
	let mut old = start;
	for (index, (source, line)) in lines.iter().zip(&parsed).enumerate() {
		let mut next = *line;
		if touched(line) {
			if format == Format::Quote {
				next.quoted = quoted;
			} else {
				next.kind = kind;
			}
		}
		if index > 0 {
			region.push('\n');
		}
		let new = start + region.len();
		let (from, prefix) = (source.len() - line.body.len(), next.prefix());
		let place = |at: usize| new + prefix.len() + (at - old).saturating_sub(from);
		if (old..=old + source.len()).contains(&selection.start) {
			moved.start = place(selection.start);
		}
		if (old..=old + source.len()).contains(&selection.end) {
			moved.end = place(selection.end);
		}
		region.push_str(&prefix);
		region.push_str(line.body);
		old += source.len() + 1;
	}
	if selection.end > end {
		moved.end = start + region.len() + (selection.end - end);
	}
	Edit {
		text: format!("{}{region}{}", &text[..start], &text[end..]),
		selection: moved,
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// `^` marks the caret, or both ends of the selection.
	fn read(marked: &str) -> (String, Range<usize>) {
		let start = marked.find('^').unwrap();
		let end = marked.rfind('^').unwrap();
		(
			marked.replace('^', ""),
			start..if end > start { end - 1 } else { start },
		)
	}

	fn write(edit: Edit) -> String {
		let mut text = edit.text;
		text.insert(edit.selection.end, '^');
		if !edit.selection.is_empty() {
			text.insert(edit.selection.start, '^');
		}
		text
	}

	fn on(marked: &str, format: Format) -> String {
		let (text, selection) = read(marked);
		write(apply(&text, selection, format))
	}

	#[test]
	fn marks_toggle_around_the_words() {
		use Format::*;
		for (before, format, after) in [
			("say ^hello^ now", Bold, "say **^hello^** now"),
			("say **^hello^** now", Bold, "say ^hello^ now"),
			("say ^**hello**^ now", Bold, "say ^hello^ now"),
			("**^word^**", Italic, "***^word^***"),
			("***^word^***", Italic, "**^word^**"),
			("***^word^***", Bold, "*^word^*"),
			("a^ big ^b", Bold, "a **^big^** b"),
			("ação ^é^ boa", Spoiler, "ação ||^é^|| boa"),
			("hi ^", Bold, "hi **^**"),
			("hi **^**", Bold, "hi ^"),
			("say ^x^ y", CodeBlock, "say \n```\n^x^\n```\n y"),
			("```\n^x^\n```", CodeBlock, "^x^"),
			("^a`b^", Code, "`` ^a`b^ ``"),
			("`` ^a`b^ ``", Code, "^a`b^"),
		] {
			assert_eq!(on(before, format), after);
		}
	}

	#[test]
	fn line_formats_toggle_every_touched_line_and_keep_the_selection() {
		use Format::*;
		for (before, format, after) in [
			("Ti^tle", Heading, "# Ti^tle"),
			("## Ti^tle", Heading, "### Ti^tle"),
			("### Ti^tle", Heading, "Ti^tle"),
			("> - it^em", Heading, "> # it^em"),
			("one\n^", List, "one\n- ^"),
			("^\nsecond", Heading, "# ^\nsecond"),
			("^one\n\ntwo^\nthree", Quote, "> ^one\n\n> two^\nthree"),
			("> ^one\n\n> two^\nthree", Quote, "^one\n\ntwo^\nthree"),
			("^a\n^b", List, "- ^a\n^b"),
			("^a\n- b^", List, "- ^a\n- b^"),
			("-# ^a^", Subtext, "^a^"),
		] {
			assert_eq!(on(before, format), after);
		}
	}

	#[test]
	fn dashes_and_quotes_land_where_a_writer_expects_them() {
		for (before, after) in [
			("^", "— ^"),
			("> ^", "> — ^"),
			("wait^", "wait—^"),
			("a ^xyz^ b", "a — ^ b"),
		] {
			assert_eq!(on(before, Format::Dash), after);
		}
		let block = |marked: &str| {
			let (text, selection) = read(marked);
			write(insert_block(&text, selection, "> q"))
		};
		assert_eq!(block("first line^"), "first line\n\n> q\n\n^");
		assert_eq!(block("^"), "> q\n\n^");
		assert_eq!(block("a\n\n^\n\nb"), "a\n\n> q\n\n^\n\nb");
		assert_eq!(
			quote("Ana", " hi\n\nthere \n"),
			"> **Ana**\n> hi\n> \n> there"
		);
	}
}
