use super::*;

impl Desktop {
    pub(super) fn offer_review(
        &self,
        id: u64,
        files: &[sharecraft::transfer::FileInfo],
        c: Colors,
        cx: &mut Context<Self>,
    ) -> Div {
        const PAGE: usize = 5;
        let pages = files.len().div_ceil(PAGE).max(1);
        let page = self.review_pages.get(&id).copied().unwrap_or(0).min(pages - 1);
        let start = page * PAGE;
        let mut review = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(rgb(c.raised))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(file_icons::folder(28.))
                    .child("Destination"),
            )
            .child(subtitle(display_path(&self.rt.root), c));
        for file in files.iter().skip(start).take(PAGE) {
            // Quoted debug display also escapes nonprinting directional controls.
            // The exact validated wire name remains unchanged.
            review = review.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(file_icons::incoming(&file.filename, 38.))
                    .child(div().flex_1().min_w_0().child(format!("{:?}", file.filename)))
                    .child(subtitle(rates::bytes(file.size), c)),
            );
        }
        if pages > 1 {
            review = review.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(button(
                        format!("review-prev-{id}"),
                        "Previous",
                        c,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.review_pages.insert(id, page.saturating_sub(1));
                            cx.notify();
                        }),
                    ))
                    .child(subtitle(format!("Page {} of {pages}", page + 1), c))
                    .child(button(
                        format!("review-next-{id}"),
                        "Next",
                        c,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.review_pages.insert(id, (page + 1).min(pages - 1));
                            cx.notify();
                        }),
                    )),
            );
        }
        review
    }
    pub(super) fn reveal_received(&mut self, path: &PathBuf, cx: &mut Context<Self>) {
        use sharecraft::transfer::{BatchStatus, checked_batch_directory};
        let result = path
            .parent()
            .ok_or_else(|| std::io::Error::other("received folder unavailable"))
            .and_then(|batch| checked_batch_directory(&self.rt.root, batch, BatchStatus::Published));
        match result {
            Ok(target) if target == *path => {
                cx.reveal_path(&target);
                self.notice = "File manager reveal requested.".into();
            }
            _ => self.notice = "Received folder is no longer available or safe to reveal.".into(),
        }
    }
    pub(super) fn job_card(&self, s: Snapshot, c: Colors, cx: &mut Context<Self>) -> Div {
        let id = s.id;
        let label = s
            .peer_id
            .as_ref()
            .and_then(|key| {
                self.rt
                    .settings
                    .trusted_devices
                    .get(key)
                    .or_else(|| self.rt.settings.lan_contacts.get(key))
                    .or_else(|| self.peers.iter().find(|p| &p.key == key).map(|p| &p.name))
            })
            .map(|name| {
                name.chars()
                    .filter(|ch| !ch.is_control())
                    .take(48)
                    .collect::<String>()
            });
        let direction = match label {
            Some(name) => format!("{} {name}", if s.outgoing { "To" } else { "From" }),
            None => {
                if s.outgoing {
                    "Outgoing".into()
                } else {
                    "Incoming".into()
                }
            }
        };
        let phase = match s.phase {
            Phase::AwaitingApproval => "Needs approval",
            Phase::AwaitingPeer => "Waiting for recipient",
            Phase::Verify => "Verify peer",
            Phase::Handshake => "Connecting securely",
            Phase::Completed => "Completed",
            Phase::Cancelled => "Cancelled",
            Phase::Failed => "Failed",
            Phase::Declined => "Declined",
            Phase::Connecting => "Connecting",
            Phase::Transferring => "Transferring",
        };
        let mut card = panel(c).child(
            div()
                .flex()
                .gap_2()
                .items_center()
                .child((if s.outgoing { Art::Upload } else { Art::Download }).draw(48.))
                .child(div().flex_1().min_w_0().child(format!("#{id} · {direction}")))
                .child(subtitle(phase, c)),
        );
        if !s.description.is_empty()
            && s.phase != Phase::Verify
            && !(s.verified && s.description.starts_with("Compare verification"))
        {
            card = card.child(subtitle(s.description, c));
        }
        if s.total > 0 {
            let pct = (s.done as f64 / s.total as f64).clamp(0.0, 1.0);
            card = card.child(progress(c, pct as f32)).child(subtitle(
                format!(
                    "{} / {} · {:.0}%",
                    rates::bytes(s.done),
                    rates::bytes(s.total),
                    pct * 100.0
                ),
                c,
            ));
            if s.phase == Phase::Transferring {
                let estimate = self.rates.estimate(id, Instant::now());
                card = card.child(subtitle(
                    match estimate {
                        Some((rate, eta)) => format!(
                            "{}/s · about {} remaining",
                            rates::bytes(rate as u64),
                            rates::eta(eta)
                        ),
                        None => "Measuring transfer speed…".into(),
                    },
                    c,
                ));
            }
        }
        if matches!(s.phase, Phase::Verify | Phase::AwaitingApproval) {
            if let Some(prompt) = self.rt.manager.approval_prompt(id) {
                let seconds = prompt.remaining.as_millis().div_ceil(1000);
                card = card.child(subtitle(format!("Decision expires in {seconds}s"), c));
                if let Some(key) = s.peer_id.as_ref() {
                    let label = self
                        .rt
                        .settings
                        .trusted_devices
                        .get(key)
                        .or_else(|| self.rt.settings.lan_contacts.get(key))
                        .map(String::as_str)
                        .unwrap_or("New device");
                    card = card.child(subtitle(format!("Peer key: {key} · {label}"), c));
                }
                if s.phase == Phase::Verify {
                    if let Some(code) = s.verification_code {
                        card=card.child(div().text_2xl().child(code.clone()))
                            .child(subtitle("Compare this code over a separate trusted channel. Confirm only if both codes match.",c))
                            .child(div().flex().gap_2()
                                .child(button(format!("verify-{id}"),"Codes match",c,true,cx.listener(move|this,_,_,cx|{let r=this.rt.manager.verify(id,&code);this.report(r,"Verification approved.");cx.notify();})))
                                .child(button(format!("deny-code-{id}"),"Do not match",c,false,cx.listener(move|this,_,_,cx|{let r=this.rt.manager.approve(id,false);this.report(r,"Verification rejected.");cx.notify();}))));
                    }
                } else {
                    card = card.child(button(
                        format!("open-offer-{id}"),
                        "Review request",
                        c,
                        true,
                        cx.listener(move |this, _, _, cx| {
                            this.review.open(id);
                            cx.notify();
                        }),
                    ));
                }
            } else {
                card = card.child(subtitle("Decision expired or already submitted.", c));
            }
        }
        if !s.phase.terminal() {
            card = card.child(button(
                format!("cancel-{id}"),
                "Cancel transfer",
                c,
                false,
                cx.listener(move |this, _, _, cx| {
                    let r = this.rt.manager.cancel(id);
                    this.report(r, "Cancellation requested.");
                    cx.notify();
                }),
            ));
        }
        if let Some(result) = s.result {
            if let Some(text) = result
                .strip_prefix("Received text: ")
                .and_then(|raw| serde_json::from_str::<String>(raw).ok())
            {
                let copy = text.clone();
                card = card.child(subtitle(result, c)).child(button(
                    format!("copy-{id}"),
                    "Copy received text",
                    c,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                        this.notice = "Received text copied.".into();
                        cx.notify();
                    }),
                ));
            } else {
                card = card.child(subtitle(result, c));
            }
        }
        if matches!(s.phase, Phase::Failed | Phase::Cancelled) && self.retry_files.contains_key(&id) {
            card = card.child(button(
                format!("retry-{id}"),
                "Review and retry",
                c,
                false,
                cx.listener(move |this, _, _, cx| {
                    this.review_retry(id);
                    cx.notify();
                }),
            ));
        }
        if let Some(path) = self.rt.manager.received_directory(id) {
            card = card.child(button(
                format!("reveal-received-{id}"),
                "Show received folder in file manager",
                c,
                false,
                cx.listener(move |this, _, _, cx| {
                    this.reveal_received(&path, cx);
                    cx.notify();
                }),
            ));
        }
        if s.verified
            && s.peer_id
                .as_ref()
                .is_some_and(|k| !self.rt.settings.trusted_devices.contains_key(k))
        {
            card = card.child(button(
                format!("remember-{id}"),
                "Remember verified device",
                c,
                false,
                cx.listener(move |this, _, _, cx| {
                    let mut next = this.rt.settings.clone();
                    let r = next
                        .remember_verified(&this.rt.manager, id, format!("Verified device {id}"))
                        .and_then(|_| this.rt.save_settings(next));
                    this.report(
                        r,
                        "Device remembered; future transfers still require verification.",
                    );
                    cx.notify();
                }),
            ));
        }
        card
    }
    pub(super) fn queue_panel(&self, c: Colors, cx: &mut Context<Self>) -> Div {
        let mut section = panel(c)
            .child(format!(
                "Outgoing queue · {} / 8 · {} held",
                self.send_queue.len(),
                self.send_queue.held_count()
            ))
            .child(subtitle(
                if self.send_queue.paused() {
                    "Paused. No queued jobs will start."
                } else if !self.send_queue.is_empty() && self.send_queue.held_count() == self.send_queue.len()
                {
                    "All jobs are held. Release one to start it."
                } else {
                    "Unheld jobs start when a transfer slot becomes available."
                },
                c,
            ))
            .child(button(
                "queue-pause",
                if self.send_queue.paused() {
                    "Resume queue"
                } else {
                    "Pause queue"
                },
                c,
                false,
                cx.listener(|this, _, _, cx| {
                    this.toggle_queue();
                    cx.notify();
                }),
            ));
        if !self.send_queue.is_empty() {
            section = section.child(button(
                "queue-clear",
                "Remove all queued jobs and pause",
                c,
                false,
                cx.listener(|this, _, _, cx| {
                    this.send_queue.cancel_all();
                    this.notice = "Queued jobs removed.".into();
                    cx.notify();
                }),
            ));
        }
        for (position, entry) in self.send_queue.entries().enumerate() {
            let id = entry.id;
            let held = entry.held;
            let mut actions = div().flex().flex_wrap().gap_2().child(button(
                format!("queue-hold-{id}"),
                if held { "Release" } else { "Hold" },
                c,
                false,
                cx.listener(move |this, _, _, cx| {
                    this.send_queue.hold(id, !held);
                    diagnostics::record(Event::QueueHeld(id, !held));
                    cx.notify();
                }),
            ));
            if position > 0 {
                actions = actions.child(button(
                    format!("queue-first-{id}"),
                    "Move to front",
                    c,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.send_queue.prioritize(id);
                        diagnostics::record(Event::QueuePrioritized(id));
                        cx.notify();
                    }),
                ));
            }
            let label = if entry.recipient.label.is_empty() {
                "Selected peer"
            } else {
                entry.recipient.label.as_str()
            };
            let art = match &entry.payload {
                send_queue::Payload::Files(paths) if paths.len() == 1 => {
                    file_icons::local(&paths[0], 40.).into_any_element()
                }
                send_queue::Payload::Files(_) => Art::Upload.draw(40.).into_any_element(),
                send_queue::Payload::Text(_) => Art::Document.draw(40.).into_any_element(),
            };
            section = section.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(art)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(format!(
                                "#{id} · {}{}",
                                entry.payload.summary(),
                                if held { " · Held" } else { "" }
                            ))
                            .child(subtitle(format!("To {label} · {}", entry.recipient.address), c))
                            .child(actions),
                    )
                    .child(button(
                        format!("queue-remove-{id}"),
                        "Remove",
                        c,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            if this.send_queue.cancel(id) {
                                diagnostics::record(Event::QueueRemoved(id));
                                this.notice = "Queued job removed.".into();
                            }
                            cx.notify();
                        }),
                    )),
            );
        }
        section.child(subtitle("Queue exists only in this session. Pause does not pause active transfers. Quit discards waiting jobs.",c))
    }
    pub(super) fn transfers(&self, c: Colors, cx: &mut Context<Self>) -> Div {
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(widgets::page_heading("Transfers"));
        let mut jobs = self.rt.manager.snapshots();
        let mut filters = div().flex().flex_wrap().border_b_1().border_color(rgb(c.border));
        for filter in [
            TransferFilter::All,
            TransferFilter::Pending,
            TransferFilter::Active,
            TransferFilter::Queued,
            TransferFilter::Finished,
        ] {
            let count = jobs.iter().filter(|s| filter.matches(s.phase)).count()
                + if matches!(filter, TransferFilter::All | TransferFilter::Queued) {
                    self.send_queue.len()
                } else {
                    0
                };
            if count == 0 && self.transfer_filter != filter && filter == TransferFilter::Pending {
                continue;
            }
            let label = if count == 0 || filter == TransferFilter::All {
                filter.label().to_owned()
            } else {
                format!("{} ({count})", filter.label())
            };
            filters = filters.child(tab(
                format!("transfer-filter-{}", filter.label()),
                label,
                c,
                self.transfer_filter == filter,
                cx.listener(move |this, _, _, cx| {
                    this.transfer_filter = filter;
                    cx.notify();
                }),
            ));
        }
        body = body.child(filters);
        if !self.send_queue.is_empty() || jobs.iter().any(|s| !s.phase.terminal()) {
            body = body.child(button(
                "cancel-all",
                "Cancel all active and queued transfers",
                c,
                false,
                cx.listener(|this, _, _, cx| {
                    this.cancel_all_transfers();
                    cx.notify();
                }),
            ));
        }
        jobs.retain(|s| self.transfer_filter.matches(s.phase));
        jobs.sort_by_key(|s| {
            (
                if matches!(s.phase, Phase::Verify | Phase::AwaitingApproval) {
                    0
                } else if !s.phase.terminal() {
                    1
                } else {
                    2
                },
                std::cmp::Reverse(s.id),
            )
        });
        let show_queue = matches!(self.transfer_filter, TransferFilter::All | TransferFilter::Queued);
        if jobs.iter().any(|job| !job.phase.terminal()) {
            body = body.child(widgets::section(Icon::Transfers, "In progress", c));
        }
        if jobs.is_empty() && (!show_queue || self.send_queue.is_empty()) {
            body = body.child(widgets::empty(
                Art::Upload,
                "No transfers here",
                "Send files from Devices or wait for a request.",
                c,
            ));
        }
        let mut terminal = Vec::new();
        for job in jobs {
            if job.phase.terminal() {
                terminal.push(job);
            } else {
                body = body.child(self.job_card(job, c, cx));
            }
        }
        if show_queue
            && (self.transfer_filter == TransferFilter::Queued
                || !self.send_queue.is_empty()
                || self.send_queue.paused())
        {
            body = body
                .child(widgets::section(Icon::Clock, "Queued", c))
                .child(self.queue_panel(c, cx));
        }
        if !terminal.is_empty() {
            body = body.child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(widgets::section(Icon::Check, "Finished", c))
                    .child(button(
                        "view-history",
                        "View history",
                        c,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.page = Page::History;
                            cx.notify();
                        }),
                    )),
            );
        }
        for job in terminal {
            body = body.child(self.job_card(job, c, cx));
        }
        body
    }
}
