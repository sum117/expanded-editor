//! Everything around the text: the bar above, the counts below, recent messages and the preview.
use super::{
	Asked, FOOTER, HEADER, Open, RECENT_MIN, ease,
	format::{self, Format},
	send::Send,
	split::Boundary,
	text::{self, Goal},
};
use crate::{
	MessagingUi, design,
	i18n::{number, translate, translate_args, translate_count},
	icons::{self, Icon},
	markdown::FormatCache,
	menu,
};
use client_core::State;
use egui::{Align, Layout, Rect, RichText, Sense, UiBuilder, pos2, vec2};
use model::{Id, KeybindAction, WritingFace, WritingPreferences};
use std::time::Instant;

/// Space above the counts for the notice of a failed send.
pub(super) const NOTICE: f32 = 84.0;
const GOAL_FLASH: f64 = 4.4;
const CALM_HINT: f64 = 2.6;
const RECENT_MESSAGES: usize = 20;
/// Below this width the bar keeps the shortcuts and drops their buttons.
const TOOLBAR_MIN: f32 = 900.0;

/// Keys of the editor itself; the formatting keys follow the user's own shortcuts.
fn keys(parts: &[&str]) -> String {
	let command = if cfg!(target_os = "macos") {
		"⌘"
	} else {
		"Ctrl"
	};
	let mut out = vec![command];
	out.extend(parts);
	out.join("+")
}

fn child(ui: &mut egui::Ui, salt: &str, rect: Rect, layout: Layout) -> egui::Ui {
	let mut child = ui.new_child(
		UiBuilder::new()
			.id_salt(("expanded-editor", salt))
			.max_rect(rect)
			.layout(layout),
	);
	child.set_clip_rect(rect.intersect(ui.clip_rect()));
	child
}

