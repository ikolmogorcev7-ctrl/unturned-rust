# CONTENT-007: проверяемый source prefab witness

Task: CONTENT-007. База:
`633777bbb0f7cfc1c2f7e03bb9f77a616d40ce71313b2960cd7699d08f2cde5e`.
U3 SDK revision: `c8f74c43e229e0510f246b17c0650c050ae0d203`.
Точные SDK/Unity source paths, anchors, hashes и ограничения доказательства —
в [CONTENT-007-SDK.md](CONTENT-007-SDK.md). Проверки exact final head и receipt
заполняет ведущий; актуальное состояние — в [STATUS.md](STATUS.md).

## Результат и публичные API

Witness — отдельный metadata companion: он показывает, **какие source nodes и
components действительно наблюдены**, и сохраняет неизвестное явно. Он помогает
ведущему проверить будущий runtime context, но сам не решает repair, eligibility,
region/clutter/rubble state, runtime attachment или итоговый hit transform.
Существующие C005/C006 `ColliderSurface`, `ColliderQuery`, ranges/bindings и
`surface_import` report APIs сохраняют прежний смысл.

- `bundle::BundleReader::prefab_runtime_witness(path, &ImportedPrefab, WitnessLimits)`
  реализован в `bundle::witness`; возвращает `PrefabRuntimeWitness` schema 1.
- `bundle::witness::validate_witness_links(surfaces, queries, witness)` проверяет
  точное соответствие принятому source collider/query companion.
- `surface_witness::import_tutorial_witness(installation, scratch, source_version)`
  возвращает отдельный `TutorialWitnessReport` schema 1.
- `surface_witness::write_tutorial_witness_report(installation, scratch, output, source_version)`
  сохраняет новый metadata-only JSON вне installation, без перезаписи.

Standalone CLI не добавлена. Опциональный original harness запускается только
из назначенного checkout через собственный runtime агента №2 на D:

```powershell
$env:UNTURNED_ORIGINAL_ROOT = 'D:\SteamLibrary\steamapps\common\Unturned'
$env:UNTURNED_WITNESS_REPORT_NAME = 'content-007-witness-review.json'
.\tools\dev.ps1 -Agent 2 -CargoArgs @(
    'test','-p','native-assets','--test','tutorial_runtime_witness','--locked','--',
    '--ignored','--test-threads=1'
)
```

`UNTURNED_WITNESS_CHECK_C006=1` включает отдельное byte comparison старого C006
report, `UNTURNED_CHECK_LEGACY_IMPORT=1` — свежего legacy cache. Эти switches
описывают предусмотренные проверки, а не их уже полученный результат. Outputs,
cache и scratch остаются private на D; существующие артефакты не перезаписываются.

## Что подтверждает граф

Nodes обходятся breadth-first, с root index 0. Child/component ordinals сохраняют
source order; inactive nodes также читаются. У каждого узла остаются исходные
name, activeSelf, layer/tag и identities. Root direct children и selectors
`Model_0`, `Decal`, `Alive`, `Dead`, `Sections` записываются отдельно. Под Sections
ищутся **имена** `Section_0..7`, затем их direct Alive/Dead; имя секции не
подменяется child ordinal. Missing, ambiguous и unknown selectors различаются.

Component inventory содержит все PPtrs каждого наблюдённого node, class IDs и
обратные owner links. Для accepted collider проверяется его точное единственное
членство в component list владельца и reciprocal owner. Owner→root chain
сопоставляется с прежним query по полным source identities, а collision range —
с прежним box ordinal/полуоткрытым triangle range. Геометрия не перестраивается.

Rigidbody class 54 получает `ConfirmedAbsent` только при полном, уникальном и
разрешённом component inventory с matching owners. Один подтверждённый Rigidbody
в полном inventory даёт `ConfirmedPresent`; unknown/unsupported/wrong-class,
duplicate, broken reference или owner mismatch дают `Unknown`. Наличие одного
известного component не доказывает полноту остальных. Отсутствие Rigidbody в
prefab не является доказательством отсутствия внешнего runtime parent Rigidbody.

Source object identity включает logical serialized file, decimal signed pathID,
class ID, object size и SHA-256 **всех** object bytes в поддержанном hash scope.
Top-level `container` SHA-256 задаёт исходный bundle для всех таких identities.
Объект больше individual cap сохраняется с `Unsupported` и `object_sha256=null`;
обрезанный/придуманный hash не используется. Strict external resolver отвергает
неоднозначные logical identities вместо выбора первого basename.

## Class catalog: ограниченное подтверждённое подмножество

