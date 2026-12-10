# CONTENT-004: SDK-привязки звуков движения

Task: CONTENT-004. Агент №2, 10 декабря 2026.
SDK: `SmartlyDressedGames/U3-SDK`, revision
`c8f74c43e229e0510f246b17c0650c050ae0d203`.
Это аудит исходного поведения и resource references; наличие/кодек/декодирование
реальных AudioClip подтверждает отдельная инвентаризация установленной игры.

## События движения

Все строки ниже — physical raw 1-based, не строки веб-рендера.
`M` обозначает PlayerMovement.cs из таблицы происхождения.

| Событие | Подтверждённая привязка и условие |
| --- | --- |
| Шаг | M815–843: `FootstepRun` только при SPRINT, иначе `FootstepWalk`; `PhysicMaterialCustomData.GetAudioDef(materialName,key)` → `OneShotAudioDefinition.GetRandomClip()`. M1624–1659: таймер `Time.time-lastFootstep > 2.1/speed`, затем grounded + moving + не PRONE. Это временной интервал, не накопленная дистанция. Вода идёт в отдельный swim/wading путь. |
| Приземление | M778–812: ключ `BipedLand`; PRONE, пустое имя поверхности, отсутствующее definition или null clip подавляют звук. M1346–1361: после перемещения и нового ground check вызывается `onLanded(velocity.y)`; локальный звук требует `!isResimulating` и `abs(velocity.y)>1`. Успешный PlayLand сбрасывает lastFootstep. |
| Отрыв при прыжке | **В штатной jump-ветке M1308–1315 отдельного audio вызова/resource reference нет**: меняются velocity и stamina. Проверенные audio методы M778–928 обслуживают land, footstep и swim; отдельную привязку Jump/BipedJump добавлять по догадке нельзя. Вывод ограничен этим movement path, а не всеми эффектами/плагинами игры. |

У удалённого игрока переход airborne→grounded проверяется внутри footstep timer
(M1633–1640). Если PlayLand вернул false, обычная ветка шага может выполняться
при остальных условиях; это flow SDK, а не подстановка другого BipedLand ref.
`PlayerLife.onLanded`2393–2462 отдельно обрабатывает fall damage, подписка2468;
`BonesRef`2388 — отдельная effect reference для breaking-bone sound. Эти пути
не являются самостоятельным jump clip binding.

Точный BonesRef GUID: `663158e0a71346068947b29978818ef7` (legacy effect31).
PlayerLife2370–2385 запускает этот EffectAsset только при ещё не сломанных ногах;
onLanded2457–2459 вызывает breakLegs по shouldBreakLegs, независимо от условия
roundedDamage>0. Для найденного installed `Bundles/Effects/General/Bones/Bones.dat`
подтверждаются GUID/TypeEffect/ID31 и отсутствие OneShotAudio. EffectAsset122
загружает GameObject `Effect`, MasterBundle добавляет `.prefab` и definition-relative
folder. Поэтому читается `Assets/CoreMasterBundle/Effects/General/Bones/Effect.prefab`.
Его AudioSource→AudioClip отдельно инвентаризируется как косвенная landing dependency;
авторские active/enabled/playOnAwake не считаются симуляцией runtime.

Громкость шага: `(1-SneakyBeaky*.75) * (crouch?.5:1) * .125 * volumeMultiplier`,
linear rolloff1..32. У land вместо .125 применяется .15, rolloff1..24.
Pitch рандомизируется между minPitch/maxPitch (M791–804,826–839).

## Выбор поверхности

M726–767 сначала сбрасывает materialName/materialIsWater. Ground SphereCast
использует BLOCK_COLLISION, `RADIUS-.001`, длину `SKIN_WIDTH+.025` и игнорирует
triggers. Затем выбирается одна ветка:

1. CLIMB → строка `Tile`.
2. SWIM либо underwater у transform.position → `Water`, materialIsWater=true.
3. Ground tag → `PhysicsTool.GetTerrainMaterialName(transform.position)`.
4. Иначе → `ground.collider.sharedMaterial.name`; отсутствующая ссылка остаётся отсутствием.