/// A toolbar button: what it does, its glyph, its name and the shortcut that does the same.
type Tool = (Format, RichText, &'static str, Option<KeybindAction>);

impl MessagingUi {
	pub(super) fn chrome(
		&mut self,
		ui: &mut egui::Ui,
		full: Rect,
		state: &mut State,
		open: &mut Open,
		goal: Option<Goal>,
		asked: &mut Asked,
	) {
		let bar = Rect::from_min_size(full.min, vec2(full.width(), HEADER));
		if open.calm {
			self.calm_whisper(ui, full, open, goal);
			let since = ui.input(|input| input.time) - open.typed;
			let typing = since < 1.5;
			let moved = ui.input(|input| input.pointer.time_since_last_movement()) as f64;
			// A pointer left on the bar does not keep it there while writing goes on.
			let near = ui.rect_contains_pointer(bar.expand2(vec2(0.0, 24.0)))
				&& (!typing || moved < since);
			if typing {
				ui.ctx().request_repaint_after_secs((1.5 - since) as f32);
			}
			let shown = if near || egui::Popup::is_any_open(ui.ctx()) {
				1.0
			} else if typing {
				0.0
			} else {
				0.35
			};
			let shown = ease(ui.ctx(), ui.scope_id().with("calm-bar"), shown, 0.18);
			if shown > 0.01 {
				let mut ui = child(ui, "bar", bar, Layout::left_to_right(Align::Center));
				ui.set_opacity(shown);
				self.bar(&mut ui, bar, state, open, goal, asked);
			}
			return;
		}
		let mut top = child(ui, "bar", bar, Layout::left_to_right(Align::Center));
		self.bar(&mut top, bar, state, open, goal, asked);
		let mut foot = Rect::from_min_max(pos2(full.left(), full.bottom() - FOOTER), full.max);
		if self.expanded_editor.preferences.recent && full.width() >= RECENT_MIN {
			foot.max.x -= super::RECENT;
		}
		self.foot(ui, foot, state, open, goal, asked);
	}

	fn bar(
		&mut self,
		ui: &mut egui::Ui,
		bar: Rect,
		state: &mut State,
		open: &mut Open,
		goal: Option<Goal>,
		asked: &mut Asked,
	) {
		let colors = design::palette(ui);
		let edge = bar.bottom() - 0.5;
		ui.painter()
			.hline(bar.x_range(), edge, egui::Stroke::new(1.0, colors.border));
		if let Some(goal) = goal {
			let ratio = ease(ui.ctx(), ui.scope_id().with("goal"), goal.ratio, 0.25);
			ui.painter().rect_filled(
				Rect::from_min_max(
					pos2(bar.left(), bar.bottom() - 2.0),
					pos2(bar.left() + bar.width() * ratio, bar.bottom()),
				),
				0,
				if goal.reached {
					colors.positive
				} else {
					colors.accent
				},
			);
		}
		ui.spacing_mut().item_spacing.x = 6.0;
		ui.add_space(16.0);
		if let Some(known) = state.channel(open.channel) {
			if known.guild.is_some() {
				let icon = crate::channel_pill::icon(known, &state.channels);
				icons::inline(ui, icon, 18.0, colors.muted);
			}
			let room = if state.reply.is_some() { 180.0 } else { 260.0 };
			let name = state.conversation_name(known);
			let title = design::semibold(ui, name, 15.0).color(colors.text_strong);
			let wanted = ui
				.painter()
				.layout_no_wrap(
					name.to_owned(),
					egui::FontId::new(15.0, design::semibold_family(ui.ctx())),
					colors.text,
				)
				.size()
				.x;
			ui.allocate_ui_with_layout(
				vec2(wanted.ceil().min(room) + 1.0, HEADER),
				Layout::left_to_right(Align::Center),
				|ui| {
					ui.add(egui::Label::new(title).truncate())
						.on_hover_text(name)
				},
			);
		}
		self.reply_chip(ui, state, &colors);

		ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
			ui.spacing_mut().item_spacing.x = 6.0;
			ui.add_space(12.0);
			let label = format!(
				"{} ({})",
				translate(if open.calm {
					"expanded-editor-leave-calm"
				} else {
					"expanded-editor-calm"
				}),
				keys(&["Shift", "F"])
			);
			if icons::toggle(ui, Icon::Fullscreen, 32.0, open.calm, &label).clicked() {
				asked.calm = true;
			}
			if !open.calm && bar.width() >= RECENT_MIN {
				let recent = self.expanded_editor.preferences.recent;
				if icons::toggle(
					ui,
					Icon::Threads,
					32.0,
					recent,
					&translate("expanded-editor-recent"),
				)
				.clicked()
				{
					self.expanded_editor.preferences.recent = !recent;
				}
			}
			self.typography(ui);
			ui.add_space(2.0);
			let chosen = ui
				.scope(|ui| {
					design::segmented(
						ui,
						&["expanded-editor-write", "expanded-editor-preview"],
						usize::from(open.preview),
					)
				})
				.inner;
			if let Some(chosen) = chosen {
				asked.preview = Some(chosen == 1);
			}
			if !open.preview && bar.width() >= TOOLBAR_MIN {
				ui.add_space(10.0);
				self.toolbar(ui, asked);
			}
		});
	}

	fn reply_chip(&mut self, ui: &mut egui::Ui, state: &mut State, colors: &design::Palette) {
		let Some(reply) = state.reply else { return };
		let author = self.reply_author(state, reply.target());
		egui::Frame::new()
			.fill(colors.raised)
			.corner_radius(6)
			.inner_margin(egui::Margin::symmetric(8, 3))
			.show(ui, |ui| {
				ui.spacing_mut().item_spacing.x = 5.0;
				icons::inline(ui, Icon::Reply, 14.0, colors.muted);
				let label = format!("{} {author}", translate("lib-ime-updates-text-replying-to"));
				ui.add(
					egui::Label::new(RichText::new(label).size(12.0).color(colors.muted))
						.truncate(),
				);
				if icons::button(
					ui,
					Icon::Close,
					18.0,
					&translate("lib-ime-updates-text-cancel-reply"),
				)
				.clicked()
				{
					state.reply = None;
				}
			});
	}

	/// Drawn right to left, so the groups are listed from the last button to the first.
	fn toolbar(&self, ui: &mut egui::Ui, asked: &mut Asked) {
		let glyph = |text: &str| RichText::new(text).size(14.0);
		let bold = |ui: &egui::Ui, text: &str| design::semibold(ui, text, 14.0);
		let groups: [&[Tool]; 2] = [
			&[
				(Format::Dash, glyph("—"), "expanded-editor-dash", None),
				(Format::List, glyph("•"), "expanded-editor-list", None),
				(Format::Quote, bold(ui, "”"), "expanded-editor-quote", None),
				(
					Format::Subtext,
					glyph("-#").size(12.0),
					"expanded-editor-subtext",
					None,
				),
				(
					Format::Heading,
					bold(ui, "H"),
					"expanded-editor-heading",
					None,
				),
			],
			&[
				(
					Format::Code,
					glyph("‹›"),
					"keybinds-action-inline-code",
					Some(KeybindAction::InlineCode),
				),
				(
					Format::Spoiler,
					glyph("||").size(12.0),
					"attachments-spoiler-label",
					Some(KeybindAction::Spoiler),
				),
				(
					Format::Strikethrough,
					glyph("S").strikethrough(),
					"keybinds-action-strikethrough",
					Some(KeybindAction::Strikethrough),
				),
				(
					Format::Underline,
					glyph("U").underline(),
					"keybinds-action-underline",
					Some(KeybindAction::Underline),
				),
				(
					Format::Italic,
					glyph("I").italics(),
					"keybinds-action-italic",
					Some(KeybindAction::Italic),
				),
				(
					Format::Bold,
					bold(ui, "B"),
					"keybinds-action-bold",
					Some(KeybindAction::Bold),
				),
			],
		];
		let colors = design::palette(ui);
		ui.spacing_mut().item_spacing.x = 2.0;
		for (index, group) in groups.into_iter().enumerate() {
			if index > 0 {
				ui.add_space(6.0);
				let (rect, _) = ui.allocate_exact_size(vec2(1.0, 18.0), Sense::hover());
				ui.painter().rect_filled(rect, 0, colors.border);
				ui.add_space(6.0);
			}
			for (format, text, name, action) in group {
				let mut label = translate(name);
				if let Some(chord) = action
					.map(|action| self.keybinds.chord(action))
					.filter(|chord| chord.is_valid())
				{
					label = format!(
						"{label} ({})",
						crate::keybinds::chord_parts(chord).join("+")
					);
				}
				if glyph_button(ui, text.clone(), 30.0, &label).clicked() {
					asked.format = Some(*format);
				}
			}
		}
	}

	fn typography(&mut self, ui: &mut egui::Ui) {
		let button = glyph_button(
			ui,
			RichText::new("Aa").size(15.0),
			36.0,
			&translate("expanded-editor-typeface-and-size"),
		);
		let preferences = &mut self.expanded_editor.preferences;
		menu::show(
			egui::Popup::menu(&button)
				.align(egui::RectAlign::BOTTOM_END)
				.gap(6.0)
				.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
			|ui| {
				ui.set_width(220.0);
				menu::heading(ui, "expanded-editor-typeface");
				for (face, key) in WritingFace::ALL.into_iter().zip([
					"expanded-editor-face-interface",
					"expanded-editor-face-serif",
					"expanded-editor-face-writer",
					"expanded-editor-face-mono",
				]) {
					// Trying one face after another keeps the popover open.
					let row = menu::Item::key(key).radio(preferences.face == face);
					if ui.add(row).clicked() {
						preferences.face = face;
					}
				}
				menu::separator(ui);
				menu::heading(ui, "expanded-editor-size");
				ui.horizontal(|ui| {
					ui.add_space(8.0);
					let sizes = WritingPreferences::SIZES;
					let at = sizes.partition_point(|size| *size < preferences.size);
					let smaller = at.checked_sub(1).map(|at| sizes[at]);
					let larger = sizes.iter().copied().find(|size| *size > preferences.size);
					for (text, size, next, key) in [
						("A−", 13.0, smaller, "expanded-editor-smaller"),
						("A+", 17.0, larger, "expanded-editor-larger"),
					] {
						let pressed = ui
							.add_enabled_ui(next.is_some(), |ui| {
								glyph_button(
									ui,
									RichText::new(text).size(size),
									36.0,
									&translate(key),
								)
							})
							.inner
							.clicked();
						if let Some(next) = next.filter(|_| pressed) {
							preferences.size = next;
						}
						if text == "A−" {
							ui.label(number(usize::from(preferences.size)));
						}
					}
				});
				menu::separator(ui);
				menu::heading(ui, "expanded-editor-word-goals");
				ui.horizontal(|ui| {
					ui.add_space(8.0);
					ui.visuals_mut().widgets.inactive.weak_bg_fill = design::palette(ui).hover;
					for goal in &mut preferences.goals {
						ui.add(
							egui::DragValue::new(goal)
								.range(WritingPreferences::GOALS)
								.speed(10.0)
								.update_while_editing(false),
						);
					}
				});
				ui.add_space(6.0);
			},
		);
	}

	fn foot(
		&mut self,
		ui: &mut egui::Ui,
		foot: Rect,
		state: &mut State,
		open: &mut Open,
		goal: Option<Goal>,
		asked: &mut Asked,
	) {
		let colors = design::palette(ui);
		if let Send::Failed(failed) = &open.send {
			let title = if failed.uncertain {
				translate_args(
					"expanded-editor-failed-uncertain",
					&[("number", &number(failed.sent + 1))],
				)
			} else if failed.sent == 0 {
				translate("expanded-editor-failed-none")
			} else {
				translate_args(
					"expanded-editor-failed-partial",
					&[
						("sent", &number(failed.sent)),
						("total", &number(failed.total)),
					],
				)
			};
			let text = match failed.reason {
				Some(reason) if !reason.is_empty() => format!("{title}\n{reason}"),
				_ => title,
			};
			let width = (foot.width() - 32.0).min(720.0);
			let card = Rect::from_min_size(
				pos2(foot.center().x - width / 2.0, foot.top() - NOTICE),
				vec2(width, NOTICE - 12.0),
			);
			let tint = if failed.uncertain {
				colors.warning
			} else {
				colors.danger
			};
			ui.painter().rect(
				card,
				8,
				colors.raised,
				egui::Stroke::new(1.0, tint.gamma_multiply(0.6)),
				egui::StrokeKind::Inside,
			);
			let mut ui = child(ui, "failed", card, Layout::right_to_left(Align::Center));
			ui.spacing_mut().item_spacing.x = 6.0;
			ui.add_space(10.0);
			asked.send |= design::button(
				&mut ui,
				"expanded-editor-retry",
				design::ButtonKind::Outline,
			)
			.clicked();
			let dismissed = design::button(
				&mut ui,
				"expanded-editor-dismiss",
				design::ButtonKind::Neutral,
			)
			.clicked();
			ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
				ui.add_space(8.0);
				icons::inline(ui, Icon::ShieldWarning, 18.0, tint);
				ui.add_space(4.0);
				ui.add(egui::Label::new(RichText::new(text).size(13.0).color(colors.text)).wrap());
			});
			if dismissed {
				open.send = Send::Idle;
				open.focus = true;
			}
		}

		ui.painter().hline(
			foot.x_range(),
			foot.top() + 0.5,
			egui::Stroke::new(1.0, colors.border),
		);
		let mut ui = child(ui, "foot", foot, Layout::right_to_left(Align::Center));
		let ui = &mut ui;
		ui.spacing_mut().item_spacing.x = 8.0;
		ui.add_space(16.0);
		self.send_button(ui, state, open, asked);
		if design::button(ui, "expanded-editor-close", design::ButtonKind::Neutral).clicked() {
			asked.close = true;
		}
		let sending = matches!(open.send, Send::Running(_));
		if foot.width() >= 1000.0 {
			ui.add_space(4.0);
			ui.label(
				RichText::new(if sending {
					translate("expanded-editor-hint-sending")
				} else {
					translate_args("expanded-editor-hint", &[("keys", &keys(&["Enter"]))])
				})
				.size(12.0)
				.color(colors.muted),
			);
		}
		ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
			ui.spacing_mut().item_spacing.x = 7.0;
			ui.add_space(20.0);
			let counted = &open.counted;
			let quiet = |text: String| RichText::new(text).size(13.0).color(colors.muted);
			// Small windows and long languages drop the less important items.
			let fits = |ui: &egui::Ui, text: &str| {
				let font = egui::FontId::proportional(13.0);
				let width = ui
					.painter()
					.layout_no_wrap(text.to_owned(), font, colors.muted)
					.size()
					.x;
				width + 24.0 <= ui.available_width()
			};
			let next = |ui: &mut egui::Ui, text: String, color: egui::Color32| {
				if fits(ui, &text) {
					ui.label(quiet("·".into()));
					ui.label(quiet(text).color(color));
				}
			};
			ui.label(
				quiet(translate_count("expanded-editor-words", counted.words, &[]))
					.color(colors.text),
			);
			let messages = counted.outgoing.plan.parts.len();
			let limit = state.content_limit();
			if messages > 1 {
				let text = translate_count("expanded-editor-messages", messages, &[]);
				next(ui, text, colors.muted);
			} else {
				let tight = counted.chars * 10 >= limit * 9;
				next(
					ui,
					format!("{} / {}", number(counted.chars), number(limit)),
					if tight { colors.warning } else { colors.muted },
				);
			}
			self.goal_menu(ui, goal);
			if counted.words >= 100 {
				let minutes = number(text::reading_minutes(counted.words));
				let text = translate_args("expanded-editor-reading-time", &[("minutes", &minutes)]);
				next(ui, text, colors.muted);
			}
			if open.saved {
				next(ui, translate("expanded-editor-draft-saved"), colors.muted);
			}
		});
	}

	fn goal_menu(&mut self, ui: &mut egui::Ui, goal: Option<Goal>) {
		let colors = design::palette(ui);
		let (text, color) = match goal {
			None => (translate("expanded-editor-goal-none"), colors.muted),
			Some(goal) if goal.reached => {
				(translate("expanded-editor-goal-reached"), colors.positive)
			}
			Some(goal) => (
				translate_args("expanded-editor-goal", &[("number", &number(goal.target))]),
				colors.text,
			),
		};
		let galley =
			ui.painter()
				.layout_no_wrap(text.clone(), egui::FontId::proportional(13.0), color);
		let size = vec2(galley.size().x + 30.0, 28.0);
		if size.x + 14.0 > ui.available_width() {
			return;
		}
		ui.label(RichText::new("·").size(13.0).color(colors.muted));
		let (rect, response) = ui.allocate_exact_size(size, Sense::click());
		if response.hovered() || response.has_focus() {
			ui.painter().rect_filled(rect, 6, colors.hover);
		}
		ui.painter().galley(
			pos2(rect.left() + 8.0, rect.center().y - galley.size().y / 2.0),
			galley,
			color,
		);
		icons::paint(
			ui.painter(),
			Icon::ChevronDown,
			Rect::from_center_size(pos2(rect.right() - 13.0, rect.center().y), vec2(12.0, 12.0)),
			colors.muted,
		);
		response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text));
		let preferences = &mut self.expanded_editor.preferences;
		menu::dropdown(&response, |ui| {
			if menu::Item::key("expanded-editor-goal-none")
				.radio(preferences.goal.is_none())
				.pick(ui)
			{
				preferences.goal = None;
			}
			for (index, target) in (0u8..).zip(preferences.goals) {
				let label = translate_count("expanded-editor-words", usize::from(target), &[]);
				if menu::Item::new(label)
					.radio(preferences.goal == Some(index))
					.pick(ui)
				{
					preferences.goal = Some(index);
				}
			}
		});
	}

	fn send_button(
		&self,
		ui: &mut egui::Ui,
		state: &mut State,
		open: &mut Open,
		asked: &mut Asked,
	) {
		let messages = open.counted.outgoing.plan.parts.len();
		let wait = state.slowmode_remaining(open.channel, Instant::now());
		let next = |wait: std::time::Duration| {
			let seconds = wait.as_secs_f32().ceil() as u64;
			translate_args(
				"expanded-editor-next-in",
				&[("time", &format!("{}:{:02}", seconds / 60, seconds % 60))],
			)
		};
		let (label, enabled) = match (&open.send, wait) {
			(Send::Running(running), Some(wait)) if running.waits() => (next(wait), false),
			(Send::Running(running), _) if running.total() > 1 => (
				translate_args(
					"expanded-editor-sending-part",
					&[
						("number", &number(running.sent + 1)),
						("total", &number(running.total())),
					],
				),
				false,
			),
			(Send::Running(_), _) => (translate("expanded-editor-sending"), false),
			(_, Some(wait)) => {
				ui.ctx()
					.request_repaint_after(wait.min(std::time::Duration::from_secs(1)));
				(next(wait), false)
			}
			_ => (
				if messages > 1 {
					translate_count("expanded-editor-send-messages", messages, &[])
				} else {
					translate("expanded-editor-send")
				},
				messages > 0 && state.can_send(open.channel),
			),
		};
		let pressed = ui
			.add_enabled_ui(enabled, |ui| {
				design::button(ui, &label, design::ButtonKind::Primary)
			})
			.inner
			.clicked();
		asked.send |= pressed;
	}

	/// The only words on a calm page: how to leave it, then the count.
	fn calm_whisper(&self, ui: &mut egui::Ui, full: Rect, open: &Open, goal: Option<Goal>) {
		let colors = design::palette(ui);
		let now = ui.input(|input| input.time);
		let hint = now - open.calm_since < CALM_HINT;
		let flash = open.goal_flash.is_some_and(|at| now - at < GOAL_FLASH);
		for (on, since, length) in [
			(hint, open.calm_since, CALM_HINT),
			(flash, open.goal_flash.unwrap_or_default(), GOAL_FLASH),
		] {
			if on {
				ui.ctx()
					.request_repaint_after_secs((since + length - now) as f32);
			}
		}
		let words = translate_count("expanded-editor-words", open.counted.words, &[]);
		let (text, color) = match &open.send {
			Send::Running(running) => (
				translate_args(
					"expanded-editor-sending-part",
					&[
						("number", &number(running.sent + 1)),
						("total", &number(running.total())),
					],
				),
				colors.muted,
			),
			_ if flash => (translate("expanded-editor-goal-reached"), colors.positive),
			_ if hint => (translate("expanded-editor-calm-hint"), colors.muted),
			_ => match goal {
				Some(goal) => (format!("{words} / {}", number(goal.target)), colors.muted),
				None => (words, colors.muted),
			},
		};
		ui.painter().text(
			full.right_bottom() - vec2(24.0, 20.0),
			egui::Align2::RIGHT_BOTTOM,
			text,
			egui::FontId::proportional(12.5),
			color.gamma_multiply(if flash || hint { 1.0 } else { 0.7 }),
		);
	}

	pub(super) fn recent_panel(
		&mut self,
		ui: &mut egui::Ui,
		panel: Rect,
		state: &State,
		open: &mut Open,
		asked: &mut Asked,
	) {
		let colors = design::palette(ui);
		ui.painter().vline(
			panel.left() + 0.5,
			panel.y_range(),
			egui::Stroke::new(1.0, colors.border),
		);
		let mut ui = child(
			ui,
			"recent",
			panel.shrink2(vec2(1.0, 0.0)),
			Layout::top_down(Align::Min),
		);
		let hide_blocked = self.hide_blocked_messages;
		let mut messages: Vec<_> = state
			.timeline
			.iter()
			.rev()
			.filter(|message| {
				message.channel == open.channel
					&& !(hide_blocked && state.user_blocked(message.author.id) == Some(true))
			})
			.take(RECENT_MESSAGES)
			.collect();
		messages.reverse();
		if messages.is_empty() {
			ui.add_space(24.0);
			ui.vertical_centered(|ui| {
				ui.label(
					RichText::new(translate("expanded-editor-recent-empty"))
						.size(13.0)
						.color(colors.muted),
				);
			});
			return;
		}
		egui::ScrollArea::vertical()
			.id_salt("recent")
			.auto_shrink([false, false])
			.stick_to_bottom(true)
			.show(&mut ui, |ui| {
				ui.add_space(10.0);
				for message in messages {
					let id = ui.scope_id().with(("recent", message.id));
					let hovered = ui
						.ctx()
						.read_response(id)
						.is_some_and(|response| response.contains_pointer());
					let row = ui.scope(|ui| {
						egui::Frame::new()
							.inner_margin(egui::Margin::symmetric(16, 7))
							.fill(if hovered {
								colors.hover
							} else {
								egui::Color32::TRANSPARENT
							})
							.show(ui, |ui| {
								ui.set_width(ui.available_width());
								ui.spacing_mut().item_spacing.y = 3.0;
								ui.horizontal(|ui| {
									ui.set_height(22.0);
									ui.spacing_mut().item_spacing.x = 7.0;
									let name = state.message_author_name(message);
									ui.label(
										design::semibold(ui, name, 13.5).color(colors.text_strong),
									);
									ui.label(
										RichText::new(crate::local_time::header(
											crate::timeline::timestamp(message.id),
										))
										.size(11.0)
										.color(colors.muted),
									);
									if hovered && !message.content.trim().is_empty() {
										ui.with_layout(
											Layout::right_to_left(Align::Center),
											|ui| {
												if icons::button(
													ui,
													Icon::Reply,
													22.0,
													&translate("expanded-editor-quote-message"),
												)
												.clicked()
												{
													asked.quote =
														Some(format::quote(name, &message.content));
												}
											},
										);
									}
								});
								let content = crate::i18n::message_text(message);
								if content.trim().is_empty() {
									for attachment in &message.attachments {
										ui.label(
											RichText::new(&attachment.filename)
												.size(13.0)
												.color(colors.muted),
										);
									}
								} else {
									self.rich(
										ui,
										state,
										&mut open.formats,
										message.id,
										0,
										&content,
									);
								}
							});
					});
					ui.interact(row.response.rect, id, Sense::hover());
				}
				ui.add_space(10.0);
			});
	}

	/// The messages as the conversation will show them, with a line at every cut.
	pub(super) fn preview_page(
		&mut self,
		ui: &mut egui::Ui,
		page: Rect,
		state: &State,
		open: &mut Open,
	) {
		let colors = design::palette(ui);
		let width = 680.0_f32.min(page.width() - 64.0);
		let left = page.center().x - width / 2.0;
		let mut ui = child(ui, "preview", page, Layout::top_down(Align::Min));
		egui::ScrollArea::vertical()
			.id_salt("preview")
			.auto_shrink([false, false])
			.show(&mut ui, |ui| {
				ui.add_space(HEADER);
				let column =
					Rect::from_min_size(pos2(left, ui.cursor().top()), vec2(width, f32::INFINITY));
				ui.scope_builder(UiBuilder::new().max_rect(column), |ui| {
					let Open {
						counted, formats, ..
					} = open;
					let total = counted.outgoing.payloads.len();
					if total == 0 {
						ui.label(
							RichText::new(translate("expanded-editor-preview-empty"))
								.color(colors.muted),
						);
					}
					let parts = counted.outgoing.plan.parts.iter();
					for (index, (part, payload)) in
						parts.zip(&counted.outgoing.payloads).enumerate()
					{
						self.rich(
							ui,
							state,
							formats,
							Id(0),
							u16::try_from(index).unwrap_or(u16::MAX),
							payload,
						);
						if index + 1 < total {
							cut(ui, index + 1, total, part.boundary);
						}
					}
				});
				ui.add_space(page.height() * 0.35);
			});
	}

	fn rich(
		&mut self,
		ui: &mut egui::Ui,
		state: &State,
		formats: &mut FormatCache,
		id: Id,
		part: u16,
		content: &str,
	) {
		let Some(channel) = state.selected else {
			return;
		};
		ui.push_id((id, part), |ui| {
			let formatted = formats.get_part(id, part, content);
			let spoilers = ui.scope_id().with("spoilers");
			let mut revealed = ui.data(|data| data.get_temp::<u32>(spoilers).unwrap_or(0));
			let mut surface = crate::select::Surface::new(ui, "expanded-editor-text");
			if formatted.jumbo() {
				design::jumbo_emoji(ui);
			}
			formatted.show_references_indented(
				ui,
				&mut self.timeline.opening,
				&crate::mentions::known_users(state, channel),
				Some(&crate::mentions::MentionSource { state, channel }),
				&mut self.profile,
				(
					&state.channels,
					&mut None,
					&state.guilds,
					crate::mentions::known_roles(state, channel),
				),
				(&mut self.avatars, state.demo, &mut revealed),
				&mut surface,
				design::MessageCardSurface::Conversation,
				0.0,
			);
			surface.finish(ui);
			if revealed != 0 {
				ui.data_mut(|data| data.insert_temp(spoilers, revealed));
			}
		});
	}
}

