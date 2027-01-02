# CONTENT-015 — точный SDK путь face-resource lookup

Task: CONTENT-015; SDK pin `c8f74c43e229e0510f246b17c0650c050ae0d203`.
Assigned starting HEAD `f6d29398357fc6740da7d2fb87afcd9d959f7c8906968a43fc72b07bfdaaa7ca`.
Это узкая дельта к принятому C014, не повтор body recipe и не Unity execution.

## Исходники и ограниченное чтение

До content read `git cat-file -s` проверил размеры трёх уже доступных local blobs;
каждый менее1MiB. Exact `git ls-tree` pin подтвердил все path/blob пары при
`GIT_NO_LAZY_FETCH=1`. Readonly `cat-file blob` сохранил raw bytes только в own
`D:\UnturnedRust\agents\agent-2\cache\content015-sdk-audit\`. Git blob SHA1 и
SHA256 проверены чанками≤65536B. Сумма109917B; SDK/Steam не изменялись, fetch и
чтение shader/других SDK sources не выполнялись.

Общий SDK prefix путей:
`Assets/Runtime/Assembly-CSharp/Unturned/Bundles/`.

| Source | Bytes | Git blob SHA1 | SHA256 |
| --- | ---: | --- | --- |
| `MasterBundleConfig.cs` | 12445 | `0a7cf4a9a58d2e9d73444c0b076c1d05f73422d3` | `7d5a09674f79e19c27e2364e05d3e276756c648e31f12c96b5a21b7ca016d5be` |
| `Assets.cs` | 93858 | `5f24fce9926cc5381770c1c001a9207528d6a137` | `da277e475ae312bce900e683cb0d72e1c49d668bc3e3d2a6efd9cb73cf295449` |
| `MasterBundle.cs` | 3614 | `ab90dd4aee2f7dd3b8d7fbabd3c6178d583b6ae2` | `8f1aef7c92e4e891977c0d532c9434dd11e2e84ad133df6651009ca3e86db2ec` |

U3 SDK License Agreement и уведомления сохраняются по
[PROVENANCE](../../../PROVENANCE.md); это не MIT SDK. Полные исходники и original
payload не добавляются в Git. Rust DAT crate также сохраняет SDK provenance.

## Typed lookup и различие двух API

- Принятый C014 call site `HumanClothes993–994` вызывает
  `Assets.coreMasterBundle.LoadAsset<Texture2D>` для двух exact face0 keys.
  Здесь HumanClothes заново не читался; исходное доказательство находится в
  [C014 witness](../content014/witness.json).
- [Assets301–305](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/Assets.cs#L301-L305)
  объявляет `coreMasterBundle` как **MasterBundleConfig**. В
  [Assets2161–2177](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/Assets.cs#L2161-L2177)
  после FinishLoad и при nonnull assetBundle выбран config с origin==coreOrigin
  и exact case-sensitive invariant-culture name `core.masterbundle`. Это SDK
  selection rule; offline explicit input path не доказывает runtime origin,
  завершение загрузки или entitlement.
- [Config204–221](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/MasterBundleConfig.cs#L204-L221)
  возвращает raw key при empty prefix; иначе конкатенирует prefix+key, если prefix
  заканчивается `/` **или** key начинается `/`; в остальных случаях вставляет
  ровно один `/`. Нормализации/обрезания extension нет. Если обе стороны содержат
  boundary slash, SDK сохраняет `//`. Fixed C015 keys не начинаются slash.
- [Config374–377](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/MasterBundleConfig.cs#L374-L377)
  выполняет **один** `assetBundle.LoadAsset<T>(formattedPath)`. В этом методе нет
  extension loop, basename matching или вызова `MasterBundle.load`.
- Другой API,
  [MasterBundle37–42,81–110](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/MasterBundle.cs#L81-L110),
  форматирует relativePath/name и пробует extensions из typeExtensions;
  Texture2D map содержит `.png`, `.jpg` на40. Этот retry не переносится в C015.

Поэтому исходные запросы остаются ровно `Items/Faces/0/Texture.png` и
`Items/Faces/0/Emission.png`. Prefix берётся из фактически прочитанного config;
source configured name/path, formatted key, raw container key и resolved object
identity сохраняются отдельно. ASCII-fold full-path matching — явная native V1
policy, не доказательство всей Unity string-lookup semantics.

## Config admission и сохранённая семантика

[Config20–45](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/MasterBundleConfig.cs#L20-L45)
читает Asset_Bundle_Name и Asset_Prefix, отказывает empty values. При наличии
Master_Bundle_Version выбирается он, иначе Asset_Bundle_Version с default
UNITY_2017_LTS; error text43–45 подтверждает численный default2. V1 принимает
только effective generation6 и exact `core.masterbundle` по своему контракту.

Новый pure `face_resources/config.rs` не читает файлы: `parse(&[u8])` использует
существующий public `native_dat::parse_with_options`; input cap64KiB проверяется
до UTF8/DAT. Standard initial UTF8 BOM допускается. Strict parser отказывает
всем diagnostics, включая ASCII-casefold duplicates; last-value-wins recovery
не используется. Relevant fields обязаны быть scalars; malformed даже shadowed
version field отвергается — это deliberate V1 admission, не вся permissive SDK
recovery. Numeric precedence Master→Asset→2 сохраняется.

Prefix — непустой relative ASCII component path. Запрещены backslash, colon,
control/NUL, non-ASCII, traversal, empty interior segments и component edge
spaces; один authored terminal slash сохраняется. Внутренние spaces, например
`My CoreBundle`, не обрезаются. `formatted(key)` повторно проверяет input и
generation6, воспроизводит SDK slash branch без normalization, проверяет
combined64KiB до allocation. Два fixed requested keys выбирает orchestration,
а config helper не создаёт reference index или proof token.

Synthetic tests в том же файле проверяют scalar shapes/UTF8/version precedence,
casefold duplicates, unsafe paths, slash branches, exact64KiB и+1 before parse,
formatted cap/+1. Cargo/fmt/Clippy и full tests выполняет ведущий через own wrapper;
автор этого файла их самостоятельно не запускал. Fingerprint/file freeze,
class142 parsing, unique targets, raw duplicates, report/publication и фактический
original closure остаются отдельной ответственностью orchestration C015.
