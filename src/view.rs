//! The main screen as the design draws it: toolbar, notice bar, the text on paper (or the start screen), the words to
//! check, the dock (Start, level, microphone, language) and the status line; menus and the close dialog over it.

use std::sync::LazyLock;

use iced::widget::text::{LineHeight, Span, Wrapping};
use iced::widget::{
    button, checkbox, column, container, mouse_area, opaque, progress_bar, responsive, rich_text, row, scrollable, space, span,
    stack, svg, text, text_editor, text_input, tooltip,
};
use iced::{Alignment, Border, Color, Element, Length, Padding, mouse};

use crate::app::{App, BARS, Busy, Level, Menu, Msg, Note, Page, St};
use crate::doc;
use crate::i18n::{self, fill};
use crate::style::{self, Btn, MEDIUM, Pal, REGULAR, SEMI, short, t};
use crate::{clock, dur, stamp};

const FILL: Length = Length::Fill;

impl App {
    pub fn pal(&self) -> Pal {
        if self.prefs.dark { style::DARK } else { style::LIGHT }
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let p = self.pal();
        let mut body = column![].width(FILL).height(FILL);
        match self.page {
            Page::Text => {
                // narrow windows (and the longer Tamil labels): Open, Copy and Save as icons only
                let wide_enough = match self.ui {
                    i18n::Ui::En => 946.0,
                    i18n::Ui::Ta => 1126.0,
                } + if self.doc.unsure().is_empty() { 0.0 } else if self.ui == i18n::Ui::Ta { 290.0 } else { 190.0 };
                body = body.push(container(responsive(move |size| self.toolbar(size.width < wide_enough))).height(56));
                if let Some(f) = &self.find {
                    body = body.push(self.find_bar(f));
                }
                if let Some(n) = &self.note {
                    body = body.push(self.notice(n));
                }
                let mut mid = row![self.paper()].spacing(12).height(FILL);
                if self.review.is_some() && self.busy != Busy::File {
                    mid = mid.push(self.review_panel());
                }
                body = body.push(container(mid).padding([0, 12]).height(FILL));
            }
            Page::Settings => body = body.push(self.settings_page()),
            Page::Guide => body = body.push(self.guide_page()),
            Page::About => body = body.push(self.about_page()),
        }
        if self.page == Page::Text || matches!(self.busy, Busy::Recording | Busy::File) {
            body = body.push(container(self.dock()).padding([0, 12]));
        }
        body = body.push(self.status_line());
        let base: Element<'_, Msg> = container(body).style(style::page).width(FILL).height(FILL).into();

        let mut layers: Vec<Element<'_, Msg>> = vec![base];
        if let Some(m) = self.menu {
            layers.push(mouse_area(container(space()).width(FILL).height(FILL)).on_press(Msg::CloseMenu).into());
            layers.push(self.menu_overlay(m));
        }
        if self.dialog {
            layers.push(self.close_dialog());
        }
        let _ = p;
        stack(layers).width(FILL).height(FILL).into()
    }

    // --- toolbar