/// "2 of 3 · split mid-paragraph" on a dashed line between two messages.
fn cut(ui: &mut egui::Ui, number_sent: usize, total: usize, boundary: Boundary) {
	let colors = design::palette(ui);
	let mut text = translate_args(
		"expanded-editor-part",
		&[("number", &number(number_sent)), ("total", &number(total))],
	);
	let rough = match boundary {
		Boundary::Paragraph | Boundary::End => None,
		Boundary::Line => Some("expanded-editor-cut-line"),
		Boundary::Sentence => Some("expanded-editor-cut-sentence"),
		Boundary::Word => Some("expanded-editor-cut-word"),
		Boundary::Grapheme => Some("expanded-editor-cut-grapheme"),
		Boundary::Fence => Some("expanded-editor-cut-fence"),
	};
	if let Some(key) = rough {
		text = format!("{text} · {}", translate(key));
	}
	ui.add_space(14.0);
	let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
	let galley = ui
		.painter()
		.layout_no_wrap(text, egui::FontId::proportional(11.5), colors.muted);
	let y = rect.center().y;
	let label = galley.size();
	ui.painter().extend(egui::Shape::dashed_line(
		&[pos2(rect.left(), y), pos2(rect.right() - label.x - 10.0, y)],
		egui::Stroke::new(1.0, colors.border),
		5.0,
		4.0,
	));
	ui.painter().galley(
		pos2(rect.right() - label.x, y - label.y / 2.0),
		galley,
		colors.muted,
	);
	ui.add_space(14.0);
}

fn glyph_button(ui: &mut egui::Ui, text: RichText, width: f32, label: &str) -> egui::Response {
	let colors = design::palette(ui);
	let (rect, response) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
	let hot = response.hovered() || response.has_focus();
	if hot {
		ui.painter().rect_filled(rect, 6, colors.hover);
	}
	let color = if !ui.is_enabled() {
		colors.muted.gamma_multiply(0.5)
	} else if hot {
		colors.text_strong
	} else {
		colors.muted
	};
	let galley = egui::WidgetText::from(text.color(color)).into_galley(
		ui,
		Some(egui::TextWrapMode::Extend),
		f32::INFINITY,
		egui::TextStyle::Body,
	);
	ui.painter()
		.galley(rect.center() - galley.size() / 2.0, galley, color);
	response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
	response.on_hover_text(label)
}
