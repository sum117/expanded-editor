//! The expanded editor: a page for long texts in place of the conversation. It writes the same
//! draft as the composer and sends a text over the message limit as several messages.
mod chrome;
mod format;
mod send;
mod split;
mod text;

use crate::{
	MessagingUi, composer_text, design, emoji_picker, fonts, formatting, markdown, mentions,
	motion, text_menu, timestamp_picker,
};
use client_core::{Command, MAX_DRAFT_BYTES, State};
use egui::text::{CCursor, CCursorRange};
use format::Format;
use model::{Id, WritingFace};
use send::{Outgoing, Send};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Quiet after the last key before the draft is stored.
const SAVE_DELAY: f64 = 0.4;
const HEADER: f32 = 48.0;
const FOOTER: f32 = 56.0;
const RECENT: f32 = 340.0;
/// Narrower windows have no room for the messages beside the text.
const RECENT_MIN: f32 = 860.0;

#[derive(Default)]
pub struct ExpandedEditor {
	pub preferences: model::WritingPreferences,
	/// Set once when a writing typeface is first needed; the host loads the installed ones.
	pub faces_wanted: bool,
	faces_asked: bool,
	open: Option<Open>,
}

struct Open {
	generation: u64,
	channel: Id,
	layout: composer_text::Layout,
	/// The text lost focus to a button; give it back.
	focus: bool,
	/// Frames that still bring the caret into view. The frame after an edit counts too: the
	/// first key in an empty field is laid out one frame late.
	follow: u8,
	preview: bool,
	calm: bool,
	calm_since: f64,
	send: Send,
	counted: Counted,
	/// When the text last changed without being stored yet.
	unsaved: Option<f64>,
	saved: bool,
	typed: f64,
	goal_reached: bool,
	goal_flash: Option<f64>,
	/// The selection while the text last had focus, for buttons that take the focus away.
	selection: Option<CCursorRange>,
	formats: markdown::FormatCache,
}

impl Open {
	fn new(generation: u64, channel: Id) -> Self {
		Self {
			generation,
			channel,
			layout: composer_text::Layout::default(),
			focus: true,
			follow: 2,
			preview: false,
			calm: false,
			calm_since: 0.0,
			send: Send::Idle,
			counted: Counted::default(),
			unsaved: None,
			saved: false,
			typed: 0.0,
			goal_reached: false,
			goal_flash: None,
			selection: None,
			formats: markdown::FormatCache::default(),
		}
	}
}

/// What the footer shows, kept until the text or the limit changes.
#[derive(Default)]
struct Counted {
	key: u64,
	words: usize,
	chars: usize,
	outgoing: Outgoing,
}

/// What the header, footer and side panel ask for; applied once they are drawn.
#[derive(Default)]
struct Asked {
	format: Option<Format>,
	quote: Option<String>,
	preview: Option<bool>,
	calm: bool,
	send: bool,
	close: bool,
}

impl ExpandedEditor {
	pub(crate) fn is_open(&self) -> bool {
		self.open.is_some()
	}

	fn measure(&self, ui: &egui::Ui) -> (egui::FontId, f32, f32) {
		let size = f32::from(self.preferences.size);
		let family = fonts::writing_family(ui.ctx(), self.preferences.face)
			.unwrap_or(egui::FontFamily::Proportional);
		let font = egui::FontId::new(size, family);
		let (width, leading) = match self.preferences.face {
			WritingFace::Interface => (30.0 * size, 1.6),
			WritingFace::Serif => (33.5 * size, 1.65),
			WritingFace::Writer => (38.0 * size, 1.6),
			WritingFace::Mono => (
				70.0 * ui.fonts_mut(|fonts| fonts.glyph_width(&font, '0')),
				1.55,
			),
		};
		(font, width, (size * leading).round())
	}
}

fn editor_id(channel: Id) -> egui::Id {
	egui::Id::unique(("expanded-editor", channel))
}