ID→name сверяется с [Unity 2022.3 Class ID Manual](https://docs.unity3d.com/2022.3/Documentation/Manual/ClassIDReference.html).
Отнесение к Component подтверждается versioned ScriptReference inheritance,
а не предположением «любой class, кроме 54, безопасен». [Component](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/Component.html)
является базой прикреплённых компонентов; [Behaviour](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/Behaviour.html),
[Renderer](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/Renderer.html) и
[Collider](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/Collider.html)
также наследуют Component. Текущее разрешённое подмножество — 21 class:

| Семейство | Подтверждённые class IDs и ScriptReference 2022.3 |
| --- | --- |
| Component | 4 [Transform](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/Transform.html), 33 [MeshFilter](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/MeshFilter.html), 54 [Rigidbody](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/Rigidbody.html), 198 [ParticleSystem](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/ParticleSystem.html), 205 [LODGroup](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/LODGroup.html) |
| Behaviour | 20 [Camera](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/Camera.html), 81 [AudioListener](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/AudioListener.html), 82 [AudioSource](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/AudioSource.html), 95 [Animator](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/Animator.html), 108 [Light](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/Light.html), 111 [Animation](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/Animation.html), 114 [MonoBehaviour](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/MonoBehaviour.html) |
| Renderer | 23 [MeshRenderer](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/MeshRenderer.html), 120 [LineRenderer](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/LineRenderer.html), 137 [SkinnedMeshRenderer](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/SkinnedMeshRenderer.html), 199 [ParticleSystemRenderer](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/ParticleSystemRenderer.html) |
| Collider | 64 [MeshCollider](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/MeshCollider.html), 65 [BoxCollider](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/BoxCollider.html), 135 [SphereCollider](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/SphereCollider.html), 136 [CapsuleCollider](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/CapsuleCollider.html), 143 [CharacterController](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/CharacterController.html) |

Ещё 12 известных non-component IDs дают `WrongClass`: 1 GameObject,21 Material,
28 Texture2D,43 Mesh,48 Shader,74 AnimationClip,83 AudioClip,115 MonoScript,
128 Font,134 PhysicMaterial,142 AssetBundle,213 Sprite. Это Object/asset inheritance,
не Component: см. например [GameObject](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/GameObject.html),
[Material](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/Material.html),
[Texture2D](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/Texture2D.html),
[AnimationClip](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/AnimationClip.html),
[MonoScript](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/MonoScript.html) и
[PhysicMaterial](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/PhysicMaterial.html).
Остальные IDs — `Unsupported`, не подтверждение non-Rigidbody. Этот catalog не
обещает весь Unity class registry. API inheritance не доказывает binary layout:
`m_Component`, `m_GameObject`, `m_Father`, `m_Children` читаются по source TypeTree.

## Definition facts и runtime context

`surface_witness::definition::parse_definition_facts` отдельно сохраняет
Metadata.Type class и gameplay Type, Interactability, Rubble, Rubble_Editor,
Interactability_Editor, Is_Clutter и Decal_* source nodes. Strict DAT parser
отклоняет duplicates. Missing, Flag/null, quoted empty, scalar и malformed
object/list не превращаются в SDK defaults. `Observed` означает **raw shape**,
не успешно разобранный enum/bool: bare Is_Clutter не присваивается true.
Неподдержанная форма/retention limit остаются явными с исходным fingerprint.

Runtime `isDecal` определяется direct child `Decal` у model, **не `.dat Type==DECAL`**.
Source Medium также может иметь такой child. SDK non-editor LevelObject удаляет
только найденный **root** Rigidbody; это не удаление Rigidbody у descendants.
Repair root/Model_0 выполняет последовательные passes с возможным ранним abort;
одного raw activeSelf для effective состояния недостаточно. Эти решения, region,
clutter/rubble и внешний runtime parent остаются у ведущего с явными inputs.
Report прямо содержит `runtime_parent_context=not_supplied_by_caller...` и
`runtime_mutation_context=not_applied...`; source snapshot не выдаётся за результат
выполненных repairs или native attachment resolver.

## Бюджеты и защита источников

| Участок | Текущие caps |
| --- | --- |
| Один prefab graph | Depth 64, nodes 4096, links 16384, work units 131072, named selectors 256 |
| Один node | Component entries 256, ordered children 4096; заявленные counts проверяются до expansion |
| Graph metadata | 8 MiB serialized/work budget; весь final witness envelope проверяется отдельно |
| Reader identity cache | Отдельные 8 MiB serialized records и до 20480 entries; это не общий budget графа |
| Hash | 32 MiB aggregate на reader одного witness; 2 MiB single object; 64 KiB streaming buffer, u64 precheck до I/O |
| TypeTree | Object 64 KiB до allocation; depth 16, values 32768, array 4096, string 1024 bytes, byte/typeless 4096 bytes, materialized 2 MiB |
| Definition parser | Input 64 KiB, depth 16, tokens 16384, nodes 4096, retained scalar 1024 bytes |
| Tutorial report | До 4096 placements /128 prefab types /4096 source files; definition reads 8 MiB aggregate; весь report и publication writer 8 MiB |

Эти числа ограничивают конкретные serialized/work/data операции; они **не являются
точной границей RSS или allocator peak**. Graph и reader cache считаются отдельно.
Budget errors прекращают построение и не превращаются в допустимый Unknown/Data
результат. При частичном I/O hash counter сохраняет фактически полученные bytes.

Sources только читаются; source/scratch/output guards отвергают traversal/reparse,
scratch/output внутри installation и перезапись. Definition bytes связываются с
GUID и hash, затем каждый включённый source повторно проверяется до публикации.
Source version — caller label, rights остаются `not_assessed-local-audit-only`.
В Git нет raw bundles/SDK payload, original assets или private runtime reports.
Unity/CLR не запускаются; Cargo/cache/audio/engine/client/CI этим срезом не меняются.

## Проверки: текущая граница подтверждения

По результату ведущего первые **14** targeted tests PASS: raw definition parser,
reader budget/hash cases и report guards. Дополнительные **15 graph synthetics**
также PASS; всего29targeted tests прошли,0failures.
Они проверяют полный/unknown component inventory, Rigidbody owner/reverse links,
классы/дубликаты/внешние ссылки, source child order/names, точный collider join,
cycles/ranges и preflight work/metadata caps.

Original Tutorial witness, повторяемость отчёта, фактические nodes/classes/names/
blockers и source hashes пока **pending**. C006 byte regression и fresh legacy
cache comparison также **pending**; ожидаемый legacy baseline — SHA-256
`a7232e7e0946bf18a8ce8fcb681b855520acf2c176d0ec23c94a4b4a1074c771`.
Полные fmt/Clippy/workspace/no-default/release/ownership проверки, final head и
CI остаются **pending**. Ведущий внесёт только фактически полученные результаты
в STATUS и versioned receipt; этот документ не объявляет runtime/audio готовность.