Terrain: Landscape205–249 выбирает `tile.materials[layer]`, где layer — один
максимальный splat weight (252–272). Строгий `>` сохраняет первый индекс при
равенстве; веса не смешиваются в новое имя поверхности. PhysicsTool153–172
разрешает LandscapeMaterialAsset и читает physicsMaterialName.
LandscapeMaterialAsset144 читает `Physics_Material`;147–151 нормализуют
успешно разобранный legacy enum через PhysicsTool.GetNameOfLegacyMaterial96–151.
Визуальный material/shader/цвет не заменяет эту physics material цепочку.

Общий PhysicsTool.GetMaterialName325–350 имеет другую underwater-ветку
`Water_Static`; movement использует собственную ветку `Water`. Эти имена
нельзя автоматически считать одним и тем же binding.

## Definition → resource → clip

PhysicsMaterialAsset52–66 задаёт UnityNames/UnityName,68 — Fallback GUID.
Extension15–22 задаёт Base GUID. PhysicsMaterialAssetBase33–39 читает `AudioDefs`
как именованные MasterBundleReference<OneShotAudioDefinition>.

MasterBundleReference25–69 принимает scalar `bundle:path`, scalar без двоеточия
с current master bundle либо объект **`MasterBundle` / `AssetPath`**.
Owner context фиксируется при разборе конкретного base/extension definition.
Fallback reference сохраняет своего владельца; relative path не перебиндится
на bundle материала, который запросил звук. Load98–139 находит bundle config;
MasterBundleConfig204–235 добавляет Asset_Prefix и кэширует formatted path.
Полный путь обычного шага/land получается из данных AudioDefs, а не из имени
ключа и не из выдуманного Resources.Load path.

PhysicMaterialCustomData:

- GetAudioDef24–40 ищет **первый существующий ключ** в material/fallback цепочке;
  после loadAsset выполняется break даже при null. Следующий fallback в этом случае не пробуется.
- EnumerateInfo190–220 следует Fallback до null; cycle guard в208–215 отсутствует.
  Нативный reader должен ограничивать цепочку и диагностировать цикл.
- Combined dictionaries имеют OrdinalIgnoreCase (315,326). PopulateInfo222–231
  использует Dictionary.Add (228): duplicate base/extension key не является last-wins.
- При занятом UnityName более поздний base asset пропускается целиком (248–256).
  Fallback linking283–291 сообщает missing GUID; extensions293–306 перечисляются
  без сортировки GUID. Универсальный детерминированный mod override order этим кодом не доказан.

OneShotAudioDefinition13–16 содержит serialized fields `clips: List<AudioClip>`,
`volumeMultiplier=1`, `minPitch=.95`, `maxPitch=1.05`.
GetRandomClip18–38: null/empty → null; один clip → он; два → случайный выбор;
три и более → shuffle sequence (40–66,79–100), с предотвращением немедленного
повтора на границе reshuffle. editorClips и shuffledClipIndex помечены NonSerialized
(106,110–111). `clips` — PPtr-список, не сами encoded audio bytes.

Дополнительные прямые references M846–848 принадлежат `core.masterbundle`:

```text
Effects/Physics/Swim/LightWading/Swim_LightWading.asset
Effects/Physics/Swim/MediumWading/Swim_MediumWading.asset
Effects/Physics/Swim/HeavyWading/Swim_HeavyWading.asset
```

Выбор M850–926: SWIM с глазами под водой → medium; SWIM у поверхности → heavy;
не SWIM, но position+.5m под водой → light; иначе `Water` + FootstepWalk/Run.
Это OneShot definitions; конкретные AudioClip identity/offset/codec требуют чтения контейнера.

## Происхождение точных исходников

SHA-256 рассчитаны по **Git blob bytes**, без CRLF-конверсии checkout.
Часть promisor blobs отсутствовала локально: использованы pinned raw HTTPS bytes,
сверенные через `SHA1("blob "+length+NUL+bytes)` с object ID в локальном pinned
tree; Git fetch и запись в SDK не выполнялись. Корень путей таблицы:
`Assets/Runtime/Assembly-CSharp/`. Публичные ссылки закреплены на тот же commit.