    fn toolbar(&self, compact: bool) -> Element<'_, Msg> {
        let s = self.s();
        let p = self.pal();
        let idle = matches!(self.busy, Busy::Idle | Busy::Loading);
        let has = !self.doc.is_empty() && idle;
        let can_open = self.busy == Busy::Idle && self.missing.is_none();
        let label = |l: &'static str| (!compact).then_some(l);
        let tp = s.tip;
        let mut r = row![
            tip(tool(&p, Some(&style::I_FOLDER), label(s.open), can_open.then_some(Msg::Open), Btn::Outline), tp.open),
            space().width(8),
            tip(tool(&p, Some(&style::I_COPY), label(s.copy), has.then_some(Msg::Copy), Btn::Plain), tp.copy),
            tip(tool(&p, Some(&style::I_SAVE), label(s.save), has.then_some(Msg::Save), Btn::Plain), tp.save),
            tip(tool(&p, None, Some(s.clear), has.then_some(Msg::Clear), Btn::Plain), tp.clear),
            container(space()).width(1).height(24).style(style::hline),
            space().width(8),
            tip(tool(&p, Some(&style::I_UNDO), None, (idle && self.doc.can_undo()).then_some(Msg::Undo), Btn::Plain), tp.undo),
            tip(tool(&p, Some(&style::I_REDO), None, (idle && self.doc.can_redo()).then_some(Msg::Redo), Btn::Plain), tp.redo),
            tip(
                tool(&p, Some(&style::I_FIND), None, has.then_some(Msg::FindToggle), if self.find.is_some() { Btn::On } else { Btn::Plain }),
                tp.find
            ),
            tip(text_btn(&p, "A−", 15.0, (self.prefs.font_size > 14.0).then_some(Msg::Smaller)), tp.smaller),
            tip(text_btn(&p, "A+", 20.0, (self.prefs.font_size < 36.0).then_some(Msg::Bigger)), tp.bigger),
            space().width(FILL),
        ]
        .spacing(2)
        .align_y(Alignment::Center);
        let n = self.doc.unsure().len();
        if n > 0 && self.busy != Busy::File {
            let badge = column![
                container(t(n.to_string(), 16.0, SEMI)).padding([0, 8]).style(style::filled(p.mark, p.ink, 0.0)),
                container(space()).height(2).width(FILL).style(style::filled(p.markline, p.ink, 0.0)),
            ]
            .width(Length::Shrink);
            let mut content = row![].spacing(8).align_y(Alignment::Center);
            if !compact {
                content = content.push(t(s.check, 16.0, MEDIUM));
            }
            content = content.push(badge);
            r = r.push(tip(
                button(container(content).height(FILL).align_y(Alignment::Center))
                    .height(44)
                    .padding([0, 12])
                    .style(style::btn(if self.review.is_some() { Btn::On } else { Btn::Plain }))
                    .on_press(Msg::ReviewToggle),
                tp.check,
            ));
        }
        r = r.push(tip(tool(&p, None, Some(s.settings), Some(Msg::Page(Page::Settings)), Btn::Plain), tp.settings));
        r = r.push(tip(tool(&p, None, Some(s.guide), Some(Msg::Page(Page::Guide)), Btn::Plain), tp.guide));
        r = r.push(tip(tool(&p, Some(&style::I_INFO), None, Some(Msg::Page(Page::About)), Btn::Plain), tp.about));
        container(r).padding(Padding { top: 4.0, right: 12.0, bottom: 8.0, left: 12.0 }).into()
    }

    fn find_bar<'a>(&'a self, f: &'a (String, String)) -> Element<'a, Msg> {
        let s = self.s();
        let p = self.pal();
        let n = self.doc.count(&f.0);
        let field = |ph: &'a str, v: &'a str, on: fn(String) -> Msg, id: &'static str, hint: &'a str| {
            let f = text_input(ph, v)
                .id(id)
                .on_input(on)
                .on_submit(Msg::ReplaceAll)
                .padding([10, 12])
                .size(17)
                .font(style::font_for(v, REGULAR))
                .width(240)
                .style(style::field);
            tip(f, hint)
        };
        let hits = if f.0.is_empty() { String::new() } else { fill(s.found, &[&n.to_string()]) };
        let r = row![
            field(s.find_w, &f.0, Msg::FindText, "find", s.tip.find_w),
            field(s.repl_w, &f.1, Msg::ReplText, "replace", s.tip.repl_w),
            tip(primary(s.repl_all, (n > 0 && matches!(self.busy, Busy::Idle | Busy::Loading)).then_some(Msg::ReplaceAll)), s.tip.repl_all),
            container(t(hits, 16.0, REGULAR).color(p.mute)).padding([0, 8]),
            tip(tool(&p, None, Some(s.done), Some(Msg::FindToggle), Btn::Plain), s.tip.find_done),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        container(r).padding(Padding { top: 0.0, right: 12.0, bottom: 10.0, left: 12.0 }).into()
    }

    // --- the notice bar

    fn notice<'a>(&'a self, n: &'a Note) -> Element<'a, Msg> {
        let s = self.s();
        let p = self.pal();
        let ui = self.ui;
        let (bg, ink, ic) = match n.level() {
            Level::Info => (p.tint, p.ink, &style::I_INFO),
            Level::Warn => (p.warn, p.warnink, &style::I_WARN),
            Level::Err => (p.err, p.errink, &style::I_WARN),
        };
        let (msg, act): (String, Option<String>) = match n {
            Note::Cleared => (s.n_cleared.into(), Some(s.undo.into())),
            Note::Copied => (s.n_copied.into(), None),
            Note::Saved(f) => (fill(s.n_saved, &[f]), None),
            Note::SaveFailed(e) => (fill(s.n_save_failed, &[e]), None),
            Note::Cancelled => (s.n_cancelled.into(), None),
            Note::FileDone { name, audio_s, wall_s } => (
                fill(s.n_file_done, &[&short(name, 48), &dur(*audio_s), &dur(*wall_s), &format!("{:.0}", audio_s / wall_s.max(1e-3))]),
                None,
            ),
            Note::Switched { lang, p: pr } => {
                let l = i18n::lang(lang, ui);
                let pct = format!("{:.0}", pr * 100.0);
                (fill(s.n_switched, &[&l, &pct, &l]), (self.prefs.lang == "auto").then(|| fill(s.always_use, &[&l])))
            }
            Note::Silent => (s.n_silent.into(), Some(s.choose_mic.into())),
            Note::MicMissing { wanted, using } => {
                let w = wanted.clone().unwrap_or_else(|| s.saved_mic.to_string());
                (fill(s.n_mic_missing, &[&w, using]), Some(s.choose_mic.into()))
            }
            Note::MicChanged(m) => (fill(s.n_mic_changed, &[m]), None),
            Note::MicProblem(m) => (fill(s.n_mic_problem, &[m]), Some(s.choose_mic.into())),
            Note::MicFailed(m) => (fill(s.n_mic_failed, &[m]), Some(s.choose_mic.into())),
            Note::Replaced(k) => (fill(s.n_replaced, &[&k.to_string()]), Some(s.undo.into())),
            Note::Learned(w) => (fill(s.n_learned, &[w]), None),
            Note::AllChecked => (s.all_checked.into(), None),
            Note::Warning(w) | Note::Error(w) => (w.clone(), None),
        };
        let act_msg = if matches!(n, Note::Replaced(_)) { Msg::Undo } else { Msg::NoteAction };
        let mut r = row![style::icon(ic, 20.0, ink), t(msg, 16.0, MEDIUM).color(ink).width(FILL)].spacing(12).align_y(Alignment::Center);
        if let Some(a) = act {
            let f = style::font_for(&a, SEMI);
            r = r.push(
                button(rich_text([Span::<'_, Msg>::new(a).underline(true).font(f).color(ink)]).size(16))
                    .padding([12, 12])
                    .style(style::btn(Btn::Plain))
                    .on_press(act_msg),
            );
        }
        r = r.push(tip(
            button(style::icon(&style::I_CLOSE, 20.0, ink)).padding(12).style(style::btn(Btn::Plain)).on_press(Msg::NoteClose),
            s.tip.note_close,
        ));
        container(container(r).padding(Padding { top: 4.0, right: 6.0, bottom: 4.0, left: 14.0 }).style(style::filled(bg, ink, 6.0)))
            .padding(Padding { top: 0.0, right: 12.0, bottom: 8.0, left: 12.0 })
            .into()
    }

    // --- the paper

    fn paper(&self) -> Element<'_, Msg> {
        let inner: Element<'_, Msg> = if let Some(searched) = &self.missing {
            scrollable(self.models_missing(searched)).style(style::scroll).height(FILL).into()
        } else if self.doc.is_empty() && self.editing.is_none() && self.partial.trim().is_empty() && self.busy != Busy::Recording {
            self.start_screen()
        } else {
            self.text_view()
        };
        container(inner).width(FILL).height(FILL).style(style::paper).into()
    }

    fn start_screen(&self) -> Element<'_, Msg> {
        let s = self.s();
        let p = self.pal();
        let codes: Vec<String> = if self.langs.is_empty() { ["ta", "te", "kn", "ml"].map(String::from).to_vec() } else { self.langs.clone() };
        let mut langs = row![].spacing(36).align_y(Alignment::End);
        for c in codes {
            let on = self.prefs.lang == c;
            let col = if on { p.brand } else { p.ink };
            let own = i18n::lang_own(&c);
            let mut en = i18n::lang(&c, self.ui);
            if en == own {
                en = i18n::lang(&c, i18n::Ui::En);
            }
            let b = column![
                t(own, 52.0, MEDIUM).color(col).line_height(LineHeight::Relative(1.55)),
                t(en, 16.0, REGULAR).color(p.mute),
                space().height(6),
                container(space()).height(4).width(FILL).style(style::filled(if on { p.brand } else { Color::TRANSPARENT }, p.ink, 0.0)),
            ]
            .width(Length::Shrink);
            let hint = fill(s.tip.pick_lang, &[&i18n::lang(&c, self.ui)]);
            langs = langs.push(tip_owned(button(b).padding([8, 0]).style(style::bare_btn).on_press(Msg::PickLang(c.clone())), hint, tooltip::Position::Bottom));
        }
        let c = column![
            column![
                t(s.hello, 40.0, SEMI).line_height(LineHeight::Relative(1.15)),
                container(t(s.hello_sub, 19.0, REGULAR).color(p.mute)).max_width(620),
            ]
            .spacing(10),
            langs,
            column![
                t(s.lang_hint, 17.0, REGULAR).color(p.mute),
                tip(button(t(s.type_here, 17.0, REGULAR).color(p.brand)).padding(0).style(style::bare_btn).on_press(Msg::EditEnd), s.tip.type_here),
            ]
            .spacing(6),
        ]
        .spacing(36);
        container(c)
            .padding(Padding { top: 48.0, right: 56.0, bottom: 40.0, left: 88.0 })
            .height(FILL)
            .align_y(Alignment::Center)
            .into()
    }

    fn text_view(&self) -> Element<'_, Msg> {
        let s = self.s();
        let p = self.pal();
        let fs = self.prefs.font_size;
        let live = if self.busy == Busy::Recording { self.doc.live_para() } else { None };
        let sel = self.review.as_ref().map(|r| r.at);
        let heard_now = self.playing_word();
        let playing_para = self.playing_para();
        let mut col = column![].spacing(22);
        for (pi, para) in self.doc.paras.iter().enumerate() {
            let is_live = live == Some(pi);
            if para.words.is_empty() && !is_live && self.editing.as_ref().is_none_or(|e| e.0 != pi) {
                continue;
            }
            let time = para.time.map(stamp).unwrap_or_default();
            // the time (files) and, when its audio is kept, a button that plays the paragraph
            let gutter: Element<'_, Msg> = if self.para_clip(pi).is_some() {
                let on = playing_para == Some(pi);
                let ink = if on { p.brand } else { p.mute };
                let mut r = row![style::icon(if on { &style::I_PLAYSTOP } else { &style::I_PLAY }, 16.0, ink)].spacing(4).align_y(Alignment::Center);
                if !time.is_empty() {
                    r = r.push(t(time, 15.0, REGULAR).color(ink));
                }
                let b = button(r).padding([3, 6]).style(style::btn(if on { Btn::On } else { Btn::Plain })).on_press(Msg::PlayPara(pi));
                container(tip(b, if on { s.tip.stop_play } else { s.tip.play_para }))
                    .width(96)
                    .padding(Padding { top: ((fs * 1.75 - 26.0) / 2.0).max(0.0), right: 12.0, bottom: 0.0, left: 0.0 })
                    .align_x(Alignment::End)
                    .into()
            } else {
                container(t(time, 15.0, REGULAR).color(p.mute))
                    .width(96)
                    .padding(Padding { top: (fs * 1.75 - 15.0 * 1.3) / 2.0, right: 18.0, bottom: 0.0, left: 0.0 })
                    .align_x(Alignment::End)
                    .into()
            };
            let body: Element<'_, Msg> = match &self.editing {
                Some((i, content)) if *i == pi => {
                    let txt = content.text();
                    let mut hint = row![t(s.edit_hint, 14.0, REGULAR).color(p.mute).width(FILL)].spacing(8).align_y(Alignment::Center);
                    if self.para_clip(pi).is_some() {
                        let on = playing_para == Some(pi);
                        let (ic, label, tp) = if on { (&style::I_PLAYSTOP, s.stop_play, s.tip.stop_play) } else { (&style::I_PLAY, s.play, s.tip.play_edit) };
                        let b = button(row![style::icon(ic, 16.0, p.ink), t(label, 14.0, MEDIUM)].spacing(6).align_y(Alignment::Center))
                            .padding([5, 10])
                            .style(style::btn(Btn::Outline))
                            .on_press(Msg::PlayPara(pi));
                        hint = hint.push(tip(b, tp));
                    }
                    column![
                        text_editor(content)
                            .id(crate::app::EDITOR_ID)
                            .on_action(Msg::EditAction)
                            .size(fs)
                            .line_height(LineHeight::Relative(1.75))
                            .font(self.text_font_for(&txt, REGULAR))
                            .padding([4, 10])
                            .style(style::para_edit)
                            .key_binding(move |k| {
                                use iced::keyboard::{Key, key::Named};
                                if k.key == Key::Named(Named::Escape) {
                                    Some(text_editor::Binding::Custom(Msg::EditDone))
                                } else if k.modifiers.command() && k.key == Key::Named(Named::Space) {
                                    Some(text_editor::Binding::Custom(Msg::PlayPara(pi)))
                                } else {
                                    text_editor::Binding::from_key_press(k)
                                }
                            }),
                        hint,
                    ]
                    .spacing(6)
                    .into()
                }
                _ => {
                    let font = self.text_font_for(&para.text(), REGULAR);
                    let mut spans: Vec<Span<'_, Msg>> = Vec::new();
                    let mut plain = String::new();
                    let mut prev_break = true;
                    for (wi, w) in para.words.iter().enumerate() {
                        if w.is_break() {
                            plain.push('\n');
                            prev_break = true;
                            continue;
                        }
                        let sep = if prev_break || w.join { "" } else { " " };
                        prev_break = false;
                        let now = heard_now == Some((pi, wi));
                        if w.conf < doc::UNSURE {
                            plain.push_str(sep);
                            let (pre, core, post) = doc::split_punct(&w.text);
                            plain.push_str(pre);
                            if !plain.is_empty() {
                                spans.push(span(std::mem::take(&mut plain)).font(font));
                            }
                            let on = sel == Some((pi, wi));
                            let mut sp = span(core.to_string())
                                .font(font)
                                .color(p.ink)
                                .background(p.mark)
                                .underline(true)
                                .padding([0, 3]);
                            if !is_live {
                                sp = sp.link(Msg::PickWord((pi, wi)));
                            }
                            if on || now {
                                sp = sp.border(Border { width: 2.0, color: if now { p.brand } else { p.markline }, radius: 3.0.into() });
                            } else {
                                sp = sp.border(Border { width: 0.0, color: Color::TRANSPARENT, radius: iced::border::Radius::new(3.0).bottom(0.0) });
                            }
                            spans.push(sp);
                            plain.push_str(post);
                        } else if now {
                            // the word being heard
                            plain.push_str(sep);
                            spans.push(span(std::mem::take(&mut plain)).font(font));
                            spans.push(
                                span(w.text.clone())
                                    .font(font)
                                    .background(p.tint)
                                    .border(Border { width: 0.0, color: Color::TRANSPARENT, radius: 3.0.into() }),
                            );
                        } else {
                            plain.push_str(sep);
                            plain.push_str(&w.text);
                        }
                    }
                    if !plain.is_empty() {
                        spans.push(span(plain).font(font));
                    }
                    if is_live {
                        let part = self.partial.trim();
                        if !part.is_empty() {
                            let sep = if para.words.is_empty() { "" } else { " " };
                            spans.push(span(format!("{sep}{part}")).font(self.text_font_for(part, REGULAR)).color(p.live));
                        }
                        spans.push(span("  ").font(font));
                        spans.push(span("\u{2009}").background(p.brand).font(font));
                    }
                    let rt = rich_text(spans)
                        .size(fs)
                        .line_height(LineHeight::Relative(1.75))
                        .color(p.ink)
                        .on_link_click(std::convert::identity)
                        .width(FILL);
                    let m = mouse_area(container(rt).max_width(fs * 40.0)).interaction(mouse::Interaction::Text);
                    if is_live { m.into() } else { m.on_press(Msg::EditPara(pi)).into() }
                }
            };
            col = col.push(row![gutter, container(body).width(FILL)]);
        }
        // a click below the text: type at the end
        let below: Element<'_, Msg> = if self.busy == Busy::Recording {
            space().height(120).into()
        } else {
            mouse_area(container(space()).width(FILL).height(160)).on_press(Msg::EditEnd).interaction(mouse::Interaction::Text).into()
        };
        let content = column![col, below].padding(Padding { top: 36.0, right: 48.0, bottom: 0.0, left: 0.0 });
        let mut sc = scrollable(content).style(style::scroll).height(FILL).width(FILL);
        if matches!(self.busy, Busy::Recording | Busy::File) {
            sc = sc.anchor_bottom();
        }
        sc.into()
    }

    fn models_missing<'a>(&'a self, searched: &'a [std::path::PathBuf]) -> Element<'a, Msg> {
        let s = self.s();
        let p = self.pal();
        let item = |name: &'static str, what: &'static str| -> Element<'a, Msg> {
            row![
                t("•", 18.0, REGULAR),
                rich_text([
                    Span::<'_, ()>::new(name).font(style::font_for(name, SEMI)),
                    Span::<'_, ()>::new(format!(" {what}")).font(style::font_for(what, REGULAR)),
                ])
                .size(18)
            ]
            .spacing(10)
            .into()
        };
        let places = searched.iter().map(|d| t(d.display().to_string(), 15.0, REGULAR).color(p.mute).into()).collect::<Vec<Element<'a, Msg>>>();
        let c = column![
            container(
                row![style::icon(&style::I_WARN, 28.0, p.errink), t(s.m_title, 28.0, SEMI).color(p.errink)]
                    .spacing(14)
                    .align_y(Alignment::Center)
            )
            .padding([14, 18])
            .style(style::filled(p.err, p.errink, 6.0)),
            t(s.m_body, 18.0, REGULAR),
            column![
                item("ta-te-kn-ml", s.m1),
                item("tinylid", s.m2),
                item("tinypar", s.m3),
                item("Silero VAD", s.m4)
            ]
            .spacing(6),
            column![t(s.m_look, 16.0, SEMI), column(places).spacing(2)].spacing(4),
            row![
                tip(primary(s.m_pick, Some(Msg::ChooseModels)), s.tip.m_pick),
                tip(tool(&p, None, Some(s.m_again), Some(Msg::CheckModels), Btn::Outline), s.tip.m_again)
            ]
            .spacing(10),
        ]
        .spacing(20)
        .max_width(720);
        container(c).padding(Padding { top: 56.0, right: 56.0, bottom: 40.0, left: 88.0 }).into()
    }

    // --- words to check

    fn review_panel(&self) -> Element<'_, Msg> {
        let s = self.s();
        let p = self.pal();
        let Some(r) = &self.review else { return space().into() };
        let un = self.doc.unsure();
        let w = self.doc.word(r.at);
        let heard = w.map(|w| doc::bare(&w.text).to_string()).unwrap_or_default();
        let same = self.doc.same_unsure(r.at).len();
        let can_play = w.is_some_and(|w| self.can_play(w.src));
        let tp = s.tip;
        let editable = !(self.busy == Busy::Recording && self.doc.live_para() == Some(r.at.0));

        let mut heard_row = row![
            rich_text([
                Span::<'_, ()>::new(format!("{} ", s.heard)).color(p.mute).font(style::font_for(s.heard, REGULAR)),
                Span::<'_, ()>::new(heard.clone()).font(self.text_font_for(&heard, SEMI)),
            ])
            .size(16)
            .width(FILL)
        ]
        .align_y(Alignment::Center)
        .spacing(8);
        if can_play {
            let word_playing = self.playing.is_some() && matches!(self.play_what, Some(crate::app::PlayWhat::Word(_)));
            let (ic, label, hint) =
                if word_playing { (&style::I_PLAYSTOP, s.stop_play, tp.stop_play) } else { (&style::I_PLAY, s.play, tp.play_word) };
            heard_row = heard_row.push(tip(tool(&p, Some(ic), Some(label), Some(Msg::Play), Btn::Outline), hint));
        }
        let fix_label = if same > 1 { fill(s.correct_n, &[&same.to_string()]) } else { s.correct_1.to_string() };
        let mut buttons = row![].spacing(8);
        if same > 1 {
            buttons = buttons.push(tip(wide(&p, s.only, editable.then_some(Msg::FixOne)), tp.only));
        }
        buttons = buttons.push(tip(wide(&p, s.keep, editable.then_some(Msg::KeepWord)), tp.keep));

        let mut list = column![];
        for &at in &un {
            let Some(x) = self.doc.word(at) else { continue };
            let time = self.doc.paras[at.0].time.map(|_| stamp(x.t)).unwrap_or_default();
            let word = doc::bare(&x.text).to_string();
            let on = at == r.at;
            let f = self.text_font_for(&word, REGULAR);
            list = list.push(tip(
                button(row![text(word).size(18).font(f).width(FILL), t(time, 15.0, REGULAR).color(p.mute)].align_y(Alignment::Center))
                    .width(FILL)
                    .padding([10, 12])
                    .style(style::btn(if on { Btn::On } else { Btn::Plain }))
                    .on_press(Msg::PickWord(at)),
                tp.word_item,
            ));
        }

        let c = column![
            row![t(s.check, 20.0, SEMI).width(FILL), tip(icon_btn(&p, &style::I_CLOSE, Msg::ReviewToggle), tp.panel_close)].align_y(Alignment::Center),
            heard_row,
            column![
                t(s.correct, 16.0, MEDIUM),
                tip(
                    text_input("", &r.draft)
                        .id("draft")
                        .on_input(Msg::Draft)
                        .on_submit(Msg::FixAll)
                        .size(22)
                        .padding([10, 12])
                        .font(self.text_font_for(&r.draft, REGULAR))
                        .style(style::field),
                    tp.draft
                ),
            ]
            .spacing(6),
            tip(
                checkbox(r.learn).label(s.learn).on_toggle(Msg::Learn).size(20).text_size(16).style(style::check).font(style::font_for(s.learn, REGULAR)),
                tp.learn
            ),
            tip_owned(
                button(container(t(fix_label, 16.0, SEMI)).center_x(FILL))
                    .width(FILL)
                    .height(44)
                    .padding([10, 18])
                    .style(style::btn(Btn::Primary))
                    .on_press_maybe(editable.then_some(Msg::FixAll)),
                if same > 1 { fill(tp.fix_n, &[&same.to_string()]) } else { tp.fix.to_string() },
                tooltip::Position::Bottom
            ),
            buttons,
            container(space()).height(1).width(FILL).style(style::hline),
            scrollable(list).style(style::scroll).height(FILL),
        ]
        .spacing(10);
        container(c)
            .width(340)
            .height(FILL)
            .padding(Padding { top: 10.0, right: 18.0, bottom: 12.0, left: 18.0 })
            .style(style::paper)
            .into()
    }

    // --- dock

    fn dock(&self) -> Element<'_, Msg> {
        let s = self.s();
        let p = self.pal();
        let listening = self.busy == Busy::Recording;
        let ink = if listening { style::WHITE } else { p.ink };
        let content: Element<'_, Msg> = if let (Busy::File, Some(f)) = (self.busy, &self.file) {
            let elapsed = self.now.saturating_duration_since(f.t0).as_secs_f32();
            let frac = (f.pos / f.audio_s.max(0.01)).clamp(0.0, 1.0);
            let times = if frac > 0.03 && elapsed > 1.0 {
                let left = elapsed / frac * (1.0 - frac);
                fill(s.file_times_left, &[&dur(f.pos), &dur(f.audio_s), &dur(left)])
            } else {
                fill(s.file_times, &[&dur(f.pos), &dur(f.audio_s)])
            };
            let times = if self.ui == i18n::Ui::Ta {
                if frac > 0.03 && elapsed > 1.0 {
                    fill(s.file_times_left, &[&dur(f.audio_s), &dur(f.pos), &dur(elapsed / frac * (1.0 - frac))])
                } else {
                    fill(s.file_times, &[&dur(f.audio_s), &dur(f.pos)])
                }
            } else {
                times
            };
            row![
                column![
                    row![t(short(&f.name, 70), 18.0, SEMI).width(FILL), t(times, 16.0, REGULAR)].spacing(16),
                    progress_bar(0.0..=1.0, frac).girth(12).style(style::bar),
                ]
                .spacing(10)
                .width(FILL),
                tip_at(
                    button(row![t(s.cancel, 16.0, MEDIUM), t("Esc", 15.0, REGULAR).color(p.mute)].spacing(8).align_y(Alignment::Center))
                        .height(56)
                        .padding([16, 20])
                        .style(style::btn(Btn::Outline))
                        .on_press(Msg::Cancel),
                    s.tip.cancel,
                    tooltip::Position::Top
                ),
            ]
            .spacing(20)
            .align_y(Alignment::Center)
            .into()
        } else {
            let rec_ink = if listening { style::REC_INK } else { p.on };
            let label = if listening { s.stop } else { s.start };
            let rec = button(
                row![
                    style::icon(if listening { &style::I_STOP } else { &style::I_MIC }, 26.0, rec_ink),
                    t(label, 20.0, SEMI).color(rec_ink).width(FILL),
                    t("F2", 15.0, MEDIUM).color(rec_ink),
                ]
                .spacing(14)
                .align_y(Alignment::Center),
            )
            .width(228)
            .height(64)
            .padding(Padding { top: 18.0, right: 22.0, bottom: 18.0, left: 20.0 })
            .style(style::rec_btn(listening))
            .on_press_maybe(self.can_start().then_some(Msg::Toggle));

            // level bars: the newest on the right
            let mut bars = row![].spacing(4).align_y(Alignment::Center).height(56);
            let pad = BARS.saturating_sub(self.levels.len());
            for k in 0..BARS {
                let h = if listening && k >= pad {
                    let l = self.levels[k - pad];
                    let db = 20.0 * l.max(1e-5).log10();
                    4.0 + ((db + 50.0) / 50.0).clamp(0.0, 1.0).powi(2) * 46.0
                } else {
                    4.0
                };
                let c = if listening { ink } else { ink.scale_alpha(0.3) };
                bars = bars.push(container(space()).width(5).height(h).style(style::filled(c, c, 3.0)));
            }
            let rec = tip_at(rec, if listening { s.tip.stop } else { s.tip.start }, tooltip::Position::Top);
            let mut r = row![rec, container(bars).width(FILL).clip(true)].spacing(20).align_y(Alignment::Center);
            if listening {
                r = r.push(container(t(clock(self.rec_secs()), 20.0, SEMI).color(ink)).width(70));
            }
            let kind = if listening { Btn::DockLive } else { Btn::Dock };
            // the menu opens over the tooltip's place: none while it is open
            let mic = dock_btn(s.mic, self.mic_label(), ink, kind, self.menu == Some(Menu::Mic), Msg::MenuToggle(Menu::Mic));
            let lang = dock_btn(s.language, self.lang_label(), ink, kind, self.menu == Some(Menu::Lang), Msg::MenuToggle(Menu::Lang));
            if self.menu.is_none() {
                r = r.push(tip_at(mic, s.tip.mic, tooltip::Position::Top));
                r = r.push(tip_at(lang, s.tip.lang, tooltip::Position::Top));
            } else {
                r = r.push(mic);
                r = r.push(lang);
            }
            r.into()
        };
        column![
            container(space()).height(1).width(FILL).style(style::hline),
            container(content).padding([14, 16]).width(FILL).style(style::dock(listening)),
        ]
        .into()
    }

    fn menu_overlay(&self, m: Menu) -> Element<'_, Msg> {
        let s = self.s();
        let p = self.pal();
        let mut items = column![];
        let (width, right, hint) = match m {
            Menu::Mic => {
                for mi in &self.mics {
                    let on = mi.id == self.prefs.cfg.mic;
                    let label = match &mi.id {
                        None if mi.name.is_empty() => s.system_mic.to_string(),
                        None => fill(s.default_mic, &[&mi.name]),
                        Some(_) => mi.name.clone(),
                    };
                    items = items.push(menu_item(&p, label, on, Msg::Mic(mi.clone())));
                }
                if self.mics.len() <= 1 && self.default_mic.is_none() {
                    items = items.push(container(t(s.no_mics, 16.0, REGULAR).color(p.mute)).padding([12, 12]));
                }
                (360.0, 12.0 + 16.0 + 218.0 + 20.0, s.mic_hint)
            }
            Menu::Lang => {
                if self.lid && self.langs.len() > 1 {
                    items = items.push(menu_item(&p, s.auto_detect.to_string(), self.prefs.lang == "auto", Msg::Lang("auto".into())));
                }
                for c in &self.langs {
                    items = items.push(menu_item(&p, i18n::lang_both(c, self.ui), self.prefs.lang == *c, Msg::Lang(c.clone())));
                }
                (320.0, 12.0 + 16.0, s.auto_hint)
            }
        };
        let menu = container(
            column![
                items,
                container(space()).height(1).width(FILL).style(style::hline),
                container(t(hint, 15.0, REGULAR).color(p.mute)).padding(Padding { top: 8.0, right: 12.0, bottom: 6.0, left: 12.0 }),
            ]
            .spacing(6),
        )
        .width(width)
        .padding(8)
        .style(style::menu);
        container(opaque(menu))
            .width(FILL)
            .height(FILL)
            .align_x(Alignment::End)
            .align_y(Alignment::End)
            .padding(Padding { top: 0.0, right, bottom: 35.0 + 14.0 + 4.0 + 56.0 + 12.0, left: 0.0 })
            .into()
    }

    fn close_dialog(&self) -> Element<'_, Msg> {
        let s = self.s();
        let p = self.pal();
        let card = container(
            column![
                t(s.d_t, 24.0, SEMI),
                t(s.d_b, 17.0, REGULAR),
                space().height(14),
                row![
                    primary(s.d_s, Some(Msg::DialogSave)),
                    tool(&p, None, Some(s.d_d), Some(Msg::DialogDrop), Btn::Outline),
                    space().width(FILL),
                    tool(&p, None, Some(s.d_k), Some(Msg::DialogKeep), Btn::Plain),
                ]
                .spacing(8),
            ]
            .spacing(10),
        )
        .width(540)
        .padding(28)
        .style(style::paper_all);
        container(opaque(card)).width(FILL).height(FILL).center(FILL).style(style::scrim).into()
    }

    // --- status line

    fn status_line(&self) -> Element<'_, Msg> {
        let s = self.s();
        let p = self.pal();
        let ui = self.ui;
        let (msg, ink) = match &self.st {
            St::Starting => (s.starting.to_string(), p.ink),
            St::Loading => (s.loading.to_string(), p.ink),
            St::Ready => (s.ready.to_string(), p.ink),
            St::OpeningMic => (s.opening_mic.to_string(), p.ink),
            St::Listening => match (&self.rec_lang, self.rec_sure) {
                (Some(l), true) => (fill(s.listening_in, &[&i18n::lang(l, ui)]), p.ink),
                _ => (s.listening_detect.to_string(), p.ink),
            },
            St::Finishing => (s.finishing.to_string(), p.ink),
            St::Reading(n) => (fill(s.reading, &[&short(n, 48)]), p.ink),
            St::Detecting => (s.detecting_file.to_string(), p.ink),
            St::Transcribing(n) => (fill(s.transcribing, &[&short(n, 48)]), p.ink),
            St::Done => (s.done_st.to_string(), p.ink),
            St::DoneRec(a) => (fill(s.done_rec, &[&dur(*a)]), p.ink),
            St::Cancelled => (s.cancelled_st.to_string(), p.ink),
            St::NoModels => (s.no_models_st.to_string(), p.errink),
            St::CouldNotStart => (s.could_not_start.to_string(), p.errink),
        };
        container(row![t(msg, 15.0, MEDIUM).color(ink).width(FILL), t(s.offline, 15.0, REGULAR).color(p.mute)].spacing(16))
            .padding(Padding { top: 7.0, right: 28.0, bottom: 8.0, left: 28.0 })
            .into()
    }
}

