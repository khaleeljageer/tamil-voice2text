//! The Settings, Guide and About pages (full pages over the text, as in the design).

use iced::widget::text::{LineHeight, Span};
use iced::widget::{button, checkbox, column, container, pick_list, rich_text, row, scrollable, slider, space, text_editor};
use iced::{Alignment, Element, Length, Padding};

use crate::app::{App, Busy, Msg, Page};
use crate::i18n::{self, Ui, fill};
use crate::style::{self, Btn, MEDIUM, REGULAR, SEMI, t};
use crate::fonts;
use crate::view::{tip, tool};

const FILL: Length = Length::Fill;

/// A model in the list: its file name and the languages it knows.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelChoice {
    name: String,
    label: String,
}

impl std::fmt::Display for ModelChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// A text font in the list: an installed family (None: the bundled Anek) and what it can write.
#[derive(Clone, Debug, PartialEq)]
pub struct FontChoice {
    family: Option<&'static str>,
    label: String,
}

impl std::fmt::Display for FontChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

impl App {
    /// Anek, then the installed fonts with the scripts each has; the chosen one stays listed if it was uninstalled.
    fn font_choices(&self) -> (Vec<FontChoice>, FontChoice) {
        let s = self.s();
        let mut v = vec![FontChoice { family: None, label: s.font_builtin.to_string() }];
        for f in &self.fonts {
            let names: Vec<String> =
                fonts::SCRIPTS.iter().zip(f.scripts).filter(|(_, has)| *has).map(|(c, _)| i18n::lang(c, self.ui)).collect();
            v.push(FontChoice { family: Some(f.family), label: format!("{} ({})", f.family, names.join(", ")) });
        }
        let sel = match self.text_font {
            None => v[0].clone(),
            Some(n) => match v.iter().find(|c| c.family == Some(n)) {
                Some(c) => c.clone(),
                None => {
                    let c = FontChoice { family: Some(n), label: n.to_string() };
                    v.push(c.clone());
                    c
                }
            },
        };
        (v, sel)
    }