fn byte_at(text: &str, index: usize) -> usize {
	text.char_indices()
		.nth(index)
		.map_or(text.len(), |(byte, _)| byte)
}

/// Replaces text and selection as one undo step.
fn write(ctx: &egui::Context, id: egui::Id, draft: &mut String, edit: format::Edit) {
	let chars = |byte: usize| CCursor::new(edit.text[..byte].chars().count());
	let range = CCursorRange::two(chars(edit.selection.start), chars(edit.selection.end));
	let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
	state.checkpoint_undo(draft);
	*draft = edit.text;
	state.cursor.set_char_range(Some(range));
	state.checkpoint_undo(draft);
	state.store(ctx, id);
}

impl MessagingUi {
	pub(crate) fn can_expand_composer(&self, state: &State, channel: Id) -> bool {
		self.editing.is_none()
			&& self.slash_commands.active.is_none()
			&& state.can_compose(channel)
			&& state.draft_bytes() < MAX_DRAFT_BYTES
			&& (state.drafts.contains_key(&channel) || state.drafts.len() < 64)
	}

	pub(crate) fn expand_composer(&mut self, ctx: &egui::Context, state: &State, channel: Id) {
		let draft = state.drafts.get(&channel).map_or("", String::as_str);
		let mut editor = egui::text_edit::TextEditState::default();
		editor
			.cursor
			.set_char_range(Some(CCursorRange::one(CCursor::new(draft.chars().count()))));
		editor.checkpoint_undo(draft);
		editor.store(ctx, editor_id(channel));
		self.mention_menu = mentions::Menu::default();
		self.emoji_picker.reset();
		self.ime_active = false;
		self.expanded_editor.open = Some(Open {
			// A text that is already long enough has nothing to celebrate.
			goal_reached: text::goal(text::words(draft), &self.expanded_editor.preferences)
				.is_some_and(|goal| goal.reached),
			..Open::new(state.generation, channel)
		});
		ctx.request_repaint();
	}

	/// Opens or closes on the shortcut, and lets go of a conversation that is no longer shown.
	pub(crate) fn sync_expanded_editor(
		&mut self,
		ctx: &egui::Context,
		state: &mut State,
		shortcut: bool,
	) {
		if let Some(open) = &self.expanded_editor.open
			&& (open.generation != state.generation || state.selected != Some(open.channel))
		{
			self.close_expanded_editor(ctx, state);
		}
		if shortcut
			&& let Some(channel) = state.selected
			&& ctx.input_mut(|input| {
				self.keybinds
					.chords(model::KeybindAction::OpenExpandedEditor)
					.any(|chord| crate::keybinds::pressed_exact(input, chord))
			}) {
			if self.expanded_editor.is_open() {
				self.close_expanded_editor(ctx, state);
			} else if self.can_expand_composer(state, channel) {
				self.expand_composer(ctx, state, channel);
			}
		}
	}

	fn close_expanded_editor(&mut self, ctx: &egui::Context, state: &mut State) {
		let Some(open) = self.expanded_editor.open.take() else {
			return;
		};
		// Another account's drafts are not this text's place any more.
		if open.generation == state.generation {
			if let Send::Running(running) = &open.send {
				self.replace_draft(state, open.channel, running.left());
			} else if open.unsaved.is_some() {
				self.draft_changes.push(open.channel);
			}
		}
		egui::text_edit::TextEditState::default().store(ctx, editor_id(open.channel));
		self.mention_menu = mentions::Menu::default();
		self.ime_active = false;
		// The composer starts a fresh undo history at the end of the text.
		self.composer_undo = None;
		self.refocus_composer = true;
		ctx.request_repaint();
	}