// --- small builders

/// With a tooltip below it: what the control does, shown when the pointer rests on it.
pub fn tip<'a>(e: impl Into<Element<'a, Msg>>, label: &'a str) -> Element<'a, Msg> {
    tip_at(e, label, tooltip::Position::Bottom)
}

pub fn tip_at<'a>(e: impl Into<Element<'a, Msg>>, label: &'a str, pos: tooltip::Position) -> Element<'a, Msg> {
    tip_owned(e, label.to_string(), pos)
}

pub fn tip_owned<'a>(e: impl Into<Element<'a, Msg>>, label: String, pos: tooltip::Position) -> Element<'a, Msg> {
    let bubble = container(t(label, 14.0, REGULAR)).padding([4, 8]).max_width(360).style(style::menu);
    tooltip(e, bubble, pos).gap(4).delay(std::time::Duration::from_millis(450)).snap_within_viewport(true).into()
}

/// A toolbar-style button: icon and/or label, 44 px high.
pub fn tool<'a>(p: &Pal, ic: Option<&LazyLock<svg::Handle>>, label: Option<&'a str>, on: Option<Msg>, kind: Btn) -> Element<'a, Msg> {
    let ink = if on.is_some() { p.ink } else { style::dim(p.ink, p.bg) };
    let mut r = row![].spacing(8).align_y(Alignment::Center);
    if let Some(i) = ic {
        r = r.push(style::icon(i, 20.0, ink));
    }
    if let Some(l) = label {
        r = r.push(t(l, 16.0, MEDIUM));
    }
    button(container(r).height(FILL).align_y(Alignment::Center))
        .height(44)
        .padding([0, 12])
        .style(style::btn(kind))
        .on_press_maybe(on)
        .into()
}

