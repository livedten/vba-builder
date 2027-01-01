//! Bounded local developer tools. Heuristics are not a VBA compiler.
use crate::operations::Language;
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use vba_core::manifest::Workspace;

const MAX_SOURCE: usize = 2 * 1024 * 1024;
const MAX_FINDINGS: usize = 250;
const MAX_LIBRARY: usize = 256 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    name: String,
    host: String,
    year: u16,
    binding: String,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: "SOLIDWORKS VBA".into(),
            host: "SOLIDWORKS".into(),
            year: 2025,
            binding: "late".into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Instruction {
    name: String,
    text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Library {
    profiles: Vec<Profile>,
    instructions: Vec<Instruction>,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            profiles: vec![Profile::default(), Profile {
                name: "Office VBA".into(),
                host: "Office".into(),
                year: 2025,
                binding: "late".into(),
            }],
            instructions: vec![Instruction {
                name: "Safe VBA".into(),
                text: "Use Option Explicit. Preserve module names and form resources. Prefer explicit error handling. Do not claim host validation without testing.".into(),
            }, Instruction {
                name: "SOLIDWORKS late binding".into(),
                text: "Prefer Late Binding; declare constants locally where required, check document and selection types, preserve user documents, and verify API signatures for the selected host version.".into(),
            }],
        }
    }
}

impl Library {
    fn validate(&self) -> Result<(), String> {
        if self.profiles.is_empty()
            || self.profiles.len() > 32
            || self.instructions.is_empty()
            || self.instructions.len() > 32
            || self.profiles.iter().any(|p| {
                p.name.trim().is_empty()
                    || p.name.len() > 120
                    || p.host.len() > 120
                    || !(2000..=2100).contains(&p.year)
                    || !matches!(p.binding.as_str(), "late" | "early" | "unspecified")
            })
            || self
                .instructions
                .iter()
                .any(|i| i.name.trim().is_empty() || i.name.len() > 120 || i.text.len() > 8192)
        {
            return Err("Invalid developer library or size limit exceeded".into());
        }
        Ok(())
    }

    fn encode(&self) -> Result<String, String> {
        self.validate()?;
        let text = toml::to_string(self).map_err(|e| e.to_string())?;
        if text.len() > MAX_LIBRARY {
            return Err("Developer library too large".into());
        }
        Ok(text)
    }

    fn decode(text: &str) -> Result<Self, String> {
        if text.len() > MAX_LIBRARY {
            return Err("Developer library too large".into());
        }
        let library: Self = toml::from_str(text).map_err(|e| e.to_string())?;
        library.validate()?;
        Ok(library)
    }
}

/// Ignore quoted strings, escaped quotes, apostrophe comments and leading Rem.
fn tokens(line: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            break;
        }
        if c == '"' {
            while let Some(x) = chars.next() {
                if x == '"' {
                    if chars.peek() == Some(&'"') {
                        chars.next();
                    } else {
                        break;
                    }
                }
            }
        } else if c.is_alphabetic() || c == '_' {
            let mut word = String::from(c);
            while chars
                .peek()
                .is_some_and(|x| x.is_alphanumeric() || *x == '_')
            {
                word.push(chars.next().expect("peeked"));
            }
            if word.eq_ignore_ascii_case("rem") && result.is_empty() {
                break;
            }
            result.push(word.to_lowercase());
        } else if !c.is_whitespace() {
            result.push(c.to_string());
        }
    }
    result
}

fn declaration(ts: &[String]) -> bool {
    ts.first().is_some_and(|s| {
        matches!(
            s.as_str(),
            "dim"
                | "private"
                | "public"
                | "friend"
                | "static"
                | "const"
                | "sub"
                | "function"
                | "property"
                | "declare"
                | "redim"
                | "enum"
                | "type"
        )
    })
}

