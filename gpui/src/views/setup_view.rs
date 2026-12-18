//! Setup/linking view — mirrors `src/gui/setup_window.rs` from the GTK version.
//!
//! Shown when the app is not yet linked to a Signal account. The view is
//! driven by the backend setup state machine ([`SetupState`]), which it
//! tracks by subscribing to [`BackendEvent::SetupResult`] on the manager's
//! event bus (the same mpsc→futures bridge pattern `MainWindow` uses):
//!
//! - [`SetupState::Pending`] — choose the setup method: register this device
//!   as the primary device (phone number + SMS) or link it as a secondary
//!   device (QR code scan). The choice is submitted through
//!   [`Manager::submit_setup_decision`].
//! - [`SetupState::DisplayLinkQR`] — the linking URL is rendered as a QR
//!   code (via the `qrcode-generator` crate) with scanning instructions.
//! - [`SetupState::Confirm`] — the SMS confirmation code is entered in a
//!   [`TextInput`] and submitted through
//!   [`Manager::submit_confirmation_code`].
//! - [`SetupState::Finished`] — success screen; `MainWindow` switches to the
//!   chat UI when it receives the same event.
//!
//! Backend errors ([`BackendEvent::Error`]) and failed submissions are shown
//! as an error banner. A cancel button on the QR and confirmation pages
//! restarts setup through the manager, which broadcasts
//! `SetupResult(Pending)` and thereby returns the view to the method choice.
//!
//! # Manager wiring
//!
//! The manager is taken from [`FlareApp`], which currently holds the demo
//! [`Manager<MemoryStore>`]; its setup API mirrors the real
//! `crate::backend::SignalManager` one-to-one ([`SetupState`] and
//! [`BackendEvent`] are shared types). When `FlareApp` is switched to
//! `SignalManager`, only the submit call sites change: registration then
//! requires a phone number + captcha (`SignalSetupDecision::Register`) and
//! linking a device name (`SignalSetupDecision::Link`), so the choice page
//! will grow the corresponding input fields (like the GTK
//! `page_decision_primary` / `page_decision_link` pages).

use gpui::{
    div, prelude::*, px, AnyElement, ClickEvent, Context, Entity, FocusHandle, FontWeight, Hsla,
    Render, SharedString, Subscription, Window,
};
use qrcode_generator::qr::{Encoder, ErrorCorrection};

use crate::backend::{BackendEvent, Manager, MemoryStore, SetupDecision, SetupState};
use crate::views::text_input::{TextInput, TextInputEvent};
use crate::FlareApp;

/// The pages of the setup flow, derived from the backend [`SetupState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SetupPage {
    /// `Pending`: choose between registering as primary and linking.
    Choice,
    /// `DisplayLinkQR`: show the linking QR code.
    LinkQr,
    /// `Confirm`: enter the SMS confirmation code.
    Confirm,
    /// `Finished`: setup complete.
    Finished,
}

/// A QR code rendered as a module matrix, ready to be drawn as a grid of
/// divs. Drawing modules as exact squares (instead of round-tripping
/// through an image) keeps the code scannable.
struct QrCode {
    /// Row-major module matrix including the quiet zone; `true` = dark module.
    modules: Vec<Vec<bool>>,
    /// Edge length of a single module in pixels.
    module_px: f32,
}

impl QrCode {
    /// Encode `url` as a QR code with low error correction (mirroring the
    /// GTK version) and pad it with the 4-module quiet zone scanners need.
    fn for_url(url: &str) -> Result<Self, String> {
        let symbol = Encoder::new(ErrorCorrection::Low)
            .encode_text(url)
            .map_err(|e| e.to_string())?;
        let matrix = symbol.to_matrix();
        let size = matrix.len();
        const QUIET_ZONE: usize = 4;
        let total = size + 2 * QUIET_ZONE;
        // Aim for ~256 px overall, but never shrink modules below 2 px so
        // the code stays scannable.
        let module_px = (256.0 / total as f32).floor().max(2.0);
        let mut modules = vec![vec![false; total]; total];
        for (y, row) in matrix.iter().enumerate() {
            for (x, dark) in row.iter().enumerate() {
                modules[y + QUIET_ZONE][x + QUIET_ZONE] = *dark;
            }
        }
        Ok(Self { modules, module_px })
    }
}

/// Theme colors copied out of the `FlareTheme` entity at the start of
/// `render`, so the borrow of `cx` ends before the page builders need it.
#[derive(Clone, Copy)]
struct SetupColors {
    foreground: Hsla,
    muted_foreground: Hsla,
    accent: Hsla,
    destructive: Hsla,
    border: Hsla,
    input_background: Hsla,
}

