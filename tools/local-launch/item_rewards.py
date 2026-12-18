"""Resolve self-use rewards by definition and GUID, before writing the local profile."""
import json

from item_world import checked


def load(folder, manifest_sha256):
    pins = json.loads(checked(folder / "files.json", manifest_sha256, 256 * 1024))

    def asset(name):
        pin = pins[name]
        data = checked(folder / name, pin["sha256"], 1024 * 1024)
        if len(data) != pin["bytes"]:
            raise ValueError(f"{name}: wrong length")
        return json.loads(data)

    return asset("rewards.json"), asset("delta/index.json")


def _container(spec, grant, record, row):
    target = spec["id"]
    definition = row["definition"]
    if (spec["amount"] != 1 or type(spec["amount"]) is not int
            or record["id"] != target or record["guid"] != spec["guid"]
            or record["dat_sha256"] != spec["sha256"] or record["dat"] != spec["dat"]
            or spec["name"] != row["name"] or definition["id"] != target
            or definition.get("slot", "none") != "none" or definition.get("storage")
            or definition.get("flask") or row["details"].get("treatment")
            or row["details"]["usable"] is not record["equippable"]):
        raise ValueError(f"{target}: unexpected return definition")
    payload = grant["state"]
    state = {("Supply", 0): "empty", ("Storage", 17): "storage",
             ("Storage", 21): "display"}.get((record["type"], len(payload)))
    if (not state or type(payload) is not list
            or any(type(v) is not int or v != 0 for v in payload)
            or grant != record["reward"]
            or grant != dict(kind=target, guid=spec["guid"], amount=1, quality=100,
                             origin="CRAFT", auto_equip=False, play_effect=False, state=payload)
            or definition.get("initial_state", state) != state):
        raise ValueError(f"{target}: unsupported initial state or grant policy")
    return state


def resolve(rows, sources, reference):
    """Check all links before assigning an immutable payload to a definition."""
    if reference is None:
        return {}
    table, index = reference
    actions, states = {}, {}
    for kind in rows.keys() & sources.keys():
        source = sources[kind]
        rewards = source["consumption"].get("self_rewards", [])
        link = table["by_id"].get(str(kind))
        if not rewards and not link:
            continue
        if (len(rewards) != 1 or not link or link["id"] != kind
                or link["guid"] != source["guid"] or table["by_guid"].get(link["guid"]) != kind
                or link["sha256"] != source["dat_sha256"] or link["stats"] != source["effects"]
                or link["size"] != rows[kind]["definition"]["size"]
                or link["name"] != rows[kind]["name"]):
            raise ValueError(f"{kind}: missing or mismatched reward")
        spec, = rewards
        if spec["type"] == "Flag_Bool":
            flag, value = spec["flag"], spec["value"]
            if (type(flag) is not int or not 0 <= flag <= 65535 or type(value) is not bool
                    or link.get("set_flag") != [flag, int(value)] or "grant" in link):
                raise ValueError(f"{kind}: invalid flag")
            actions[kind] = {"flag": {"id": flag, "value": value}}
        elif spec["type"] == "Item":
            target = spec["id"]
            grant = link.get("grant")
            if (type(target) is not int or target not in rows or target in sources
                    or "set_flag" in link or not grant or table["rewards"].get(str(target)) != grant
                    or index["by_guid"].get(spec["guid"]) != target):
                raise ValueError(f"{kind}: missing or mismatched return")
            states[target] = _container(spec, grant, index["by_id"][str(target)], rows[target])
            actions[kind] = {"item": target}
        else:
            raise ValueError(f"{kind}: unsupported reward type")
    for kind, state in states.items():
        rows[kind]["definition"]["initial_state"] = state
    return actions
