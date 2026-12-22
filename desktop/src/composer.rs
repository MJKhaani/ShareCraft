use super::*;
impl Desktop {
    pub(super) fn composer(&self, c: Colors, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut compose = panel(c)
            .p_3()
            .debug_selector(|| "composer".into())
            .gap_3()
            .min_w_0();
        if let Some(peer) = self.selected_peer() {
            let key = peer.key.clone();
            let mut selected = div().flex().flex_col().gap_1().child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(div().flex_1().min_w_0().child(title(format!(
                            "Send to {}",
                            peer.name
                                .chars()
                                .filter(|ch| !ch.is_control())
                                .take(36)
                                .collect::<String>()
                        ))))
                    .child(widgets::icon_button(
                        "peer-info",
                        Icon::Info,
                        c,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.peer_details = !this.peer_details;
                            cx.notify();
                        }),
                    ))
                    .child(widgets::icon_button(
                        "clear-recipient",
                        Icon::Close,
                        c,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.clear_recipient();
                            cx.notify();
                        }),
                    )),
            );
            if self.peer_details || peer.manual {
                selected = selected
                    .child(subtitle(format!("{} · Check the recipient key", peer.address), c))
                    .child(subtitle(peer.key.clone(), c));
                if self.rt.settings.trusted_devices.contains_key(&peer.key) {
                    selected = selected
                        .child(self.field(4, c, window, cx))
                        .child(button(
                            "rename-remembered",
                            "Save remembered label",
                            c,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.update_selected_label();
                                cx.notify();
                            }),
                        ))
                        .child(button(
                            "save-endpoint",
                            "Save this endpoint",
                            c,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.save_selected_endpoint();
                                cx.notify();
                            }),
                        ));
                }
                if peer.manual {
                    selected = selected.child(button(
                        "remove-manual",
                        "Remove session peer",
                        c,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.peers.retain(|p| p.key != key);
                            if this.selected.as_ref() == Some(&key) {
                                this.selected = None;
                                this.label_draft.clear();
                            }
                            this.notice = "Session peer removed. Saved endpoints are unchanged.".into();
                            cx.notify();
                        }),
                    ));
                }
            }
            compose = compose.child(selected);
        } else {
            compose = compose.child(widgets::section(Icon::Send, "Send files", c));
        }

        let text_mode = self.text_mode;
        {
            let files = if self.pending_files.is_empty() {
                "Files".to_owned()
            } else {
                format!("Files ({})", self.pending_files.len())
            };
            compose = compose.child(
                widgets::segments(c)
                    .child(widgets::segment(
                        "compose-files",
                        Icon::Document,
                        files,
                        c,
                        !text_mode,
                        cx.listener(|this, _, _, cx| {
                            this.text_mode = false;
                            this.ime.cancel();
                            cx.notify();
                        }),
                    ))
                    .child(widgets::segment(
                        "compose-text",
                        Icon::Edit,
                        "Text",
                        c,
                        text_mode,
                        cx.listener(|this, _, _, cx| {
                            this.text_mode = true;
                            cx.notify();
                        }),
                    )),
            );
        }
        if !text_mode {
            compose = self.file_composer(compose, c, window, cx);
        } else {
            compose = compose.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child("Message")
                    .child(self.field(0, c, window, cx))
                    .child(subtitle(
                        format!(
                            "{} / 65536 bytes · Arrow keys, Shift to select, Ctrl/Cmd+A/C/X/V/Z",
                            self.draft.len()
                        ),
                        c,
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(button(
                                "send-draft",
                                "Send message now",
                                c,
                                true,
                                cx.listener(|this, _, _, cx| {
                                    this.send_draft();
                                    cx.notify();
                                }),
                            ))
                            .child(button(
                                "queue-draft",
                                "Queue message",
                                c,
                                false,
                                cx.listener(|this, _, _, cx| {
                                    this.enqueue_selected(false);
                                    cx.notify();
                                }),
                            ))
                            .child(button(
                                "clear-draft",
                                "Clear message",
                                c,
                                false,
                                cx.listener(|this, _, _, cx| {
                                    this.draft.clear();
                                    cx.notify();
                                }),
                            ))
                            .child(button(
                                "clipboard",
                                "Send clipboard text",
                                c,
                                false,
                                cx.listener(|this, _, _, cx| {
                                    this.send_clipboard(cx);
                                    cx.notify();
                                }),
                            )),
                    ),
            );
        }
        #[cfg(target_os = "macos")]
        if self.show_inbox {
            compose = compose.child(self.share_inbox_panel(c, cx));
        }
        compose
    }
    fn file_composer(&self, mut compose: Div, c: Colors, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let staged = !self.pending_files.is_empty();
        compose = compose.child(
            div()
                .id("external-file-drop")
                .py_2()
                .rounded_lg()
                .border_1()
                .border_dashed()
                .border_color(rgb(c.focus))
                .bg(rgb(c.drop_zone))
                .drag_over::<ExternalPaths>(move |style, _, _, _| {
                    style.border_color(rgb(c.accent)).bg(rgb(c.raised))
                })
                .flex()
                .flex_col()
                .items_center()
                .child(Art::Upload.draw(if staged { 100. } else { 128. }))
                .child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child("Drop files or folders here"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .py_1()
                        .child(widgets::link(
                            "files",
                            "Browse files",
                            c,
                            cx.listener(|this, _, _, cx| {
                                this.choose_files(false, cx);
                                cx.notify();
                            }),
                        ))
                        .child(subtitle("·", c))
                        .child(widgets::link(
                            "folders",
                            "Choose folders",
                            c,
                            cx.listener(|this, _, _, cx| {
                                this.choose_files(true, cx);
                                cx.notify();
                            }),
                        )),
                )
                .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                    this.stage_window_drop(paths.paths().to_vec());
                    cx.notify();
                })),
        );
        if staged {
            let mismatch = self
                .pending_files
                .recipient()
                .is_some_and(|key| self.selected.as_deref() != Some(key));
            let mut review = div().flex().flex_col().gap_2();
            if self.pending_files.drop_count() > 0 {
                review = review.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(subtitle(
                            format!("{} added by last drop", self.pending_files.drop_count()),
                            c,
                        ))
                        .child(widgets::link(
                            "undo-drop",
                            "Undo drop",
                            c,
                            cx.listener(|this, _, _, cx| {
                                this.undo_drop();
                                cx.notify();
                            }),
                        )),
                );
            }
            if self.file_details || mismatch {
                if let Some(key) = self.pending_files.recipient() {
                    let name = self
                        .peers
                        .iter()
                        .find(|p| p.key == key)
                        .map(|p| {
                            p.name
                                .chars()
                                .filter(|ch| !ch.is_control())
                                .take(80)
                                .collect::<String>()
                        })
                        .unwrap_or_else(|| "Unavailable device".into());
                    review = review.child(subtitle(format!("Drop assignment: {name} · {key}"), c));
                    if self.selected.as_deref() != Some(key) {
                        review=review.child(subtitle("Selected device differs from the assigned recipient. Sending is blocked until reviewed.",c));
                    }
                    review = review.child(button(
                        "unassign-drop",
                        "Remove file recipient assignment",
                        c,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.pending_files.unassign();
                            this.notice =
                                "Recipient assignment removed. Review the recipient before sending.".into();
                            cx.notify();
                        }),
                    ));
                }
                if let Some(peer) = self.selected_peer() {
                    if self.pending_files.recipient() != Some(peer.key.as_str()) {
                        let key = peer.key.clone();
                        review = review.child(button(
                            "assign-drop",
                            "Assign files to selected device",
                            c,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                if this.selected.as_deref() == Some(key.as_str()) {
                                    this.pending_files.assign(key.clone());
                                    this.notice = "File recipient assignment updated explicitly.".into();
                                }
                                cx.notify();
                            }),
                        ));
                    }
                }
            }
            for (index, path) in self.pending_files.visible().iter().enumerate() {
                let selected = path.clone();
                let name = path
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Selected path".into());
                let name = name
                    .chars()
                    .map(|ch| if ch.is_control() { '�' } else { ch })
                    .take(180)
                    .collect::<String>();
                let detail = if self.file_details {
                    display_path(path)
                        .chars()
                        .map(|ch| if ch.is_control() { '�' } else { ch })
                        .take(320)
                        .collect()
                } else {
                    file_icons::description(path, window, cx)
                };
                review = review.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(c.border))
                        .px_2()
                        .py_1()
                        .child(file_icons::local(path, 36.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .truncate()
                                        .child(name),
                                )
                                .child(subtitle(detail, c)),
                        )
                        .child(widgets::icon_button(
                            format!("remove-staged-{index}"),
                            Icon::Close,
                            c,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                file_icons::invalidate(&selected, cx);
                                this.pending_files.remove(&selected);
                                this.preflight.invalidate();
                                this.notice.clear();
                                cx.notify();
                            }),
                        )),
                );
            }
            if self.pending_files.page_count() > 1 {
                review = review.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(button(
                            "previous-staged",
                            "Previous",
                            c,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.pending_files.previous();
                                cx.notify();
                            }),
                        ))
                        .child(subtitle(
                            format!(
                                "Page {} of {}",
                                self.pending_files.page_index() + 1,
                                self.pending_files.page_count()
                            ),
                            c,
                        ))
                        .child(button(
                            "next-staged",
                            "Next",
                            c,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.pending_files.next();
                                cx.notify();
                            }),
                        )),
                );
            }
            let count = self.pending_files.len();
            let mut summary = format!("{count} {}", if count == 1 { "item" } else { "items" });
            match self.preflight.result() {
                Some(Ok(info)) => {
                    summary = format!(
                        "{} {} · {}",
                        info.files,
                        if info.files == 1 { "file" } else { "files" },
                        rates::bytes(info.bytes)
                    )
                }
                Some(Err(std::io::ErrorKind::Interrupted)) => summary.push_str(" · Check stopped"),
                Some(Err(kind)) => {
                    review = review.child(subtitle(
                        format!("Selection check failed ({kind}). Review file names, access and sizes."),
                        c,
                    ))
                }
                None if self.preflight.busy() => summary.push_str(" · Checking…"),
                None => {}
            }
            if self.file_details {
                review = review.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(button(
                            "check-staged",
                            if self.preflight.busy() {
                                "Stop check"
                            } else {
                                "Check size"
                            },
                            c,
                            false,
                            cx.listener(|this, _, _, cx| {
                                if this.preflight.busy() {
                                    this.preflight.stop();
                                    cx.notify();
                                    return;
                                }
                                let result = this.preflight.start(this.pending_files.paths().to_vec());
                                this.report(result, "Checking selection locally.");
                                cx.notify();
                            }),
                        ))
                        .child(button(
                            "queue-staged",
                            "Queue files",
                            c,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.enqueue_selected(true);
                                cx.notify();
                            }),
                        ))
                        .child(button(
                            "clear-staged",
                            "Clear",
                            c,
                            false,
                            cx.listener(|this, _, _, cx| {
                                this.pending_files.clear();
                                this.preflight.invalidate();
                                this.notice.clear();
                                cx.notify();
                            }),
                        )),
                );
            }
            compose = compose.child(review).child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pt_2()
                    .border_t_1()
                    .border_color(rgb(c.border))
                    .child(div().flex_1().min_w_0().child(subtitle(summary, c)))
                    .child(widgets::icon_button(
                        "file-options",
                        Icon::More,
                        c,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.file_details = !this.file_details;
                            cx.notify();
                        }),
                    ))
                    .child(button(
                        "send-staged",
                        "Send files",
                        c,
                        true,
                        cx.listener(|this, _, _, cx| {
                            this.send_pending();
                            cx.notify();
                        }),
                    )),
            );
        }
        compose
    }
}