| ID / файл и основные строки | SHA-256 |
| --- | --- |
| M — [Unturned/Player/PlayerMovement.cs:726–928,1308–1361,1624–1659](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L726-L928) | `4c05367ddfc99f08700c4b851a43b766d0981627bd737d6bd9d47c137420c7b4` |
| [Unturned/Player/PlayerLife.cs:2388–2468](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerLife.cs#L2388-L2468) | `f6dba26156e651aa7e2c0b95c6f473e1d9df1792c3d15f0ef60d6d50bf20c884` |
| [Unturned/Bundles/PhysicMaterialCustomData.cs:24–40,190–326](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/PhysicMaterialCustomData.cs#L190-L326) | `022ed68e6240363eb4940161c02c7da0d55db2a8591b95ec2f6fda52c9eab0a6` |
| [Unturned/Bundles/PhysicsMaterialAssetBase.cs:29–42](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/PhysicsMaterialAssetBase.cs#L29-L42) | `fbf3a46f1f94533fc07cf823a09506ea46fe03ba14c8378f1ac52e732c7295f1` |
| [Unturned/Bundles/PhysicsMaterialAsset.cs:48–102](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/PhysicsMaterialAsset.cs#L48-L102) | `db626b3054393b4ab8c27f14f284d8d46c860c9e8dbaa13e8da606c73017a1dd` |
| [Unturned/Bundles/PhysicsMaterialExtensionAsset.cs:15–22](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/PhysicsMaterialExtensionAsset.cs#L15-L22) | `aa7ae306bbc894329b16d078782d76f2aed337a7cb1a2a2d6912a5684f6df270` |
| [Unturned/Tools/PhysicsTool.cs:96–172,325–350](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Tools/PhysicsTool.cs#L96-L172) | `f3d906ae2764da702e157647026ec0a613a6222b1e1cd98b29484501562a3daf` |
| [Framework/Landscapes/Landscape.cs:205–272](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Framework/Landscapes/Landscape.cs#L205-L272) | `7714ea5948227bd4731c0785797ff93ab146fc8ad31f7c73c920ef52bd6b63b8` |
| [Unturned/Bundles/LandscapeMaterialAsset.cs:144–151](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/LandscapeMaterialAsset.cs#L144-L151) | `a1713206dc159cd409648a44a566255315aee260729b8239a19e72a12b1484b1` |
| [Unturned/Bundles/MasterBundleReference.cs:25–69,98–139](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/MasterBundleReference.cs#L25-L69) | `ab73ea33dd504c098cce493f37d2b9fd6f739ff17700e974f07b677d7f973643` |
| [Unturned/Bundles/MasterBundleConfig.cs:204–235](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/MasterBundleConfig.cs#L204-L235) | `7d5a09674f79e19c27e2364e05d3e276756c648e31f12c96b5a21b7ca016d5be` |
| [Unturned/ModHooks/OneShotAudioDefinition.cs:13–100](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/ModHooks/OneShotAudioDefinition.cs#L13-L100) | `3a66e5ca120345899663f6d1a5b1c5681424baafc31b4f67c7594c36ee6cfef6` |
| [Unturned/Bundles/EffectAsset.cs:113–126](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/EffectAsset.cs#L113-L126) | `c4a85d0261495239ecf88d2aaeac1c81d38f3be6b3d2e103052c5f48342d036c` |
| [Unturned/Bundles/MasterBundle.cs:41,81–114](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/MasterBundle.cs#L81-L114) | `8f1aef7c92e4e891977c0d532c9434dd11e2e84ad133df6651009ca3e86db2ec` |

## Граница доказательства

SDK-аудит не задаёт перечень установленных PhysicsMaterials/AudioClip и не
подтверждает наличие или права на каждый resource. CONTENT-004 inventory должен
сохранить владельца выбранного binding, fallback chain, container/serialized
file/pathID, hashes и явные missing/duplicate/cycle/unsupported outcomes.
Null definition, пустой clips и отсутствие отдельного jump binding — разные
состояния; новый звук вместо отсутствующего оригинального не назначается.
Playback, codec parity и native API здесь не реализованы. Оригинальные audio/PCM,
контейнеры и SDK source payload в Git не добавляются; лицензионные notices сохраняются.
