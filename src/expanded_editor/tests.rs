use super::{editor_id, send::Send};
use crate::MessagingUi;
use client_core::{Command, Envelope, Event, State, auth::Failure};
use egui::{Key, Modifiers};

fn frame(
	ctx: &egui::Context,
	view: &mut MessagingUi,
	state: &mut State,
	events: Vec<egui::Event>,
) -> Vec<(String, String)> {
	let mut commands = vec![];
	let output = ctx.run_ui(
		egui::RawInput {
			screen_rect: Some(egui::Rect::from_min_size(
				egui::Pos2::ZERO,
				egui::vec2(1200.0, 800.0),
			)),
			events,
			..Default::default()
		},
		|ui| commands.extend(view.show(ui, state)),
	);
	output.drop_without_applying_deltas();
	commands
		.into_iter()
		.filter_map(|command| match command {
			Command::Send { nonce, content, .. } => Some((nonce, content)),
			_ => None,
		})
		.collect()
}

fn key(key: Key, modifiers: Modifiers) -> Vec<egui::Event> {
	vec![egui::Event::Key {
		key,
		physical_key: None,
		pressed: true,
		repeat: false,
		modifiers,
	}]
}

fn answer(state: &mut State, nonce: &str, content: &str, sent: bool) {
	let channel = state.selected.unwrap();
	let result = if sent {
		let mut message = test_support::message(9000, channel);
		message.author = state.user.clone().unwrap();
		message.content = content.into();
		message.nonce = Some(nonce.into());
		Ok(message)
	} else {
		Err(Failure::Forbidden)
	};
	state.apply(Envelope {
		generation: state.generation,
		event: Event::SendResult {
			nonce: nonce.into(),
			result,
		},
	});
}

/// An editor open on three paragraphs that need a message each.
fn opened() -> (egui::Context, MessagingUi, State, [String; 3]) {
	let ctx = egui::Context::default();
	crate::design::apply(&ctx);
	let mut state = test_support::demo_state();
	let parts = ["a", "b", "c"].map(|letter| format!("{letter}{}", " word".repeat(390)));
	let channel = state.selected.unwrap();
	state.drafts.insert(channel, parts.join("\n\n"));
	let mut view = MessagingUi::default();
	frame(&ctx, &mut view, &mut state, vec![]);
	view.expand_composer(&ctx, &state, channel);
	frame(&ctx, &mut view, &mut state, vec![]);
	(ctx, view, state, parts)
}

#[test]
fn a_long_text_goes_out_as_ordered_messages_and_the_draft_shrinks_with_each() {
	let (ctx, mut view, mut state, parts) = opened();
	let channel = state.selected.unwrap();
	let send = key(Key::Enter, Modifiers::COMMAND | Modifiers::CTRL);
	frame(&ctx, &mut view, &mut state, send);
	for (index, part) in parts.iter().enumerate() {
		let sent = frame(&ctx, &mut view, &mut state, vec![]);
		let [(nonce, content)] = &sent[..] else {
			panic!("one message at a time, not {}", sent.len());
		};
		assert_eq!(content, part);
		assert_eq!(state.drafts[&channel], parts[index..].join("\n\n"));
		assert!(frame(&ctx, &mut view, &mut state, vec![]).is_empty());
		answer(&mut state, nonce, content, true);
	}
	frame(&ctx, &mut view, &mut state, vec![]);
	assert!(!view.expanded_editor.is_open());
	assert!(!state.drafts.contains_key(&channel));
}

#[test]
fn a_refused_message_keeps_the_rest_and_can_be_sent_again() {
	let (ctx, mut view, mut state, parts) = opened();
	let channel = state.selected.unwrap();
	let send = || key(Key::Enter, Modifiers::COMMAND | Modifiers::CTRL);
	frame(&ctx, &mut view, &mut state, send());
	let first = frame(&ctx, &mut view, &mut state, vec![]).remove(0);
	answer(&mut state, &first.0, &first.1, true);
	let second = frame(&ctx, &mut view, &mut state, vec![]).remove(0);
	answer(&mut state, &second.0, &second.1, false);
	assert!(frame(&ctx, &mut view, &mut state, vec![]).is_empty());
	let open = view.expanded_editor.open.as_ref().unwrap();
	assert!(matches!(&open.send, Send::Failed(failed) if failed.sent == 1 && failed.total == 3));
	assert_eq!(state.drafts[&channel], parts[1..].join("\n\n"));
	assert!(state.pending.is_empty());
	frame(&ctx, &mut view, &mut state, send());
	let again = frame(&ctx, &mut view, &mut state, vec![]).remove(0);
	assert_eq!(again.1, parts[1]);

	// Escape stops here: the message on its way keeps its row, the rest returns to the composer.
	frame(
		&ctx,
		&mut view,
		&mut state,
		key(Key::Escape, Modifiers::NONE),
	);
	assert!(!view.expanded_editor.is_open());
	assert_eq!(state.drafts[&channel], parts[2]);
	assert_eq!(state.pending.len(), 1);
}

#[test]
fn typing_and_formatting_pass_the_message_limit_and_undo() {
	let (ctx, mut view, mut state, _) = opened();
	let channel = state.selected.unwrap();
	let before = state.drafts[&channel].clone();
	frame(
		&ctx,
		&mut view,
		&mut state,
		vec![egui::Event::Text(" end".into())],
	);
	assert_eq!(state.drafts[&channel], format!("{before} end"));
	frame(
		&ctx,
		&mut view,
		&mut state,
		key(Key::B, Modifiers::COMMAND | Modifiers::CTRL),
	);
	assert!(state.drafts[&channel].ends_with(" end****"));
	frame(
		&ctx,
		&mut view,
		&mut state,
		key(Key::Z, Modifiers::COMMAND | Modifiers::CTRL),
	);
	assert_eq!(state.drafts[&channel], format!("{before} end"));
	assert!(ctx.memory(|memory| memory.has_focus(editor_id(channel))));
}

#[test]
fn escape_closes_a_profile_card_before_the_editor() {
	let (ctx, mut view, mut state, _) = opened();
	let user = state.user.clone().unwrap();
	view.profile.open_full(user);
	frame(&ctx, &mut view, &mut state, vec![]);
	let escape = || key(Key::Escape, Modifiers::NONE);
	frame(&ctx, &mut view, &mut state, escape());
	frame(&ctx, &mut view, &mut state, vec![]);
	assert!(view.profile.open_user().is_none());
	assert!(view.expanded_editor.is_open());
	frame(&ctx, &mut view, &mut state, escape());
	assert!(!view.expanded_editor.is_open());
}