fn text_btn<'a>(_p: &Pal, label: &'a str, size: f32, on: Option<Msg>) -> Element<'a, Msg> {
    button(container(t(label, size, MEDIUM)).height(FILL).align_y(Alignment::Center))
        .height(44)
        .padding([0, 12])
        .style(style::btn(Btn::Plain))
        .on_press_maybe(on)
        .into()
}

pub fn primary<'a>(label: &'a str, on: Option<Msg>) -> Element<'a, Msg> {
    button(container(t(label, 16.0, SEMI)).height(FILL).align_y(Alignment::Center))
        .height(44)
        .padding([0, 18])
        .style(style::btn(Btn::Primary))
        .on_press_maybe(on)
        .into()
}

fn wide<'a>(_p: &Pal, label: &'a str, on: Option<Msg>) -> Element<'a, Msg> {
    button(container(t(label, 16.0, MEDIUM)).center(FILL))
        .width(FILL)
        .height(44)
        .padding([0, 8])
        .style(style::btn(Btn::Outline))
        .on_press_maybe(on)
        .into()
}

pub fn icon_btn<'a>(p: &Pal, ic: &LazyLock<svg::Handle>, on: Msg) -> Element<'a, Msg> {
    button(style::icon(ic, 20.0, p.ink)).padding(12).style(style::btn(Btn::Plain)).on_press(on).into()
}

