//! Opt-in versioned SOLIDWORKS documentation context, never a VBA host connection.
use crate::operations::Language;
use eframe::egui;
use scraper::{ElementRef, Html, Selector};
use serde::Serialize;
use serde_json::{Value, json};
use std::{sync::mpsc, time::Duration};

const MAX_HTML: u64 = 2 * 1024 * 1024;
const MAX_EXCERPT: usize = 12 * 1024;
const MAX_SOURCES: usize = 4;
const MIN_YEAR: u16 = 2018;
const MAX_YEAR: u16 = 2027;

#[derive(Clone, Debug)]
struct Lookup {
    url: String,
    symbol: String,
    title: String,
}
fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.as_bytes()[0].is_ascii_alphabetic()
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
/// Only a public API symbol may enter the URL. No user question, code, key or path.
fn lookup(year: u16, input: &str) -> Result<Lookup, String> {
    if !(MIN_YEAR..=MAX_YEAR).contains(&year) {
        return Err("Unsupported documentation year".into());
    }
    let input = input.trim();
    if input.len() > 201 {
        return Err("API symbol is too long".into());
    }
    let parts: Vec<_> = input.split('.').collect();
    if parts.len() > 2 || parts.iter().any(|id| !identifier(id)) {
        return Err("Enter Interface.Member, Interface, or swEnumeration_e".into());
    }
    let (library, symbol, title) = if parts.len() == 2 && parts[0].starts_with('I') {
        (
            "sldworks",
            format!("{}~{}", parts[0], parts[1]),
            format!("{} ({})", parts[1], parts[0]),
        )
    } else if parts.len() == 1 && parts[0].starts_with("sw") && parts[0].ends_with("_e") {
        ("swconst", parts[0].to_owned(), parts[0].to_owned())
    } else if parts.len() == 1 && parts[0].starts_with('I') {
        ("sldworks", parts[0].to_owned(), parts[0].to_owned())
    } else {
        return Err("Enter Interface.Member, Interface, or swEnumeration_e".into());
    };
    let folder = if library == "swconst" {
        "swconst"
    } else {
        "sldworksapi"
    };
    let url = format!(
        "https://help.solidworks.com/{year}/English/api/{folder}/SOLIDWORKS.Interop.{library}~SOLIDWORKS.Interop.{library}.{symbol}.html"
    );
    Ok(Lookup {
        url,
        symbol: input.to_owned(),
        title,
    })
}