	/// Draws the editor in the space below the title bar.
	pub(crate) fn show_expanded_editor(
		&mut self,
		ui: &mut egui::Ui,
		state: &mut State,
		commands: &mut Vec<Command>,
	) {
		let Some(mut open) = self.expanded_editor.open.take() else {
			return;
		};
		let ctx = ui.ctx().clone();
		let channel = open.channel;
		if matches!(
			self.expanded_editor.preferences.face,
			WritingFace::Serif | WritingFace::Writer
		) && !std::mem::replace(&mut self.expanded_editor.faces_asked, true)
		{
			self.expanded_editor.faces_wanted = true;
		}
		open.send = match std::mem::take(&mut open.send) {
			Send::Running(running) => {
				match self.keep_sending(&ctx, state, channel, running, commands) {
					Some(send) => {
						if matches!(send, Send::Failed(_)) {
							open.focus = true;
							open.preview = false;
						}
						send
					}
					None => {
						open.send = Send::Idle;
						open.unsaved = None;
						self.expanded_editor.open = Some(open);
						self.close_expanded_editor(&ctx, state);
						return;
					}
				}
			}
			other => other,
		};

		let now = ctx.input(|input| input.time);
		let keyboard = ctx.memory(|memory| memory.top_modal_layer().is_none())
			&& !self.timestamp_picker.is_open()
			&& !self.switcher.is_open()
			&& !self.any_settings_open();
		let sending = matches!(open.send, Send::Running(_));
		// The text leaves the state while it is edited, so suggestions can read the rest of it.
		let mut draft = state.drafts.remove(&channel).unwrap_or_default();
		let before = draft.len();
		let mut asked = Asked::default();
		let mut changed = false;
		if keyboard && !self.ime_active {
			self.expanded_keys(&ctx, &open, &mut asked);
		}

		let full = ui.available_rect_before_wrap();
		let colors = design::palette(ui);
		ui.painter().rect_filled(
			full,
			0,
			design::section_surface(ui, colors.chat, design::ImageSection::MessageList),
		);
		design::paint_chat_background(ui, full);
		let mut page = full;
		page.min.y += HEADER;
		if !open.calm {
			page.max.y -= FOOTER;
			if matches!(open.send, Send::Failed(_)) {
				page.max.y -= chrome::NOTICE;
			}
			if self.expanded_editor.preferences.recent && full.width() >= RECENT_MIN {
				let panel = egui::Rect::from_min_max(
					egui::pos2(page.right() - RECENT, page.top()),
					egui::pos2(page.right(), full.bottom()),
				);
				page.max.x = panel.left();
				self.recent_panel(ui, panel, state, &mut open, &mut asked);
			}
		}

		let limit = state.content_limit();
		self.count(&mut open, &draft, limit);
		if open.preview {
			self.preview_page(ui, page, state, &mut open);
		} else {
			changed |= self.writing_page(
				ui,
				page,
				state,
				&mut open,
				&mut draft,
				keyboard && !sending,
				commands,
			);
		}
		if changed {
			self.count(&mut open, &draft, limit);
		}
		let goal = text::goal(open.counted.words, &self.expanded_editor.preferences);
		let reached = goal.is_some_and(|goal| goal.reached);
		if reached && !open.goal_reached && !sending {
			open.goal_flash = Some(now);
		}
		if !sending {
			open.goal_reached = reached;
		}
		self.chrome(ui, full, state, &mut open, goal, &mut asked);

		if let Some(format) = asked.format.filter(|_| !sending && !open.preview) {
			let selection = selected(&draft, open.selection);
			let edit = format::apply(&draft, selection, format);
			write(&ctx, editor_id(channel), &mut draft, edit);
			changed = true;
			open.focus = true;
		}
		if let Some(quote) = asked.quote.filter(|_| !sending) {
			let selection = selected(&draft, open.selection);
			let edit = format::insert_block(&draft, selection, &quote);
			write(&ctx, editor_id(channel), &mut draft, edit);
			changed = true;
			open.preview = false;
			open.focus = true;
		}
		if let Some(preview) = asked.preview {
			open.preview = preview;
			open.focus = !preview;
			open.follow = 2;
		}
		if asked.calm {
			open.calm = !open.calm;
			open.calm_since = now;
			open.focus = !open.preview;
			open.follow = 2;
		}
		if changed {
			open.typed = now;
			open.follow = 1;
			open.unsaved = Some(now);
			open.saved = false;
			if matches!(open.send, Send::Failed(_)) {
				open.send = Send::Idle;
			}
			ctx.request_repaint();
			if !self.interface_tweak_on(extensions::InterfaceTweak::SilentTyping)
				&& !draft.is_empty()
				&& let Some(command) = state.prepare_typing(channel, std::time::Instant::now())
			{
				commands.push(command);
			}
		}
		if asked.send && !sending && state.can_send(channel) {
			open.send = self.start_sending(state, &draft);
			if matches!(open.send, Send::Running(_)) {
				open.preview = false;
				open.unsaved = None;
				self.draft_changes.push(channel);
				ctx.request_repaint();
			}
		}
		if draft.is_empty() {
			if before > 0 {
				self.clear_draft(state, channel);
				open.unsaved = None;
			}
		} else {
			state.drafts.insert(channel, draft);
		}
		if let Some(since) = open.unsaved {
			let left = since + SAVE_DELAY - now;
			if left <= 0.0 {
				self.draft_changes.push(channel);
				open.unsaved = None;
				open.saved = true;
			} else {
				ctx.request_repaint_after_secs(left as f32);
			}
		}
		self.expanded_editor.open = Some(open);
		if asked.close {
			self.close_expanded_editor(&ctx, state);
		}
	}