pub struct SetupView {
    app: Entity<FlareApp>,
    manager: Manager<MemoryStore>,
    focus_handle: FocusHandle,
    /// Latest setup state reported by the backend state machine.
    setup_state: SetupState,
    /// Set while a backend call (decision / code / cancel) is in flight.
    busy: bool,
    /// Setup failure to display (backend errors and failed submissions).
    error: Option<SharedString>,
    /// The rendered linking QR code, when the state is `DisplayLinkQR`.
    qr_code: Option<QrCode>,
    /// Input field for the SMS confirmation code.
    code_input: Entity<TextInput>,
    /// Keeps entity subscriptions alive (dropping a `Subscription` cancels it).
    _subscriptions: Vec<Subscription>,
}

impl SetupView {
    pub fn new(app: Entity<FlareApp>, cx: &mut Context<Self>) -> Self {
        let manager = app.read(cx).manager.clone();
        let setup_state = manager.setup_state();
        let qr_code = match &setup_state {
            SetupState::DisplayLinkQR(url) => QrCode::for_url(url).ok(),
            _ => None,
        };

        // SMS confirmation code input (shown on the `Confirm` page).
        let code_input = cx.new(|cx| TextInput::new(app.clone(), cx));
        code_input.update(cx, |input, cx| {
            input.set_placeholder("Confirmation code", cx);
            input.set_multi_line(false, cx);
        });

        // Pressing Enter in the code field submits it (mirrors the GTK
        // `entry_confirm` activating the confirm button).
        let subscription = cx.subscribe(&code_input, |this, _entity, event, cx| {
            if let TextInputEvent::Send(code) = event {
                this.submit_confirmation_code(code.clone(), cx);
            }
        });

        // Bridge the backend's std::sync::mpsc event bus into the GPUI event
        // loop (the same pattern `MainWindow` uses): a blocking thread
        // forwards events into a futures channel, and a GPUI task applies
        // them to this view. The task exits (and takes the thread down with
        // it) once this view is released.
        let backend_rx = manager.subscribe();
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<BackendEvent>();
        std::thread::spawn(move || {
            while let Ok(event) = backend_rx.recv() {
                if tx.unbounded_send(event).is_err() {
                    break;
                }
            }
        });
        cx.spawn(async move |this, cx| {
            use futures::StreamExt;
            while let Some(event) = rx.next().await {
                let alive = this
                    .update(cx, |this, cx| this.handle_backend_event(event, cx))
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();

        Self {
            app,
            manager,
            focus_handle: cx.focus_handle(),
            setup_state,
            busy: false,
            error: None,
            qr_code,
            code_input,
            _subscriptions: vec![subscription],
        }
    }

    /// The page to show, derived from the backend setup state.
    fn current_page(&self) -> SetupPage {
        match &self.setup_state {
            SetupState::Pending => SetupPage::Choice,
            SetupState::DisplayLinkQR(_) => SetupPage::LinkQr,
            SetupState::Confirm => SetupPage::Confirm,
            SetupState::Finished => SetupPage::Finished,
        }
    }

    /// Apply a backend event to the view state. Fed by the event-bridge
    /// task started in [`SetupView::new`].
    fn handle_backend_event(&mut self, event: BackendEvent, cx: &mut Context<Self>) {
        match event {
            BackendEvent::SetupResult(state) => {
                log::debug!("Setup state changed: {state:?}");
                self.busy = false;
                self.error = None;
                self.qr_code = match &state {
                    SetupState::DisplayLinkQR(url) => match QrCode::for_url(url) {
                        Ok(qr) => Some(qr),
                        Err(e) => {
                            self.error = Some(SharedString::from(format!(
                                "Failed to generate the QR code: {e}"
                            )));
                            None
                        }
                    },
                    _ => None,
                };
                self.setup_state = state;
                cx.notify();
            }
            BackendEvent::Error(message) => {
                log::error!("Backend error during setup: {message}");
                self.busy = false;
                self.error = Some(SharedString::from(message));
                cx.notify();
            }
            _ => {}
        }
    }

    /// Submit the setup-method decision to the backend (`Pending` advances
    /// to `Confirm` for registration or `DisplayLinkQR` for linking).
    ///
    /// NOTE: when `FlareApp` switches to the real `SignalManager`, this call
    /// takes a `SignalSetupDecision` instead — registration then needs the
    /// phone number + captcha and linking a device name, so the choice page
    /// will grow the corresponding input fields (like the GTK version).
    fn submit_setup_decision(&mut self, decision: SetupDecision, cx: &mut Context<Self>) {
        log::debug!("Submitting setup decision: {decision:?}");
        let manager = self.manager.clone();
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = manager.submit_setup_decision(decision).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                if let Err(error) = result {
                    log::error!("Failed to submit the setup decision: {error}");
                    this.error =
                        Some(SharedString::from(format!("Failed to start setup: {error}")));
                }
                // On success the backend advances the state machine and the
                // resulting `SetupResult` event (received through the event
                // bridge) switches the page.
                cx.notify();
            });
        })
        .detach();
    }

    /// Submit the SMS confirmation code (`Confirm` advances to `Finished`).
    fn submit_confirmation_code(&mut self, code: String, cx: &mut Context<Self>) {
        let code = code.trim().to_string();
        if code.is_empty() {
            self.error = Some(SharedString::from(
                "Please enter the confirmation code from the SMS.",
            ));
            cx.notify();
            return;
        }
        log::debug!("Submitting SMS confirmation code");
        let manager = self.manager.clone();
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = manager.submit_confirmation_code(code).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                if let Err(error) = result {
                    log::error!("Failed to submit the confirmation code: {error}");
                    this.error = Some(SharedString::from(format!(
                        "Failed to verify the code: {error}"
                    )));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Verify button on the `Confirm` page: submit the code field's content.
    fn verify_code(&mut self, _: &ClickEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let code = self.code_input.read(cx).text().to_string();
        self.submit_confirmation_code(code, cx);
    }

    /// Cancel button on the QR and confirmation pages: go back to the
    /// method choice.
    ///
    /// Restarts setup through the manager, which broadcasts
    /// `SetupResult(Pending)`; the event bridge then switches this view back
    /// to the choice page. (With the real `SignalManager` the equivalent is
    /// `clear_registration()`.)
    fn cancel_setup(&mut self, _: &ClickEvent, _window: &mut Window, cx: &mut Context<Self>) {
        log::debug!("Cancelling setup, returning to the method choice");
        let manager = self.manager.clone();
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = manager.begin_setup().await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                if let Err(error) = result {
                    log::error!("Failed to cancel setup: {error}");
                    this.error =
                        Some(SharedString::from(format!("Failed to go back: {error}")));
                }
                cx.notify();
            });
        })
        .detach();
    }

    // --- Rendering ---

    /// A themed button. `primary` fills it with the accent color, otherwise
    /// it is outlined.
    fn button(
        &self,
        cx: &Context<Self>,
        id: &'static str,
        label: &'static str,
        primary: bool,
        colors: &SetupColors,
        on_click: impl Fn(&mut Self, &ClickEvent, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let base = div()
            .id(id)
            .px_6()
            .py_2()
            .rounded_lg()
            .font_weight(FontWeight::MEDIUM)
            .text_sm()
            .cursor_pointer()
            .when(self.busy, |el| el.opacity(0.5))
            .on_click(cx.listener(on_click));
        let styled = if primary {
            base.bg(colors.accent).text_color(gpui::white())
        } else {
            base.border_1()
                .border_color(colors.border)
                .text_color(colors.foreground)
                .hover(|s| s.bg(colors.input_background))
        };
        styled.child(label).into_any_element()
    }

    /// The app logo shown above the page content.
    fn logo(colors: &SetupColors) -> AnyElement {
        div()
            .size(px(80.0))
            .rounded_full()
            .bg(colors.accent)
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .text_3xl()
                    .text_color(gpui::white())
                    .font_weight(FontWeight::BOLD)
                    .child("F"),
            )
            .into_any_element()
    }

    /// Draw the QR code as a grid of square divs on a white card.
    fn render_qr_code(qr: &QrCode) -> AnyElement {
        let module = px(qr.module_px);
        div()
            .flex()
            .flex_col()
            .bg(gpui::white())
            .p_2()
            .rounded_lg()
            .children(qr.modules.iter().map(|row| {
                div().flex().flex_row().children(row.iter().map(|dark| {
                    div()
                        .w(module)
                        .h(module)
                        .when(*dark, |el| el.bg(gpui::black()))
                }))
            }))
            .into_any_element()
    }

    /// `Pending` page: choose the setup method.
    fn render_choice_page(&self, cx: &Context<Self>, colors: &SetupColors) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_6()
            .child(Self::logo(colors))
            .child(
                div()
                    .text_2xl()
                    .font_weight(FontWeight::BOLD)
                    .child("Welcome to Flare"),
            )
            .child(
                div()
                    .text_color(colors.muted_foreground)
                    .text_center()
                    .max_w(px(400.0))
                    .child("Choose how to set up this device."),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .w(px(320.0))
                    .child(self.button(
                        cx,
                        "setup-register-primary",
                        "Register as Primary Device",
                        true,
                        colors,
                        |this, _, _, cx| {
                            this.submit_setup_decision(SetupDecision::RegisterPrimary, cx)
                        },
                    ))
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .text_center()
                            .child(
                                "Use this device as your main Signal device \
                                 (phone number + SMS).",
                            ),
                    )
                    .child(self.button(
                        cx,
                        "setup-link-secondary",
                        "Link as Secondary Device",
                        false,
                        colors,
                        |this, _, _, cx| {
                            this.submit_setup_decision(SetupDecision::LinkSecondary, cx)
                        },
                    ))
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .text_center()
                            .child(
                                "Scan a QR code with Signal on your phone \
                                 to link this device.",
                            ),
                    ),
            )
            .into_any_element()
    }

    /// `DisplayLinkQR` page: QR code + linking instructions.
    fn render_link_qr_page(&self, cx: &Context<Self>, colors: &SetupColors) -> AnyElement {
        let url = match &self.setup_state {
            SetupState::DisplayLinkQR(url) => SharedString::from(url.clone()),
            _ => SharedString::default(),
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_6()
            .child(Self::logo(colors))
            .child(
                div()
                    .text_2xl()
                    .font_weight(FontWeight::BOLD)
                    .child("Link This Device"),
            )
            .child(
                div()
                    .text_color(colors.muted_foreground)
                    .text_center()
                    .max_w(px(400.0))
                    .child(
                        "Open Signal on your phone, go to Settings → Linked Devices, \
                         tap + and scan this code.",
                    ),
            )
            .when_some(self.qr_code.as_ref(), |el, qr| {
                el.child(Self::render_qr_code(qr))
            })
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .max_w(px(400.0))
                    .truncate()
                    .child(url),
            )
            .child(self.button(
                cx,
                "setup-cancel-link",
                "Cancel",
                false,
                colors,
                Self::cancel_setup,
            ))
            .into_any_element()
    }

    /// `Confirm` page: SMS confirmation code input.
    fn render_confirm_page(&self, cx: &Context<Self>, colors: &SetupColors) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_6()
            .child(Self::logo(colors))
            .child(
                div()
                    .text_2xl()
                    .font_weight(FontWeight::BOLD)
                    .child("Confirm Your Phone Number"),
            )
            .child(
                div()
                    .text_color(colors.muted_foreground)
                    .text_center()
                    .max_w(px(400.0))
                    .child(
                        "We sent you an SMS with a confirmation code. \
                         Enter it below to finish the registration.",
                    ),
            )
            .child(div().w(px(280.0)).child(self.code_input.clone()))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(self.button(
                        cx,
                        "setup-verify-code",
                        "Verify",
                        true,
                        colors,
                        Self::verify_code,
                    ))
                    .child(self.button(
                        cx,
                        "setup-cancel-confirm",
                        "Cancel",
                        false,
                        colors,
                        Self::cancel_setup,
                    )),
            )
            .into_any_element()
    }

    /// `Finished` page: success screen. `MainWindow` switches to the chat
    /// UI when it receives the same `SetupResult(Finished)` event.
    fn render_finished_page(&self, colors: &SetupColors) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_6()
            .child(Self::logo(colors))
            .child(
                div()
                    .text_2xl()
                    .font_weight(FontWeight::BOLD)
                    .child("Setup Complete"),
            )
            .child(
                div()
                    .text_color(colors.muted_foreground)
                    .text_center()
                    .max_w(px(400.0))
                    .child(
                        "This device is now linked to your Signal account. \
                         Loading your messages…",
                    ),
            )
            .into_any_element()
    }
}

