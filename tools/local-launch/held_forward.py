"""Join a pinned Forward audit to the exact held manifest it was made against."""
import json

from item_world import checked

INDEX_LIMIT = 1 << 20


def qualified(index_path, report_path, report_sha256):
    # The offline audit identifies the archive's object, compares its program
    # payloads and checks keywords, render state, references and texture bytes.
    report = json.loads(checked(report_path, report_sha256, INDEX_LIMIT))
    index = json.loads(checked(index_path, report["held_sha256"], INDEX_LIMIT))
    if (report["schema"] != 1 or report["decal_stencil_required_in_deferred"] is not True
            or not report["materials"] or index["schema"] != 1):
        raise ValueError("unsupported material report")
    for row in report["materials"]:
        record = index["materials"][row["material"]]
        if ("forward" in record or record != row["descriptor"] or record["mode"] != 1
                or index["textures"][record["texture"]]["sha256"] != row["texture_sha256"]):
            raise ValueError("material or base texture differs from audited source")
        record["forward"] = {
            "shader_id": row["shader_id"],
            "shader_sha256": report["shader_sha256"],
            "keywords": ["_ALPHATEST_ON"],
            "source_sha256": record["source_sha256"],
        }
    return index