fn dock_btn<'a>(label: &'a str, value: String, ink: Color, kind: Btn, open: bool, on: Msg) -> Element<'a, Msg> {
    let c = row![
        column![
            t(label, 14.0, REGULAR).color(ink).wrapping(Wrapping::None),
            t(short(&value, 21), 16.0, SEMI).color(ink).wrapping(Wrapping::None)
        ]
        .spacing(0)
        .width(FILL),
        style::icon(&style::I_UP, 20.0, ink),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let _ = open;
    button(container(c).height(FILL).align_y(Alignment::Center)).width(218).height(56).padding([0, 12]).style(style::btn(kind)).on_press(on).into()
}

fn menu_item<'a>(p: &Pal, label: String, on: bool, msg: Msg) -> Element<'a, Msg> {
    let tick: Element<'a, Msg> = if on { style::icon(&style::I_TICK, 20.0, p.ink) } else { space().width(20).into() };
    button(container(row![tick, t(label, 17.0, if on { MEDIUM } else { REGULAR })].spacing(12).align_y(Alignment::Center)).height(FILL).align_y(Alignment::Center))
        .width(FILL)
        .height(48)
        .padding([0, 12])
        .style(style::btn(if on { Btn::On } else { Btn::Plain }))
        .on_press(msg)
        .into()
}
