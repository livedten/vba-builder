# VBA Builder

Универсальная утилита на Rust для анализа, извлечения и экспериментальной пересборки VBA-проектов. Первая целевая среда — SOLIDWORKS 2023+ x64.

Версия 0.4.1-alpha.1: проект с TOML-манифестом, обычные классы .cls, управление составом стандартных модулей и обычных классов, сохранение исходной кодовой страницы и ресурсов форм. Исходный макрос не изменяется.

Сборка программы: `cargo build --release --locked`. Проверка: `cargo test --workspace --locked`.

```powershell
vba-builder.exe export-project MyMacro.swp project
# Изменить код в папке project.
vba-builder.exe build-project MyMacro.swp project MyMacro.rebuilt.swp
vba-builder.exe validate MyMacro.rebuilt.swp
```

Команды `add-module`, `add-class`, `rename-module` и `remove-module` меняют состав компонентов. `export-class` и `replace-class` работают с файлами .cls; параметр `--native` использует кодовую страницу проекта. См. [структуру проекта](PROJECT.md) и [порядок работы](STRUCTURE.md). Вызовы и ссылки на классы в других модулях автоматически не переименовываются.

Команды export-vbe-form, verify-vbe-form и extract-vbe-form-code экспериментально работают с парой FRM/FRX. Импорт в VBE ещё не подтверждён; обратная сборка пока сохраняет существующий дизайн. Команды export-form и verify-form извлекают и проверяют бинарный снимок ресурсов формы, включая вложенные хранилища. См. [работу с формами](FORMS.md). Старые команды extract, build, replace сохранены. Формы пока экспортируются как код .frm.txt, без редактируемых дизайнерских ресурсов FRM/FRX. При пересборке ресурсы остаются в SWP-шаблоне.

Новая версия сериализует SWP на основе исходного контейнера, но выполнение и компиляция VBA в SOLIDWORKS ещё не подтверждены. Сборка с нуля, полноценный FRM/FRX, другие форматы и GUI запланированы. Не заменяйте рабочий макрос до проверки в SOLIDWORKS.
