//! Sends the written text as one message after another, each once the previous one has arrived.
use super::split::Plan;
use crate::{MessagingUi, design, i18n};
use client_core::{Command, State};
use model::{Delivery, Id};
use std::time::{Duration, Instant};

/// The messages a text becomes, after the sender's own rewrites.
#[derive(Default)]
pub(super) struct Outgoing {
	silent: bool,
	pub plan: Plan,
	pub payloads: Vec<String>,
	/// A rewrite grew one message past the limit and no smaller cut helped.
	too_long: bool,
	skipped: bool,
	emptied: bool,
}

impl Outgoing {
	fn raw(&self, text: &str) -> String {
		if self.silent && !text.is_empty() {
			format!("@silent {text}")
		} else {
			text.to_owned()
		}
	}

	/// The draft that is left once `sent` messages are out.
	fn rest(&self, sent: usize) -> String {
		self.raw(&self.plan.remainder(sent))
	}
}

#[derive(Default)]
pub(super) enum Send {
	#[default]
	Idle,
	Running(Running),
	Failed(Failed),
}

pub(super) struct Running {
	outgoing: Outgoing,
	pub sent: usize,
	/// The nonce of the message on its way.
	in_flight: Option<String>,
}

impl Running {
	pub fn total(&self) -> usize {
		self.outgoing.payloads.len()
	}
	pub fn waits(&self) -> bool {
		self.in_flight.is_none()
	}
	/// What stays in the draft when the editor lets go: the message on its way keeps its own
	/// row in the conversation.
	pub fn left(&self) -> String {
		self.outgoing
			.rest(self.sent + usize::from(self.in_flight.is_some()))
	}
}

pub(super) struct Failed {
	pub sent: usize,
	pub total: usize,
	pub reason: Option<&'static str>,
	/// The server may have kept the message although no answer arrived.
	pub uncertain: bool,
}

impl MessagingUi {
	pub(super) fn outgoing(&self, draft: &str, limit: usize) -> Outgoing {
		let (text, silent) = model::message_options::content(draft);
		let mut out = Outgoing {
			silent,
			..Outgoing::default()
		};
		let clean = self.interface_tweak_on(extensions::InterfaceTweak::CleanOutgoingLinks);
		let mut room = limit;
		// Rewrites can lengthen a message, so leave as much space as the longest one needed.
		for _ in 0..4 {
			out.plan = Plan::new(text, room);
			out.skipped = false;
			out.payloads = Vec::with_capacity(out.plan.parts.len());
			for part in &out.plan.parts {
				let (mut payload, skipped, _) = self.outgoing_transform(&part.content, false);
				out.skipped |= skipped;
				if clean && let Some(cleaned) = crate::clean_links::clean(&payload) {
					payload = cleaned;
				}
				out.payloads.push(payload);
			}
			let longest = out
				.payloads
				.iter()
				.map(|payload| payload.chars().count())
				.max()
				.unwrap_or_default();
			out.too_long = longest > limit;
			if !out.too_long {
				break;
			}
			room = room.saturating_sub(longest - limit).max(limit / 4);
		}
		out.emptied = !out.payloads.is_empty()
			&& out.payloads.iter().all(|payload| payload.trim().is_empty());
		out
	}

	/// Checks the text and starts sending it; the draft stays whole until messages arrive.
	pub(super) fn start_sending(&mut self, state: &State, draft: &str) -> Send {
		let limit = state.content_limit();
		let outgoing = self.outgoing(draft, limit);
		let error = if outgoing.emptied {
			Some(i18n::translate("composer-replacements-removed-all-text"))
		} else if outgoing.too_long {
			Some(i18n::translate_args(
				"composer-rewrite-too-long",
				&[("limit", &limit.to_string())],
			))
		} else {
			None
		};
		if let Some(error) = error {
			self.toasts.push(design::Level::Error, error);
			return Send::Idle;
		}
		if outgoing.skipped {
			self.toasts.push(
				design::Level::Warning,
				i18n::translate("composer-replacements-too-large"),
			);
		}
		if outgoing.payloads.is_empty() {
			return Send::Idle;
		}
		Send::Running(Running {
			outgoing,
			sent: 0,
			in_flight: None,
		})
	}

	/// Takes sending as far as it goes this frame. `None` means every message arrived.
	pub(super) fn keep_sending(
		&mut self,
		ctx: &egui::Context,
		state: &mut State,
		channel: Id,
		mut running: Running,
		commands: &mut Vec<Command>,
	) -> Option<Send> {
		if let Some(nonce) = &running.in_flight {
			let pending = state.pending.iter().find(|pending| pending.nonce == *nonce);
			match pending.map(|pending| (pending.delivery, pending.reason, pending.reply)) {
				Some((Delivery::Sending, ..)) => return Some(Send::Running(running)),
				Some((delivery @ (Delivery::Rejected | Delivery::Ambiguous), reason, reply)) => {
					state.discard_pending(nonce);
					state.reply = state.reply.or(reply);
					return Some(Send::Failed(Failed {
						sent: running.sent,
						total: running.total(),
						reason,
						uncertain: delivery == Delivery::Ambiguous,
					}));
				}
				Some((Delivery::Confirmed, ..)) | None => {
					running.in_flight = None;
					running.sent += 1;
					self.replace_draft(state, channel, running.outgoing.rest(running.sent));
				}
			}
		}
		// A rewrite may have emptied a single message; there is nothing to send for it.
		while running
			.outgoing
			.payloads
			.get(running.sent)
			.is_some_and(|payload| payload.trim().is_empty())
		{
			running.sent += 1;
			self.replace_draft(state, channel, running.outgoing.rest(running.sent));
		}
		let Some(payload) = running.outgoing.payloads.get(running.sent) else {
			self.replace_draft(state, channel, String::new());
			return None;
		};
		if let Some(wait) = state.slowmode_remaining(channel, Instant::now()) {
			ctx.request_repaint_after(wait.min(Duration::from_secs(1)));
			return Some(Send::Running(running));
		}
		state.drafts.insert(channel, running.outgoing.raw(payload));
		let command = state.prepare_send();
		let rest = running.outgoing.rest(running.sent);
		self.replace_draft(state, channel, rest);
		let Some(command) = command else {
			return Some(Send::Failed(Failed {
				sent: running.sent,
				total: running.total(),
				reason: Some(state.status),
				uncertain: false,
			}));
		};
		if let Command::Send { nonce, .. } = &command {
			let written = &running.outgoing.plan.parts[running.sent].content;
			if written != payload {
				state.remember_pending_draft(nonce, running.outgoing.raw(written));
			}
			running.in_flight = Some(nonce.clone());
		}
		self.timeline.follow_latest(state);
		commands.push(command);
		Some(Send::Running(running))
	}

	pub(super) fn replace_draft(&mut self, state: &mut State, channel: Id, text: String) {
		if text.is_empty() {
			self.clear_draft(state, channel);
		} else {
			state.drafts.insert(channel, text);
			self.draft_changes.push(channel);
		}
	}
}