    fn page_head<'a>(&'a self, title: &'a str, right: Option<&'a str>) -> Element<'a, Msg> {
        let p = self.pal();
        let s = self.s();
        let mut r = row![
            tip(tool(&p, Some(&style::I_BACK), Some(s.back), Some(Msg::Page(Page::Text)), Btn::Outline), s.tip.back),
            t(title, 30.0, SEMI).line_height(LineHeight::Relative(1.2)),
            space().width(FILL),
        ]
        .spacing(14)
        .align_y(Alignment::Center);
        if let Some(x) = right {
            r = r.push(t(x, 16.0, REGULAR).color(p.mute));
        }
        r.into()
    }

    fn page_frame<'a>(&'a self, content: Element<'a, Msg>) -> Element<'a, Msg> {
        container(
            container(scrollable(container(content).padding(Padding { top: 24.0, right: 40.0, bottom: 32.0, left: 40.0 })).style(style::scroll))
                .width(FILL)
                .height(FILL)
                .style(style::paper),
        )
        .padding(Padding { top: 4.0, right: 12.0, bottom: 0.0, left: 12.0 })
        .height(FILL)
        .into()
    }

    pub fn settings_page(&self) -> Element<'_, Msg> {
        let s = self.s();
        let p = self.pal();
        let c = &self.prefs.cfg;
        let idle = self.busy == Busy::Idle;
        let seg = |label: &'static str, on: bool, msg: Msg| -> Element<'_, Msg> {
            button(container(t(label, 16.0, MEDIUM)).height(FILL).align_y(Alignment::Center))
                .height(44)
                .padding([0, 12])
                .style(style::btn(if on { Btn::On } else { Btn::Outline }))
                .on_press(msg)
                .into()
        };
        let line = |label: &'static str, hint: &'static str, right: Element<'static, Msg>| -> Element<'static, Msg> {
            // on the label: a tooltip over the control would show beside its open list
            row![container(tip(t(label, 16.0, REGULAR), hint)).width(FILL), right].spacing(16).align_y(Alignment::Center).into()
        };
        let tp = s.tip;
        let fs = self.prefs.font_size;
        let (font_list, font_sel) = self.font_choices();
        // a few words of each script in the chosen font
        let sample = ["தமிழ்", "తెలుగు", "ಕನ್ನಡ", "മലയാളം", "Aa 123"]
            .map(|w| Span::<'_, ()>::new(format!("{w}   ")).font(self.text_font_for(w, REGULAR)));
        let font_col = column![
            line(
                s.font_l,
                tp.font,
                pick_list(font_list, Some(font_sel), |c: FontChoice| Msg::TextFont(c.family))
                    .width(300)
                    .padding([10, 12])
                    .text_size(16)
                    .style(style::pick)
                    .menu_style(style::pick_menu)
                    .into()
            ),
            container(rich_text(sample).size(24).line_height(LineHeight::Relative(1.6)))
                .padding([6, 14])
                .width(FILL)
                .style(style::filled(p.bg, p.ink, 6.0)),
            t(s.font_h, 14.0, REGULAR).color(p.mute),
        ]
        .spacing(8);

        let look = column![
            t(s.s_look, 20.0, SEMI),
            line(s.ui_lang, tp.ui_lang, row![seg("English", self.ui == Ui::En, Msg::UiLang(Ui::En)), seg("தமிழ்", self.ui == Ui::Ta, Msg::UiLang(Ui::Ta))].spacing(4).into()),
            line(s.theme, tp.theme, row![seg(s.light, !self.prefs.dark, Msg::Dark(false)), seg(s.dark, self.prefs.dark, Msg::Dark(true))].spacing(4).into()),
            line(
                s.size,
                tp.size,
                row![
                    slider(14.0..=36.0, fs, Msg::FontSize).step(2.0).width(180).style(style::slide),
                    container(t(format!("{fs:.0} pt"), 16.0, SEMI)).width(54).align_x(Alignment::End),
                ]
                .spacing(12)
                .align_y(Alignment::Center)
                .into()
            ),
            font_col,
            line(s.paras_s, tp.paras, checkbox(c.paragraphs).on_toggle_maybe(idle.then_some(Msg::Paragraphs)).size(24).style(style::check).into()),
            column![
                tip(t(s.custom, 20.0, SEMI), tp.custom),
                t(s.custom_h, 16.0, REGULAR).color(p.mute),
                text_editor(&self.hotwords)
                    .on_action(Msg::Hotwords)
                    .size(18)
                    .line_height(LineHeight::Relative(1.6))
                    .font(self.text_font_for(&self.prefs.cfg.hotwords, REGULAR))
                    .height(160)
                    .padding([10, 12])
                    .style(style::area),
            ]
            .spacing(6),
        ]
        .spacing(20)
        .width(FILL);

        let max_threads = std::thread::available_parallelism().map_or(4, |n| n.get()).max(1) as f32;
        let models: Vec<ModelChoice> = self
            .model_names
            .iter()
            .map(|n| ModelChoice { name: n.clone(), label: model_label(n, &self.langs, &c.model, self.ui) })
            .collect();
        let sel = models.iter().find(|m| m.name == c.model).cloned();
        let mut model_col = column![
            tip(t(s.model, 16.0, REGULAR), tp.model),
            pick_list(models, sel, |m: ModelChoice| Msg::Model(m.name))
                .width(FILL)
                .padding([10, 12])
                .text_size(16)
                .style(style::pick)
                .menu_style(style::pick_menu),
            t(s.model_h, 16.0, REGULAR).color(p.mute),
        ]
        .spacing(8);
        let from = match &self.models_dir {
            Some(d) => fill(s.models_in, &[&d.display().to_string()]),
            None if self.langs.is_empty() => String::new(), // not loaded yet
            None => s.models_builtin.to_string(),
        };
        if !from.is_empty() {
            model_col = model_col.push(t(from, 14.0, REGULAR).color(p.mute));
        }

        let rec = column![
            t(s.s_rec, 20.0, SEMI),
            tip(
                column![
                    row![t(s.beam, 16.0, REGULAR).width(FILL), t(c.beam.to_string(), 16.0, SEMI)],
                    slider(1.0..=8.0, c.beam as f32, Msg::Beam).step(1.0).style(style::slide),
                    row![t(s.faster, 16.0, REGULAR).color(p.mute).width(FILL), t(s.careful, 16.0, REGULAR).color(p.mute)],
                ]
                .spacing(8),
                tp.beam
            ),
            tip(
                row![
                    column![t(s.low, 16.0, REGULAR), t(s.low_h, 16.0, REGULAR).color(p.mute)].width(FILL),
                    checkbox(c.low_cpu).on_toggle(Msg::LowCpu).size(24).style(style::check),
                ]
                .align_y(Alignment::Center),
                tp.low
            ),
            column![
                tip(
                    column![
                        row![t(s.threads, 16.0, REGULAR).width(FILL), t(c.threads.to_string(), 16.0, SEMI)],
                        slider(1.0..=max_threads, c.threads as f32, Msg::Threads).step(1.0).style(style::slide),
                    ]
                    .spacing(8),
                    tp.threads
                ),
                t(format!("{} {}", s.accel, self.cpu), 16.0, REGULAR).color(p.mute),
                t(s.gpu_note, 14.0, REGULAR).color(p.mute),
            ]
            .spacing(8),
            model_col,
            container(column![t(s.priv_t, 17.0, SEMI), t(s.priv_b, 16.0, REGULAR)].spacing(2))
                .padding([16, 18])
                .width(FILL)
                .style(style::filled(p.tint, p.ink, 6.0)),
        ]
        .spacing(20)
        .width(FILL);

        let content = column![self.page_head(s.settings, Some(s.auto_apply)), row![look, rec].spacing(64)].spacing(22);
        self.page_frame(content.into())
    }

    pub fn guide_page(&self) -> Element<'_, Msg> {
        let s = self.s();
        let p = self.pal();
        let topics = s.guide_topics;
        let k = self.guide_topic.min(topics.len() - 1);
        let mut nav = column![].spacing(4).width(240);
        for (i, (name, _)) in topics.iter().enumerate() {
            nav = nav.push(
                button(container(t(*name, 17.0, MEDIUM)).height(FILL).align_y(Alignment::Center))
                    .width(FILL)
                    .height(44)
                    .padding([0, 12])
                    .style(style::btn(if i == k { Btn::On } else { Btn::Plain }))
                    .on_press(Msg::GuideTopic(i)),
            );
        }
        let (name, items) = topics[k];
        let mut body = column![t(name, 26.0, SEMI).line_height(LineHeight::Relative(1.25))].spacing(22).max_width(700);
        for (h, para) in items.iter() {
            body = body.push(
                column![t(*h, 19.0, SEMI), t(*para, 18.0, REGULAR).line_height(LineHeight::Relative(1.55))].spacing(4),
            );
        }
        body = body.push(space().height(12));
        body = body.push(t(s.credits, 14.0, REGULAR).color(p.mute));
        let content = column![self.page_head(s.guide, None), row![nav, body].spacing(56)].spacing(26);
        self.page_frame(content.into())
    }

    pub fn about_page(&self) -> Element<'_, Msg> {
        let s = self.s();
        let p = self.pal();
        let ui = self.ui;
        let credit = move |c: &i18n::Credit| -> Element<'static, Msg> {
            let what = if ui == Ui::Ta { c.2 } else { c.1 };
            row![
                column![t(c.0, 17.0, SEMI), t(what, 15.0, REGULAR).color(p.mute)].width(FILL),
                t(c.3, 15.0, REGULAR).width(150),
                t(c.4, 15.0, REGULAR).color(p.mute).width(310),
            ]
            .spacing(16)
            .align_y(Alignment::Center)
            .into()
        };
        let list = |title: &'static str, items: &'static [i18n::Credit]| {
            column![t(title, 20.0, SEMI)].extend(items.iter().map(credit)).spacing(12)
        };
        let body = column![
            column![
                t(s.app, 26.0, SEMI).line_height(LineHeight::Relative(1.25)),
                t(fill(s.a_version, &[env!("CARGO_PKG_VERSION")]), 16.0, REGULAR).color(p.mute),
                t(s.a_what, 18.0, REGULAR).line_height(LineHeight::Relative(1.55)),
                t(s.a_license, 16.0, REGULAR),
            ]
            .spacing(6),
            container(
                column![
                    t(s.a_thanks, 20.0, SEMI),
                    t(s.a_tiny, 17.0, REGULAR).line_height(LineHeight::Relative(1.55)),
                    credit(&i18n::TINYASR),
                ]
                .spacing(10)
            )
            .padding([16, 18])
            .width(FILL)
            .style(style::filled(p.tint, p.ink, 6.0)),
            list(s.a_models, i18n::CREDIT_MODELS),
            list(s.a_libs, i18n::CREDIT_LIBS),
            t(s.a_more, 15.0, REGULAR).line_height(LineHeight::Relative(1.55)).color(p.mute),
        ]
        .spacing(28)
        .max_width(820);
        self.page_frame(column![self.page_head(s.about, None), body].spacing(26).into())
    }
}

/// "ta-te-kn-ml (Tamil, Telugu, Kannada, Malayalam)": the languages of the loaded model, or what the name says.
fn model_label(name: &str, loaded_langs: &[String], loaded: &str, ui: Ui) -> String {
    let codes: Vec<String> = if name == loaded && !loaded_langs.is_empty() {
        loaded_langs.to_vec()
    } else {
        name.split('-').filter(|c| c.len() == 2).map(String::from).collect()
    };
    let names: Vec<String> = codes.iter().map(|c| i18n::lang(c, ui)).filter(|n| n.len() > 2).collect();
    if names.is_empty() { name.to_string() } else { format!("{name} ({})", names.join(", ")) }
}
