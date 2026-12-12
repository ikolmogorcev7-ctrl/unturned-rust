# CONTENT-009 — bounded raw Mesh preflight

ВЫПОЛНЕНО: PR19 принят ведущим через INT009, head0ddd7327,
merge67740af2. Этот файл исторический; не переиспользовать Task/PR.
Следующее поручение: [CONTENT-010](CONTENT-010.md).

Это НОВОЕ задание, отличное от выполненного CONTENT008/PR17. Не повторять
характерный audit и не создавать второй PR с прежним Task ID.

Агент №2, checkout `D:\UnturnedRust\worktrees\agent-2-content\unturned-rust`,
ветка `codex/agent-2-content`. Прочитай AGENTS/TASKS/ARCHITECTURE/DEPENDENCIES,
свою STATUS и CONTENT008/SDK note. Сохрани изменения; только чистую ветку
обновляй fetch и ff-only к текущей origin/codex/native-foundation, содержащей
INT008 и BRDF-PROBE001. Без reset/rebase/force. EnvironmentProbe и сборки только
через собственный `tools/dev.ps1 -Agent 2`; scratch/cache/output только Agent2 D.

Проблема: core0.6.3 может reserve/unpack packed NumItems до проверки размеров
результата. C008 защищает этот путь двумя exact objectSHA+size pins. Нужно
подготовить отдельный raw preflight ДО вызова core decoder, сохранив pins.

1. В `bundle/character/` добавь bounded callable preflight raw class43 Mesh для
   явно подтверждённого source layout Unity2022.3.62f3/serialized22/little-endian.
   Привяжи evidence к тем же immutable object bytes/identity/hash, которые затем
   читает decoder. Источники layout/версии и provenance должны быть проверяемыми.
2. До seek/read/alloc/unpack проверяй counts, checked products/offsets/remaining
   bytes, packed NumItems/bit sizes/required storage/expanded size и aggregate
   work. Zero-bit packed vectors также ограничиваются по expanded item count.
   Unknown versions/layout/streaming/compression возвращают Unsupported до
   опасного decoder; не использовать post-decode checks как защиту reserve.
3. Сохрани отдельно raw channel/skin presence и decoded projection: отсутствие
   raw данных нельзя подменять padding или synthesized weight1. Для двух C008
   meshes докажи фактически прочитанные flags/counts; unverifiable оставляй
   явным. Preflight не должен автоматически снимать exact-pin guard или делать
   неизвестный контент разрешённым. RootBone/animation evaluation этим заданием
   не закрываются, guessed SDK Spine/slot0 запрещены.
4. Meaningful synthetic tests должны проверять именно layout/count errors,
   а не только hash mismatch: malformed/truncated/overflow/huge zero-bit count,
   indices/weights/packet boundaries и budget-before-decoder callback. Два
   повторных original imports/reports с новым prefix, source unchanged, old
   C008 counts/identities/geometry и неизменные ограничения там, где новых
   доказательств нет. Предоставь маленький metadata-only receipt.

Границы: character module/new tests и собственные notes; тонкий export при
необходимости. Общие cache/schema/Cargo/lock/CI, client/engine/audio и чужие
модули не менять. Если нужен upstream reader API/vendor patch, подготовь точное
минимальное предложение ведущему; обходить приватные поля догадками нельзя.
Steam только чтение; Unity не устанавливать. Raw source/numeric assets не в Git.

После проверки: НОВЫЙ draft PR в codex/native-foundation,
строка `Task: CONTENT-009`, без самостоятельного merge и без PR17 reuse.
STATUS: exact base/head, source layout/hashes, budget tests и before-decode proof,
фактические команды/результаты, remaining blockers и dependency proposal.