	fn count(&self, open: &mut Open, draft: &str, limit: usize) {
		let mut hasher = DefaultHasher::new();
		(draft, limit).hash(&mut hasher);
		let key = hasher.finish().max(1);
		if open.counted.key != key {
			let text = model::message_options::content(draft).0;
			open.counted = Counted {
				key,
				words: text::words(text),
				chars: text.trim().chars().count(),
				outgoing: self.outgoing(draft, limit),
			};
		}
	}

	fn expanded_keys(&mut self, ctx: &egui::Context, open: &Open, asked: &mut Asked) {
		use egui::{Key, Modifiers};
		let command_shift = Modifiers::COMMAND | Modifiers::SHIFT;
		ctx.input_mut(|input| {
			asked.send = input.consume_key(Modifiers::COMMAND, Key::Enter);
			if input.consume_key(command_shift, Key::P) {
				asked.preview = Some(!open.preview);
			}
			asked.calm = input.consume_key(command_shift, Key::F);
		});
		if !open.preview {
			asked.format =
				formatting::Style::consume(ctx, &self.keybinds).map(|style| match style {
					formatting::Style::Bold => Format::Bold,
					formatting::Style::Italic => Format::Italic,
					formatting::Style::Underline => Format::Underline,
					formatting::Style::Strikethrough => Format::Strikethrough,
					formatting::Style::Code => Format::Code,
					formatting::Style::CodeBlock => Format::CodeBlock,
					formatting::Style::Spoiler => Format::Spoiler,
				});
		}
		// Menus, suggestions and whatever the recent messages opened close first; the text field
		// keeps its focus on Escape.
		let taken = self.popup_open_frame
			|| egui::Popup::is_any_open(ctx)
			|| self.profile.open_user().is_some()
			|| self.profile_image.is_some()
			|| self.timeline.viewing.is_some()
			|| self.timeline.embed_viewing.is_some()
			|| self.mention_menu.claims_tab()
			|| self.mention_menu.needs_games()
			|| text_menu::takes_escape(ctx, editor_id(open.channel));
		if !taken && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
			if open.preview {
				asked.preview = Some(false);
			} else if open.calm {
				asked.calm = true;
			} else {
				asked.close = true;
			}
		}
	}

	/// The text column. Returns whether the text changed.
	#[allow(clippy::too_many_arguments)]
	fn writing_page(
		&mut self,
		ui: &mut egui::Ui,
		page: egui::Rect,
		state: &mut State,
		open: &mut Open,
		draft: &mut String,
		enabled: bool,
		commands: &mut Vec<Command>,
	) -> bool {
		let ctx = ui.ctx().clone();
		let channel = open.channel;
		let id = editor_id(channel);
		let mut changed = false;
		let (font, measure, leading) = self.expanded_editor.measure(ui);
		// The limit applies to each message, not to the text.
		emoji_picker::set_content_limit(usize::MAX / 2);
		let remaining = MAX_DRAFT_BYTES.saturating_sub(state.draft_bytes());

		let target = timestamp_picker::Target {
			generation: state.generation,
			channel,
			editing: None,
		};
		let mut pick = self.timestamp_picker.show(&ctx, target);
		let composing = self.ime_active;
		let input_method = ctx.input(|input| input.events.iter().any(crate::ime_updates_text));
		ctx.input(|input| {
			for event in &input.events {
				match event {
					egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
						self.ime_active = enabled && !text.is_empty();
					}
					egui::Event::Ime(egui::ImeEvent::Commit(_)) => self.ime_active = false,
					_ => {}
				}
			}
		});
		let settled = enabled && !composing && !self.ime_active && !input_method;
		if enabled
			&& (std::mem::take(&mut open.focus)
				|| self.mention_menu.pointer_interacting(&ctx, channel))
		{
			ctx.memory_mut(|memory| memory.request_focus(id));
		}
		text_menu::restore_opener(&ctx);
		text_menu::apply_refocus(&ctx, id);
		let focused = ctx.memory(|memory| memory.has_focus(id));
		let listing = enabled && !self.ime_active && focused;
		let users = if listing || draft.contains("<@") {
			mentions::known_users(state, channel)
		} else {
			Vec::new()
		};
		let mass = state.permission(channel, model::permissions::MENTION_EVERYONE) == Some(true);
		let caret = egui::TextEdit::load_state(&ctx, id)
			.and_then(|state| state.cursor.char_range())
			.filter(CCursorRange::is_empty)
			.map(|range| range.primary.index.0);
		self.mention_menu.hide_nitro_emojis = self.hide_nitro_emojis;
		if std::mem::take(&mut self.mention_menu.retry_games) {
			state.game_mentions.status = client_core::game_mentions::Status::Idle;
		}
		self.mention_menu
			.refresh(state, channel, draft, caret.filter(|_| listing), &users);
		if state.game_mentions.status == client_core::game_mentions::Status::Idle
			&& (self.mention_menu.needs_games() || draft.contains("<@$"))
		{
			state.game_mentions.request();
			ctx.request_repaint();
		}
		if settled && focused {
			pick = pick.or_else(|| self.mention_menu.keys(&ctx));
		}
		let place = |ctx: &egui::Context, cursor: usize| {
			let mut editor = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
			editor
				.cursor
				.set_char_range(Some(CCursorRange::one(CCursor::new(cursor))));
			editor.store(ctx, id);
		};
		if let Some(pick) = pick
			&& let Some(cursor) = self.timestamp_picker.accept(draft, pick, target, remaining)
		{
			place(&ctx, cursor);
			changed = true;
		}
		if settled
			&& focused
			&& let Some(caret) = caret
			&& let Some(cursor) = emoji_picker::complete_shortcode(draft, caret, remaining, false)
		{
			place(&ctx, cursor);
			changed = true;
		}

		let demo = state.demo;
		let scope = Scope {
			state,
			channel,
			users: &users,
			mass,
		};
		let calm = open.calm;
		let follow = open.follow > 0;
		open.follow = open.follow.saturating_sub(1);
		if follow {
			ctx.request_repaint();
		}
		let layout = &mut open.layout;
		layout.leading = Some(leading);
		let width = measure.min(page.width() - 64.0).max(120.0);
		let left = page.center().x - width / 2.0;
		let mut child = ui.new_child(
			egui::UiBuilder::new()
				.scope_id(id.with("page"))
				.max_rect(page),
		);
		child.set_clip_rect(page.intersect(ui.clip_rect()));
		let selection = text_menu::selection_for_menu(&ctx, id);
		let mut beside = None;
		let mut output = egui::ScrollArea::vertical()
			.id_salt("text")
			.auto_shrink([false, false])
			.show(&mut child, |ui| {
				ui.style_mut()
					.text_styles
					.insert(egui::TextStyle::Body, font.clone());
				let space = ui
					.interact(ui.clip_rect(), id.with("beside"), egui::Sense::click())
					.on_hover_cursor(egui::CursorIcon::Text);
				if space.clicked() {
					beside = space.interact_pointer_pos();
				}
				let (above, below) = if calm {
					(page.height() * 0.5, page.height() * 0.5)
				} else {
					(HEADER, page.height() * 0.35)
				};
				ui.add_space(above);
				let column = egui::Rect::from_min_size(
					egui::pos2(left, ui.cursor().top()),
					egui::vec2(width, f32::INFINITY),
				);
				let output = ui
					.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
						if settled {
							if ctx.input(|input| {
								input.key_pressed(egui::Key::Backspace)
									|| input.key_pressed(egui::Key::Delete)
							}) {
								galley(layout, ui, draft, width, &scope, &mut self.avatars);
								layout.select_deleted_inline(&ctx, id);
							}
							composer_text::paste_link_on_selection(&ctx, id, draft, usize::MAX / 8);
						}
						let rtl = layout.bidi_active(draft);
						if rtl && focused && caret_reads_rtl(&ctx, id, draft) {
							composer_text::swap_arrows(&ctx);
						}
						let behind = ui.painter().add(egui::Shape::Noop);
						let avatars = &mut self.avatars;
						let mut layouter =
							|ui: &egui::Ui, buffer: &dyn egui::TextBuffer, width: f32| {
								galley(layout, ui, buffer.as_str(), width, &scope, avatars)
							};
						let hint = egui::RichText::new(crate::composer_hint(state, channel));
						let mut output = ui
							.scope(|ui| {
								// Visual-order text paints its own caret and selection.
								if rtl {
									let visuals = ui.visuals_mut();
									visuals.text_cursor.stroke.color = egui::Color32::TRANSPARENT;
									visuals.selection.bg_fill = egui::Color32::TRANSPARENT;
								}
								egui::TextEdit::multiline(draft)
									.id(id)
									.interactive(enabled)
									.layouter(&mut layouter)
									.event_filter(egui::EventFilter {
										tab: self.mention_menu.claims_tab(),
										horizontal_arrows: true,
										vertical_arrows: true,
										escape: true,
									})
									.desired_rows(1)
									.desired_width(f32::INFINITY)
									.frame(egui::Frame::NONE)
									.hint_text(hint)
									.show(ui)
							})
							.inner;
						layout.bidi_pointer(&mut output, &ctx);
						layout.paint(ui, &output, &mut self.avatars);
						if rtl {
							layout.paint_bidi(ui, &output, behind);
						} else {
							self.spelling.paint(ui, &output, draft);
						}
						self.spelling
							.track_menu_target(&ctx, id, &output, draft, !rtl);
						output
					})
					.inner;
				ui.add_space(below);
				if let Some(at) = beside.take() {
					let cursor = output.galley.cursor_from_pos(at - output.galley_pos);
					place(&ctx, cursor.index.0);
					ctx.memory_mut(|memory| memory.request_focus(id));
				}
				let moved = output.response.changed() || changed || follow;
				if moved
					&& let Some(range) = output.cursor_range
					&& !ctx.input(|input| input.pointer.any_down())
				{
					let line = output
						.galley
						.pos_from_cursor(range.primary)
						.translate(output.galley_pos.to_vec2());
					if calm {
						ui.scroll_to_rect(line, Some(egui::Align::Center));
					} else {
						ui.scroll_to_rect(line.expand2(egui::vec2(0.0, leading * 2.0)), None);
					}
				}
				output
			})
			.inner;

		if settled {
			layout.snap_cursor(&mut output, &ctx);
		}
		if output.response.has_focus() {
			open.selection = output.cursor_range;
		}
		let cursor = output
			.cursor_range
			.filter(CCursorRange::is_empty)
			.map(|range| range.primary);
		self.mention_menu.refresh(
			state,
			channel,
			draft,
			cursor.map(|cursor| cursor.index.0).filter(|_| listing),
			&users,
		);
		// egui moves the focus on a Tab nobody claimed the frame before.
		if listing && self.mention_menu.claims_tab() {
			ctx.memory_mut(|memory| {
				memory.set_focus_lock_filter(
					id,
					egui::EventFilter {
						tab: true,
						horizontal_arrows: true,
						vertical_arrows: true,
						escape: true,
					},
				);
			});
		}
		if let Some(cursor) = cursor {
			let line = output
				.galley
				.pos_from_cursor(cursor)
				.translate(output.galley_pos.to_vec2());
			let anchor = egui::Rect::from_min_max(
				egui::pos2(left, line.top()),
				egui::pos2(left + width.min(560.0), line.bottom()),
			);
			if let Some(pick) = self.mention_menu.show(ui, anchor, &mut self.avatars, demo)
				&& let Some(cursor) = self.timestamp_picker.accept(draft, pick, target, remaining)
			{
				place(&ctx, cursor);
				output.response.request_focus();
				changed = true;
			}
		}
		let anchor = layout.bidi_caret_anchor(&output);
		if text_menu::show(
			&mut output.response,
			id,
			draft,
			settled,
			selection,
			anchor,
			Some(text_menu::ComposerSpelling {
				spelling: &mut self.spelling,
				content_limit: usize::MAX / 2,
				allow_silent: true,
			}),
		) {
			ctx.memory_mut(|memory| memory.request_focus(id));
			ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
		}
		changed |= output.response.changed();
		if changed
			&& !self.ime_active
			&& let Some(editor) = egui::TextEdit::load_state(&ctx, id)
		{
			editor.checkpoint_undo(draft);
		}
		self.mention_lookup.text = self.mention_menu.member_query().to_owned();
		self.mention_lookup.sync(&ctx, state, channel, 0, commands);
		changed
	}
}

