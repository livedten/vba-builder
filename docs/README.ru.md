# VBA Builder

Универсальная утилита на Rust для анализа, извлечения и экспериментальной пересборки VBA-проектов. Первая целевая среда — SOLIDWORKS 2023+ x64.

Версия 0.2.0-alpha.1: чтение контейнера, извлечение и замена кода нескольких модулей, классов и форм, обработка Windows-1251, сжатие MS-OVBA и проверка структуры. Исходный макрос не изменяется. Формы и классы экспортируются как текст кода, не полные импортируемые компоненты.

Сборка программы: `cargo build --release --locked`. Проверка: `cargo test --workspace --locked`.

```powershell
vba-builder.exe extract MyMacro.swp sources
# Внести изменения в существующие файлы sources.
vba-builder.exe build MyMacro.swp sources MyMacro.rebuilt.swp
vba-builder.exe validate MyMacro.rebuilt.swp
```

Команда `replace <template> <module> <source-file> <new-output>` заменяет код одного существующего модуля.

Новая версия сериализует SWP на основе исходного контейнера, но выполнение и компиляция VBA в SOLIDWORKS ещё не подтверждены. Добавление и удаление модулей, импорт FRM/FRX, сборка с нуля, другие форматы и GUI запланированы. Не заменяйте рабочий макрос до проверки в SOLIDWORKS.