fn identifier(s: &str) -> bool {
    s.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

// Documented obsolete entries, deliberately not a complete API database.
// Sources: official SOLIDWORKS API Help, 2025/2026.
const OBSOLETE: &[(&str, &str, &str)] = &[
    (
        "save2",
        "IModelDoc2.Save3",
        "https://help.solidworks.com/2026/English/api/sldworksapi/SolidWorks.Interop.sldworks~SolidWorks.Interop.sldworks.IModelDoc2~Save2.html",
    ),
    (
        "getcustominfovalue",
        "IModelDocExtension.CustomPropertyManager",
        "https://help.solidworks.com/2026/English/api/sldworksapi/SolidWorks.Interop.sldworks~SolidWorks.Interop.sldworks.IModelDoc2~GetCustomInfoValue.html",
    ),
    (
        "getcustominfotype",
        "IModelDocExtension.CustomPropertyManager",
        "https://help.solidworks.com/2025/English/api/sldworksapi/SolidWorks.Interop.sldworks~SolidWorks.Interop.sldworks.IModelDoc2~GetCustomInfoType.html",
    ),
    (
        "getcustominfotype2",
        "IModelDocExtension.CustomPropertyManager",
        "https://help.solidworks.com/2025/english/api/sldworksapi/solidworks.interop.sldworks~solidworks.interop.sldworks.imodeldoc2~getcustominfotype2.html",
    ),
    (
        "custominfo",
        "IModelDocExtension.CustomPropertyManager",
        "https://help.solidworks.com/2025/english/api/sldworksapi/SolidWorks.Interop.sldworks~SolidWorks.Interop.sldworks.IModelDoc2~CustomInfo.html",
    ),
];

#[derive(Default)]
struct Report {
    findings: Vec<String>,
    members: BTreeSet<String>,
    truncated: bool,
}

impl Report {
    fn push(&mut self, message: String) {
        if self.findings.len() < MAX_FINDINGS {
            self.findings.push(message);
        } else {
            self.truncated = true;
        }
    }
}

fn analyze(sources: &[(&str, &str)], solidworks: bool) -> Report {
    let mut report = Report::default();
    let mut known = BTreeSet::new();
    let mut size = 0usize;
    for (name, body) in sources {
        size = size.saturating_add(body.len());
        known.insert(name.to_lowercase());
        if size > MAX_SOURCE {
            report.truncated = true;
            return report;
        }
        for line in body.lines() {
            let ts = tokens(line);
            if declaration(&ts) || ts.last().is_some_and(|s| s == "_") {
                known.extend(ts.into_iter().filter(|s| identifier(s)));
            }
        }
    }
    for (name, body) in sources {
        let explicit = body
            .lines()
            .any(|line| tokens(line) == ["option", "explicit"]);
        if !explicit {
            report.push(format!("{name}: Option Explicit missing / отсутствует"));
        }
        let mut continuation = false;
        for (n, line) in body.lines().enumerate() {
            let ts = tokens(line);
            let at = format!("{name}:{}", n + 1);
            if ts.is_empty() {
                continue;
            }
            for pair in ts.windows(2) {
                if pair[0] == "." && identifier(&pair[1]) && solidworks {
                    let member = &pair[1];
                    if report.members.len() < MAX_FINDINGS {
                        report.members.insert(member.clone());
                    } else {
                        report.truncated = true;
                    }
                    if let Some((_, replacement, url)) =
                        OBSOLETE.iter().find(|r| r.0 == member.as_str())
                    {
                        report.push(format!(
                            "{at}: .{member} -> {replacement} (possible obsolete API / возможно устаревший API) | {url}"
                        ));
                    }
                }
            }
            let skip = continuation || ts.iter().any(|s| s == ":") || declaration(&ts);
            continuation = ts.last().is_some_and(|s| s == "_");
            if skip || continuation {
                continue;
            }
            let first = ts[0].as_str();
            let offset = usize::from(matches!(first, "set" | "let" | "for" | "call"));
            if let Some(word) = ts.get(offset)
                && identifier(word)
                && (first == "call" && ts.get(offset + 1).is_none_or(|s| s != ".")
                    || ts.get(offset + 1).is_some_and(|s| s == "="))
                && !known.contains(word)
                && !matches!(
                    word.as_str(),
                    "me" | "debug"
                        | "msgbox"
                        | "inputbox"
                        | "shell"
                        | "doevents"
                        | "print"
                        | "true"
                        | "false"
                )
            {
                report.push(format!(
                    "{at}: {word} — possible unresolved variable/procedure / возможно не объявлено"
                ));
            }
            if solidworks {
                for (i, word) in ts.iter().enumerate() {
                    if word.starts_with("sw")
                        && word.contains('_')
                        && identifier(word)
                        && !known.contains(word)
                        && (i == 0 || ts[i - 1] != ".")
                    {
                        report.push(format!(
                            "{at}: {word} — check external constant / проверьте внешнюю константу"
                        ));
                    }
                }
            }
        }
    }
    report
}

/// LCS for small inputs; bounded prefix/suffix replacement for larger inputs.
pub fn line_diff(before: &str, after: &str) -> String {
    if before.len().saturating_add(after.len()) > MAX_SOURCE {
        return "Diff size limit / превышен лимит сравнения".into();
    }
    let a: Vec<_> = before.split('\n').collect();
    let b: Vec<_> = after.split('\n').collect();
    if a.len().saturating_add(b.len()) > 10_000 {
        return "Diff line limit / превышен лимит строк".into();
    }
    let mut out = String::new();
    let mut emit = |mark: char, line: &str| {
        out.push(mark);
        out.push(' ');
        out.push_str(line);
        out.push('\n');
    };
    let width = b.len() + 1;
    if (a.len() + 1).saturating_mul(width) <= 1_000_000 {
        let mut dp = vec![0u32; (a.len() + 1) * width];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                dp[i * width + j] = if a[i] == b[j] {
                    dp[(i + 1) * width + j + 1] + 1
                } else {
                    dp[(i + 1) * width + j].max(dp[i * width + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < a.len() || j < b.len() {
            if i < a.len() && j < b.len() && a[i] == b[j] {
                emit(' ', a[i]);
                i += 1;
                j += 1;
            } else if i < a.len()
                && (j == b.len() || dp[(i + 1) * width + j] >= dp[i * width + j + 1])
            {
                emit('-', a[i]);
                i += 1;
            } else {
                emit('+', b[j]);
                j += 1;
            }
        }
    } else {
        let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        let suffix = a[prefix..]
            .iter()
            .rev()
            .zip(b[prefix..].iter().rev())
            .take_while(|(x, y)| x == y)
            .count();
        emit(' ', "[large diff: changed block / большой блок изменений]");
        for line in &a[prefix..a.len() - suffix] {
            emit('-', line);
        }
        for line in &b[prefix..b.len() - suffix] {
            emit('+', line);
        }
    }
    out
}

#[derive(Default)]
pub struct Tools {
    library: Library,
    profile: usize,
    instruction: usize,
    include: bool,
    report: Option<Report>,
    diff: String,
    message: String,
}

impl Tools {
    pub fn clear_results(&mut self) {
        self.report = None;
        self.diff.clear();
        self.include = false;
    }

    pub fn request_instructions(&self) -> Option<String> {
        if !self.include || self.library.validate().is_err() {
            return None;
        }
        let p = self.library.profiles.get(self.profile)?;
        let i = self.library.instructions.get(self.instruction)?;
        Some(format!(
            "User-selected development profile: {} {} ({} binding).\nUser-selected coding instructions:\n{}",
            p.host, p.year, p.binding, i.text
        ))
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        lang: Language,
        work: &Workspace,
        drafts: &BTreeMap<usize, String>,
        selected: Option<usize>,
        baseline: Option<&Workspace>,
    ) {
        let t = |en, ru| lang.text(en, ru);
        egui::CollapsingHeader::new(t("Development tools", "Инструменты разработки")).show(ui, |ui| {
            ui.label(t("Local heuristic analysis; no VBA execution or network. Review findings in the real host.", "Локальный эвристический анализ, без запуска VBA и сети. Проверяйте замечания в реальном хосте."));
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("dev_profile").selected_text(&self.library.profiles[self.profile].name).show_ui(ui, |ui| {
                    for (n,p) in self.library.profiles.iter().enumerate() { ui.selectable_value(&mut self.profile,n,&p.name); }
                });
                if ui.add_enabled(self.library.profiles.len()<32,egui::Button::new(t("New profile","Новый профиль"))).clicked() {
                    self.library.profiles.push(Profile::default()); self.profile=self.library.profiles.len()-1;
                }
                if ui.add_enabled(self.library.profiles.len()>1,egui::Button::new(t("Remove","Удалить"))).clicked() {
                    self.library.profiles.remove(self.profile); self.profile=0;
                }
            });
            let p=&mut self.library.profiles[self.profile];
            ui.horizontal_wrapped(|ui| {
                ui.label(t("Profile name","Имя профиля")); ui.text_edit_singleline(&mut p.name);
                ui.label(t("Host","Хост")); ui.text_edit_singleline(&mut p.host);
                ui.add(egui::DragValue::new(&mut p.year).range(2000..=2100));
                for (binding,label) in [("late","Late"),("early","Early"),("unspecified","Any")] {
                    ui.selectable_value(&mut p.binding,binding.into(),label);
                }
            });
            let solidworks=p.host.eq_ignore_ascii_case("SOLIDWORKS");
            egui::CollapsingHeader::new(t("AI instruction library","Библиотека инструкций ИИ")).show(ui,|ui|{
                ui.horizontal_wrapped(|ui|{
                    egui::ComboBox::from_id_salt("dev_instruction").selected_text(&self.library.instructions[self.instruction].name).show_ui(ui,|ui|{
                        for(n,i) in self.library.instructions.iter().enumerate(){ui.selectable_value(&mut self.instruction,n,&i.name);}
                    });
                    if ui.add_enabled(self.library.instructions.len()<32,egui::Button::new(t("New instruction","Новая инструкция"))).clicked(){
                        self.library.instructions.push(Instruction{name:"Custom".into(),text:String::new()});self.instruction=self.library.instructions.len()-1;
                    }
                    if ui.add_enabled(self.library.instructions.len()>1,egui::Button::new(t("Remove","Удалить"))).clicked(){self.library.instructions.remove(self.instruction);self.instruction=0;}
                });
                let i=&mut self.library.instructions[self.instruction];ui.text_edit_singleline(&mut i.name);
                ui.add(egui::TextEdit::multiline(&mut i.text).desired_rows(4).desired_width(f32::INFINITY));
                ui.checkbox(&mut self.include,t("Include selected profile and instruction in AI request preview","Включить профиль и инструкцию в предпросмотр запроса ИИ"));
                ui.weak(t("No API keys or source code belong in these files. Sending still requires consent.","Не сохраняйте здесь ключи API или код. Отправка по-прежнему требует согласия."));
            });
            ui.horizontal_wrapped(|ui|{
                if ui.button(t("Save new library TOML","Сохранить новую библиотеку TOML")).clicked()
                    && let Some(path)=rfd::FileDialog::new().set_file_name("developer-profiles.toml").save_file(){
                    self.message=match self.library.encode().and_then(|text|std::fs::OpenOptions::new().write(true).create_new(true).open(path).and_then(|mut f|f.write_all(text.as_bytes())).map_err(|e|e.to_string())){Ok(())=>t("Library saved locally","Библиотека сохранена локально").into(),Err(e)=>e};
                }
                if ui.button(t("Load library TOML","Загрузить библиотеку TOML")).clicked()
                    && let Some(path)=rfd::FileDialog::new().add_filter("TOML",&["toml"]).pick_file(){
                    let mut text=String::new();
                    match std::fs::File::open(path).and_then(|f|f.take(MAX_LIBRARY as u64+1).read_to_string(&mut text)).map_err(|e|e.to_string()).and_then(|_|Library::decode(&text)){
                        Ok(l)=>{self.library=l;self.profile=0;self.instruction=0;self.include=false;self.message=t("Library loaded","Библиотека загружена").into();},
                        Err(e)=>self.message=e
                    }
                }
            });
            if !self.message.is_empty(){ui.label(&self.message);}
            if ui.button(t("Analyze project (current drafts)","Анализ проекта (текущие черновики)")).clicked(){
                let sources:Vec<_>=work.components().iter().enumerate().map(|(n,c)|(c.name.as_str(),drafts.get(&n).unwrap_or(&c.body).as_str())).collect();
                self.report=Some(analyze(&sources,solidworks));
            }
            if let Some(report)=&self.report{
                ui.label(t("Last analysis snapshot; rerun after editing. Possible unresolved symbols may be external or host members.","Последний снимок анализа; повторите после правок. Возможны внешние символы и члены хоста."));
                ui.label(format!("{}: {} · {}: {}",t("Findings","Замечания"),report.findings.len(),t("Member candidates","Кандидаты API"),report.members.len()));
                egui::ScrollArea::vertical().id_salt("dev_findings").max_height(240.).show(ui,|ui|{
                    for f in &report.findings{
                        if let Some((message,url))=f.rsplit_once(" | https://"){
                            ui.label(message);ui.hyperlink_to(t("Official source","Официальный источник"),format!("https://{url}"));
                        }else{ui.label(f);}
                    }
                    if report.truncated{ui.label(t("Analysis limit reached","Достигнут лимит анализа"));}
                    if !report.members.is_empty(){ui.label(t("Dotted members: possible API calls, not resolved types","Члены после точки: кандидаты API, типы не разрешены"));ui.label(report.members.iter().cloned().collect::<Vec<_>>().join(", "));}
                });
            }
            if let Some(index)=selected && let Some(c)=work.components().get(index)
                && ui.button(t("Compare selected module with original","Сравнить выбранный модуль с оригиналом")).clicked(){
                let original=baseline.and_then(|w|w.components().iter().find(|old|old.name.eq_ignore_ascii_case(&c.name)));
                self.diff=match original{
                    Some(old)=>line_diff(&old.body,drafts.get(&index).unwrap_or(&c.body)),
                    None=>line_diff("",drafts.get(&index).unwrap_or(&c.body)),
                };
            }
            if !self.diff.is_empty(){
                ui.label(t("Last comparison snapshot (- removed, + added)","Последний снимок сравнения (- удалено, + добавлено)"));
                egui::ScrollArea::both().id_salt("dev_diff").max_height(240.).show(ui,|ui|{
                    ui.add(egui::TextEdit::multiline(&mut self.diff.as_str()).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexical_analysis_ignores_strings_and_comments() {
        let source = "Option Explicit\nDim model As Object\nmodel.Save2 0\n' model.GetCustomInfoValue\nMsgBox \"model.Save2\"\nSet missing = model\nCall missingProc\nx = swExample_e";
        let result = analyze(&[("Demo", source)], true);
        assert!(result.findings.iter().any(|f| f.contains("Save3")));
        assert!(
            !result
                .findings
                .iter()
                .any(|f| f.contains("GetCustomInfoValue"))
        );
        assert!(result.findings.iter().any(|f| f.contains("missing")));
        assert!(result.findings.iter().any(|f| f.contains("missingproc")));
        assert!(result.findings.iter().any(|f| f.contains("swexample_e")));
        assert_eq!(result.members.len(), 1);
    }

    #[test]
    fn diff_insert_remove_and_unchanged() {
        let text = line_diff("one\ntwo\nthree", "one\nnew\nthree");
        assert_eq!(text, "  one\n- two\n+ new\n  three\n");
        assert_eq!(line_diff("same", "same"), "  same\n");
    }

    #[test]
    fn library_roundtrip_and_limits() {
        let library = Library::default();
        let restored = Library::decode(&library.encode().unwrap()).unwrap();
        assert_eq!(restored.profiles.len(), 2);
        let mut tools = Tools::default();
        assert!(tools.request_instructions().is_none());
        tools.include = true;
        assert!(tools.request_instructions().unwrap().contains("SOLIDWORKS"));
        tools.clear_results();
        assert!(tools.request_instructions().is_none());
        assert!(Library::decode(&"x".repeat(MAX_LIBRARY + 1)).is_err());
    }
}