/// What mentions in the text are named from.
struct Scope<'a> {
	state: &'a State,
	channel: Id,
	users: &'a [model::User],
	mass: bool,
}

fn galley(
	layout: &mut composer_text::Layout,
	ui: &egui::Ui,
	text: &str,
	width: f32,
	scope: &Scope<'_>,
	avatars: &mut crate::avatars::Avatars,
) -> std::sync::Arc<egui::Galley> {
	layout.galley_games(
		ui,
		text,
		width,
		scope.users,
		mentions::known_roles(scope.state, scope.channel),
		&scope.state.channels,
		&scope.state.game_mentions,
		scope.mass,
		avatars,
		scope.state.demo,
	)
}

fn caret_reads_rtl(ctx: &egui::Context, id: egui::Id, draft: &str) -> bool {
	egui::TextEdit::load_state(ctx, id)
		.and_then(|state| state.cursor.char_range())
		.is_some_and(|range| composer_text::paragraph_rtl(draft, range.primary.index.0))
}

/// The selected bytes, or the end of the text.
fn selected(draft: &str, range: Option<CCursorRange>) -> std::ops::Range<usize> {
	range.map_or(draft.len()..draft.len(), |range| {
		let [start, end] = range.sorted_cursors().map(|cursor| cursor.index.0);
		byte_at(draft, start)..byte_at(draft, end)
	})
}

/// Eases between 0 and 1, at once while motion is reduced.
fn ease(ctx: &egui::Context, id: egui::Id, to: f32, seconds: f32) -> f32 {
	ctx.animate_value_with_time(id, to, motion::time(ctx, seconds))
}

#[cfg(test)]
mod tests;