impl Render for SetupView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Copy the colors out of the theme up front so the borrow of `cx`
        // ends before the page builders need it.
        let colors = {
            let theme = self.app.read(cx).theme.read(cx);
            SetupColors {
                foreground: theme.foreground,
                muted_foreground: theme.muted_foreground,
                accent: theme.accent,
                destructive: theme.destructive,
                border: theme.border,
                input_background: theme.input_background,
            }
        };

        let page = match self.current_page() {
            SetupPage::Choice => self.render_choice_page(cx, &colors),
            SetupPage::LinkQr => self.render_link_qr_page(cx, &colors),
            SetupPage::Confirm => self.render_confirm_page(cx, &colors),
            SetupPage::Finished => self.render_finished_page(&colors),
        };

        div()
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_6()
            .p_12()
            .text_color(colors.foreground)
            .child(page)
            .when_some(self.error.clone(), |el, error| {
                el.child(
                    div()
                        .max_w(px(400.0))
                        .px_4()
                        .py_2()
                        .rounded_lg()
                        .bg(colors.destructive.opacity(0.15))
                        .text_color(colors.destructive)
                        .text_sm()
                        .text_center()
                        .child(error),
                )
            })
            .when(self.busy, |el| {
                el.child(
                    div()
                        .text_sm()
                        .text_color(colors.muted_foreground)
                        .child("Contacting Signal…"),
                )
            })
    }
}
