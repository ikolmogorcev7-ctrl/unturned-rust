"""Join authored hand and item clips for local, baseline self-use profiles."""
import item_rewards
from item_world import indexed


def links(source, binding, model):
    """Match by definition and original asset identity, never just the arm pose."""
    kind = source["id"]
    if (model["id"] != kind or source["guid"] != binding["guid"]
            or source["guid"] != model["guid"] or binding["instance"] != model["instance_name"]
            or binding["hook"] != model["hook"] or binding["model"] != model["model"]):
        raise ValueError(f"{kind}: mismatched held object")
    actions = []
    roles = set()
    for slot in model["actions"]:
        role = slot["name"]
        original = source["animations"][role]
        if (role in roles or role not in ("Equip", "Use", "Refill", "Aid")
                or slot["clip"] != original["path_id"] or slot["slot"] != original["slot"]
                or slot["enabled"] is not original["enabled"]
                or slot["duration_ticks"] != original["ticks60"]):
            raise ValueError(f"{kind}: invalid {role} binding")
        roles.add(role)
        if not slot["enabled"]:
            continue
        hand = binding["actions"][role]
        if (hand["path_id"] != slot["clip"] or hand["ticks"] != slot["duration_ticks"]
                or not hand["id"]):
            raise ValueError(f"{kind}: held and hand clocks disagree")
        actions.append({"role": role, "arms": hand["id"], "path_id": int(slot["clip"])})
    if (roles != set(source["animations"]) or not {"Equip", "Use"} <= roles
            or {a["role"] for a in actions} != set(binding["actions"])):
        raise ValueError(f"{kind}: missing or extra actions")
    return {"guid": source["guid"], "actions": actions}


def bind(profile, catalog, bindings, held, warning, *, timed=False, rewards=None):
    sources = {i["id"]: i for i in catalog["items"]}
    models = {i["id"]: i for i in held["items"]}
    if (len(sources) != len(catalog["items"]) or len(models) != len(held["items"])
            or not warning.strip()):
        raise ValueError("ambiguous sources or missing spoilage text")
    parts = {}
    pending = []
    rows = indexed(profile["catalog"], True)
    grants = item_rewards.resolve(rows, sources, rewards)
    for kind, row in rows.items():
        if kind not in sources:
            continue
        item = sources[kind]
        binding = bindings["items"][str(kind)]
        parts[kind] = links(item, binding, models[kind])
        if item["type"] == "Refill":
            if "flask" not in row["definition"] or "refill" not in row["details"]:
                raise ValueError(f"{kind}: bind water contents before self-use")
            continue
        effect = item["effects"]
        use = item["consumption"]
        details = row["details"]
        if (not use["remove_on_success"] or use["quantity"] != 1 or not use["can_equip"]
                or effect["apply"] != "finish" or (not timed and (effect["vision"] or effect["warmth"]))
                or effect.get("explosion") or (use["self_rewards"] and kind not in grants)
                or effect["experience"]):
            if details.get("treatment"):
                raise ValueError(f"{kind}: partial action would omit effects")
            pending.append(kind)
            continue
        for key in ("food", "water", "health", "bones", "bleeding"):
            value = effect[key]
            if key in ("bones", "bleeding"):
                if value not in ("Heal", "None"):
                    raise ValueError(f"{kind}: unsupported injury change")
                value = value == "Heal"
            if details[key] != value:
                raise ValueError(f"{kind}: card and effect disagree for {key}")
        hand = binding["actions"]["Use"]
        action = {"action": hand["id"], "ticks": hand["ticks"]}
        if kind in grants:
            action["reward"] = grants[kind]
        for key in ("energy", "oxygen", "virus", "disinfectant", "vision", "warmth"):
            if effect[key]:
                action[key] = effect[key]
        if item["audio"]["pitch"] == [1, 1]:
            action["fixed_pitch"] = True
        elif item["audio"]["pitch"] != [0.9, 1.1]:
            raise ValueError(f"{kind}: unsupported pitch range")
        if not details["usable"] or details.get("treatment", action) != action:
            raise ValueError(f"{kind}: conflicting Use binding")
        if details["food"] or details["water"]:
            details["spoilage_warning"] = warning
        details["treatment"] = action
    return parts, pending