#[derive(Clone, Serialize, Debug)]
struct Source {
    symbol: String,
    url: String,
    provenance: &'static str,
    excerpt: String,
    truncated: bool,
}
fn visible_text(element: ElementRef<'_>, limit: usize) -> (String, bool) {
    let mut result = String::new();
    for node in element.descendants() {
        let Some(text) = node.value().as_text() else {
            continue;
        };
        if node.ancestors().any(|n| {
            n.value().as_element().is_some_and(|el| {
                matches!(
                    el.name(),
                    "script" | "style" | "noscript" | "template" | "nav" | "footer" | "header"
                ) || el.attr("hidden").is_some()
                    || el.attr("aria-hidden") == Some("true")
            })
        }) {
            continue;
        }
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        if !result.is_empty() && result.len() < limit {
            result.push('\n');
        }
        let available = limit.saturating_sub(result.len());
        if text.len() > available {
            let mut end = available;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            result.push_str(&text[..end]);
            return (result, true);
        }
        result.push_str(text);
    }
    (result, false)
}
fn contains_word(text: &str, word: &str) -> bool {
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|w| w.eq_ignore_ascii_case(word))
}
fn extract_page(q: &Lookup, html: &str) -> Result<Source, String> {
    let document = Html::parse_document(html);
    let headings = Selector::parse("h1, h2, h3, [role=heading]").expect("static selector");
    // Match the exact symbol in visible headings; a help-shell title is not an API topic.
    let matched = document.select(&headings).any(|h| {
        let (heading, _) = visible_text(h, 512);
        q.symbol
            .split('.')
            .all(|part| contains_word(&heading, part))
            && (heading.to_ascii_lowercase().contains("method")
                || heading.to_ascii_lowercase().contains("property")
                || heading.to_ascii_lowercase().contains("interface")
                || heading.to_ascii_lowercase().contains("enumeration")
                || heading.to_ascii_lowercase().contains("event"))
    });
    if !matched {
        return Err(format!(
            "API topic not found for {} (site may require JavaScript). Open the link and paste a short excerpt.",
            q.title
        ));
    }
    let mut excerpt = None;
    for selector in ["#mainBody", "#topicContent", "main", "article", "body"] {
        let sel = Selector::parse(selector).expect("static selector");
        for el in document.select(&sel).take(16) {
            let (text, truncated) = visible_text(el, MAX_EXCERPT);
            let lower = text.to_ascii_lowercase();
            if q.symbol.split('.').all(|part| contains_word(&text, part))
                && (lower.contains("syntax") || lower.contains("members"))
            {
                excerpt = Some((text, truncated));
                break;
            }
        }
        if excerpt.is_some() {
            break;
        }
    }
    let (excerpt, truncated) =
        excerpt.ok_or("No visible syntax or members found; use a manual excerpt")?;
    Ok(Source {
        symbol: q.symbol.clone(),
        url: q.url.clone(),
        provenance: "retrieved_html_unverified",
        excerpt,
        truncated,
    })
}
fn fetch(q: Lookup) -> Result<Source, String> {
    // q can only come from lookup(); no redirects, no cookies, no credentials,
    // no script execution or recursive loading of images/styles/links.
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .https_only(true)
        .max_redirects(0)
        .max_redirects_will_error(true)
        .build()
        .into();
    let mut response = agent
        .get(&q.url)
        .header("Accept", "text/html")
        .call()
        .map_err(|_| "Documentation request failed; open the link and paste an excerpt")?;
    if !response.status().is_success() {
        return Err("Documentation returned a non-success status".into());
    }
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !content_type.to_ascii_lowercase().starts_with("text/html") {
        return Err("Documentation did not return HTML".into());
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_HTML)
        .read_to_string()
        .map_err(|_| "Invalid or oversized documentation response")?;
    extract_page(&q, &body)
}
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Binding {
    #[default]
    Late,
    Early,
    Either,
}
impl Binding {
    fn name(self) -> &'static str {
        match self {
            Self::Late => "late",
            Self::Early => "early",
            Self::Either => "unspecified",
        }
    }
}
pub struct HelpPanel {
    enabled: bool,
    year: u16,
    binding: Binding,
    query: String,
    pasted: String,
    sources: Vec<Source>,
    pending: Option<mpsc::Receiver<Result<Source, String>>>,
    message: String,
}
impl Default for HelpPanel {
    fn default() -> Self {
        Self {
            enabled: false,
            year: 2025,
            binding: Binding::Late,
            query: String::new(),
            pasted: String::new(),
            sources: vec![],
            pending: None,
            message: String::new(),
        }
    }
}
impl HelpPanel {
    pub fn reset_project(&mut self) {
        // Keep the selected host preferences, but never carry excerpts or pending
        // responses from another workspace.
        self.query.clear();
        self.pasted.clear();
        self.sources.clear();
        self.pending = None;
        self.message.clear();
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn context(&self) -> Option<Value> {
        self.enabled.then(|| json!({"host":"SOLIDWORKS","year":self.year,"binding":self.binding.name(),"documentation":self.sources}))
    }
    fn add_source(&mut self, source: Source) {
        if let Some(old) = self
            .sources
            .iter_mut()
            .find(|s| s.symbol.eq_ignore_ascii_case(&source.symbol))
        {
            *old = source;
        } else if self.sources.len() < MAX_SOURCES {
            self.sources.push(source);
        } else {
            self.message = "Reference limit reached; remove a source first".into();
        }
    }
    pub fn ui(&mut self, ui: &mut egui::Ui, lang: Language, allow: bool) {
        let t = |en, ru| lang.text(en, ru);
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(result) => {
                    self.pending = None;
                    match result {
                        Ok(s) => {
                            self.message = t(
                                "Reference loaded. Review it before sending.",
                                "Справка загружена. Проверьте её перед отправкой.",
                            )
                            .into();
                            self.add_source(s);
                        }
                        Err(e) => self.message = e,
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.message = "Documentation worker disconnected".into();
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(150))
                }
            }
        }
        ui.add_enabled_ui(allow && !self.busy(),|ui|{
            ui.checkbox(&mut self.enabled,t("SOLIDWORKS API context","Контекст SOLIDWORKS API"));
            if !self.enabled { return; }
            ui.horizontal_wrapped(|ui|{
                let old=self.year;
                egui::ComboBox::from_id_salt("sw_help_year").selected_text(self.year.to_string()).show_ui(ui,|ui|{
                    for year in (MIN_YEAR..=MAX_YEAR).rev(){ui.selectable_value(&mut self.year,year,year.to_string());}
                });
                if old!=self.year {self.reset_project();}
                ui.selectable_value(&mut self.binding,Binding::Late,"Late Binding");
                ui.selectable_value(&mut self.binding,Binding::Early,"Early Binding");
                ui.selectable_value(&mut self.binding,Binding::Either,t("Unspecified","Не задано"));
            });
            ui.label(t("Choose the installed host year. Only the API symbol is sent to SOLIDWORKS Help; reference text is included in the AI preview. Changing year clears references.",
                "Выберите год установленного SOLIDWORKS. В справку отправляется только имя API; текст справки входит в предпросмотр запроса ИИ. Смена года очищает источники."));
            ui.add(egui::TextEdit::singleline(&mut self.query).char_limit(201).hint_text("ISldWorks.OpenDoc6 / swDocumentTypes_e"));
            match lookup(self.year,&self.query) {
                Ok(q)=>{
                    ui.hyperlink_to(t("Open official topic (browser)","Открыть официальную справку (браузер)"),&q.url);
                    if ui.button(t("Load topic text","Загрузить текст справки")).clicked(){
                        let (tx,rx)=mpsc::channel();
                        let q=q.clone();
                        match std::thread::Builder::new().spawn(move||{let _=tx.send(fetch(q));}){
                            Ok(_)=>{self.pending=Some(rx);self.message.clear();},
                            Err(_)=>self.message="Cannot start documentation worker".into()
                        }
                    }
                    ui.collapsing(t("Paste a short reference excerpt","Вставить выдержку из справки"),|ui|{
                        ui.add(egui::TextEdit::multiline(&mut self.pasted).char_limit(MAX_EXCERPT).desired_rows(3));
                        ui.label(t("Manual excerpts are not verified; check the topic and year.","Ручные выдержки не проверяются; сверяйте тему и год."));
                        if ui.add_enabled(!self.pasted.trim().is_empty() && self.pasted.len()<=MAX_EXCERPT,egui::Button::new(t("Attach excerpt","Добавить выдержку"))).clicked(){
                            let excerpt=std::mem::take(&mut self.pasted);
                            self.add_source(Source{symbol:q.symbol.clone(),url:q.url.clone(),provenance:"user_supplied_unverified",excerpt,truncated:false});
                        }
                        if self.pasted.len()>MAX_EXCERPT {ui.label(t("Excerpt exceeds 12 KiB","Выдержка больше 12 КиБ"));}
                    });
                },
                Err(e)=>if !self.query.trim().is_empty(){ui.label(e);}
            }
            let mut remove=None;
            for (i,s) in self.sources.iter().enumerate(){
                ui.push_id(i,|ui|{
                    ui.horizontal_wrapped(|ui|{
                        ui.label(format!("{} · {}{}",s.symbol,if s.provenance=="user_supplied_unverified"{t("manual","ручной")}else{t("retrieved","загружен")},if s.truncated{t(" · truncated"," · сокращён")}else{""}));
                        if ui.small_button(t("Remove","Удалить")).clicked(){remove=Some(i);}
                    });
                    ui.hyperlink_to(&s.url,&s.url);
                    ui.collapsing(t("Review source text","Просмотр текста источника"),|ui|{
                        let mut text=s.excerpt.clone();
                        egui::ScrollArea::vertical().max_height(200.).show(ui,|ui|{ui.add(egui::TextEdit::multiline(&mut text).interactive(false));});
                    });
                });
            }
            if let Some(i)=remove {self.sources.remove(i);}
        });
        if self.busy() {
            ui.spinner();
            ui.label(t(
                "Loading documentation (up to 30 s)",
                "Загрузка справки (до 30 с)",
            ));
        }
        if self.enabled && !self.message.is_empty() {
            ui.label(&self.message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_version_and_symbols_only() {
        assert_eq!(
            lookup(2025, "ISldWorks.OpenDoc6").unwrap().url,
            "https://help.solidworks.com/2025/English/api/sldworksapi/SOLIDWORKS.Interop.sldworks~SOLIDWORKS.Interop.sldworks.ISldWorks~OpenDoc6.html"
        );
        assert!(
            lookup(2026, "swDocumentTypes_e")
                .unwrap()
                .url
                .contains("/2026/English/api/swconst/")
        );
        assert!(lookup(2024, "IModelDoc2").is_ok());
        for v in [
            "https://evil.example",
            "ISldWorks.OpenDoc6?key=secret",
            "IModelDoc2/../foo",
            "I.Some.Method",
            "I.а",
            "I.%2f",
            "I.;foo",
            "Private source text",
        ] {
            assert!(lookup(2025, v).is_err(), "{v}");
        }
        assert!(lookup(9999, "ISldWorks").is_err());
    }
    #[test]
    fn visible_topic_excludes_active_markup_and_rejects_shells() {
        let q = lookup(2025, "ISynthetic.Example").unwrap();
        let data = r#"<html><body><main><h1>Example Method (ISynthetic)</h1><h2>Syntax</h2><pre>Function Example() As Long</pre><script>SECRET</script><div hidden>SECRET</div><nav>SECRET</nav></main></body></html>"#;
        let s = extract_page(&q, data).unwrap();
        assert!(s.excerpt.contains("Function Example() As Long"));
        assert!(!s.excerpt.contains("SECRET"));
        assert_eq!(s.provenance, "retrieved_html_unverified");
        for bad in [
            "<h1>Welcome to Web Help</h1><script>Example Method (ISynthetic) Syntax</script>",
            "<h1>Example2 Method (ISynthetic)</h1>Syntax",
            "<h1>Example Method (ISynthetic)</h1>Missing content",
        ] {
            assert!(extract_page(&q, bad).is_err());
        }
        let html = format!(
            "<main><h1>Example Method (ISynthetic)</h1><h2>Syntax</h2>{}</main>",
            "ё".repeat(MAX_EXCERPT)
        );
        let s = extract_page(&q, &html).unwrap();
        assert!(s.truncated && s.excerpt.len() <= MAX_EXCERPT);
    }
    #[test]
    fn context_is_opt_in_and_clears_across_projects() {
        let mut p = HelpPanel::default();
        assert!(p.context().is_none());
        p.enabled = true;
        let q = lookup(p.year, "ISynthetic.Example").unwrap();
        p.add_source(Source {
            symbol: q.symbol,
            url: q.url,
            provenance: "user_supplied_unverified",
            excerpt: "synthetic".into(),
            truncated: false,
        });
        assert_eq!(p.context().unwrap()["binding"], "late");
        assert_eq!(
            p.context().unwrap()["documentation"][0]["excerpt"],
            "synthetic"
        );
        p.reset_project();
        assert_eq!(
            p.context().unwrap()["documentation"]
                .as_array()
                .unwrap()
                .len(),
            0
        );
    }
}
