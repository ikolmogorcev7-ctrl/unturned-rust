# Сборка, проверки и изменения движка

Запускайте команды в корне репозитория. Поддерживаемый минимум Rust 1.88 с Cargo. Для проверок нужен также стабильный Rust с rustfmt и Clippy. В рабочих деревьях агентов Windows используйте [обёртку](../tools/dev.ps1) со своим номером агента. Например, `./tools/dev.ps1 -Agent 1 -Jobs 2 -CargoArgs @('test','--locked','-p','native-host')`. Параметры Cargo ниже приведены для независимой копии.

## Сервер без графики

```shell
cargo build --release --locked -p native-host
cargo run --release --locked -p native-host -- --rules crates/host/tests/fixtures/rules.json --workers 1 --ticks 60 --checkpoint sample.session
cargo run --release --locked -p native-host -- --rules crates/host/tests/fixtures/rules.json --workers 4 --ticks 60 --resume sample.session
cargo test --locked -p native-engine -p native-host
```

Отдельный файл правил из теста целиком синтетический. Вторая команда создаёт запись, третья выводит JSON на такте 120. Для локального профиля инструмент `python tools/local-launch/gameplay_rules.py <inventory.json> <player-folder> <rules.json>` требует проверенные исходные данные при подготовке. Для оконного профиля полученный хеш помещают в `rules_sha256` и обновляют контрольную сумму самого инвентаря. Серверу при запуске достаточно итогового файла. Подробнее в [ADR 002](adr/002-session.md).

## Проверка изменения

```shell
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --all-targets --no-fail-fast
python -B -m unittest discover -s tools/local-launch -p test_gameplay_rules.py
cargo build --locked --release --workspace
```

У инструмента сравнения хранилищ собственный [манифест](../tools/layout-bench/Cargo.toml). Команды повторения и условия в [PERFORMANCE](PERFORMANCE.md). Сборка клиента под Linux требует системные заголовки ALSA, Wayland и X11. Точные пакеты Ubuntu и проверки программного Vulkan с синхронизацией приведены в [CI](../.github/workflows/ci.yml). Локальные примеры с внешними данными и пропущенные тесты учитываются отдельно.

## Правила разработки

1. Сверить назначение, родительский коммит и состояние дерева. Не включать несвязанные файлы и локальные игровые ресурсы. Инструкции в [AGENTS.md](../AGENTS.md).
2. При изменении правил добавить воспроизводимую проверку без окна и GPU. Для зависимости от такта сверить повтор с разной группировкой кадров и разным числом потоков. Зафиксировать ошибку до исправления и проверку после.
3. Ограничивать входные размеры, проверять переполнения и атомарность отказов. При работе с Vulkan документировать владельца, время жизни и синхронизацию у каждого небезопасного вызова.
4. Изменения производительности сравнивать в release на одинаковых входах с проверкой результата. Сохранять сведения о процессоре, версии сборки и занятых ресурсах. Отделять измерения CPU, GPU и полной игры.
5. Перед приёмкой сверить точный SHA, состояние CI, результат, известные границы и следующий шаг. Не заменять текущую проверенную сборку непроверенной.
