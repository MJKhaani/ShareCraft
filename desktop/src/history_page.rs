use super::*;

impl Desktop {
    pub(super) fn edit_history(
        &mut self,
        entry: Option<sharecraft::state::HistoryEntry>,
        cx: &mut Context<Self>,
    ) {
        if self.history_busy {
            return;
        }
        let Some(history) = self.rt.history.clone() else {
            return;
        };
        self.history_busy = true;
        let message = if entry.is_some() {
            "Record removed."
        } else {
            "History cleared."
        };
        let background = cx.background_executor().clone();
        cx.spawn(async move |view, cx| {
            let result = background
                .spawn(async move {
                    match entry {
                        Some(entry) => history.remove(&entry),
                        None => history.clear(),
                    }
                })
                .await;
            let _ = view.update(cx, |this, cx| {
                this.history_busy = false;
                this.report(result, message);
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn history(&self, c: Colors, cx: &mut Context<Self>) -> Div {
        use history_view::{Direction, Outcome};
        let mut body = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(widgets::page_heading("History"))
            .child(subtitle(
                "Redacted local history; no names, text, keys or file paths.",
                c,
            ));
        match &self.rt.history {
            Some(h) => {
                let mut directions = div().flex().flex_wrap().gap_2();
                for direction in Direction::ALL {
                    directions = directions.child(tab(
                        direction.label(),
                        direction.label(),
                        c,
                        self.history_view.direction == direction,
                        cx.listener(move |this, _, _, cx| {
                            this.history_view.direction = direction;
                            this.history_view.page = 0;
                            cx.notify();
                        }),
                    ));
                }
                let mut outcomes = div().flex().flex_wrap().gap_2();
                for outcome in Outcome::ALL {
                    outcomes = outcomes.child(tab(
                        outcome.label(),
                        outcome.label(),
                        c,
                        self.history_view.outcome == outcome,
                        cx.listener(move |this, _, _, cx| {
                            this.history_view.outcome = outcome;
                            this.history_view.page = 0;
                            cx.notify();
                        }),
                    ));
                }
                let mut periods = div().flex().flex_wrap().gap_2();
                for period in history_view::Period::ALL {
                    periods = periods.child(tab(
                        period.label(),
                        period.label(),
                        c,
                        self.history_view.period == period,
                        cx.listener(move |this, _, _, cx| {
                            this.history_view.period = period;
                            this.history_view.page = 0;
                            cx.notify();
                        }),
                    ));
                }
                periods = periods
                    .child(button(
                        "history-order",
                        if self.history_view.oldest_first {
                            "Oldest first"
                        } else {
                            "Newest first"
                        },
                        c,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.history_view.oldest_first = !this.history_view.oldest_first;
                            this.history_view.page = 0;
                            cx.notify();
                        }),
                    ))
                    .child(button(
                        "history-reset",
                        "Reset filters",
                        c,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.history_view = Default::default();
                            cx.notify();
                        }),
                    ));
                if self.history_busy {
                    return body.child(subtitle("Updating history…", c));
                }
                let entries = self.history_view.filtered(h.entries());
                let (page, pages, range) = self.history_view.range(entries.len());
                body = body.child(directions).child(outcomes).child(periods).child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(button(
                            "copy-history",
                            "Copy filtered history as JSON",
                            c,
                            false,
                            cx.listener(|this, _, _, cx| {
                                if let Some(h) = &this.rt.history {
                                    match this.history_view.export(h.entries()) {
                                        Ok(json) => {
                                            cx.write_to_clipboard(ClipboardItem::new_string(json));
                                            this.notice = "Redacted filtered history copied.".into();
                                        }
                                        Err(_) => this.notice = "History export failed.".into(),
                                    }
                                }
                                cx.notify();
                            }),
                        ))
                        .child(button(
                            "clear-history",
                            "Clear retained history",
                            c,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.history_view.remove = None;
                                this.history_view.confirm_clear = true;
                                cx.notify();
                            }),
                        )),
                );
                if self.history_view.confirm_clear {
                    body = body.child(
                        panel(c)
                            .child("Permanently clear all retained history?")
                            .child(subtitle(
                                "This removes local history records, not received files or active transfers.",
                                c,
                            ))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(button(
                                        "cancel-history-clear",
                                        "Cancel",
                                        c,
                                        false,
                                        cx.listener(|this, _, _, cx| {
                                            this.history_view.confirm_clear = false;
                                            cx.notify();
                                        }),
                                    ))
                                    .child(button(
                                        "confirm-history-clear",
                                        "Clear all history",
                                        c,
                                        true,
                                        cx.listener(|this, _, _, cx| {
                                            this.history_view.confirm_clear = false;
                                            this.history_view.page = 0;
                                            this.edit_history(None, cx);
                                            cx.notify();
                                        }),
                                    )),
                            ),
                    );
                }
                body = body.child(subtitle(history_view::summary(&entries), c));
                if entries.is_empty() {
                    body = body.child(widgets::empty(
                        Art::Archive,
                        "No matching transfers",
                        "Try another filter.",
                        c,
                    ));
                }
                for index in range {
                    let e = &entries[index];
                    let mut row = panel(c)
                        .p_3()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .child(if e.outgoing { Icon::Upload } else { Icon::Download }.draw(c.focus, 20.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(format!(
                                    "{} · {} · {} / {}",
                                    if e.outgoing { "Outgoing" } else { "Incoming" },
                                    e.outcome,
                                    rates::bytes(e.done),
                                    rates::bytes(e.total)
                                ))
                                .child(subtitle(history_view::timestamp(e.timestamp), c)),
                        );
                    if let Some(id) = e.session_id.filter(|id| {
                        matches!(e.outcome.as_str(), "failed" | "cancelled")
                            && self.retry_files.contains_key(id)
                    }) {
                        row = row.child(button(
                            format!("history-retry-{id}"),
                            "Review and retry",
                            c,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.review_retry(id);
                                cx.notify();
                            }),
                        ));
                    }
                    if let Some((id, path)) = e
                        .session_id
                        .and_then(|id| self.rt.manager.received_directory(id).map(|path| (id, path)))
                    {
                        row = row.child(button(
                            format!("history-reveal-{id}"),
                            "Show folder",
                            c,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.reveal_received(&path, cx);
                                cx.notify();
                            }),
                        ));
                    }
                    let entry = e.clone();
                    if self.history_view.remove.as_ref() == Some(e) {
                        row = row
                            .child(button(
                                format!("history-cancel-{index}"),
                                "Cancel",
                                c,
                                false,
                                cx.listener(|this, _, _, cx| {
                                    this.history_view.remove = None;
                                    cx.notify();
                                }),
                            ))
                            .child(button(
                                format!("history-delete-{index}"),
                                "Remove record",
                                c,
                                true,
                                cx.listener(move |this, _, _, cx| {
                                    this.history_view.remove = None;
                                    this.edit_history(Some(entry.clone()), cx);
                                    cx.notify();
                                }),
                            ));
                    } else {
                        row = row.child(widgets::icon_button(
                            format!("history-remove-{index}"),
                            Icon::Trash,
                            c,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.history_view.confirm_clear = false;
                                this.history_view.remove = Some(entry.clone());
                                cx.notify();
                            }),
                        ));
                    }
                    body = body.child(row);
                }
                if pages > 1 {
                    body = body.child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .child(button(
                                "history-prev",
                                "Previous",
                                c,
                                false,
                                cx.listener(move |this, _, _, cx| {
                                    this.history_view.page = page.saturating_sub(1);
                                    cx.notify();
                                }),
                            ))
                            .child(subtitle(format!("Page {} of {pages}", page + 1), c))
                            .child(button(
                                "history-next",
                                "Next",
                                c,
                                false,
                                cx.listener(move |this, _, _, cx| {
                                    this.history_view.page = (page + 1).min(pages - 1);
                                    cx.notify();
                                }),
                            )),
                    );
                }
            }
            None => {
                body = body.child(
                    widgets::empty(Art::Archive, "History is off", "Enable history in Settings.", c).child(
                        button(
                            "history-settings",
                            "Open settings",
                            c,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.page = Page::Settings;
                                this.settings_section = SettingsSection::Profile;
                                cx.notify();
                            }),
                        ),
                    ),
                )
            }
        }
        body
    }
}
